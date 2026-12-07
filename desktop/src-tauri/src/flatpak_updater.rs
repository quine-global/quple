//! Updates on Linux, for the Flatpak (com.quineglobal.Quple, from Quine's
//! Flatpak repo: .forgejo/workflows/flatpak.yml), the way the Mac app has
//! Sparkle (updater.rs): Quple › Check for Updates… in the main window's
//! menu, plus a background check, which offers an update once it's out.
//!
//! All of it goes through Flatpak's own portal (org.freedesktop.portal.Flatpak),
//! which any Flatpak app may use without extra permissions:
//! - an update monitor, which checks the app's remote every few minutes and
//!   says when a newer build is published (or already installed);
//! - Update, which installs it, as `flatpak update` would, reporting
//!   progress: "nothing to do" is how Check for Updates… learns it's up to
//!   date. It refuses an update that asks for more permissions, which only
//!   `flatpak update` (or a software centre) may grant;
//! - Spawn with "latest version", which starts the new build, so Quple can
//!   restart into it.
//!
//! The background offer waits while a call is open, so it never interrupts
//! one. Anywhere else (not in our Flatpak) there's no menu and no check:
//! whatever installed Quple updates it.

use std::collections::HashMap;
use std::sync::Mutex;

use gtk::prelude::*;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, Runtime};
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue, Value};

pub const CHECK_FOR_UPDATES_ID: &str = "check-for-updates";
/// Quple › Quit: our own item, since muda's predefined Quit is unsupported
/// on GTK (it shows greyed out).
pub const QUIT_ID: &str = "quit";

const APP_ID: &str = "com.quineglobal.Quple";
const PORTAL: &str = "org.freedesktop.portal.Flatpak";
const PORTAL_PATH: &str = "/org/freedesktop/portal/Flatpak";
const MONITOR_IFACE: &str = "org.freedesktop.portal.Flatpak.UpdateMonitor";
const UPDATE_COMMAND: &str = "flatpak update com.quineglobal.Quple";

/// The portal's Progress statuses.
const PROGRESS_EMPTY: u32 = 1;
const PROGRESS_DONE: u32 = 2;
const PROGRESS_ERROR: u32 = 3;
/// Spawn's "run the newest installed build, not this one's".
const SPAWN_LATEST_VERSION: u32 = 1 << 1;

type Dict = HashMap<String, OwnedValue>;

#[derive(Default)]
struct State {
    /// The update monitor, once the portal has made it.
    monitor: Option<(Connection, OwnedObjectPath)>,
    /// Check for Updates… was chosen: say so even if there's nothing new.
    manual: bool,
    /// The remote build already offered, so it's offered once, not at every
    /// poll; and a background offer held back until no call is open.
    offered: Option<String>,
    pending: Option<Offer>,
}

#[derive(Clone, Copy)]
enum Offer {
    /// A newer build is published: update, then restart.
    Update,
    /// It's already installed (by `flatpak update`, say): just restart.
    Restart,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap().get_or_insert_with(State::default))
}

/// Our Flatpak only: puts Quple › Check for Updates… on the main window and
/// starts the portal's update monitor.
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    if std::env::var("FLATPAK_ID").as_deref() != Ok(APP_ID) {
        return;
    }
    if let Err(err) = add_menu(app) {
        eprintln!("quple: couldn't add the update menu: {err}");
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(err) = watch(&app) {
            eprintln!("quple: Flatpak update monitor failed: {err}");
        }
    });
}

fn add_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    let Some(main) = app.get_webview_window("main") else {
        return Ok(());
    };
    let check = MenuItem::with_id(
        app,
        CHECK_FOR_UPDATES_ID,
        "Check for Updates…",
        true,
        None::<&str>,
    )?;
    let quple = Submenu::with_items(
        app,
        "Quple",
        true,
        &[
            &check,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, QUIT_ID, "Quit", true, Some("CmdOrCtrl+Q"))?,
        ],
    )?;
    main.set_menu(Menu::with_items(app, &[&quple])?)?;
    Ok(())
}

/// Makes the update monitor and handles its signals, for as long as the app runs.
fn watch<R: Runtime>(app: &AppHandle<R>) -> zbus::Result<()> {
    let conn = Connection::session()?;
    let portal = Proxy::new(&conn, PORTAL, PORTAL_PATH, PORTAL)?;
    let path: OwnedObjectPath = portal.call("CreateUpdateMonitor", &(Dict::new(),))?;
    let monitor = Proxy::new(&conn, PORTAL, path.clone(), MONITOR_IFACE)?;
    let signals = monitor.receive_all_signals()?;
    with_state(|s| s.monitor = Some((conn.clone(), path)));
    for msg in signals {
        let header = msg.header();
        let Some(member) = header.member() else {
            continue;
        };
        let Ok((info,)) = msg.body().deserialize::<(Dict,)>() else {
            continue;
        };
        match member.as_str() {
            "UpdateAvailable" => update_available(app, &info),
            "Progress" => progress(app, &info),
            _ => {}
        }
    }
    Ok(())
}

fn string(info: &Dict, key: &str) -> String {
    info.get(key)
        .and_then(|v| String::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default()
}

fn update_available<R: Runtime>(app: &AppHandle<R>, info: &Dict) {
    let running = string(info, "running-commit");
    let local = string(info, "local-commit");
    let remote = string(info, "remote-commit");
    if remote.is_empty() || remote == running {
        return;
    }
    let offer = if local == remote {
        Offer::Restart
    } else {
        Offer::Update
    };
    let fresh = with_state(|s| {
        if s.offered.as_deref() == Some(remote.as_str()) {
            return false;
        }
        s.offered = Some(remote);
        s.pending = Some(offer);
        true
    });
    if fresh {
        offer_pending(app, false);
    }
}

/// Shows the held-back offer. In the background (`asked` false) it waits
/// while a call is open: the meeting window's close calls this again.
pub fn offer_pending<R: Runtime>(app: &AppHandle<R>, asked: bool) {
    let in_call = app
        .webview_windows()
        .keys()
        .any(|label| label.starts_with("meeting-"));
    if in_call && !asked {
        return;
    }
    let Some(offer) = with_state(|s| s.pending.take()) else {
        return;
    };
    let app_ = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (text, button) = match offer {
            Offer::Update => ("A new version of Quple is available", "Update and Restart"),
            Offer::Restart => ("A new version of Quple is installed", "Restart Now"),
        };
        let detail = match offer {
            Offer::Update => "Quple can install it now and restart.",
            Offer::Restart => "Restart Quple to start using it.",
        };
        if ask(&app_, text, detail, button) {
            match offer {
                Offer::Update => start_update(&app_, false),
                Offer::Restart => restart(&app_),
            }
        }
    });
}

/// Quple › Check for Updates…: asks the portal to update; its Progress
/// says what happened ("nothing to do" included).
pub fn check_for_updates<R: Runtime>(app: &AppHandle<R>) {
    start_update(app, true);
}

fn start_update<R: Runtime>(app: &AppHandle<R>, manual: bool) {
    let monitor = with_state(|s| {
        s.manual = manual;
        s.monitor.clone()
    });
    let Some((conn, path)) = monitor else {
        tell(
            app,
            "Can't check for updates",
            &format!("Flatpak's update service isn't available. You can update Quple with:\n\n{UPDATE_COMMAND}"),
        );
        return;
    };
    let app = app.clone();
    std::thread::spawn(move || {
        let result = Proxy::new(&conn, PORTAL, path, MONITOR_IFACE)
            .and_then(|monitor| monitor.call::<_, _, ()>("Update", &("", Dict::new())));
        if let Err(err) = result {
            // "Already installing": its Progress will say how it went.
            if !err.to_string().contains("Already installing") {
                failed(&app, &err.to_string());
            }
        }
    });
}

fn progress<R: Runtime>(app: &AppHandle<R>, info: &Dict) {
    let status = info
        .get("status")
        .and_then(|v| u32::try_from(v.try_clone().ok()?).ok())
        .unwrap_or_default();
    let manual = with_state(|s| s.manual);
    match status {
        PROGRESS_EMPTY if manual => {
            // Nothing to install, but maybe a newer build than this one is
            // installed already: the monitor's offer covers that.
            if with_state(|s| s.pending.is_none() && s.offered.is_none()) {
                tell(
                    app,
                    "You're up to date",
                    "This is the newest version of Quple.",
                );
            } else {
                with_state(|s| {
                    s.pending.get_or_insert(Offer::Restart);
                });
                offer_pending(app, true);
            }
        }
        PROGRESS_DONE => {
            let app_ = app.clone();
            let _ = app.run_on_main_thread(move || {
                if ask(
                    &app_,
                    "Quple has been updated",
                    "Restart Quple to start using the new version.",
                    "Restart Now",
                ) {
                    restart(&app_);
                }
            });
        }
        PROGRESS_ERROR => failed(app, &string(info, "error-message")),
        _ => {}
    }
}

fn failed<R: Runtime>(app: &AppHandle<R>, message: &str) {
    tell(
        app,
        "Quple couldn't update itself",
        &format!("{message}\n\nYou can update it from a terminal with:\n\n{UPDATE_COMMAND}"),
    );
}

/// Starts the newest installed build through the portal, then quits.
fn restart<R: Runtime>(app: &AppHandle<R>) {
    let spawned = Connection::session().and_then(|conn| {
        let portal = Proxy::new(&conn, PORTAL, PORTAL_PATH, PORTAL)?;
        let cwd = b"/\0".to_vec();
        let argv = vec![b"quple\0".to_vec()];
        let fds: HashMap<u32, OwnedFd> = HashMap::new();
        let envs: HashMap<String, String> = HashMap::new();
        let options: HashMap<String, Value> = HashMap::new();
        portal.call::<_, _, u32>(
            "Spawn",
            &(cwd, argv, fds, envs, SPAWN_LATEST_VERSION, options),
        )
    });
    match spawned {
        Ok(_) => app.exit(0),
        Err(err) => tell(
            app,
            "Couldn't restart Quple",
            &format!("{err}\n\nQuit and open it again to use the new version."),
        ),
    }
}

fn dialog<R: Runtime>(app: &AppHandle<R>, text: &str, detail: &str) -> gtk::MessageDialog {
    let parent = app
        .get_webview_window("main")
        .and_then(|w| w.gtk_window().ok());
    let dialog = gtk::MessageDialog::new(
        parent.as_ref(),
        gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
        gtk::MessageType::Info,
        gtk::ButtonsType::None,
        text,
    );
    dialog.set_secondary_text(Some(detail));
    dialog
}

/// A question with Later and `button`; true for `button`. Main thread only.
fn ask<R: Runtime>(app: &AppHandle<R>, text: &str, detail: &str, button: &str) -> bool {
    let dialog = dialog(app, text, detail);
    dialog.add_button("Later", gtk::ResponseType::Cancel);
    dialog.add_button(button, gtk::ResponseType::Accept);
    dialog.set_default_response(gtk::ResponseType::Accept);
    let answer = dialog.run();
    dialog.close();
    answer == gtk::ResponseType::Accept
}

/// A message with OK, from any thread.
fn tell<R: Runtime>(app: &AppHandle<R>, text: &str, detail: &str) {
    let (app_, text, detail) = (app.clone(), text.to_string(), detail.to_string());
    let _ = app.run_on_main_thread(move || {
        let dialog = dialog(&app_, &text, &detail);
        dialog.add_button("OK", gtk::ResponseType::Ok);
        dialog.run();
        dialog.close();
    });
}
