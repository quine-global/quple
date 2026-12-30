// A ringing call on macOS rings like FaceTime: the ringtone loops (NSSound)
// until the call is answered, declined or gone, and a small floating panel
// in the top-right corner says who is calling, with Decline and Accept
// buttons (src/incoming.html). The panel floats over every app, on every
// Space and over full-screen apps, and doesn't take focus. app.js starts and
// stops the ring (start_ringing / stop_ringing in lib.rs); the panel's
// buttons come back to it as a `call-panel` event.
//
// A call that rings out leaves a "Missed call" notification. Notifications
// need a real .app bundle: under `cargo run` there's no bundle identifier
// and UNUserNotificationCenter would throw, so there's none there.

use std::cell::RefCell;
use std::sync::OnceLock;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, AllocAnyThread};
use objc2_app_kit::{NSSound, NSStatusWindowLevel, NSWindow, NSWindowCollectionBehavior};
use objc2_foundation::{NSBundle, NSData, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use tauri::utils::config::WindowEffectsConfig;
use tauri::utils::{WindowEffect, WindowEffectState};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// desktop/scripts/make-ringtone.py writes it; the Linux app plays the same
/// file in its webview.
static RINGTONE: &[u8] = include_bytes!("../../src/ringtone.wav");

/// capabilities/default.json lets `incoming-call-*` windows emit events.
const PANEL_LABEL_PREFIX: &str = "incoming-call-";
const PANEL_WIDTH: f64 = 340.0;
const PANEL_HEIGHT: f64 = 68.0;
/// From the screen's top-right corner (below the menu bar), as macOS
/// places its notifications.
const PANEL_MARGIN: f64 = 14.0;

static APP: OnceLock<AppHandle> = OnceLock::new();

thread_local! {
    /// The ringtone, on the main thread (NSSound isn't Send).
    static SOUND: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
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

        /// Clicking a missed call opens Quple.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            _response: &UNNotificationResponse,
            handler: &block2::DynBlock<dyn Fn()>,
        ) {
            if let Some(app) = APP.get() {
                crate::show_main(app);
            }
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

/// Only a bundled app may post notifications.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    NSBundle::mainBundle().bundleIdentifier()?;
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

/// Asks to post notifications (once: macOS remembers the answer), for
/// missed calls.
pub fn setup(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Some(center) = center() else { return };

    // The center keeps only a weak reference to its delegate; this one lives
    // as long as the app.
    let delegate = Delegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    std::mem::forget(delegate);

    let done = RcBlock::new(|granted: Bool, _err: *mut NSError| {
        if !granted.as_bool() {
            eprintln!("quple: notifications aren't allowed; missed calls won't show");
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
}

/// One panel per call; a label only takes letters, digits, `-` and `_`.
fn panel_label(meeting_id: &str) -> String {
    let id: String = meeting_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    format!("{PANEL_LABEL_PREFIX}{id}")
}

/// The panel's top-left corner: the top-right of the screen with the menu
/// bar, below it.
fn panel_position(app: &AppHandle) -> (f64, f64) {
    let Some(monitor) = app.primary_monitor().ok().flatten() else {
        return (PANEL_MARGIN, PANEL_MARGIN + 24.0);
    };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let right = (area.position.x as f64 + area.size.width as f64) / scale;
    let top = area.position.y as f64 / scale;
    (right - PANEL_WIDTH - PANEL_MARGIN, top + PANEL_MARGIN)
}

fn show_panel(app: &AppHandle, meeting_id: &str, from: &str, server: &str) {
    let label = panel_label(meeting_id);
    if app.get_webview_window(&label).is_some() {
        return;
    }
    let call = serde_json::json!({ "meetingId": meeting_id, "from": from, "server": server });
    let (x, y) = panel_position(app);
    let built = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("incoming.html".into()))
        .title(format!("Call from {from}"))
        .initialization_script(format!("window.QUPLE_CALL = {call};"))
        .inner_size(PANEL_WIDTH, PANEL_HEIGHT)
        .position(x, y)
        .decorations(false)
        .transparent(true)
        .shadow(true)
        // Liquid Glass on macOS 26, the popover material before it.
        .effects(WindowEffectsConfig {
            effects: vec![WindowEffect::LiquidGlassRegular, WindowEffect::Popover],
            state: Some(WindowEffectState::Active),
            radius: Some(18.0),
            ..Default::default()
        })
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .closable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        // Ring without taking the keyboard from whatever you're doing, and
        // let one click on a button work. (After inner_size, which focuses.)
        .focused(false)
        .accept_first_mouse(true)
        .build();
    let window = match built {
        Ok(w) => w,
        Err(e) => {
            eprintln!("quple: couldn't open the incoming-call panel: {e}");
            return;
        }
    };
    // Above full-screen apps too, and out of Cmd-` and Exposé.
    if let Ok(ptr) = window.ns_window() {
        // SAFETY: Tauri's NSWindow, alive as long as `window`; main thread.
        let ns: &NSWindow = unsafe { &*(ptr as *const NSWindow) };
        ns.setLevel(NSStatusWindowLevel);
        ns.setCollectionBehavior(
            ns.collectionBehavior()
                | NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
    }
}

fn close_panel(app: &AppHandle, meeting_id: &str) {
    if let Some(w) = app.get_webview_window(&panel_label(meeting_id)) {
        let _ = w.destroy();
    }
}

/// Starts the ringtone and shows the call's panel. Main thread only.
pub fn start(app: &AppHandle, meeting_id: &str, from: &str, server: &str) {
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
    show_panel(app, meeting_id, from, server);
}

/// Stops the ringtone and takes the call's panel down. Main thread only.
pub fn stop(app: &AppHandle, meeting_id: &str) {
    SOUND.with(|cell| {
        if let Some(s) = cell.borrow().as_ref() {
            s.stop();
        }
    });
    close_panel(app, meeting_id);
}

/// A call rang out unanswered: leave a note in Notification Center.
pub fn missed(meeting_id: &str, from: &str, server: &str) {
    let Some(center) = center() else { return };
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str("Missed call"));
    content.setBody(&NSString::from_str(&format!("{from} called you on {server}")));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&format!("missed-{meeting_id}")),
        &content,
        None,
    );
    center.addNotificationRequest_withCompletionHandler(&request, None);
}

