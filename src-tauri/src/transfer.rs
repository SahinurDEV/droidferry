//! Copying between the phone and this computer. No UI code here, so the tests
//! can run all of it against a virtual phone.

use std::collections::HashSet;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use mtp_rs::{
    ByteRange, CancelToken, DateTime, Error as MtpError, NewObjectInfo, ObjectHandle, Storage,
    UtcOffset, DEFAULT_CANCEL_TIMEOUT,
};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

use crate::names::{safe_local_name, unique};

#[derive(Debug)]
pub enum Failure {
    Cancelled,
    Phone(MtpError),
    Local(String),
}

impl From<MtpError> for Failure {
    fn from(e: MtpError) -> Self {
        match e {
            MtpError::Cancelled => Failure::Cancelled,
            e => Failure::Phone(e),
        }
    }
}

fn local(path: &Path) -> impl Fn(std::io::Error) -> Failure + '_ {
    move |e| Failure::Local(format!("{}: {e}", path.display()))
}

/// Where a transfer reports to, and how it learns that it should stop.
pub struct Job<'a> {
    pub cancel: &'a CancelToken,
    /// (current file, bytes done, bytes in total)
    pub report: &'a (dyn Fn(&str, u64, u64) + Send + Sync),
}

impl Job<'_> {
    fn check(&self) -> Result<(), Failure> {
        if self.cancel.is_cancelled() {
            Err(Failure::Cancelled)
        } else {
            Ok(())
        }
    }
}

pub fn parent_of(handle: ObjectHandle) -> Option<ObjectHandle> {
    (handle != ObjectHandle::ROOT).then_some(handle)
}

async fn local_names(dir: &Path) -> Result<HashSet<String>, Failure> {
    let mut names = HashSet::new();
    let mut entries = tokio::fs::read_dir(dir).await.map_err(local(dir))?;
    while let Some(entry) = entries.next_entry().await.map_err(local(dir))? {
        names.insert(entry.file_name().to_string_lossy().to_lowercase());
    }
    Ok(names)
}

async fn phone_names(
    storage: &Storage,
    folder: ObjectHandle,
    job: &Job<'_>,
) -> Result<HashSet<String>, Failure> {
    let objects = storage
        .list_objects_with_cancel(parent_of(folder), Some(job.cancel))
        .await?;
    Ok(objects.iter().map(|o| o.filename.to_lowercase()).collect())
}

/// Phones usually send local time without a zone. Read it in this computer's
/// zone, which is nearly always the phone's zone too.
fn unix_seconds(date: DateTime) -> Option<i64> {
    date.to_unix_seconds().or_else(|| {
        chrono::NaiveDate::from_ymd_opt(date.year.into(), date.month.into(), date.day.into())?
            .and_hms_opt(date.hour.into(), date.minute.into(), date.second.into())?
            .and_local_timezone(chrono::Local)
            .earliest()
            .map(|d| d.timestamp())
    })
}

struct PhoneFile {
    handle: ObjectHandle,
    path: PathBuf,
    size: u64,
    modified: Option<DateTime>,
}

/// Copy phone objects (files, or folders with everything in them) into
/// `dest`. Returns the paths created directly inside `dest`.
pub async fn download(
    storage: &Storage,
    handles: &[ObjectHandle],
    dest: &Path,
    job: &Job<'_>,
) -> Result<Vec<PathBuf>, Failure> {
    // Plan first, so the progress bar knows the total from the start.
    let mut taken = local_names(dest).await?;
    let (mut roots, mut dirs, mut files) = (Vec::new(), Vec::new(), Vec::new());
    let mut pending = Vec::new();
    for &handle in handles {
        job.check()?;
        let object = storage.get_object_info(handle).await?;
        let name = unique(&safe_local_name(&object.filename), &taken);
        taken.insert(name.to_lowercase());
        let path = dest.join(name);
        roots.push(path.clone());
        if object.is_folder() {
            pending.push((object.handle, path));
        } else {
            files.push(PhoneFile {
                handle,
                path,
                size: object.size,
                modified: object.modified,
            });
        }
    }
    while let Some((folder, dir)) = pending.pop() {
        let mut taken = HashSet::new();
        for object in storage
            .list_objects_with_cancel(Some(folder), Some(job.cancel))
            .await?
        {
            let name = unique(&safe_local_name(&object.filename), &taken);
            taken.insert(name.to_lowercase());
            let path = dir.join(name);
            if object.is_folder() {
                pending.push((object.handle, path));
            } else {
                files.push(PhoneFile {
                    handle: object.handle,
                    path,
                    size: object.size,
                    modified: object.modified,
                });
            }
        }
        dirs.push(dir);
    }

    for dir in &dirs {
        tokio::fs::create_dir_all(dir).await.map_err(local(dir))?;
    }
    let total = files.iter().map(|f| f.size).sum();
    let mut done = 0;
    for file in &files {
        job.check()?;
        done += download_file(storage, file, done, total, job).await?;
    }
    Ok(roots)
}

async fn download_file(
    storage: &Storage,
    file: &PhoneFile,
    done: u64,
    total: u64,
    job: &Job<'_>,
) -> Result<u64, Failure> {
    let name = file
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // Write under a temporary name: a file with its real name is always whole.
    let part = file.path.with_file_name(format!("{name}.droidferry-part"));
    let result = write_part(storage, file, &name, &part, done, total, job).await;
    let result = match result {
        // Someone may have created the real name while we were copying.
        Ok(_) if tokio::fs::try_exists(&file.path).await.unwrap_or(true) => Err(Failure::Local(
            format!("{} already exists", file.path.display()),
        )),
        Ok(size) => tokio::fs::rename(&part, &file.path)
            .await
            .map(|()| size)
            .map_err(local(&file.path)),
        Err(e) => Err(e),
    };
    if result.is_err() {
        let _ = tokio::fs::remove_file(&part).await;
    }
    result
}

async fn write_part(
    storage: &Storage,
    file: &PhoneFile,
    name: &str,
    part: &Path,
    done: u64,
    total: u64,
    job: &Job<'_>,
) -> Result<u64, Failure> {
    let mut out = tokio::fs::File::create(part).await.map_err(local(part))?;
    let mut body = storage.download(file.handle, ByteRange::Full).await?;
    let mut received = 0u64;
    (job.report)(name, done, total);
    while let Some(chunk) = body.next_chunk().await {
        let chunk = chunk?;
        if job.cancel.is_cancelled() {
            let _ = body.cancel(DEFAULT_CANCEL_TIMEOUT).await;
            return Err(Failure::Cancelled);
        }
        if let Err(e) = out.write_all(&chunk).await {
            let _ = body.cancel(DEFAULT_CANCEL_TIMEOUT).await;
            return Err(local(part)(e));
        }
        received += chunk.len() as u64;
        (job.report)(name, done + received, total);
    }
    if received != body.size() {
        return Err(Failure::Local(format!(
            "{name}: the phone sent {received} of {} bytes",
            body.size()
        )));
    }
    out.flush().await.map_err(local(part))?;
    let out = out.into_std().await;
    if let Some(secs) = file.modified.and_then(unix_seconds) {
        if let Ok(secs) = u64::try_from(secs) {
            // Keeping the date is nice to have; not every disk supports it.
            let _ = out.set_modified(UNIX_EPOCH + Duration::from_secs(secs));
        }
    }
    out.sync_all().map_err(local(part))?;
    Ok(received)
}

enum Step {
    /// Go into this new folder, created inside the current one.
    Enter(String),
    Leave,
    File {
        path: PathBuf,
        name: String,
        size: u64,
    },
}

/// Copy local files and folders into a phone folder. Returns the handles
/// created directly inside `folder`.
pub async fn upload(
    storage: &Storage,
    folder: ObjectHandle,
    paths: &[PathBuf],
    job: &Job<'_>,
) -> Result<Vec<ObjectHandle>, Failure> {
    let mut taken = phone_names(storage, folder, job).await?;
    let mut steps = Vec::new();
    for path in paths {
        let name = path
            .file_name()
            .ok_or_else(|| Failure::Local(format!("{} cannot be copied", path.display())))?
            .to_string_lossy();
        let name = unique(&safe_local_name(&name), &taken);
        taken.insert(name.to_lowercase());
        let path = path.clone();
        steps.extend(
            tokio::task::spawn_blocking(move || {
                let mut steps = Vec::new();
                plan_upload(&path, name, &mut steps).map(|()| steps)
            })
            .await
            .map_err(|e| Failure::Local(e.to_string()))??,
        );
    }
    let total = steps
        .iter()
        .map(|s| {
            if let Step::File { size, .. } = s {
                *size
            } else {
                0
            }
        })
        .sum();
    // Zero can mean "the phone did not say", so only a known limit counts.
    let free = storage.info().free_space;
    if free > 0 && total > free {
        return Err(Failure::Phone(MtpError::StorageFull));
    }

    let mut stack = vec![folder];
    let mut created = Vec::new();
    let mut done = 0;
    for step in steps {
        job.check()?;
        let parent = parent_of(*stack.last().expect("Enter and Leave are balanced"));
        let top = stack.len() == 1;
        match step {
            Step::Enter(name) => {
                let handle = storage.create_folder(parent, &name).await?;
                if top {
                    created.push(handle);
                }
                stack.push(handle);
            }
            Step::Leave => {
                stack.pop();
            }
            Step::File { path, name, size } => {
                let handle =
                    upload_file(storage, parent, &path, &name, size, done, total, job).await?;
                done += size;
                if top {
                    created.push(handle);
                }
            }
        }
    }
    Ok(created)
}

fn plan_upload(path: &Path, name: String, steps: &mut Vec<Step>) -> Result<(), Failure> {
    let meta = std::fs::metadata(path).map_err(local(path))?;
    if !meta.is_dir() {
        steps.push(Step::File {
            path: path.to_owned(),
            name,
            size: meta.len(),
        });
        return Ok(());
    }
    steps.push(Step::Enter(name));
    let mut taken = HashSet::new();
    let mut entries: Vec<_> = std::fs::read_dir(path)
        .and_then(Iterator::collect)
        .map_err(local(path))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        // Links inside a folder can point anywhere, even back to the folder
        // itself, so they are not followed.
        let kind = entry.file_type().map_err(local(path))?;
        if kind.is_symlink() || entry.file_name() == ".DS_Store" {
            continue;
        }
        let name = unique(
            &safe_local_name(&entry.file_name().to_string_lossy()),
            &taken,
        );
        taken.insert(name.to_lowercase());
        plan_upload(&entry.path(), name, steps)?;
    }
    steps.push(Step::Leave);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn upload_file(
    storage: &Storage,
    parent: Option<ObjectHandle>,
    path: &Path,
    name: &str,
    size: u64,
    done: u64,
    total: u64,
    job: &Job<'_>,
) -> Result<ObjectHandle, Failure> {
    let file = tokio::fs::File::open(path).await.map_err(local(path))?;
    let mut info = NewObjectInfo::file(name, size);
    let modified = file.metadata().await.ok().and_then(|m| m.modified().ok());
    if let Some(date) = modified
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .and_then(|d| DateTime::from_unix_seconds(d.as_secs() as i64, UtcOffset::UTC))
    {
        info = info.with_modified(date);
    }
    (job.report)(name, done, total);
    let result = storage
        .upload_with_progress(
            parent,
            info,
            ReaderStream::with_capacity(file, 256 * 1024),
            |p| {
                (job.report)(name, done + p.bytes_transferred, total);
                if job.cancel.is_cancelled() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        )
        .await;
    match result {
        Ok(handle) => Ok(handle),
        Err(e) => {
            // Do not leave a half-written file under its real name.
            if let Some(partial) = e.partial {
                let _ = storage.delete(partial).await;
            }
            Err(if job.cancel.is_cancelled() {
                Failure::Cancelled
            } else {
                e.source.into()
            })
        }
    }
}
