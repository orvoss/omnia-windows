//! macOS notifications through `UNUserNotificationCenter`: inline quick reply, Mark as read, Copy/Save actions (a
//! "Copy 123456" button for verification codes), per-network sounds, avatar attachments, time-sensitive reminders, and
//! group clearing when a chat is read elsewhere.
//!
//! `UNUserNotificationCenter.currentNotificationCenter` raises an Objective-C exception if the process is not running
//! inside an `.app` bundle (for example during `cargo test` or a raw binary run). Every entry point checks
//! `NSBundle.mainBundle.bundleIdentifier` first and skips safely when absent.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};

use anyhow::{Result, anyhow};
use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSSet, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationAttachment, UNNotificationCategory,
    UNNotificationCategoryOptions, UNNotificationDefaultActionIdentifier,
    UNNotificationDismissActionIdentifier, UNNotificationInterruptionLevel, UNNotificationPresentationOptions,
    UNNotificationRequest,
    UNNotificationResponse, UNNotificationSound, UNTextInputNotificationAction,
    UNTextInputNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use super::{ToastSpec, dispatch};

const PAYLOAD_KEY: &str = "omnia_payload";

const CAT_MESSAGE: &str = "omnia.message";
/// "Copy code" on a message: no longer used for new notifications (they get a per-code category, see
/// [`CODE_CATEGORIES`]) but still registered so ones shown by an older build keep their buttons.
const CAT_MESSAGE_CODE: &str = "omnia.message.code";
/// Per-code categories, `<prefix><sanitized code>.<hash>`: a message with reply, and a plain copy toast.
const CAT_CODE_MESSAGE_PREFIX: &str = "omnia.code.message.";
const CAT_CODE_COPY_PREFIX: &str = "omnia.code.copy.";
/// How many recent codes keep their own categories (and so their "Copy 123456" buttons).
const MAX_CODE_CATEGORIES: usize = 16;
const CAT_CLIP_COPY: &str = "omnia.clip.copy";
const CAT_CLIP_SAVE: &str = "omnia.clip.save";
const CAT_CLIP_COPY_SAVE: &str = "omnia.clip.copy_save";
const CAT_CALL: &str = "omnia.call";
const CAT_REMINDER: &str = "omnia.reminder";

const ACT_REPLY: &str = "reply";
const ACT_READ: &str = "read";
const ACT_COPY: &str = "copy";
const ACT_SAVE: &str = "save";
const ACT_OPEN: &str = "open";

/// Delivered notification identifiers grouped by `ToastSpec::group`, so [`clear_group`] removes them when read.
static DELIVERED: LazyLock<Mutex<HashMap<String, Vec<String>>>> = LazyLock::new(Default::default);
/// Monotonic counter so temporary attachment copies never collide across notifications.
static ATTACHMENT_SEQ: AtomicU64 = AtomicU64::new(1);
/// Codes of recent notifications, oldest first, each with its own categories so its button reads "Copy 123456"
/// (a category's actions are fixed when it's registered). The lock is held while categories are registered, so
/// concurrent toasts never register an older set over a newer one.
static CODE_CATEGORIES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());
/// Logged once if running outside an `.app` bundle.
static WARNED_NO_BUNDLE: AtomicBool = AtomicBool::new(false);

struct SendableDelegate(Retained<OmniaNotificationDelegate>);
// SAFETY: Objective-C delegates are retained once for the life of the process and invoked by UserNotifications.
unsafe impl Send for SendableDelegate {}
unsafe impl Sync for SendableDelegate {}

static DELEGATE: OnceLock<SendableDelegate> = OnceLock::new();

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "OmniaNotificationDelegate"]
    struct OmniaNotificationDelegate;

    unsafe impl NSObjectProtocol for OmniaNotificationDelegate {}

    unsafe impl UNUserNotificationCenterDelegate for OmniaNotificationDelegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion_handler: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            // omnia-core already drops notifications for the focused chat, so any notification that reaches here
            // should be shown even while the app is active.
            let opts = UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound;
            completion_handler.call((opts,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive_response(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion_handler: &DynBlock<dyn Fn()>,
        ) {
            handle_response(response);
            completion_handler.call(());
        }
    }
);

impl OmniaNotificationDelegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn has_app_bundle() -> bool {
    if NSBundle::mainBundle().bundleIdentifier().is_some() {
        return true;
    }
    if !WARNED_NO_BUNDLE.swap(true, Ordering::Relaxed) {
        tracing::info!("Running outside a macOS .app bundle; native UserNotifications are disabled");
    }
    false
}

fn handle_response(response: &UNNotificationResponse) {
    let action_id = response.actionIdentifier();
    let default_id = unsafe { UNNotificationDefaultActionIdentifier };
    let dismiss_id = unsafe { UNNotificationDismissActionIdentifier };
    if &*action_id == dismiss_id {
        return;
    }

    let user_info = response.notification().request().content().userInfo();
    let key = NSString::from_str(PAYLOAD_KEY);
    let payload = user_info
        .objectForKey(&key)
        .and_then(|obj| obj.downcast::<NSString>().ok())
        .map(|s| s.to_string())
        .unwrap_or_default();

    let (action, reply) = if &*action_id == default_id {
        ("open", None)
    } else {
        match action_id.to_string().as_str() {
            ACT_REPLY => {
                let text = response
                    .downcast_ref::<UNTextInputNotificationResponse>()
                    .map(|r| r.userText().to_string());
                ("reply", text)
            }
            ACT_READ => ("read", None),
            ACT_COPY => ("copy", None),
            ACT_SAVE => ("save", None),
            ACT_OPEN => ("open", None),
            _ => ("open", None),
        }
    };

    dispatch(&format!("{action}:{payload}"), reply);
}

/// A category id part made from `code`: its letters and digits, and a hash so codes differing only in other
/// characters still get different categories.
fn code_key(code: &str) -> String {
    let readable: String = code.chars().filter(char::is_ascii_alphanumeric).take(32).collect();
    // FNV-1a: stable across runs, unlike `DefaultHasher`.
    let hash = code.bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    format!("{readable}.{hash:08x}")
}

fn code_category(spec: &ToastSpec, code: &str) -> String {
    let prefix = if spec.reply { CAT_CODE_MESSAGE_PREFIX } else { CAT_CODE_COPY_PREFIX };
    format!("{prefix}{}", code_key(code))
}

/// Every category omnia uses: the fixed ones, and a pair for each code in `codes`. [`listen_for_activations`] and
/// [`show`] both register through this, so neither drops the other's categories.
fn categories(codes: &VecDeque<String>) -> Retained<NSSet<UNNotificationCategory>> {
    let action = |id: &str, title: &str, options: UNNotificationActionOptions| {
        UNNotificationAction::actionWithIdentifier_title_options(
            &NSString::from_str(id),
            &NSString::from_str(title),
            options,
        )
    };
    let reply_action: Retained<UNNotificationAction> = UNTextInputNotificationAction::actionWithIdentifier_title_options_textInputButtonTitle_textInputPlaceholder(
        &NSString::from_str(ACT_REPLY),
        &NSString::from_str("Reply"),
        UNNotificationActionOptions::empty(),
        &NSString::from_str("Send"),
        &NSString::from_str("Reply"),
    )
    .into_super();
    let read_action = action(ACT_READ, "Mark as read", UNNotificationActionOptions::empty());
    let copy_code_action = action(ACT_COPY, "Copy code", UNNotificationActionOptions::empty());
    let copy_action = action(ACT_COPY, "Copy", UNNotificationActionOptions::empty());
    let save_action = action(ACT_SAVE, "Save", UNNotificationActionOptions::empty());
    let open_chat_action = action(ACT_OPEN, "Open chat", UNNotificationActionOptions::Foreground);
    let open_action = action(ACT_OPEN, "Open", UNNotificationActionOptions::Foreground);

    let empty_intents: Retained<NSArray<NSString>> = NSArray::new();
    let make = |id: &str, actions: &[&UNNotificationAction]| {
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(id),
            &NSArray::from_slice(actions),
            &empty_intents,
            UNNotificationCategoryOptions::empty(),
        )
    };

    let mut all = vec![
        make(CAT_MESSAGE, &[&reply_action, &read_action]),
        make(CAT_MESSAGE_CODE, &[&copy_code_action, &reply_action, &read_action]),
        make(CAT_CLIP_COPY, &[&copy_action]),
        make(CAT_CLIP_SAVE, &[&save_action]),
        make(CAT_CLIP_COPY_SAVE, &[&copy_action, &save_action]),
        make(CAT_CALL, &[&open_chat_action]),
        make(CAT_REMINDER, &[&open_action]),
    ];
    for code in codes {
        let label = super::copy_label(&ToastSpec { copy_code: Some(code.clone()), ..ToastSpec::default() })
            .unwrap_or_else(|| "Copy".to_owned());
        let copy_this = action(ACT_COPY, &label, UNNotificationActionOptions::empty());
        let key = code_key(code);
        all.push(make(&format!("{CAT_CODE_MESSAGE_PREFIX}{key}"), &[&copy_this, &reply_action, &read_action]));
        all.push(make(&format!("{CAT_CODE_COPY_PREFIX}{key}"), &[&copy_this]));
    }
    let refs: Vec<&UNNotificationCategory> = all.iter().map(|c| &**c).collect();
    NSSet::from_slice(&refs)
}

fn register_categories(center: &UNUserNotificationCenter) {
    let codes = CODE_CATEGORIES.lock().unwrap_or_else(|e| e.into_inner());
    center.setNotificationCategories(&categories(&codes));
}

/// Makes sure `code` has its categories registered before a notification uses them. Registration is asynchronous,
/// so this waits (briefly) until the system reports the new category.
fn register_code(center: &UNUserNotificationCenter, code: &str, category: &str) {
    let mut codes = CODE_CATEGORIES.lock().unwrap_or_else(|e| e.into_inner());
    if codes.back().is_some_and(|last| last == code) {
        return;
    }
    let known = codes.iter().any(|c| c == code);
    codes.retain(|c| c != code);
    codes.push_back(code.to_owned());
    while codes.len() > MAX_CODE_CATEGORIES {
        codes.pop_front();
    }
    if known {
        // Already registered; only its place in the queue changed.
        return;
    }
    center.setNotificationCategories(&categories(&codes));
    drop(codes);

    let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);
    let wanted = category.to_owned();
    let completion = RcBlock::new(move |set: core::ptr::NonNull<NSSet<UNNotificationCategory>>| {
        let set = unsafe { set.as_ref() };
        if set.iter().any(|c| c.identifier().to_string() == wanted) {
            let _ = tx.try_send(());
        }
    });
    center.getNotificationCategoriesWithCompletionHandler(&completion);
    if rx.recv_timeout(std::time::Duration::from_secs(1)).is_err() {
        tracing::debug!("macOS didn't confirm the notification category {category} in time");
    }
}

pub fn listen_for_activations() {
    if !has_app_bundle() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let delegate = DELEGATE.get_or_init(|| SendableDelegate(OmniaNotificationDelegate::new()));
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate.0)));
    register_categories(&center);

    let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge;
    let completion = RcBlock::new(|granted: Bool, error: *mut NSError| {
        if !error.is_null() {
            let err = unsafe { &*error };
            tracing::warn!("macOS notification permission error: {}", err.localizedDescription());
        } else if !granted.as_bool() {
            tracing::info!("macOS notification permission was not granted");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(options, &completion);
}

/// The fixed category for `spec`; a toast with a code uses [`code_category`] instead.
fn category_for(spec: &ToastSpec) -> Option<&'static str> {
    if spec.reply {
        Some(CAT_MESSAGE)
    } else if spec.copy_text && spec.save_file {
        Some(CAT_CLIP_COPY_SAVE)
    } else if spec.copy_text || spec.copy_code.is_some() {
        Some(CAT_CLIP_COPY)
    } else if spec.save_file {
        Some(CAT_CLIP_SAVE)
    } else if spec.open_chat {
        Some(CAT_CALL)
    } else if spec.reminder {
        Some(CAT_REMINDER)
    } else {
        None
    }
}

/// Copies `source` into a temporary file because `UNNotificationAttachment` moves the file into the system store.
/// In a private folder of the user's (`crate::files`), not the shared `/tmp`; copies the system didn't take are
/// removed once stale.
fn stage_attachment(source: &PathBuf) -> Option<PathBuf> {
    let dir = crate::files::private_dir("toast-attachments").ok()?;
    crate::files::prune_stale(&dir, crate::files::STALE_AFTER);
    let ext = attachment_extension(source);
    let seq = ATTACHMENT_SEQ.fetch_add(1, Ordering::Relaxed);
    let dest = dir.join(format!("toast-{}-{seq}.{ext}", std::process::id()));
    // Not over anything already there (a link someone left would be followed).
    let _ = std::fs::remove_file(&dest);
    let mut from = std::fs::File::open(source).ok()?;
    let mut to = std::fs::OpenOptions::new().write(true).create_new(true).open(&dest).ok()?;
    std::io::copy(&mut from, &mut to).ok()?;
    Some(dest)
}

/// The source's extension if it's a plain one (letters and digits, short), else `png`.
fn attachment_extension(source: &std::path::Path) -> String {
    source
        .extension()
        .and_then(|e| e.to_str())
        .filter(|e| !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "png".to_owned())
}

pub fn show(spec: ToastSpec) -> Result<()> {
    if !has_app_bundle() {
        return Ok(());
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&spec.title));
    if let Some(attribution) = &spec.attribution {
        content.setSubtitle(&NSString::from_str(attribution));
    }
    content.setBody(&NSString::from_str(&spec.body));
    content.setThreadIdentifier(&NSString::from_str(&spec.group));

    if let Some(code) = &spec.copy_code {
        let category = code_category(&spec, code);
        register_code(&center, code, &category);
        content.setCategoryIdentifier(&NSString::from_str(&category));
    } else if let Some(category) = category_for(&spec) {
        content.setCategoryIdentifier(&NSString::from_str(category));
    }

    if spec.reminder || spec.time_sensitive {
        content.setInterruptionLevel(UNNotificationInterruptionLevel::TimeSensitive);
    }

    if let Some(sound_name) = spec.sound.macos_name() {
        let sound = if sound_name == "default" {
            UNNotificationSound::defaultSound()
        } else {
            // A file name with its extension, in the bundle's Resources.
            UNNotificationSound::soundNamed(&NSString::from_str(sound_name))
        };
        content.setSound(Some(&sound));
    }

    let key = NSString::from_str(PAYLOAD_KEY);
    let val = NSString::from_str(&spec.payload);
    let user_info: Retained<NSDictionary<NSString, NSString>> = NSDictionary::from_slices(&[&*key], &[&*val]);
    // SAFETY: Objective-C NSDictionary<NSString*, NSString*> is toll-free erased to NSDictionary<AnyObject, AnyObject>.
    let any_user_info: Retained<NSDictionary> = unsafe { Retained::cast_unchecked(user_info) };
    unsafe { content.setUserInfo(&any_user_info) };

    if let Some(image) = &spec.image
        && let Some(staged) = stage_attachment(image)
    {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&staged.to_string_lossy()));
        match unsafe {
            UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
                &NSString::from_str("avatar"),
                &url,
                None,
            )
        } {
            Ok(attachment) => {
                let arr = NSArray::from_slice(&[&*attachment]);
                content.setAttachments(&arr);
            }
            Err(e) => {
                tracing::debug!("Couldn't attach macOS notification image: {}", e.localizedDescription());
                let _ = std::fs::remove_file(&staged);
            }
        }
    }

    let identifier = format!("{}\u{1f}{}", spec.group, spec.tag);
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&identifier),
        &content,
        None,
    );

    let (tx, rx) = std::sync::mpsc::sync_channel::<Option<String>>(1);
    let completion = RcBlock::new(move |error: *mut NSError| {
        let msg = if error.is_null() {
            None
        } else {
            Some(unsafe { &*error }.localizedDescription().to_string())
        };
        let _ = tx.send(msg);
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&completion));

    if let Ok(Some(err)) = rx.recv_timeout(std::time::Duration::from_secs(5)) {
        return Err(anyhow!("macOS notification failed: {err}"));
    }

    let mut delivered = DELIVERED.lock().unwrap_or_else(|e| e.into_inner());
    let list = delivered.entry(spec.group).or_default();
    if !list.contains(&identifier) {
        list.push(identifier);
    }
    Ok(())
}

pub fn clear_group(group: &str) {
    if !has_app_bundle() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let tracked = DELIVERED.lock().unwrap_or_else(|e| e.into_inner()).remove(group).unwrap_or_default();
    if !tracked.is_empty() {
        let strings: Vec<Retained<NSString>> = tracked.iter().map(|id| NSString::from_str(id)).collect();
        let refs: Vec<&NSString> = strings.iter().map(|s| &**s).collect();
        let arr = NSArray::from_slice(&refs);
        center.removeDeliveredNotificationsWithIdentifiers(&arr);
    }
    // Also clear any delivered notifications from an earlier run that share this group's threadIdentifier.
    let target = group.to_owned();
    let completion = RcBlock::new(move |notifications: core::ptr::NonNull<NSArray<UNNotification>>| {
        let notifications = unsafe { notifications.as_ref() };
        let mut ids: Vec<Retained<NSString>> = Vec::new();
        for notification in notifications.iter() {
            let req = notification.request();
            if req.content().threadIdentifier().to_string() == target {
                ids.push(req.identifier());
            }
        }
        if !ids.is_empty() {
            let refs: Vec<&NSString> = ids.iter().map(|s| &**s).collect();
            let arr = NSArray::from_slice(&refs);
            UNUserNotificationCenter::currentNotificationCenter().removeDeliveredNotificationsWithIdentifiers(&arr);
        }
    });
    center.getDeliveredNotificationsWithCompletionHandler(&completion);
}
