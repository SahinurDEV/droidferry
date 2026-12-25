//! DroidFerry: the commands that the window (in `ui/`) can call.

pub mod demo;
#[cfg(target_os = "macos")]
mod drag_out;
#[cfg(target_os = "macos")]
mod look;
pub mod names;
pub mod transfer;
pub mod usb;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine;
use mtp_rs::{
    CancelToken, Error as MtpError, MtpDevice, ObjectHandle, ObjectInfo, Storage, StorageId,
};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
#[cfg(target_os = "macos")]
use tauri::Manager;
use tauri::{AppHandle, State};

use transfer::{Failure, Job, SameName};

/// Without a ready-made thumbnail, only pictures this small are read whole.
const MAX_THUMB_FALLBACK: u64 = 2 << 20;

#[derive(Default)]
struct App {
    phone: Mutex<Option<MtpDevice>>,
    /// The phone's storages as they were when it was connected. Asking the
    /// phone for one again costs a question each time, and a folder listing
    /// or a thumbnail has no use for fresh free-space numbers.
    storages: Mutex<Vec<Arc<Storage>>>,
    /// How long the last connecting and the last listing took, for the report.
    times: Mutex<Vec<String>>,
    transfers: Mutex<HashMap<String, Arc<Running>>>,
    /// Half-received files that a paused or broken-off copy left to go on
    /// from, by transfer. They are removed when the copy is given up.
    parts: Mutex<HashMap<String, Vec<PathBuf>>>,
}

/// `code` lets the window offer help; `message` is shown as it is.
#[derive(Serialize)]
struct Problem {
    code: &'static str,
    message: String,
}

impl Problem {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl From<MtpError> for Problem {
    fn from(e: MtpError) -> Self {
        let (code, message) = match &e {
            MtpError::Cancelled => ("cancelled", "Cancelled.".into()),
            MtpError::ExclusiveAccess => ("busy", "Another program is using the phone.".into()),
            MtpError::PermissionDenied => (
                "permission",
                "This computer does not let DroidFerry use the phone. On Linux, add a udev rule (see the README).".into(),
            ),
            MtpError::Disconnected | MtpError::NoDevice | MtpError::DeviceReset => {
                ("gone", "The phone was disconnected. Plug it in again, then reconnect.".into())
            }
            MtpError::StorageFull => ("full", "There is not enough free space on the phone.".into()),
            MtpError::AccessDenied => ("denied", "The phone refused this. The file or storage may be read-only.".into()),
            MtpError::Unsupported => ("unsupported", "This phone does not support that.".into()),
            MtpError::StaleHandle | MtpError::NotFound => {
                ("stale", "That item has changed on the phone. Refresh and try again.".into())
            }
            MtpError::Busy | MtpError::Timeout => {
                ("slow", "The phone did not answer in time. Unlock it and try again.".into())
            }
            e => ("other", e.to_string()),
        };
        Self { code, message }
    }
}

impl From<Failure> for Problem {
    fn from(e: Failure) -> Self {
        match e {
            Failure::Cancelled => MtpError::Cancelled.into(),
            Failure::Phone(e) => e.into(),
            Failure::Local(message) => Self::new("local", message),
        }
    }
}

type Answer<T> = Result<T, Problem>;

// Handles are 64-bit, more than a JavaScript number can hold, so the window
// only ever sees them as text.
fn parse(id: &str) -> Answer<u64> {
    id.parse()
        .map_err(|_| Problem::new("other", "Invalid item."))
}

impl App {
    fn phone(&self) -> Answer<MtpDevice> {
        self.phone
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| MtpError::NoDevice.into())
    }

    /// The storage with free-space numbers of this moment.
    async fn storage(&self, id: &str) -> Answer<Storage> {
        Ok(self.phone()?.storage(StorageId(parse(id)?)).await?)
    }

    /// The storage as it was when the phone was connected: no question to
    /// the phone. For everything that does not need the free space.
    async fn known_storage(&self, id: &str) -> Answer<Arc<Storage>> {
        let wanted = StorageId(parse(id)?);
        let known = self
            .storages
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.id() == wanted)
            .cloned();
        match known {
            Some(storage) => Ok(storage),
            None => Ok(Arc::new(self.storage(id).await?)),
        }
    }

    fn forget_phone(&self) {
        self.storages.lock().unwrap().clear();
        self.phone.lock().unwrap().take();
    }

    fn keep_part(&self, transfer: &str, part: &Path) {
        let mut parts = self.parts.lock().unwrap();
        let kept = parts.entry(transfer.to_owned()).or_default();
        if !kept.iter().any(|p| p == part) {
            kept.push(part.to_owned());
        }
    }

    /// Remove the halves of one transfer, or of all of them.
    fn drop_parts(&self, transfer: Option<&str>) {
        let mut parts = self.parts.lock().unwrap();
        let gone: Vec<PathBuf> = match transfer {
            Some(id) => parts.remove(id).unwrap_or_default(),
            None => parts.drain().flat_map(|(_, kept)| kept).collect(),
        };
        for part in gone {
            let _ = std::fs::remove_file(part);
        }
    }

    fn note_time(&self, what: &str, line: String) {
        let mut times = self.times.lock().unwrap();
        times.retain(|t| !t.starts_with(what));
        times.push(format!("{what}: {line}"));
    }
}

/// `--demo` on the command line opens the demo phone at once.
#[tauri::command]
fn wants_demo() -> bool {
    std::env::args().any(|arg| arg == "--demo")
}

#[derive(Serialize)]
struct FoundPhone {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct Found {
    phones: Vec<FoundPhone>,
    /// Names of phones that are plugged in without file transfer.
    charging: Vec<String>,
    /// An iPhone or iPad is plugged in: not what this app is for.
    iphone: bool,
}

#[tauri::command]
async fn find_phones() -> Answer<Found> {
    tauri::async_runtime::spawn_blocking(look_for_phones)
        .await
        .map_err(|e| Problem::new("other", e.to_string()))?
}

#[tauri::command]
async fn usb_report(app: State<'_, App>) -> Answer<String> {
    let mut report = tauri::async_runtime::spawn_blocking(usb::report)
        .await
        .map_err(|e| Problem::new("other", e.to_string()))?;
    for line in app.times.lock().unwrap().iter() {
        report.push_str(line);
        report.push('\n');
    }
    Ok(report)
}

fn look_for_phones() -> Answer<Found> {
    let mut found = MtpDevice::list_devices_with_known(&usb::hidden_file_transfer())?;
    let iphone = found.iter().any(|d| d.vendor_id == usb::APPLE);
    found.retain(|d| d.vendor_id != usb::APPLE);
    let ready: Vec<_> = found.iter().map(|d| (d.vendor_id, d.product_id)).collect();
    let charging = usb::charging_only(&ready);
    let phones = found
        .into_iter()
        .map(|d| FoundPhone {
            id: d.location_id.to_string(),
            name: d
                .product
                .or(d.manufacturer)
                .unwrap_or_else(|| "Android phone".into()),
        })
        .collect();
    Ok(Found {
        phones,
        charging,
        iphone,
    })
}

#[derive(Serialize)]
struct StorageView {
    id: String,
    name: String,
    free: u64,
    total: u64,
    writable: bool,
}

#[derive(Serialize)]
struct PhoneView {
    name: String,
    storages: Vec<StorageView>,
    can_upload: bool,
    can_delete: bool,
    can_rename: bool,
    can_create_folder: bool,
}

/// `id` comes from `find_phones`; without one, the demo phone is opened.
#[tauri::command]
async fn connect(app: State<'_, App>, id: Option<String>, take_over: bool) -> Answer<PhoneView> {
    // Let go of the old session first: a phone accepts only one.
    app.forget_phone();
    let started = Instant::now();
    let device = match id {
        Some(id) => open_phone(parse(&id)?, take_over).await?,
        None => {
            let dir = demo::default_dir();
            demo::prepare(&dir).map_err(|e| Problem::new("local", e.to_string()))?;
            demo::open(&dir).await?
        }
    };
    let opened = started.elapsed();
    let (view, storages) = describe(&device).await?;
    app.note_time(
        "Connecting",
        format!(
            "opened in {} ms, storages in {} ms",
            opened.as_millis(),
            (started.elapsed() - opened).as_millis()
        ),
    );
    *app.storages.lock().unwrap() = storages.into_iter().map(Arc::new).collect();
    *app.phone.lock().unwrap() = Some(device);
    Ok(view)
}

/// The connected phone again, with fresh free-space numbers.
#[tauri::command]
async fn phone_info(app: State<'_, App>) -> Answer<PhoneView> {
    Ok(describe(&app.phone()?).await?.0)
}

async fn describe(device: &MtpDevice) -> Answer<(PhoneView, Vec<Storage>)> {
    let storages = device.storages().await?;
    if storages.is_empty() {
        return Err(Problem::new(
            "locked",
            "The phone is not sharing its files yet. Unlock it and choose \"File transfer\" in its USB notification.",
        ));
    }
    let (info, can) = (device.device_info(), device.capabilities());
    let view = PhoneView {
        name: info.model.clone(),
        can_upload: can.can_upload,
        can_delete: can.can_delete,
        can_rename: can.can_rename,
        can_create_folder: can.can_create_folder,
        storages: storages
            .iter()
            .map(|s| StorageView {
                id: s.id().0.to_string(),
                name: s.info().description.clone(),
                free: s.info().free_space,
                total: s.info().total_capacity,
                writable: s.info().is_writable,
            })
            .collect(),
    };
    Ok((view, storages))
}

#[tauri::command]
fn disconnect(app: State<'_, App>) {
    for running in app.transfers.lock().unwrap().values() {
        running.cancel.cancel();
    }
    app.forget_phone();
}

/// Open a phone. With `take_over`, first stop `ptpcamerad`, the macOS camera
/// service that takes every phone for itself. macOS restarts it at once, so
/// this is a race that can need a few rounds. The window only sets `take_over`
/// after the user asked for it.
async fn open_phone(location: u64, take_over: bool) -> Result<MtpDevice, MtpError> {
    let rounds = if take_over && cfg!(target_os = "macos") {
        10
    } else {
        1
    };
    let mut result = Err(MtpError::NoDevice);
    for _ in 0..rounds {
        if rounds > 1 {
            let _ = tokio::process::Command::new("/usr/bin/pkill")
                .args(["-9", "-x", "ptpcamerad"])
                .status()
                .await;
        }
        result = MtpDevice::builder()
            .known_devices(&usb::hidden_file_transfer())
            .open_by_location(location)
            .await;
        if !matches!(&result, Err(e) if e.is_exclusive_access()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
    result
}

#[derive(Serialize)]
struct Item {
    /// The object handle.
    id: String,
    name: String,
    folder: bool,
    hidden: bool,
    size: u64,
    /// ISO 8601; without a zone it means local time.
    modified: Option<String>,
}

fn phone_item(o: ObjectInfo) -> Item {
    let modified = o.modified.map(|d| {
        let zone = match (d.offset, d.to_unix_seconds()) {
            (Some(_), Some(secs)) => {
                return chrono::DateTime::from_timestamp(secs, 0)
                    .unwrap_or_default()
                    .to_rfc3339()
            }
            _ => "",
        };
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
            d.year, d.month, d.day, d.hour, d.minute, d.second
        )
    });
    Item {
        id: o.handle.0.to_string(),
        folder: o.is_folder(),
        hidden: o.filename.starts_with('.'),
        size: o.size,
        modified,
        name: o.filename,
    }
}

#[tauri::command]
async fn list_phone(app: State<'_, App>, storage: String, folder: String) -> Answer<Vec<Item>> {
    let storage = app.known_storage(&storage).await?;
    let folder = transfer::parent_of(ObjectHandle(parse(&folder)?));
    let started = Instant::now();
    let found = storage.list_objects(folder).await?;
    app.note_time(
        "Last folder",
        format!(
            "{} items in {} ms",
            found.len(),
            started.elapsed().as_millis()
        ),
    );
    Ok(found.into_iter().map(phone_item).collect())
}

fn check_name(name: &str) -> Answer<&str> {
    let name = name.trim();
    if name.is_empty() || names::safe_local_name(name) != name {
        return Err(Problem::new(
            "name",
            "That name cannot be used. Leave out / \\ : * ? \" < > | and do not end it with a dot.",
        ));
    }
    Ok(name)
}

#[tauri::command]
async fn new_phone_folder(
    app: State<'_, App>,
    storage: String,
    folder: String,
    name: String,
) -> Answer<String> {
    let name = check_name(&name)?;
    let storage = app.storage(&storage).await?;
    let parent = transfer::parent_of(ObjectHandle(parse(&folder)?));
    free_name(&storage, parent, name, None).await?;
    Ok(storage.create_folder(parent, name).await?.0.to_string())
}

#[tauri::command]
async fn rename_on_phone(
    app: State<'_, App>,
    storage: String,
    id: String,
    name: String,
) -> Answer<()> {
    let name = check_name(&name)?;
    let storage = app.storage(&storage).await?;
    let handle = ObjectHandle(parse(&id)?);
    let parent = transfer::parent_of(storage.get_object_info(handle).await?.parent);
    free_name(&storage, parent, name, Some(handle)).await?;
    Ok(storage.rename(handle, name).await?)
}

/// Phones differ in what they do with a name that exists, so never ask them.
async fn free_name(
    storage: &Storage,
    parent: Option<ObjectHandle>,
    name: &str,
    except: Option<ObjectHandle>,
) -> Answer<()> {
    let wanted = name.to_lowercase();
    let taken = storage
        .list_objects(parent)
        .await?
        .iter()
        .any(|o| Some(o.handle) != except && o.filename.to_lowercase() == wanted);
    if taken {
        return Err(Problem::new(
            "name",
            format!("\"{name}\" already exists in this folder."),
        ));
    }
    Ok(())
}

#[tauri::command]
async fn delete_on_phone(app: State<'_, App>, storage: String, ids: Vec<String>) -> Answer<()> {
    let storage = app.storage(&storage).await?;
    for id in ids {
        storage.delete(ObjectHandle(parse(&id)?)).await?;
    }
    Ok(())
}

fn image_type(name: &str) -> Option<&'static str> {
    Some(match name.rsplit('.').next()?.to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "avif" => "image/avif",
        _ => return None,
    })
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// A small picture for the list, or nothing when there is no cheap way to
/// get one.
#[tauri::command]
async fn thumbnail(app: State<'_, App>, storage: String, id: String) -> Answer<Option<String>> {
    let storage = app.known_storage(&storage).await?;
    let handle = ObjectHandle(parse(&id)?);
    if let Ok(bytes) = storage.thumbnail(handle).await {
        if !bytes.is_empty() {
            return Ok(Some(data_url("image/jpeg", &bytes)));
        }
    }
    let info = storage.get_object_info(handle).await?;
    match image_type(&info.filename) {
        Some(mime) if info.size <= MAX_THUMB_FALLBACK => Ok(Some(data_url(
            mime,
            &storage.download_to_vec(handle).await?,
        ))),
        _ => Ok(None),
    }
}

#[derive(Clone, Serialize)]
struct Progress {
    file: String,
    done: u64,
    total: u64,
    /// The number of the file that is copied now, and how many there are.
    number: u64,
    count: u64,
}

/// Forwards progress to the window, at most ten times a second.
struct Reporter {
    channel: Channel<Progress>,
    last: Mutex<Option<Instant>>,
    number: AtomicU64,
    count: AtomicU64,
}

impl Reporter {
    fn new(channel: Channel<Progress>) -> Self {
        Self {
            channel,
            last: Mutex::new(None),
            number: AtomicU64::new(0),
            count: AtomicU64::new(0),
        }
    }

    fn file(&self, number: u64, count: u64) {
        self.number.store(number, Ordering::Relaxed);
        self.count.store(count, Ordering::Relaxed);
    }

    fn bytes(&self, file: &str, done: u64, total: u64) {
        let mut last = self.last.lock().unwrap();
        if done < total && last.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        *last = Some(Instant::now());
        let _ = self.channel.send(Progress {
            file: file.to_owned(),
            done,
            total,
            number: self.number.load(Ordering::Relaxed),
            count: self.count.load(Ordering::Relaxed),
        });
    }
}

/// A transfer that runs now.
#[derive(Default)]
struct Running {
    cancel: CancelToken,
    /// It was stopped to be gone on with later.
    paused: AtomicBool,
}

/// Registers a transfer for `cancel_transfer`, and forgets it when dropped.
struct Registered<'a> {
    app: &'a App,
    id: String,
    state: Arc<Running>,
    cancel: CancelToken,
}

impl<'a> Registered<'a> {
    fn new(app: &'a App, id: String) -> Self {
        let state = Arc::new(Running::default());
        let cancel = state.cancel.clone();
        app.transfers
            .lock()
            .unwrap()
            .insert(id.clone(), Arc::clone(&state));
        Self {
            app,
            id,
            state,
            cancel,
        }
    }
}

impl Drop for Registered<'_> {
    fn drop(&mut self) {
        self.app.transfers.lock().unwrap().remove(&self.id);
    }
}

/// Start dragging phone files out of the window (macOS only). Returns whether
/// a drag began.
#[tauri::command]
async fn drag_files_out(window: tauri::WebviewWindow, items: serde_json::Value) -> Answer<bool> {
    #[cfg(target_os = "macos")]
    {
        let other = |e: &dyn std::fmt::Display| Problem::new("other", e.to_string());
        let items: Vec<drag_out::Dragged> = serde_json::from_value(items).map_err(|e| other(&e))?;
        let (tell, began) = tokio::sync::oneshot::channel();
        let app = window.app_handle().clone();
        window
            .with_webview(move |webview| {
                // SAFETY: on macOS this is the window's WKWebView, a kind of
                // NSView, and this closure runs on the main thread.
                let view: &objc2_app_kit::NSView = unsafe { &*webview.inner().cast() };
                let _ = tell.send(drag_out::start(&app, view, &items));
            })
            .map_err(|e| other(&e))?;
        Ok(began.await.unwrap_or(false))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, items);
        Ok(false)
    }
}

/// A dropped phone file: where it goes, and who waits for it.
#[derive(Deserialize)]
struct Promised {
    promise: String,
    id: String,
    path: PathBuf,
    twin: Option<PathBuf>,
}

/// What a copy did, for the window.
#[derive(Serialize)]
struct Copied {
    copied: u64,
    skipped: u64,
    failed: Vec<FailedFile>,
    made: Vec<String>,
    /// The folder on this computer that the files went to, when the window
    /// did not choose it.
    place: Option<PathBuf>,
}

#[derive(Serialize)]
struct FailedFile {
    name: String,
    message: String,
}

impl From<transfer::Outcome> for Copied {
    fn from(out: transfer::Outcome) -> Self {
        let failed = out.failed.into_iter().map(|(name, e)| FailedFile {
            name,
            message: Problem::from(e).message,
        });
        Self {
            copied: out.copied,
            skipped: out.skipped,
            failed: failed.collect(),
            made: out.made.iter().map(|h| h.0.to_string()).collect(),
            place: None,
        }
    }
}

/// Copy files that were dragged out of the window to where they were dropped.
#[tauri::command]
async fn copy_to_computer(
    handle: AppHandle,
    app: State<'_, App>,
    transfer: String,
    storage: String,
    files: Vec<Promised>,
    progress: Channel<Progress>,
) -> Answer<Copied> {
    let copy = async {
        let running = Registered::new(&app, transfer);
        let storage = app.storage(&storage).await?;
        let wanted = files
            .iter()
            .map(|f| {
                Ok(transfer::Wanted {
                    handle: ObjectHandle(parse(&f.id)?),
                    path: f.path.clone(),
                    twin: f.twin.clone(),
                })
            })
            .collect::<Answer<Vec<_>>>()?;
        let reporter = Reporter::new(progress);
        let job = Job {
            cancel: &running.cancel,
            report: &|file, done, total| reporter.bytes(file, done, total),
            file: &|number, count| reporter.file(number, count),
            paused: &running.state.paused,
            kept: &|part| app.keep_part(&running.id, part),
            skip_hidden: false,
        };
        let out = transfer::download(&storage, &wanted, &job).await?;
        app.drop_parts(Some(&running.id));
        Ok(out.into())
    };
    let result: Answer<Copied> = copy.await;
    let promises = files.into_iter().map(|f| f.promise).collect();
    end_promises(handle, promises, result.is_ok());
    result
}

/// Dropped files that will not be copied after all.
#[tauri::command]
fn forget_promises(handle: AppHandle, promises: Vec<String>) {
    end_promises(handle, promises, false);
}

fn end_promises(handle: AppHandle, promises: Vec<String>, copied: bool) {
    #[cfg(target_os = "macos")]
    let _ = handle.run_on_main_thread(move || drag_out::finish(&promises, copied));
    #[cfg(not(target_os = "macos"))]
    let _ = (handle, promises, copied);
}

#[tauri::command]
async fn copy_to_phone(
    app: State<'_, App>,
    transfer: String,
    storage: String,
    folder: String,
    paths: Vec<PathBuf>,
    same_name: Option<SameName>,
    progress: Channel<Progress>,
) -> Answer<Copied> {
    let running = Registered::new(&app, transfer);
    let storage = app.storage(&storage).await?;
    let folder = ObjectHandle(parse(&folder)?);
    let reporter = Reporter::new(progress);
    let job = Job {
        cancel: &running.cancel,
        report: &|file, done, total| reporter.bytes(file, done, total),
        file: &|number, count| reporter.file(number, count),
        paused: &running.state.paused,
        kept: &|_| {},
        skip_hidden: false,
    };
    let same_name = same_name.unwrap_or_default();
    Ok(transfer::upload(&storage, folder, &paths, same_name, &job)
        .await?
        .into())
}

/// What the window must know about dropped files before it copies them.
#[derive(Serialize)]
struct LocalItem {
    name: String,
    folder: bool,
    size: u64,
}

#[tauri::command]
async fn local_items(paths: Vec<PathBuf>) -> Vec<LocalItem> {
    let read = move || {
        let items = paths.iter().filter_map(|path| {
            let meta = std::fs::metadata(path).ok()?;
            Some(LocalItem {
                name: names::safe_local_name(&path.file_name()?.to_string_lossy()),
                folder: meta.is_dir(),
                size: meta.len(),
            })
        });
        items.collect()
    };
    tauri::async_runtime::spawn_blocking(read)
        .await
        .unwrap_or_default()
}

/// Copy a phone folder (the camera folder) to the Pictures folder of this
/// computer. What is already there is left alone, so every time only what is
/// new on the phone is copied.
#[tauri::command]
async fn import_photos(
    app: State<'_, App>,
    transfer: String,
    storage: String,
    folder: String,
    progress: Channel<Progress>,
) -> Answer<Copied> {
    let running = Registered::new(&app, transfer);
    let model = app.phone()?.device_info().model.clone();
    let phone = app.storage(&storage).await?;
    let handle = ObjectHandle(parse(&folder)?);
    let info = phone.get_object_info(handle).await?;
    let pictures = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| Problem::new("local", "This computer has no Pictures folder."))?;
    let place = pictures
        .join("DroidFerry")
        .join(names::safe_local_name(&model));
    tokio::fs::create_dir_all(&place)
        .await
        .map_err(|e| Problem::new("local", format!("{}: {e}", place.display())))?;
    let reporter = Reporter::new(progress);
    let job = Job {
        cancel: &running.cancel,
        report: &|file, done, total| reporter.bytes(file, done, total),
        file: &|number, count| reporter.file(number, count),
        paused: &running.state.paused,
        kept: &|part| app.keep_part(&running.id, part),
        skip_hidden: true,
    };
    let wanted = transfer::Wanted {
        handle,
        path: place.join(names::safe_local_name(&info.filename)),
        twin: None,
    };
    let out = transfer::download(&phone, &[wanted], &job).await?;
    app.drop_parts(Some(&running.id));
    Ok(Copied {
        place: Some(place),
        ..out.into()
    })
}

/// Show a folder of this computer in its file manager.
#[tauri::command]
async fn show_folder(path: PathBuf) -> Answer<()> {
    if !path.is_dir() {
        return Err(Problem::new("local", "That folder is not there now."));
    }
    open_with_system(path.as_os_str()).await.map(|_| ())
}

/// Download the newest DroidFerry with the browser. The address is fixed.
#[tauri::command]
async fn get_update() -> Answer<()> {
    let link =
        "https://github.com/SahinurDEV/droidferry/releases/latest/download/DroidFerry-macOS.dmg";
    open_with_system(link.as_ref()).await.map(|_| ())
}

async fn open_with_system(what: &std::ffi::OsStr) -> Answer<bool> {
    let program = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let opened = tokio::process::Command::new(program)
        .arg(what)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .await
        .map_err(|e| Problem::new("local", e.to_string()))?;
    Ok(opened.success())
}

/// A file or folder that a search found, and the folders that lead to it.
#[derive(Serialize)]
struct Hit {
    #[serde(flatten)]
    item: Item,
    names: Vec<String>,
    ids: Vec<String>,
}

/// No search shows more than this: a longer list is of no use to read.
const MOST_HITS: usize = 500;

/// Look through every folder of a storage for names that contain `text`.
/// Hits are sent as they are found. Returns whether everything was looked at.
#[tauri::command]
async fn search_phone(
    app: State<'_, App>,
    transfer: String,
    storage: String,
    text: String,
    found: Channel<Vec<Hit>>,
) -> Answer<bool> {
    let running = Registered::new(&app, transfer);
    let phone = app.known_storage(&storage).await?;
    let text = text.to_lowercase();
    let mut folders = std::collections::VecDeque::from([(None, Vec::new(), Vec::new())]);
    let mut hits = 0;
    while let Some((folder, names, ids)) = folders.pop_front() {
        let listed = phone
            .list_objects_with_cancel(folder, Some(&running.cancel))
            .await;
        let objects = match listed.map_err(Failure::from) {
            Ok(objects) => objects,
            // A folder that the phone does not show is no reason to stop.
            Err(e) if folder.is_some() && !e.stops_all() => continue,
            Err(e) => return Err(e.into()),
        };
        let mut batch = Vec::new();
        for object in objects {
            if object.filename.starts_with('.') {
                continue;
            }
            if object.is_folder() {
                let mut names = names.clone();
                let mut ids = ids.clone();
                names.push(object.filename.clone());
                ids.push(object.handle.0.to_string());
                folders.push_back((Some(object.handle), names, ids));
            }
            if object.filename.to_lowercase().contains(&text) {
                batch.push(Hit {
                    item: phone_item(object),
                    names: names.clone(),
                    ids: ids.clone(),
                });
            }
        }
        batch.truncate(MOST_HITS - hits);
        hits += batch.len();
        if !batch.is_empty() {
            let _ = found.send(batch);
        }
        if hits >= MOST_HITS {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Where files that are opened straight from the phone are kept meanwhile.
/// The folder is emptied when DroidFerry starts and when it quits.
fn opened_dir() -> PathBuf {
    std::env::temp_dir().join("DroidFerry-opened")
}

/// Fetch one file from the phone and open it on this computer: in the app
/// that opens such files, or with `look` in Quick Look.
#[tauri::command]
async fn open_from_phone(
    window: AppHandle,
    app: State<'_, App>,
    transfer: String,
    storage: String,
    id: String,
    look: bool,
    progress: Channel<Progress>,
) -> Answer<Copied> {
    let running = Registered::new(&app, transfer);
    let phone = app.storage(&storage).await?;
    let handle = ObjectHandle(parse(&id)?);
    let info = phone.get_object_info(handle).await?;
    if info.is_folder() {
        return Err(Problem::new("other", "That is a folder."));
    }
    // A file that changed on the phone gets another folder, so an old copy
    // is never shown for it.
    let stamp = info.modified.map_or(0, |d| {
        (((u64::from(d.year) * 13 + u64::from(d.month)) * 32 + u64::from(d.day)) * 25
            + u64::from(d.hour))
            * 3600
            + u64::from(d.minute) * 60
            + u64::from(d.second)
    });
    let dir = opened_dir().join(format!("{storage}-{id}-{stamp}"));
    let path = dir.join(names::safe_local_name(&info.filename));
    let have = tokio::fs::metadata(&path).await.ok().map(|m| m.len());
    if have != Some(info.size) {
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir)
            .await
            .map_err(|e| Problem::new("local", e.to_string()))?;
        let reporter = Reporter::new(progress);
        let job = Job {
            cancel: &running.cancel,
            report: &|file, done, total| reporter.bytes(file, done, total),
            file: &|number, count| reporter.file(number, count),
            paused: &running.state.paused,
            kept: &|part| app.keep_part(&running.id, part),
            skip_hidden: false,
        };
        let wanted = transfer::Wanted {
            handle,
            path: path.clone(),
            twin: None,
        };
        let mut out = transfer::download(&phone, &[wanted], &job).await?;
        if let Some((_, e)) = out.failed.pop() {
            return Err(e.into());
        }
        // It is a copy: what is changed in it does not go back to the phone.
        if let Ok(meta) = tokio::fs::metadata(&path).await {
            let mut permissions = meta.permissions();
            permissions.set_readonly(true);
            let _ = tokio::fs::set_permissions(&path, permissions).await;
        }
    }
    show_on_computer(window, &path, look).await?;
    Ok(Copied {
        copied: 1,
        skipped: 0,
        failed: Vec::new(),
        made: Vec::new(),
        place: None,
    })
}

async fn show_on_computer(handle: AppHandle, path: &std::path::Path, look: bool) -> Answer<()> {
    #[cfg(target_os = "macos")]
    if look {
        let (tell, shown) = tokio::sync::oneshot::channel();
        let path = path.to_owned();
        let asked = handle.run_on_main_thread(move || {
            let _ = tell.send(look::show(&path));
        });
        return match (asked, shown.await) {
            (Ok(()), Ok(true)) => Ok(()),
            _ => Err(Problem::new(
                "local",
                "Quick Look could not show this file.",
            )),
        };
    }
    let _ = (handle, look);
    let opened = open_with_system(path.as_os_str()).await?;
    if !opened && cfg!(target_os = "macos") {
        return Err(Problem::new(
            "local",
            "No app on this Mac opens this kind of file. Drag it to your Mac instead.",
        ));
    }
    Ok(())
}

fn forget_opened() {
    // Opened files are read-only, which stops Windows from deleting them.
    #[cfg(windows)]
    for entry in std::fs::read_dir(opened_dir())
        .into_iter()
        .flatten()
        .flatten()
    {
        for file in std::fs::read_dir(entry.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            if let Ok(meta) = file.metadata() {
                let mut permissions = meta.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                let _ = std::fs::set_permissions(file.path(), permissions);
            }
        }
    }
    let _ = std::fs::remove_dir_all(opened_dir());
}

/// Stop a transfer. With `pause` it is to be gone on with later, so a file
/// that is half here is kept.
#[tauri::command]
fn cancel_transfer(app: State<'_, App>, transfer: String, pause: Option<bool>) {
    if let Some(running) = app.transfers.lock().unwrap().get(&transfer) {
        running
            .paused
            .store(pause.unwrap_or(false), Ordering::Relaxed);
        running.cancel.cancel();
    }
}

/// A copy was given up: remove the half files that it left to go on from.
#[tauri::command]
fn forget_transfer(app: State<'_, App>, transfer: String) {
    app.drop_parts(Some(&transfer));
}

pub fn run() {
    forget_opened();
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .manage(App::default())
        .invoke_handler(tauri::generate_handler![
            wants_demo,
            find_phones,
            usb_report,
            connect,
            phone_info,
            disconnect,
            list_phone,
            new_phone_folder,
            rename_on_phone,
            delete_on_phone,
            thumbnail,
            open_from_phone,
            drag_files_out,
            copy_to_computer,
            forget_promises,
            copy_to_phone,
            cancel_transfer,
            forget_transfer,
            local_items,
            import_photos,
            show_folder,
            get_update,
            search_phone,
        ])
        .build(tauri::generate_context!())
        .expect("DroidFerry could not start")
        .run(|handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                forget_opened();
                // Nothing goes on from these after a quit.
                tauri::Manager::state::<App>(handle).drop_parts(None);
            }
        });
}
