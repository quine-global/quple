#[cfg(target_os = "linux")]
mod flatpak_updater;
#[cfg(target_os = "macos")]
mod media_access;
#[cfg(target_os = "macos")]
mod old_id;
mod quine;
#[cfg(target_os = "macos")]
mod ring;
#[cfg(target_os = "macos")]
mod tray;
#[cfg(target_os = "macos")]
mod updater;

use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use tauri::webview::NewWindowResponse;
use tauri::{Emitter, Manager, Url, WebviewUrl, WebviewWindowBuilder};

/// Everything the app needs to remember between launches: which Quple server
/// to talk to, and where that server says to sign in (src/servers.js). Saved as plain JSON in the app's data dir - there's nothing
/// sensitive in it (the Quine sign-in is kept separately, see quine.rs).
/// Who you are comes from your Quine account.
#[derive(Serialize, Deserialize, Clone)]
struct AppConfig {
    #[serde(default = "default_server_url")]
    server_url: String,
    #[serde(default = "default_identity_url")]
    identity_url: String,
    /// Open calls in the browser rather than a window of the app, where
    /// there's a choice (CAN_CHOOSE_MEETING_PLACE).
    #[serde(default)]
    calls_in_browser: bool,
}

fn default_server_url() -> String {
    "https://meet.quineglobal.com".to_string()
}

/// Quine accounts: Keycloak's realm `public` at login.quineglobal.com.
fn default_identity_url() -> String {
    "https://login.quineglobal.com/realms/public".to_string()
}

/// The identity server Quple used before login.quineglobal.com, which never
/// went live; a config that still names it gets the current default.
const RETIRED_IDENTITY_URL: &str = "https://identity.quineglobal.com";

// `#[serde(default = "...")]` only kicks in during deserialization, so a
// derived `Default` impl would silently give these empty strings instead of
// their real defaults. Implement it by hand to match.
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            server_url: default_server_url(),
            identity_url: default_identity_url(),
            calls_in_browser: false,
        }
    }
}

fn config_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("could not resolve app data dir: {e}"))?;
    fs::create_dir_all(&dir).map_err(|e| format!("could not create app data dir: {e}"))?;
    Ok(dir.join("config.json"))
}

#[tauri::command]
fn load_config(app: tauri::AppHandle) -> Result<AppConfig, String> {
    let path = config_path(&app)?;
    match fs::read_to_string(&path) {
        Ok(raw) => {
            let mut config: AppConfig =
                serde_json::from_str(&raw).map_err(|e| format!("corrupt config: {e}"))?;
            if config.identity_url.trim_end_matches('/') == RETIRED_IDENTITY_URL {
                config.identity_url = default_identity_url();
            }
            Ok(config)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(AppConfig::default()),
        Err(e) => Err(format!("could not read config: {e}")),
    }
}

#[tauri::command]
fn save_config(app: tauri::AppHandle, config: AppConfig) -> Result<(), String> {
    let path = config_path(&app)?;
    let raw = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    fs::write(&path, raw).map_err(|e| format!("could not write config: {e}"))
}

// WKWebView's default user agent has no `Version/... Safari/...` token, so
// Jitsi Meet's browser sniffing treats it as an unknown browser and refuses to
// start ("WebRTC is not available in your browser") even though the webview
// supports WebRTC fine. Present as desktop
// Safari.
#[cfg(target_os = "macos")]
const SAFARI_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
     AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.6 Safari/605.1.15";

const POPUP_LABEL_PREFIX: &str = "popup-";

static POPUP_COUNTER: AtomicU32 = AtomicU32::new(0);

/// Percent-encodes everything except RFC 3986 unreserved characters, so a
/// value can't break out of its `key=value` slot in a URL.
fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Without a handler WKWebView silently blocks `window.open`. Open each popup
/// as a real window sharing the opener's webview configuration, so it can
/// report back to the opener.
fn web_window<'a>(
    app: &'a tauri::AppHandle,
    label: impl Into<String>,
    url: Url,
) -> WebviewWindowBuilder<'a, tauri::Wry, tauri::AppHandle> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(url));

    #[cfg(target_os = "macos")]
    let builder = builder.user_agent(SAFARI_USER_AGENT);

    let app_ = app.clone();
    builder.on_new_window(move |url, features| {
        let n = POPUP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let builder = WebviewWindowBuilder::new(
            &app_,
            format!("{POPUP_LABEL_PREFIX}{n}"),
            WebviewUrl::External("about:blank".parse().unwrap()),
        )
        .window_features(features)
        .title(url.host_str().unwrap_or("Quple"));

        #[cfg(target_os = "macos")]
        let builder = builder.user_agent(SAFARI_USER_AGENT);

        match builder.build() {
            Ok(window) => NewWindowResponse::Create { window },
            Err(_) => NewWindowResponse::Deny,
        }
    })
}

/// Reports the meeting's state to the app through the page's title, the one
/// channel out of the meeting window that needs no IPC access (the window
/// has none: see open_meeting). Jitsi Meet's web app keeps its state in
/// `window.APP`: `store` (Redux; a conference there means joined) and
/// `conference.membersCount` (everyone, us included), and the mic and
/// camera in `features/base/media` (video's `muted` is a bitmask of who
/// muted it; it's also set when the camera couldn't be opened, so `tracks`
/// says whether each is really on). Read every half second; the title only changes, and so only
/// reports, when the state does.
///
/// It also makes the red button a plain hang-up, and closes the window on
/// it:
/// - Jitsi shows a "Leave / End meeting for all" menu to a moderator when
///   the server supports ending a meeting for everyone. Quple doesn't need
///   it: hanging up ends the call on the other side's app too (through
///   Quple's server). So the conference says it doesn't support that.
/// - After hanging up, with no welcome or close page (our Jitsi has
///   neither), Jitsi stays on the room and shows a sticky "Thank you for
///   using …" notification. That notification only follows leaving (not a
///   dropped connection), so on seeing it, go to /quple-hung-up: leaving the
///   room's page is what closes the window (open_meeting's on_navigation).
///
/// And it hides Jitsi's logo (its `watermark`), which has no setting an app
/// may pass in the URL.
const MEETING_STATE_SCRIPT: &str = r#"
(function () {
  if (window.top !== window) return;
  var left = false;
  var style = null;
  setInterval(function () {
    try {
      if (!style && document.head) {
        style = document.createElement('style');
        style.textContent = '.watermark { display: none !important; }';
        document.head.appendChild(style);
      }
      var app = window.APP;
      if (!app || !app.store || !app.conference) return;
      var state = app.store.getState();
      var st = state['features/base/conference'];
      var conf = st && st.conference;
      if (conf && conf.isEndConferenceSupported) {
        conf.isEndConferenceSupported = function () { return false; };
      }
      var notes = (state['features/notifications'] || {}).notifications || [];
      if (!left && notes.some(function (n) { return n.props && n.props.titleKey === 'dialog.thankYou'; })) {
        left = true;
        location.assign(location.origin + '/quple-hung-up');
        return;
      }
      var joined = !!conf;
      var remotes = 0;
      if (joined) {
        try { remotes = Math.max(0, app.conference.membersCount - 1); } catch (e) {}
      }
      var media = state['features/base/media'] || {};
      var tracks = state['features/base/tracks'] || [];
      var live = function (type) {
        return tracks.some(function (t) { return t.local && t.mediaType === type && t.jitsiTrack && !t.muted; });
      };
      var title = 'quple-state:' + JSON.stringify({
        joined: joined,
        remotes: remotes,
        audioMuted: !!(media.audio && media.audio.muted),
        videoMuted: !!(media.video && media.video.muted),
        audioLive: live('audio'),
        videoLive: live('video')
      });
      if (document.title !== title) document.title = title;
    } catch (e) {}
  }, 500);
})();
"#;
/// The meeting's buttons: Jitsi's own list (its TOOLBAR_BUTTONS) without
/// raising a hand and inviting people, which make no sense in a call between
/// two. A button that's left out loses its keyboard shortcut too.
const MEETING_BUTTONS: &str = r#"["camera","chat","closedcaptions","desktop","download","embedmeeting","etherpad","feedback","filesharing","fullscreen","hangup","help","highlight","linktosalesforce","livestreaming","microphone","mute-everyone","mute-video-everyone","participants-pane","polls","profile","recording","security","select-background","settings","shareaudio","noisesuppression","sharedvideo","shortcuts","stats","tileview","toggle-camera","videoquality","whiteboard"]"#;

const MEETING_STATE_PREFIX: &str = "quple-state:";

/// On Linux, calls open in the browser instead of a meeting window, unless
/// the app is built with `webkit-webrtc`: the webview there is WebKitGTK,
/// and the GNOME runtime's is built without WebRTC, so Jitsi Meet can't run
/// in it. The Flatpak bundles its own WebKitGTK with WebRTC and builds with
/// the feature (desktop/flatpak/). In the browser the app can't see the
/// room; app.js's watchdog goes on Quple's server alone.
const MEETING_ONLY_IN_BROWSER: bool = cfg!(all(target_os = "linux", not(feature = "webkit-webrtc")));

/// With `webkit-webrtc`, Settings offers the browser anyway
/// (`calls_in_browser`), should WebKitGTK's WebRTC let a call down.
const CAN_CHOOSE_MEETING_PLACE: bool = cfg!(all(target_os = "linux", feature = "webkit-webrtc"));

fn meeting_in_browser(app: &tauri::AppHandle) -> bool {
    MEETING_ONLY_IN_BROWSER
        || (CAN_CHOOSE_MEETING_PLACE && load_config(app.clone()).is_ok_and(|c| c.calls_in_browser))
}

/// Where calls can open, for app.js: only in the browser, or a choice
/// between the app and the browser (Settings).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MeetingPlaces {
    only_in_browser: bool,
    can_choose: bool,
}

#[tauri::command]
fn meeting_places() -> MeetingPlaces {
    MeetingPlaces {
        only_in_browser: MEETING_ONLY_IN_BROWSER,
        can_choose: CAN_CHOOSE_MEETING_PLACE,
    }
}

/// A meeting window's state, for the main window's watchdog (app.js).
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct MeetingState {
    room: String,
    joined: bool,
    remotes: u32,
    audio_muted: bool,
    video_muted: bool,
    audio_live: bool,
    video_live: bool,
}

/// A meeting window closed, or Jitsi left the room (its hang-up button).
#[derive(Serialize, Clone)]
struct MeetingClosed {
    room: String,
}

fn meeting_label(room: &str) -> String {
    format!("meeting-{room}")
}

/// Asks for the microphone and camera ahead of the first call (macOS; a
/// no-op elsewhere, and once you've answered).
#[tauri::command]
fn ask_for_media() {
    #[cfg(target_os = "macos")]
    media_access::ask();
}

/// The room's page, with the settings Quple wants there. Jitsi Meet reads
/// config overrides from the URL fragment as `key=<JSON value>` pairs.
///
/// Not among them: skipping the pre-join page. Jitsi takes a link that does
/// as "start without media", so that nobody's link can turn your camera on,
/// and every call would start with the mic and camera off. The Jitsi server
/// skips the page itself (`prejoinConfig.enabled: false` in its config.js).
fn meeting_url(
    jitsi_base: &str,
    room: &str,
    display_name: &str,
    audio_muted: bool,
    video_muted: bool,
) -> Result<Url, String> {
    let name_json = serde_json::to_string(display_name).map_err(|e| e.to_string())?;
    let base = jitsi_base.trim().trim_end_matches('/');
    let url = format!(
        "{base}/{room}#userInfo.displayName={}\
         &config.startWithAudioMuted={audio_muted}&config.startWithVideoMuted={video_muted}\
         &config.disableReactions=true&config.disableInviteFunctions=true\
         &config.hideConferenceSubject=true\
         &config.toolbarButtons={}&config.disabledNotifications={}",
        percent_encode(&name_json),
        percent_encode(MEETING_BUTTONS),
        // No "You're now a moderator" when the other side hangs up: the call
        // ends then anyway.
        percent_encode(r#"["notify.moderator"]"#)
    );
    Url::parse(&url).map_err(|_| format!("invalid meeting URL for {base}/{room}"))
}

/// The software Quple is built from, and its licenses (build_licenses.rs).
#[tauri::command]
fn licenses() -> &'static str {
    include_str!(concat!(env!("OUT_DIR"), "/licenses.json"))
}

/// Ends a meeting: closes its window (the app hung up, or the call ended).
#[tauri::command]
fn close_meeting(app: tauri::AppHandle, room: String) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(&meeting_label(&room)) {
        w.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Rejoins a meeting: reloads its page, which joins the same room afresh.
#[tauri::command]
fn rejoin_meeting(app: tauri::AppHandle, room: String) -> Result<(), String> {
    match app.get_webview_window(&meeting_label(&room)) {
        Some(w) => w.eval("location.reload()").map_err(|e| e.to_string()),
        None => Err(format!("no meeting window for {room}")),
    }
}

/// Mutes (or unmutes) the microphone in a meeting: muted at once when the
/// call moves to another device, which may be right beside this one.
#[tauri::command]
fn set_meeting_muted(app: tauri::AppHandle, room: String, muted: bool) -> Result<(), String> {
    match app.get_webview_window(&meeting_label(&room)) {
        Some(w) => w
            .eval(format!(
                "try {{ window.APP && APP.conference.muteAudio({muted}).catch(function () {{}}); }} catch (e) {{}}"
            ))
            .map_err(|e| e.to_string()),
        None => Err(format!("no meeting window for {room}")),
    }
}

/// Opens (or focuses) a dedicated window for a Jitsi meeting. The meeting
/// window is plain remote web content with no Tauri capability grants, so
/// third-party JS running inside Jitsi never gets access to the app's IPC
/// bridge or filesystem.
#[tauri::command]
fn open_meeting(
    app: tauri::AppHandle,
    jitsi_base: String,
    room: String,
    display_name: String,
    peer: Option<String>,
    audio_muted: Option<bool>,
    video_muted: Option<bool>,
) -> Result<(), String> {
    let room = room.trim().to_string();
    if room.is_empty() {
        return Err("room is required".into());
    }
    // The Quple server says where the call is; the window must only ever go to
    // a web page.
    match Url::parse(jitsi_base.trim()) {
        Ok(u) if matches!(u.scheme(), "https" | "http") && u.host_str().is_some() => {}
        _ => return Err(format!("{jitsi_base} isn't a Jitsi Meet server URL")),
    }

    let label = meeting_label(&room);
    if let Some(existing) = app.get_webview_window(&label) {
        existing.set_focus().map_err(|e| e.to_string())?;
        return Ok(());
    }

    // The mic and camera start as they were at the end of the last call
    // (app.js keeps that), and on for the first.
    let display_name = display_name.trim();
    let audio_muted = audio_muted.unwrap_or(false);
    let video_muted = video_muted.unwrap_or(false);
    let in_browser = meeting_in_browser(&app);
    let url = meeting_url(&jitsi_base, &room, display_name, audio_muted, video_muted)?;

    if in_browser {
        use tauri_plugin_opener::OpenerExt;
        return app
            .opener()
            .open_url(url.as_str(), None::<&str>)
            .map_err(|e| format!("could not open the call in the browser: {e}"));
    }

    let title = match peer.as_deref().map(str::trim) {
        Some(p) if !p.is_empty() => format!("Quple — {p}"),
        _ => format!("Quple — {room}"),
    };
    let app_ = app.clone();
    let room_ = room.clone();
    let room_path = format!("/{room}");
    // Set once the page has reached the room: leaving it after that is
    // Jitsi's hang-up button (it goes to its close or welcome page).
    let reached = Arc::new(AtomicBool::new(false));
    let app_title = app.clone();
    let room_title = room.clone();
    let title_ = title.clone();
    // WebKitGTK only gives a page WebRTC and getUserMedia when its settings
    // say so, and Tauri can't set them before the first load: start blank,
    // and go to the meeting once they're set (below).
    #[cfg(target_os = "linux")]
    let first_url: Url = "about:blank".parse().unwrap();
    #[cfg(not(target_os = "linux"))]
    let first_url = url.clone();
    let window = web_window(&app, label, first_url)
        .title(&title)
        .inner_size(1000.0, 700.0)
        .min_inner_size(480.0, 360.0)
        .initialization_script(MEETING_STATE_SCRIPT)
        .on_document_title_changed(move |window, page_title| {
            let Some(json) = page_title.strip_prefix(MEETING_STATE_PREFIX) else {
                return;
            };
            // Keep the window's own title, whatever the page's says.
            let _ = window.set_title(&title_);
            let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
                return;
            };
            let state = MeetingState {
                room: room_title.clone(),
                joined: v["joined"].as_bool().unwrap_or(false),
                remotes: v["remotes"].as_u64().unwrap_or(0) as u32,
                audio_muted: v["audioMuted"].as_bool().unwrap_or(false),
                video_muted: v["videoMuted"].as_bool().unwrap_or(false),
                audio_live: v["audioLive"].as_bool().unwrap_or(false),
                video_live: v["videoLive"].as_bool().unwrap_or(false),
            };
            let _ = app_title.emit_to("main", "meeting-state", state);
        })
        .on_navigation(move |url| {
            if url.path() == room_path {
                reached.store(true, Ordering::Relaxed);
                return true;
            }
            if !reached.load(Ordering::Relaxed) {
                return true;
            }
            // Hung up in Jitsi: the call's over, close its window instead.
            let app = app_.clone();
            let room = room_.clone();
            let _ = app_.run_on_main_thread(move || {
                if let Some(w) = app.get_webview_window(&meeting_label(&room)) {
                    let _ = w.close();
                }
            });
            false
        });
    // WebKitGTK denies the camera and microphone unless asked; WKWebView
    // asks the user itself. Only the meeting's own server gets them.
    #[cfg(target_os = "linux")]
    let window = {
        let meeting_host = url.host_str().map(str::to_owned);
        window.on_permission_request(move |webview, kind| {
            use tauri::webview::{PermissionKind, PermissionResponse};
            let host = webview.url().ok().and_then(|u| u.host_str().map(str::to_owned));
            match kind {
                PermissionKind::Camera | PermissionKind::Microphone | PermissionKind::DisplayCapture
                    if host.is_some() && host == meeting_host =>
                {
                    PermissionResponse::Allow
                }
                _ => PermissionResponse::Default,
            }
        })
    };
    let window = window
        .build()
        .map_err(|e| format!("could not open meeting window: {e}"))?;

    #[cfg(target_os = "linux")]
    {
        let url = url.clone();
        window
            .with_webview(move |webview| {
                use webkit2gtk::{SettingsExt, WebViewExt};
                let view = webview.inner();
                if let Some(settings) = WebViewExt::settings(&view) {
                    settings.set_enable_webrtc(true);
                    settings.set_enable_media_stream(true);
                }
                view.load_uri(url.as_str());
            })
            .map_err(|e| format!("could not open meeting window: {e}"))?;
    }

    // However it closes (its close button, Jitsi's hang-up, the app ending
    // the call), the main window hears of it.
    let app_closed = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Destroyed = event {
            let _ = app_closed.emit_to("main", "meeting-closed", MeetingClosed { room: room.clone() });
            // An update offer held back during the call (flatpak_updater.rs),
            // a moment later, once the window is gone from the app's list.
            #[cfg(target_os = "linux")]
            {
                let app = app_closed.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    flatpak_updater::offer_pending(&app, false);
                });
            }
        }
    });

    Ok(())
}

/// Brings the main window back: closed to the menu bar (macOS), minimized,
/// or behind other windows.
fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// A call is ringing. On macOS, loop the ringtone and show a floating
/// panel with Decline and Accept, like FaceTime's (ring.rs), leaving
/// whatever you're doing in front. Elsewhere, show the main window (its
/// own incoming-call card) and flash it. Returns whether the ringtone is
/// playing natively; if not (Linux), app.js plays it.
#[tauri::command]
fn start_ringing(app: tauri::AppHandle, meeting_id: String, from: String, server: String) -> bool {
    #[cfg(target_os = "macos")]
    {
        let app_ = app.clone();
        let _ = app.run_on_main_thread(move || ring::start(&app_, &meeting_id, &from, &server));
        true
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (meeting_id, from, server);
        show_main(&app);
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.request_user_attention(Some(tauri::UserAttentionType::Critical));
        }
        false
    }
}

/// The call stopped ringing (answered, declined, or gone): quiet the
/// ringtone and take its panel down. `missed` leaves a "Missed call"
/// notification.
#[tauri::command]
fn stop_ringing(app: tauri::AppHandle, meeting_id: String, from: String, server: String, missed: bool) {
    #[cfg(target_os = "macos")]
    {
        let app_ = app.clone();
        let _ = app.run_on_main_thread(move || {
            ring::stop(&app_, &meeting_id);
            if missed {
                ring::missed(&meeting_id, &from, &server);
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, meeting_id, from, server, missed);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "macos")]
    old_id::move_data();
    let builder = tauri::Builder::default();
    // Updates through Sparkle, with Check for Updates… in the app menu.
    #[cfg(target_os = "macos")]
    let builder = builder
        .plugin(tauri_plugin_sparkle_updater::init())
        .menu(|handle| updater::menu(handle))
        .on_menu_event(|app, event| {
            if event.id() == updater::CHECK_FOR_UPDATES_ID {
                updater::check_for_updates(app);
            }
        })
        .setup(|app| {
            updater::setup(app.handle());
            tray::setup(app.handle())?;
            ring::setup(app.handle());
            Ok(())
        });
    // Updates through Flatpak's portal, with Quple › Check for Updates… on
    // the main window (our Flatpak only).
    #[cfg(target_os = "linux")]
    let builder = builder
        .on_menu_event(|app, event| {
            if event.id() == flatpak_updater::CHECK_FOR_UPDATES_ID {
                flatpak_updater::check_for_updates(app);
            } else if event.id() == flatpak_updater::QUIT_ID {
                app.exit(0);
            }
        })
        .setup(|app| {
            flatpak_updater::setup(app.handle());
            Ok(())
        });
    builder
        .plugin(tauri_plugin_opener::init())
        .manage(quine::QuineAuth::default())
        .invoke_handler(tauri::generate_handler![
            load_config,
            save_config,
            meeting_places,
            licenses,
            ask_for_media,
            open_meeting,
            close_meeting,
            rejoin_meeting,
            set_meeting_muted,
            start_ringing,
            stop_ringing,
            quine::quine_sign_in,
            quine::quine_cancel_sign_in,
            quine::quine_restore,
            quine::quine_access_token,
            quine::quine_sign_out
        ])
        .build(tauri::generate_context!())
        .expect("error while building Quple")
        .run(|app, event| {
            // Clicking the Dock icon brings back the window closed to the
            // menu bar.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_main(app);
            }
            let _ = (app, event);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meeting_link_leaves_the_prejoin_page_to_the_server() {
        let url = meeting_url("https://jitsi.example.com/", "quple-1", "al&ice", false, true).unwrap();
        println!("{url}");
        assert!(url.as_str().starts_with("https://jitsi.example.com/quple-1#userInfo.displayName=%22al%26ice%22&"));
        assert!(url.as_str().contains("&config.startWithAudioMuted=false&config.startWithVideoMuted=true&"));
        // Jitsi would start without the mic and camera (meeting_url).
        assert!(!url.as_str().contains("prejoin"));
        serde_json::from_str::<Vec<String>>(MEETING_BUTTONS).unwrap();
    }
}
