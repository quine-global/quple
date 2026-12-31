//! Up to 0.1.5 the Mac app's identifier was com.quple.desktop. macOS names
//! an app's data folders after it, so under the new one the app would start
//! signed out and with default settings. This moves the folders over.

use std::fs;
use std::path::{Path, PathBuf};

const OLD: &str = "com.quple.desktop";
const NEW: &str = "com.quineglobal.Quple";

/// Under ~/Library: the sign-in and config.json (lib.rs, quine.rs), and the
/// windows' localStorage (app.js: microphone and camera choices, device id).
const FOLDERS: [&str; 2] = ["Application Support", "WebKit"];

/// Must run before Tauri starts, as both folders are created on first use.
pub fn move_data() {
    if let Some(home) = std::env::var_os("HOME") {
        move_data_in(&PathBuf::from(home).join("Library"));
    }
}

fn move_data_in(library: &Path) {
    for folder in FOLDERS {
        let (old, new) = (library.join(folder).join(OLD), library.join(folder).join(NEW));
        // Never over data the app already has under its new identifier.
        if !old.is_dir() || new.exists() {
            continue;
        }
        if let Err(err) = fs::rename(&old, &new) {
            eprintln!("quple: couldn't move {}: {err}", old.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("quple-old-id-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for folder in FOLDERS {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        dir
    }

    fn write(library: &Path, folder: &str, id: &str, text: &str) {
        let dir = library.join(folder).join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("data"), text).unwrap();
    }

    fn read(library: &Path, folder: &str, id: &str) -> Option<String> {
        fs::read_to_string(library.join(folder).join(id).join("data")).ok()
    }

    #[test]
    fn moves_both_folders_once() {
        let lib = library("moves");
        for folder in FOLDERS {
            write(&lib, folder, OLD, folder);
        }
        move_data_in(&lib);
        move_data_in(&lib);
        for folder in FOLDERS {
            assert_eq!(read(&lib, folder, NEW).as_deref(), Some(folder));
            assert!(!lib.join(folder).join(OLD).exists());
        }
        fs::remove_dir_all(lib).unwrap();
    }

    #[test]
    fn keeps_what_the_new_identifier_already_has() {
        let lib = library("keeps");
        write(&lib, FOLDERS[0], OLD, "old");
        write(&lib, FOLDERS[0], NEW, "new");
        move_data_in(&lib);
        assert_eq!(read(&lib, FOLDERS[0], NEW).as_deref(), Some("new"));
        assert_eq!(read(&lib, FOLDERS[0], OLD).as_deref(), Some("old"));
        fs::remove_dir_all(lib).unwrap();
    }

    #[test]
    fn a_first_install_has_nothing_to_move() {
        let lib = library("first");
        move_data_in(&lib);
        assert!(!lib.join(FOLDERS[0]).join(NEW).exists());
        fs::remove_dir_all(lib).unwrap();
    }

    #[test]
    fn matches_the_app_s_identifier() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert_eq!(config["identifier"], NEW);
    }
}
