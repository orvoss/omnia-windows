//! macOS AppKit and WebKit helpers: bringing omnia to the front, bouncing the Dock icon, the system share sheet, Quick
//! Look previews, and noticing when the WKWebView's content process dies.
//!
//! AppKit must be used from the main thread. The helpers that may be called from any thread ([`activate_app`],
//! [`request_user_attention`]) run at once on the main thread and otherwise post themselves to the main dispatch queue;
//! the ones that need a view ([`show_share_sheet`], [`install_wkwebview_crash_handler`]) refuse to run elsewhere.

use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use anyhow::{Result, anyhow, bail};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, AnyProtocol, NSObject, NSObjectProtocol, Sel};
use objc2::{AnyThread, ClassType, DefinedClass, MainThreadMarker, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSRequestUserAttentionType, NSSharingServicePicker, NSView};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};

/// libdispatch's main queue (`dispatch_get_main_queue()` is a macro for `&_dispatch_main_q`), from libSystem.
#[repr(C)]
struct DispatchQueue {
    _private: [u8; 0],
}

unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// Runs `f` on the main thread: now if this is the main thread, else soon (posted to the main queue, not waited for,
/// so a caller the main thread is waiting on can't deadlock).
fn on_main<F: FnOnce(MainThreadMarker) + Send + 'static>(f: F) {
    if let Some(mtm) = MainThreadMarker::new() {
        f(mtm);
        return;
    }
    extern "C" fn run<F: FnOnce(MainThreadMarker)>(context: *mut c_void) {
        // SAFETY: `context` is the box leaked below, handed to exactly one call.
        let f = unsafe { Box::from_raw(context.cast::<F>()) };
        // SAFETY: work on the main queue runs on the main thread.
        let mtm = unsafe { MainThreadMarker::new_unchecked() };
        // A panic mustn't unwind into libdispatch.
        if std::panic::catch_unwind(AssertUnwindSafe(|| f(mtm))).is_err() {
            tracing::warn!("A macOS main-thread task panicked");
        }
    }
    let context = Box::into_raw(Box::new(f)).cast::<c_void>();
    // SAFETY: `_dispatch_main_q` lives for the whole process; `run::<F>` takes ownership of `context`.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, context, run::<F>) };
}

pub fn activate_app() {
    on_main(|mtm| {
        let app = NSApplication::sharedApplication(mtm);
        // `activate` (macOS 14) only asks politely; omnia comes forward because the user clicked a toast or the tray.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    });
}

pub fn request_user_attention(critical: bool) {
    on_main(move |mtm| {
        let kind = if critical {
            NSRequestUserAttentionType::CriticalRequest
        } else {
            NSRequestUserAttentionType::InformationalRequest
        };
        // Does nothing while omnia is the active app.
        NSApplication::sharedApplication(mtm).requestUserAttention(kind);
    });
}

thread_local! {
    /// The share picker on screen, kept alive while it shows (main thread only).
    static PICKER: RefCell<Option<Retained<NSSharingServicePicker>>> = const { RefCell::new(None) };
}

pub fn show_share_sheet(ns_view_ptr: *mut c_void, path: &Path, x: f64, y: f64) -> Result<()> {
    if MainThreadMarker::new().is_none() {
        bail!("The share sheet must be shown from the main thread");
    }
    if ns_view_ptr.is_null() {
        bail!("No view to show the share sheet from");
    }
    if !path.exists() {
        bail!("{} doesn't exist", path.display());
    }
    // SAFETY: the caller hands over a live `NSView*` (Tauri's `ns_view()`), used here on the main thread.
    let view: &NSView = unsafe { &*ns_view_ptr.cast::<NSView>() };
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let item: &AnyObject = url.as_ref();
    let items = NSArray::from_slice(&[item]);
    // SAFETY: the items are `NSURL`s, which the picker accepts.
    let picker = unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &items) };
    // (x, y) is from the view's top-left (CSS); AppKit's origin is the bottom-left unless the view is flipped.
    let y = if view.isFlipped() { y } else { view.bounds().size.height - y };
    let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(1.0, 1.0));
    picker.showRelativeToRect_ofView_preferredEdge(rect, view, NSRectEdge::MinY);
    PICKER.with(|slot| *slot.borrow_mut() = Some(picker));
    Ok(())
}

pub fn quick_look_file(path: &Path) -> Result<()> {
    if !path.exists() {
        bail!("{} doesn't exist", path.display());
    }
    // `qlmanage -p` shows the system Quick Look panel out of process, so the web view keeps first responder and
    // there's no `QLPreviewPanel` data source to wire up.
    let mut child = Command::new("/usr/bin/qlmanage")
        .arg("-p")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| anyhow!("Couldn't start Quick Look: {e}"))?;
    // Reap it when the preview closes, so it doesn't linger as a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// What the navigation delegate proxy wraps.
struct ProxyIvars {
    /// The web view's own navigation delegate (wry's), which gets every other delegate call. `navigationDelegate` is
    /// weak, so holding it here keeps it alive as long as the proxy is attached.
    original: Option<Retained<AnyObject>>,
    on_crash: Arc<dyn Fn() + Send + Sync>,
}

define_class!(
    /// Stands in as a WKWebView's `navigationDelegate`: hears `webViewWebContentProcessDidTerminate:` and forwards
    /// everything (including that call) to the original delegate, so Tauri's navigation hooks keep working.
    #[unsafe(super(NSObject))]
    #[name = "OmniaWebViewNavigationProxy"]
    #[ivars = ProxyIvars]
    struct NavigationProxy;

    unsafe impl NSObjectProtocol for NavigationProxy {}

    impl NavigationProxy {
        #[unsafe(method(respondsToSelector:))]
        fn responds_to_selector(&self, selector: Sel) -> bool {
            let own: bool = unsafe { msg_send![super(self), respondsToSelector: selector] };
            own || self.original_responds_to(selector)
        }

        #[unsafe(method(conformsToProtocol:))]
        fn conforms_to_protocol(&self, protocol: &AnyProtocol) -> bool {
            let own: bool = unsafe { msg_send![super(self), conformsToProtocol: protocol] };
            own || self.ivars().original.as_ref().is_some_and(|original| {
                let conforms: bool = unsafe { msg_send![&**original, conformsToProtocol: protocol] };
                conforms
            })
        }

        #[unsafe(method(forwardingTargetForSelector:))]
        fn forwarding_target_for_selector(&self, selector: Sel) -> *mut AnyObject {
            match &self.ivars().original {
                Some(original) if self.original_responds_to(selector) => Retained::as_ptr(original).cast_mut(),
                _ => std::ptr::null_mut(),
            }
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn web_content_process_did_terminate(&self, web_view: &AnyObject) {
            let on_crash = self.ivars().on_crash.clone();
            if std::panic::catch_unwind(AssertUnwindSafe(|| on_crash())).is_err() {
                tracing::warn!("The web view crash handler panicked");
            }
            let selector = sel!(webViewWebContentProcessDidTerminate:);
            if let Some(original) = &self.ivars().original
                && self.original_responds_to(selector)
            {
                let _: () = unsafe { msg_send![&**original, webViewWebContentProcessDidTerminate: web_view] };
            }
        }
    }
);

impl NavigationProxy {
    fn new(original: Option<Retained<AnyObject>>, on_crash: Arc<dyn Fn() + Send + Sync>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(ProxyIvars { original, on_crash });
        unsafe { msg_send![super(this), init] }
    }

    fn original_responds_to(&self, selector: Sel) -> bool {
        self.ivars().original.as_ref().is_some_and(|original| {
            let responds: bool = unsafe { msg_send![&**original, respondsToSelector: selector] };
            responds
        })
    }
}

/// The key the proxy is attached to its web view under (its address is what counts).
static PROXY_KEY: u8 = 0;

pub fn install_wkwebview_crash_handler(wk_webview_ptr: *mut c_void, on_crash: Arc<dyn Fn() + Send + Sync>) -> Result<()> {
    if MainThreadMarker::new().is_none() {
        bail!("The web view crash handler must be installed from the main thread");
    }
    if wk_webview_ptr.is_null() {
        bail!("No web view to watch");
    }
    // SAFETY: the caller hands over a live `WKWebView*` (Tauri's `PlatformWebview::inner()`), used on the main thread.
    let web_view: &AnyObject = unsafe { &*wk_webview_ptr.cast::<AnyObject>() };
    let can_set: bool = unsafe { msg_send![web_view, respondsToSelector: sel!(setNavigationDelegate:)] };
    if !can_set {
        bail!("Not a WKWebView: it has no navigation delegate");
    }

    let current: Option<Retained<AnyObject>> = unsafe { msg_send![web_view, navigationDelegate] };
    // Installing twice wraps the first proxy's original, not the proxy itself.
    let original = match current {
        Some(current) if current.class() == NavigationProxy::class() => {
            // SAFETY: just checked that it is a `NavigationProxy`.
            let proxy: &NavigationProxy = unsafe { &*Retained::as_ptr(&current).cast::<NavigationProxy>() };
            proxy.ivars().original.clone()
        }
        other => other,
    };
    let proxy = NavigationProxy::new(original, on_crash);
    // WebKit reads which delegate methods exist (`respondsToSelector:`) when the delegate is set.
    let _: () = unsafe { msg_send![web_view, setNavigationDelegate: &*proxy] };
    // The web view holds its delegate weakly: tie the proxy's life to the web view's.
    unsafe {
        objc2::ffi::objc_setAssociatedObject(
            wk_webview_ptr.cast::<AnyObject>(),
            (&raw const PROXY_KEY).cast::<c_void>(),
            Retained::as_ptr(&proxy).cast_mut().cast::<AnyObject>(),
            objc2::ffi::OBJC_ASSOCIATION_RETAIN_NONATOMIC,
        );
    }
    Ok(())
}
