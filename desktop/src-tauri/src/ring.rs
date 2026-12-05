// A ringing call on macOS rings like a phone: the ringtone loops (NSSound)
// until the call is answered, declined or gone, and a notification says who
// is calling, with Accept and Decline buttons. app.js starts and stops the
// ring (start_ringing / stop_ringing in lib.rs); the notification's buttons
// come back to it as a `call-notification` event.
//
// Notifications need a real .app bundle: under `cargo run` there's no bundle
// identifier and UNUserNotificationCenter would throw, so only the ringtone
// plays there.

use std::cell::RefCell;
use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread};
use objc2_app_kit::NSSound;
use objc2_foundation::{NSArray, NSBundle, NSData, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationDefaultActionIdentifier, UNNotificationInterruptionLevel,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

/// desktop/scripts/make-ringtone.py writes it; the Linux app plays the same
/// file in its webview.
static RINGTONE: &[u8] = include_bytes!("../../src/ringtone.wav");

const CALL_CATEGORY: &str = "quple-call";
const ACCEPT_ID: &str = "accept";
const DECLINE_ID: &str = "decline";
const CALL_ID_PREFIX: &str = "call-";

static APP: OnceLock<AppHandle> = OnceLock::new();

thread_local! {
    /// The ringtone, on the main thread (NSSound isn't Send).
    static SOUND: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
}

/// A notification button pressed (or the notification clicked: `open`),
/// for app.js.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CallNotification {
    action: &'static str,
    meeting_id: String,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class
    // doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "QupleNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Show the banner even when Quple is the frontmost app.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            handler: &block2::DynBlock<dyn Fn()>,
        ) {
            on_response(response);
            handler.call(());
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        unsafe { msg_send![super(this), init] }
    }
}

fn on_response(response: &UNNotificationResponse) {
    let Some(app) = APP.get() else { return };
    let id = response.notification().request().identifier().to_string();
    let Some(meeting_id) = id.strip_prefix(CALL_ID_PREFIX) else {
        // A missed call: clicking it just opens Quple.
        crate::show_main(app);
        return;
    };
    let action = response.actionIdentifier();
    let action = if action.to_string() == ACCEPT_ID {
        "accept"
    } else if action.to_string() == DECLINE_ID {
        "decline"
    } else if &*action == unsafe { UNNotificationDefaultActionIdentifier } {
        "open"
    } else {
        // Dismissed: the call keeps ringing in the app.
        return;
    };
    if action != "decline" {
        crate::show_main(app);
    }
    let _ = app.emit_to(
        "main",
        "call-notification",
        CallNotification {
            action,
            meeting_id: meeting_id.to_string(),
        },
    );
}

/// Only a bundled app may post notifications.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// Asks to post notifications (once: macOS remembers the answer), and
/// registers the incoming-call notification's Accept and Decline buttons.
pub fn setup(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Some(center) = center() else { return };

    // The center keeps only a weak reference to its delegate; this one lives
    // as long as the app.
    let delegate = Delegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    std::mem::forget(delegate);

    let accept = UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(ACCEPT_ID),
        &NSString::from_str("Accept"),
        UNNotificationActionOptions::Foreground,
    );
    let decline = UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(DECLINE_ID),
        &NSString::from_str("Decline"),
        UNNotificationActionOptions::Destructive,
    );
    let category = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(CALL_CATEGORY),
        &NSArray::from_retained_slice(&[accept, decline]),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    );
    center.setNotificationCategories(&NSSet::from_retained_slice(&[category]));

    let done = RcBlock::new(|granted: Bool, _err: *mut NSError| {
        if !granted.as_bool() {
            eprintln!("quple: notifications aren't allowed; calls still ring in the app");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
}

fn post(id: &str, title: &str, body: &str, category: Option<&str>) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    if let Some(category) = category {
        content.setCategoryIdentifier(&NSString::from_str(category));
        // The ringtone is the sound; the banner stays silent.
        content.setInterruptionLevel(UNNotificationInterruptionLevel::Active);
    }
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(id),
        &content,
        None,
    );
    center.addNotificationRequest_withCompletionHandler(&request, None);
}

fn remove(id: &str) {
    let Some(center) = center() else { return };
    let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
    center.removeDeliveredNotificationsWithIdentifiers(&ids);
    center.removePendingNotificationRequestsWithIdentifiers(&ids);
}

/// Starts the ringtone and posts the call's notification. Main thread only.
pub fn start(meeting_id: &str, from: &str) {
    SOUND.with(|cell| {
        let mut sound = cell.borrow_mut();
        if sound.is_none() {
            let data = NSData::with_bytes(RINGTONE);
            *sound = NSSound::initWithData(NSSound::alloc(), &data);
            if let Some(s) = sound.as_ref() {
                s.setLoops(true);
            }
        }
        if let Some(s) = sound.as_ref() {
            if !s.isPlaying() {
                s.play();
            }
        }
    });
    post(
        &format!("{CALL_ID_PREFIX}{meeting_id}"),
        from,
        "Incoming Quple call",
        Some(CALL_CATEGORY),
    );
}

/// Stops the ringtone and takes the call's notification down. Main thread
/// only.
pub fn stop(meeting_id: &str) {
    SOUND.with(|cell| {
        if let Some(s) = cell.borrow().as_ref() {
            s.stop();
        }
    });
    remove(&format!("{CALL_ID_PREFIX}{meeting_id}"));
}

/// A call rang out unanswered: leave a note in Notification Center.
pub fn missed(meeting_id: &str, from: &str) {
    post(
        &format!("missed-{meeting_id}"),
        "Missed call",
        &format!("{from} called you on Quple"),
        None,
    );
}
