//! Dragging files from the phone to the Mac.
//!
//! The files are not on the Mac yet when a drag starts, so the drag carries
//! "file promises", as in Photos or Mail. When the user drops them, the
//! receiver (mostly Finder) names a path for each file, and only then are they
//! copied from the phone. Everything here runs on the main thread.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession,
    NSDraggingSource, NSEvent, NSEventModifierFlags, NSEventType, NSFilePromiseProvider,
    NSFilePromiseProviderDelegate, NSView, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSError, NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::names::safe_local_name;

/// A phone file or folder, as the window describes it.
#[derive(Clone, Deserialize, Serialize)]
pub struct Dragged {
    storage: String,
    id: String,
    name: String,
    folder: bool,
}

/// Sent to the window, which copies the file and then calls `finish`.
#[derive(Clone, Serialize)]
struct Promise {
    promise: String,
    storage: String,
    id: String,
    name: String,
    path: PathBuf,
    /// The path with the file's own name, when the receiver chose another
    /// name because that one was taken.
    twin: Option<PathBuf>,
}

type Done = RcBlock<dyn Fn(*mut NSError)>;

thread_local! {
    static SOURCE: OnceCell<Retained<Source>> = const { OnceCell::new() };
    /// Receivers that wait for their file.
    static WAITING: RefCell<(u64, HashMap<String, Done>)> = RefCell::default();
}

#[link(name = "CoreServices", kind = "framework")]
extern "C" {
    static kUTTagClassFilenameExtension: &'static NSString;
    fn UTTypeCreatePreferredIdentifierForTag(
        class: &NSString,
        tag: &NSString,
        conforming_to: &NSString,
    ) -> *mut NSString;
}

/// The uniform type of a file, so that apps know what they are offered.
fn uniform_type(item: &Dragged) -> Retained<NSString> {
    let data = NSString::from_str("public.data");
    if item.folder {
        return NSString::from_str("public.folder");
    }
    let Some((_, extension)) = item.name.rsplit_once('.') else {
        return data;
    };
    // SAFETY: plain CoreServices call with three strings; it returns an owned
    // string or null.
    unsafe {
        let tag = NSString::from_str(extension);
        let found =
            UTTypeCreatePreferredIdentifierForTag(kUTTagClassFilenameExtension, &tag, &data);
        Retained::from_raw(found).unwrap_or(data)
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Source has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = AppHandle]
    struct Source;

    unsafe impl NSObjectProtocol for Source {}

    unsafe impl NSDraggingSource for Source {
        #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
        fn operations(&self, _: &NSDraggingSession, _: NSDraggingContext) -> NSDragOperation {
            NSDragOperation::Copy
        }

        #[unsafe(method(draggingSession:endedAtPoint:operation:))]
        fn ended(&self, _: &NSDraggingSession, _: NSPoint, _: NSDragOperation) {
            let _ = self.ivars().emit("drag-ended", ());
        }
    }

    unsafe impl NSFilePromiseProviderDelegate for Source {
        #[unsafe(method_id(filePromiseProvider:fileNameForType:))]
        fn file_name(&self, provider: &NSFilePromiseProvider, _: &NSString) -> Retained<NSString> {
            let name = dragged(provider).map_or_else(String::new, |d| d.name);
            NSString::from_str(&safe_local_name(&name))
        }

        #[unsafe(method(filePromiseProvider:writePromiseToURL:completionHandler:))]
        fn write(
            &self,
            provider: &NSFilePromiseProvider,
            url: &NSURL,
            done: &DynBlock<dyn Fn(*mut NSError)>,
        ) {
            let (Some(item), Some(path)) = (dragged(provider), url.path()) else {
                return done.call((Retained::as_ptr(&cancelled()).cast_mut(),));
            };
            let promise = WAITING.with_borrow_mut(|(last, waiting)| {
                *last += 1;
                waiting.insert(last.to_string(), done.copy());
                last.to_string()
            });
            let path = PathBuf::from(path.to_string());
            let twin = path.with_file_name(safe_local_name(&item.name));
            let _ = self.ivars().emit(
                "file-promised",
                Promise {
                    promise,
                    storage: item.storage,
                    id: item.id,
                    name: item.name,
                    twin: (twin != path && twin.exists()).then_some(twin),
                    path,
                },
            );
        }

        #[unsafe(method_id(operationQueueForFilePromiseProvider:))]
        fn queue(&self, _: &NSFilePromiseProvider) -> Retained<NSOperationQueue> {
            NSOperationQueue::mainQueue()
        }
    }
);

fn dragged(provider: &NSFilePromiseProvider) -> Option<Dragged> {
    let info = provider.userInfo()?;
    serde_json::from_str(&info.downcast_ref::<NSString>()?.to_string()).ok()
}

/// The window already told the user what went wrong, so receivers only learn
/// that there is no file. This error makes them stay quiet.
fn cancelled() -> Retained<NSError> {
    const USER_CANCELLED: isize = 3072;
    NSError::new(USER_CANCELLED, &NSString::from_str("NSCocoaErrorDomain"))
}

/// Tell the receivers of these promises whether their files are there now.
pub fn finish(promises: &[String], copied: bool) {
    let blocks: Vec<Done> = WAITING.with_borrow_mut(|(_, waiting)| {
        let found = promises.iter().filter_map(|p| waiting.remove(p));
        found.collect()
    });
    let error = cancelled();
    for done in blocks {
        done.call((if copied {
            std::ptr::null_mut()
        } else {
            Retained::as_ptr(&error).cast_mut()
        },));
    }
}

/// Start dragging from the pointer. Returns whether a drag began: by the time
/// this runs, the user may have let go of the button.
pub fn start(app: &AppHandle, view: &NSView, items: &[Dragged]) -> bool {
    const LEFT_BUTTON: usize = 1;
    const ICON: f64 = 64.0;
    let (Some(mtm), Some(window)) = (MainThreadMarker::new(), view.window()) else {
        return false;
    };
    if items.is_empty() || NSEvent::pressedMouseButtons() & LEFT_BUTTON == 0 {
        return false;
    }
    let source = SOURCE.with(|s| {
        s.get_or_init(|| {
            let source = Source::alloc(mtm).set_ivars(app.clone());
            // SAFETY: NSObject's init takes nothing and always works.
            unsafe { msg_send![super(source), init] }
        })
        .clone()
    });
    let pointer = window.mouseLocationOutsideOfEventStream();
    let at = view.convertPoint_fromView(pointer, None);
    let workspace = NSWorkspace::sharedWorkspace();
    let mut dragging = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let kind = uniform_type(item);
        let provider = NSFilePromiseProvider::initWithFileType_delegate(
            NSFilePromiseProvider::alloc(),
            &kind,
            ProtocolObject::from_ref(&*source),
        );
        let info = serde_json::to_string(item).unwrap_or_default();
        let info = NSString::from_str(&info);
        let one = NSDraggingItem::initWithPasteboardWriter(
            NSDraggingItem::alloc(),
            ProtocolObject::from_ref(&*provider),
        );
        #[allow(deprecated)] // Its replacement needs macOS 11.
        let icon = workspace.iconForFileType(&kind);
        // A small pile, however many files there are.
        let shift = i.min(5) as f64 * 5.0;
        let frame = NSRect::new(
            NSPoint::new(at.x - ICON / 2.0 + shift, at.y - ICON / 2.0 + shift),
            NSSize::new(ICON, ICON),
        );
        let icon: &AnyObject = &icon;
        // SAFETY: userInfo may be any object, and an NSImage is valid contents.
        unsafe {
            provider.setUserInfo(Some(&info));
            one.setDraggingFrame_contents(frame, Some(icon));
        }
        dragging.push(one);
    }
    // The page noticed the drag, so AppKit's own event is long gone.
    let time = NSApplication::sharedApplication(mtm)
        .currentEvent()
        .map_or(0.0, |e| e.timestamp());
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        NSEventType::LeftMouseDragged,
        pointer,
        NSEventModifierFlags::empty(),
        time,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    );
    let Some(event) = event else { return false };
    view.beginDraggingSessionWithItems_event_source(
        &NSArray::from_retained_slice(&dragging),
        &event,
        ProtocolObject::from_ref(&*source),
    );
    true
}
