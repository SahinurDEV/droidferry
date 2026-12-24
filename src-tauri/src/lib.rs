//! DroidFerry: the commands that the window (in `ui/`) can call.

pub mod demo;
#[cfg(target_os = "macos")]
mod drag_out;
pub mod names;
pub mod transfer;
pub mod usb;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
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

use transfer::{Failure, Job};

/// Pictures above this size are not previewed; they would have to be copied
/// into memory in one piece.
const MAX_PREVIEW: u64 = 40 << 20;
/// Without a ready-made thumbnail, only pictures this small are read whole.
const MAX_THUMB_FALLBACK: u64 = 2 << 20;

#[derive(Default)]
struct App {
    phone: Mutex<Option<MtpDevice>>,
    transfers: Mutex<HashMap<String, CancelToken>>,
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

    async fn storage(&self, id: &str) -> Answer<Storage> {
        Ok(self.phone()?.storage(StorageId(parse(id)?)).await?)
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
async fn usb_report() -> Answer<String> {
    tauri::async_runtime::spawn_blocking(usb::report)
        .await
        .map_err(|e| Problem::new("other", e.to_string()))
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
    app.phone.lock().unwrap().take();
    let device = match id {
        Some(id) => open_phone(parse(&id)?, take_over).await?,
        None => {
            let dir = demo::default_dir();
            demo::prepare(&dir).map_err(|e| Problem::new("local", e.to_string()))?;
            demo::open(&dir).await?
        }
    };
    let view = describe(&device).await?;
    *app.phone.lock().unwrap() = Some(device);
    Ok(view)
}

/// The connected phone again, with fresh free-space numbers.
#[tauri::command]
async fn phone_info(app: State<'_, App>) -> Answer<PhoneView> {
    describe(&app.phone()?).await
}

async fn describe(device: &MtpDevice) -> Answer<PhoneView> {
    let storages = device.storages().await?;
    if storages.is_empty() {
        return Err(Problem::new(
            "locked",
            "The phone is not sharing its files yet. Unlock it and choose \"File transfer\" in its USB notification.",
        ));
    }
    let (info, can) = (device.device_info(), device.capabilities());
    Ok(PhoneView {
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
    })
}

#[tauri::command]
fn disconnect(app: State<'_, App>) {
    for cancel in app.transfers.lock().unwrap().values() {
        cancel.cancel();
    }
    app.phone.lock().unwrap().take();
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
    let storage = app.storage(&storage).await?;
    let folder = transfer::parent_of(ObjectHandle(parse(&folder)?));
    Ok(storage
        .list_objects(folder)
        .await?
        .into_iter()
        .map(phone_item)
        .collect())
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
    let storage = app.storage(&storage).await?;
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

fn previewable(name: &str, size: u64) -> Answer<&'static str> {
    let mime = image_type(name).ok_or_else(|| {
        Problem::new(
            "preview",
            "Only pictures can be previewed. Drag the file to your computer to open it.",
        )
    })?;
    if size > MAX_PREVIEW {
        return Err(Problem::new(
            "preview",
            "This picture is too large to preview. Drag it to your computer to open it.",
        ));
    }
    Ok(mime)
}

#[tauri::command]
async fn preview_phone(app: State<'_, App>, storage: String, id: String) -> Answer<String> {
    let storage = app.storage(&storage).await?;
    let handle = ObjectHandle(parse(&id)?);
    let info = storage.get_object_info(handle).await?;
    let mime = previewable(&info.filename, info.size)?;
    Ok(data_url(mime, &storage.download_to_vec(handle).await?))
}

#[derive(Clone, Serialize)]
struct Progress {
    file: String,
    done: u64,
    total: u64,
}

/// Forward progress to the window, at most ten times a second.
fn reporter(channel: Channel<Progress>) -> impl Fn(&str, u64, u64) + Send + Sync {
    let last: Mutex<Option<Instant>> = Mutex::new(None);
    move |file, done, total| {
        let mut last = last.lock().unwrap();
        if done < total && last.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        *last = Some(Instant::now());
        let _ = channel.send(Progress {
            file: file.to_owned(),
            done,
            total,
        });
    }
}

/// Registers a transfer for `cancel_transfer`, and forgets it when dropped.
struct Registered<'a> {
    app: &'a App,
    id: String,
    cancel: CancelToken,
}

impl<'a> Registered<'a> {
    fn new(app: &'a App, id: String) -> Self {
        let cancel = CancelToken::new();
        app.transfers
            .lock()
            .unwrap()
            .insert(id.clone(), cancel.clone());
        Self { app, id, cancel }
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
        let job = Job {
            cancel: &running.cancel,
            report: &reporter(progress),
        };
        Ok(transfer::download(&storage, &wanted, &job).await?.into())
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
    progress: Channel<Progress>,
) -> Answer<Copied> {
    let running = Registered::new(&app, transfer);
    let storage = app.storage(&storage).await?;
    let folder = ObjectHandle(parse(&folder)?);
    let job = Job {
        cancel: &running.cancel,
        report: &reporter(progress),
    };
    Ok(transfer::upload(&storage, folder, &paths, &job)
        .await?
        .into())
}

#[tauri::command]
fn cancel_transfer(app: State<'_, App>, transfer: String) {
    if let Some(cancel) = app.transfers.lock().unwrap().get(&transfer) {
        cancel.cancel();
    }
}

pub fn run() {
    tauri::Builder::default()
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
            preview_phone,
            drag_files_out,
            copy_to_computer,
            forget_promises,
            copy_to_phone,
            cancel_transfer,
        ])
        .run(tauri::generate_context!())
        .expect("DroidFerry could not start");
}
