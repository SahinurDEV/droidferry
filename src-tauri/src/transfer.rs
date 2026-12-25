//! Copying between the phone and this computer. No UI code here, so the tests
//! can run all of it against a virtual phone.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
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

fn already_exists(path: &Path) -> Failure {
    Failure::Local(format!("{} already exists", path.display()))
}

/// Where a transfer reports to, and how it learns that it should stop.
pub struct Job<'a> {
    pub cancel: &'a CancelToken,
    /// (current file, bytes done, bytes in total)
    pub report: &'a (dyn Fn(&str, u64, u64) + Send + Sync),
    /// (number of the file that starts now, files to copy in all)
    pub file: &'a (dyn Fn(u64, u64) + Send + Sync),
    /// Set when the copy is only paused and not given up.
    pub paused: &'a AtomicBool,
    /// Told about every half-received file that is kept to go on from.
    pub kept: &'a (dyn Fn(&Path) + Send + Sync),
    /// Leave out what the phone hides: names that begin with a dot.
    pub skip_hidden: bool,
}

/// For a copy that is never paused.
pub static NOT_PAUSED: AtomicBool = AtomicBool::new(false);

/// What to do with a dropped file when the phone folder has another file of
/// that name. A file of the same size is always taken for the same file.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SameName {
    /// Keep both: the new one gets a number after its name.
    #[default]
    Both,
    Replace,
    Skip,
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

/// A phone object (a file, or a folder with everything in it) to copy.
pub struct Wanted {
    pub handle: ObjectHandle,
    /// Where it goes.
    pub path: PathBuf,
    /// Where it would have gone if nothing had been in the way. When the same
    /// thing is already there, the copy continues there instead.
    pub twin: Option<PathBuf>,
}

/// What a copy did.
#[derive(Debug, Default)]
pub struct Outcome {
    /// Files copied now.
    pub copied: u64,
    /// Files that were already there, with the same name and size.
    pub skipped: u64,
    /// Files that could not be copied, and why. The others were still copied.
    pub failed: Vec<(String, Failure)>,
    /// Uploads only: what is now directly inside the target folder.
    pub made: Vec<ObjectHandle>,
}

impl Failure {
    /// Whether the whole copy must stop, and not only one file.
    pub(crate) fn stops_all(&self) -> bool {
        match self {
            Failure::Cancelled => true,
            Failure::Local(_) => false,
            Failure::Phone(e) => !matches!(
                e,
                MtpError::NotFound
                    | MtpError::StaleHandle
                    | MtpError::AccessDenied
                    | MtpError::Unsupported
                    | MtpError::NameTooLong { .. }
                    | MtpError::AlreadyExists
            ),
        }
    }
}

impl Outcome {
    /// Count one file. An error that concerns only this file is noted, and the
    /// copy goes on.
    fn count<T>(&mut self, name: &str, result: Result<T, Failure>) -> Result<Option<T>, Failure> {
        match result {
            Ok(value) => {
                self.copied += 1;
                Ok(Some(value))
            }
            Err(e) if e.stops_all() => Err(e),
            Err(e) => {
                self.failed.push((name.to_owned(), e));
                Ok(None)
            }
        }
    }
}

/// A phone that cannot say sizes over 4 GB says this instead.
const SIZE_UNKNOWN: u64 = u32::MAX as u64;

/// What is in a local folder: the name in lower case, then the name as it is
/// and, for a file, its size. A folder that is not there is empty.
fn local_names(dir: &Path) -> Result<HashMap<String, (String, Option<u64>)>, Failure> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(HashMap::new()),
        Err(e) => return Err(local(dir)(e)),
    };
    let mut names = HashMap::new();
    for entry in entries {
        let entry = entry.map_err(local(dir))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let size = match entry.metadata() {
            Ok(meta) if meta.is_file() => Some(meta.len()),
            Ok(meta) if meta.is_dir() => None,
            // Something else with this name: never the same as a phone file.
            _ => Some(u64::MAX),
        };
        names.insert(name.to_lowercase(), (name, size));
    }
    Ok(names)
}

/// A name next to `path` that is still free.
fn free_sibling(path: &Path) -> Result<PathBuf, Failure> {
    let dir = path.parent().unwrap_or(Path::new(""));
    let taken = local_names(dir)?.into_keys().collect();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    Ok(dir.join(unique(&name, &taken)))
}

/// Copy phone objects to this computer. A file that is already there with the
/// same size is left alone, and a folder that is already there is filled up, so
/// that a copy that was cut short can simply be made again. Nothing is ever
/// overwritten.
pub async fn download(
    storage: &Storage,
    wanted: &[Wanted],
    job: &Job<'_>,
) -> Result<Outcome, Failure> {
    let mut out = Outcome::default();
    // Plan first, so the progress bar knows the total from the start.
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    let mut pending = Vec::new();
    for want in wanted {
        job.check()?;
        let object = storage.get_object_info(want.handle).await?;
        let same = |path: &Path| match std::fs::metadata(path) {
            Ok(meta) if object.is_folder() => meta.is_dir(),
            Ok(meta) => meta.is_file() && meta.len() == object.size,
            Err(_) => false,
        };
        let path = match &want.twin {
            Some(twin) if same(twin) => twin,
            _ => &want.path,
        };
        if same(path) && !object.is_folder() {
            out.skipped += 1;
            continue;
        }
        let path = if same(path) || !path.try_exists().map_err(local(path))? {
            path.clone()
        } else {
            free_sibling(path)?
        };
        if object.is_folder() {
            pending.push((object.handle, path));
        } else {
            files.push(PhoneFile {
                handle: want.handle,
                path,
                size: object.size,
                modified: object.modified,
            });
        }
    }
    while let Some((folder, dir)) = pending.pop() {
        let mut there = local_names(&dir)?;
        let mut taken: HashSet<String> = there.keys().cloned().collect();
        for object in storage
            .list_objects_with_cancel(Some(folder), Some(job.cancel))
            .await?
        {
            if job.skip_hidden && object.filename.starts_with('.') {
                continue;
            }
            let name = safe_local_name(&object.filename);
            // Taking it out of `there` means that only one phone object can
            // match what is already in the folder.
            let name = match there.remove(&name.to_lowercase()) {
                Some((_, Some(size))) if !object.is_folder() && size == object.size => {
                    out.skipped += 1;
                    continue;
                }
                Some((name, None)) if object.is_folder() => name,
                _ => unique(&name, &taken),
            };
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
    for (n, file) in files.iter().enumerate() {
        job.check()?;
        (job.file)(n as u64 + 1, files.len() as u64);
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        let result = download_file(storage, file, &name, done, total, job).await;
        out.count(&name, result)?;
        done += file.size;
    }
    Ok(out)
}

async fn download_file(
    storage: &Storage,
    file: &PhoneFile,
    name: &str,
    done: u64,
    total: u64,
    job: &Job<'_>,
) -> Result<u64, Failure> {
    // Write under a temporary name: a file with its real name is always whole.
    // The size is in that name, so that only a half of this very file is
    // ever gone on from.
    let part = file
        .path
        .with_file_name(format!("{name}.{}.droidferry-part", file.size));
    let result = write_part(storage, file, name, &part, done, total, job).await;
    let result = match result {
        // Someone may have created the real name while we were copying.
        Ok(_) if tokio::fs::try_exists(&file.path).await.unwrap_or(true) => {
            Err(already_exists(&file.path))
        }
        Ok(size) => tokio::fs::rename(&part, &file.path)
            .await
            .map(|()| size)
            .map_err(local(&file.path)),
        Err(e) => Err(e),
    };
    if let Err(e) = &result {
        // A pause, or a phone that went away: the half that is there is kept,
        // and the next try goes on from it.
        let keep = match e {
            Failure::Cancelled => job.paused.load(Ordering::Relaxed),
            Failure::Phone(_) => e.stops_all(),
            Failure::Local(_) => false,
        };
        let has = tokio::fs::metadata(&part).await.map_or(0, |m| m.len());
        if keep && has > 0 {
            (job.kept)(&part);
        } else {
            let _ = tokio::fs::remove_file(&part).await;
        }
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
    // Go on from a half that an earlier try left, if the phone can do that.
    let have = tokio::fs::metadata(part).await.map_or(0, |m| m.len());
    let rest = if have > 0 && have < file.size {
        storage
            .download(file.handle, ByteRange::From(have))
            .await
            .ok()
    } else {
        None
    };
    let (mut out, mut body, mut received) = match rest {
        Some(body) => {
            let out = tokio::fs::OpenOptions::new().append(true).open(part).await;
            (out.map_err(local(part))?, body, have)
        }
        None => {
            let out = tokio::fs::File::create(part).await.map_err(local(part))?;
            let body = storage.download(file.handle, ByteRange::Full).await?;
            (out, body, 0)
        }
    };
    (job.report)(name, done + received, total);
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

/// A local file or folder to upload.
enum Node {
    File {
        path: PathBuf,
        name: String,
        size: u64,
    },
    Folder {
        name: String,
        inside: Vec<Node>,
    },
}

enum Step {
    /// Go into this new folder, created inside the current one.
    Make(String),
    /// Go into this folder, which is already on the phone.
    Enter(ObjectHandle),
    Leave,
    File {
        path: PathBuf,
        name: String,
        size: u64,
        /// The phone file that this one takes the place of, and its name.
        replaces: Option<(ObjectHandle, String)>,
    },
}

/// Copy local files and folders into a phone folder. A file that is already
/// there with the same size is left alone, and a folder that is already there
/// is filled up, so that a copy that was cut short can simply be made again.
/// `same_name` is for the dropped files themselves, not for what is in folders.
pub async fn upload(
    storage: &Storage,
    folder: ObjectHandle,
    paths: &[PathBuf],
    same_name: SameName,
    job: &Job<'_>,
) -> Result<Outcome, Failure> {
    let mut out = Outcome::default();
    let mut nodes = Vec::new();
    for path in paths {
        job.check()?;
        let shown = path.file_name().unwrap_or(path.as_os_str());
        let shown = shown.to_string_lossy().into_owned();
        let name = safe_local_name(&shown);
        let path = path.clone();
        let read = tokio::task::spawn_blocking(move || read_tree(&path, name));
        match read.await.map_err(|e| Failure::Local(e.to_string()))? {
            Ok(node) => nodes.push(node),
            Err(e) => out.failed.push((shown, e)),
        }
    }
    let mut steps = Vec::new();
    let plan = Plan {
        storage,
        job,
        same_name,
    };
    plan_upload(plan, Some(folder), nodes, &mut steps, &mut out).await?;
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

    // `None` is a folder that could not be made: what belongs in it fails too.
    let mut stack = vec![Some(folder)];
    let mut done = 0;
    let count = steps
        .iter()
        .filter(|s| matches!(s, Step::File { .. }))
        .count() as u64;
    let mut number = 0;
    for step in steps {
        job.check()?;
        let parent = *stack.last().expect("entering and leaving are balanced");
        let top = stack.len() == 1;
        let made = match step {
            Step::Enter(handle) => {
                stack.push(Some(handle));
                Some(handle)
            }
            Step::Make(name) => {
                let made = match parent {
                    Some(parent) => {
                        let made = storage.create_folder(parent_of(parent), &name).await;
                        out.count(&name, made.map_err(Failure::from))?
                    }
                    None => None,
                };
                // Only files are counted.
                out.copied -= u64::from(made.is_some());
                stack.push(made);
                made
            }
            Step::Leave => {
                stack.pop();
                None
            }
            Step::File {
                path,
                name,
                size,
                replaces,
            } => {
                number += 1;
                (job.file)(number, count);
                let result = match parent {
                    Some(parent) => {
                        let parent = parent_of(parent);
                        upload_file(storage, parent, &path, &name, size, done, total, job).await
                    }
                    None => Err(Failure::Local("its folder could not be made".into())),
                };
                done += size;
                let made = out.count(&name, result)?;
                // The old file goes only when the new one is whole on the
                // phone. If the phone then cannot rename, both names stay.
                if let (Some(new), Some((old, name))) = (made, replaces) {
                    if storage.delete(old).await.is_ok() {
                        let _ = storage.rename(new, &name).await;
                    }
                }
                made
            }
        };
        if top {
            out.made.extend(made);
        }
    }
    Ok(out)
}

fn read_tree(path: &Path, name: String) -> Result<Node, Failure> {
    let meta = std::fs::metadata(path).map_err(local(path))?;
    if !meta.is_dir() {
        return Ok(Node::File {
            path: path.to_owned(),
            name,
            size: meta.len(),
        });
    }
    let mut entries: Vec<_> = std::fs::read_dir(path)
        .and_then(Iterator::collect)
        .map_err(local(path))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut inside = Vec::new();
    for entry in entries {
        // Links inside a folder can point anywhere, even back to the folder
        // itself, so they are not followed.
        let kind = entry.file_type().map_err(local(path))?;
        if kind.is_symlink() || entry.file_name() == ".DS_Store" {
            continue;
        }
        let name = safe_local_name(&entry.file_name().to_string_lossy());
        inside.push(read_tree(&entry.path(), name)?);
    }
    Ok(Node::Folder { name, inside })
}

#[derive(Clone, Copy)]
struct Plan<'a> {
    storage: &'a Storage,
    job: &'a Job<'a>,
    same_name: SameName,
}

/// Turn local files into steps, leaving out what the phone folder already has.
/// `folder` is `None` for a folder that is not on the phone yet.
fn plan_upload<'a>(
    plan: Plan<'a>,
    folder: Option<ObjectHandle>,
    nodes: Vec<Node>,
    steps: &'a mut Vec<Step>,
    out: &'a mut Outcome,
) -> Pin<Box<dyn Future<Output = Result<(), Failure>> + Send + 'a>> {
    Box::pin(async move {
        let Plan {
            storage,
            job,
            same_name,
        } = plan;
        // What is inside a dropped folder is never asked about.
        let inner = Plan {
            same_name: SameName::Both,
            ..plan
        };
        // The name in lower case, then the handle and, for a file, its size.
        let mut there = HashMap::new();
        if let Some(folder) = folder {
            for o in storage
                .list_objects_with_cancel(parent_of(folder), Some(job.cancel))
                .await?
            {
                let size = (!o.is_folder()).then_some(o.size);
                there.insert(o.filename.to_lowercase(), (o.handle, size));
            }
        }
        let mut taken: HashSet<String> = there.keys().cloned().collect();
        for node in nodes {
            let name = match &node {
                Node::File { name, .. } | Node::Folder { name, .. } => name,
            };
            // Taking it out of `there` means that only one local file can
            // match what is already on the phone.
            let same = there.remove(&name.to_lowercase());
            let free = unique(name, &taken);
            let original = name.clone();
            match (node, same) {
                (Node::File { size, .. }, Some((_, Some(on_phone))))
                    if on_phone == size || (on_phone == SIZE_UNKNOWN && size > SIZE_UNKNOWN) =>
                {
                    out.skipped += 1;
                }
                (Node::Folder { inside, .. }, Some((handle, None))) => {
                    steps.push(Step::Enter(handle));
                    plan_upload(inner, Some(handle), inside, steps, out).await?;
                    steps.push(Step::Leave);
                }
                (Node::File { .. }, Some((_, Some(_)))) if same_name == SameName::Skip => {
                    out.skipped += 1;
                }
                (Node::File { path, size, .. }, same) => {
                    let replaces = match same {
                        Some((old, Some(_))) if same_name == SameName::Replace => {
                            Some((old, original))
                        }
                        _ => None,
                    };
                    taken.insert(free.to_lowercase());
                    steps.push(Step::File {
                        path,
                        name: free,
                        size,
                        replaces,
                    });
                }
                (Node::Folder { inside, .. }, _) => {
                    taken.insert(free.to_lowercase());
                    steps.push(Step::Make(free));
                    plan_upload(inner, None, inside, steps, out).await?;
                    steps.push(Step::Leave);
                }
            }
        }
        Ok(())
    })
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
