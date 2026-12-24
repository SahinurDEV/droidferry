//! Quick Look: the Mac's own panel that shows a file without opening an app.
//! Everything here runs on the main thread.

use std::cell::{OnceCell, RefCell};
use std::path::Path;

use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSString, NSURL};

// QLPreviewPanel lives here.
#[link(name = "Quartz", kind = "framework")]
extern "C" {}

thread_local! {
    static SHOWN: OnceCell<Retained<Shown>> = const { OnceCell::new() };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Shown has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Option<Retained<NSURL>>>]
    struct Shown;

    unsafe impl NSObjectProtocol for Shown {}

    /// What QLPreviewPanelDataSource asks for: one file.
    impl Shown {
        #[unsafe(method(numberOfPreviewItemsInPreviewPanel:))]
        fn count(&self, _: &AnyObject) -> isize {
            isize::from(self.ivars().borrow().is_some())
        }

        #[unsafe(method_id(previewPanel:previewItemAtIndex:))]
        fn item(&self, _: &AnyObject, _: isize) -> Option<Retained<NSURL>> {
            self.ivars().borrow().clone()
        }
    }
);

/// Show a file in the Quick Look panel. Returns whether that worked.
pub fn show(path: &Path) -> bool {
    let (Some(mtm), Some(panels), Some(path)) = (
        MainThreadMarker::new(),
        AnyClass::get(c"QLPreviewPanel"),
        path.to_str(),
    ) else {
        return false;
    };
    let shown = SHOWN.with(|s| {
        s.get_or_init(|| {
            let shown = Shown::alloc(mtm).set_ivars(RefCell::new(None));
            // SAFETY: NSObject's init takes nothing and always works.
            unsafe { msg_send![super(shown), init] }
        })
        .clone()
    });
    *shown.ivars().borrow_mut() = Some(NSURL::fileURLWithPath(&NSString::from_str(path)));
    // SAFETY: these are QLPreviewPanel's documented messages, sent on the main
    // thread. The panel does not keep its data source alive; `SHOWN` does.
    unsafe {
        let panel: Option<Retained<AnyObject>> = msg_send![panels, sharedPreviewPanel];
        let Some(panel) = panel else {
            return false;
        };
        let _: () = msg_send![&*panel, makeKeyAndOrderFront: None::<&AnyObject>];
        let _: () = msg_send![&*panel, setDataSource: &**shown];
        let _: () = msg_send![&*panel, reloadData];
    }
    true
}
