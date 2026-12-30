// Writes $OUT_DIR/licenses.json for the app's licenses page (src/licenses.js):
// every crate compiled into it, by `cargo metadata`, with the license files
// from its sources, plus what isn't a crate. Part of build.rs, so the page
// always matches Cargo.lock.
//
// {"texts": ["…"], "packages": [{"name", "version", "license", "url", "texts": [0]}]}

use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::{env, fs, process::Command};

#[derive(Default)]
struct Licenses {
    texts: Vec<String>,
    index: HashMap<String, usize>,
    packages: BTreeMap<(String, String), Value>,
}

impl Licenses {
    fn text(&mut self, text: String) -> usize {
        let text = text.replace("\r\n", "\n").trim().to_string();
        *self.index.entry(text.clone()).or_insert_with(|| {
            self.texts.push(text);
            self.texts.len() - 1
        })
    }

    fn add(&mut self, name: &str, version: &str, license: &str, url: &str, files: Vec<String>) {
        let texts: Vec<usize> = files.into_iter().map(|t| self.text(t)).collect();
        self.packages.insert(
            (name.to_lowercase(), version.to_string()),
            json!({ "name": name, "version": version, "license": license, "url": url, "texts": texts }),
        );
    }
}

/// The license files at the top of a crate's sources.
fn license_files(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else { return vec![] };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    paths.sort();
    paths
        .iter()
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            ["license", "licence", "copying", "notice", "unlicense"].iter().any(|s| name.starts_with(s))
        })
        .filter_map(|p| fs::read(p).ok())
        .map(|raw| String::from_utf8_lossy(&raw).into_owned())
        .collect()
}

fn metadata() -> Value {
    let run = |offline: bool| {
        let mut cmd = Command::new(env::var("CARGO").expect("CARGO"));
        cmd.args(["metadata", "--format-version", "1", "--locked", "--filter-platform"]);
        cmd.arg(env::var("TARGET").expect("TARGET"));
        if env::var_os("CARGO_FEATURE_WEBKIT_WEBRTC").is_some() {
            cmd.args(["--features", "webkit-webrtc"]);
        }
        if offline {
            cmd.arg("--offline");
        }
        cmd.output().expect("cargo metadata")
    };
    let mut out = run(true);
    if !out.status.success() {
        out = run(false);
    }
    assert!(out.status.success(), "cargo metadata: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("cargo metadata's JSON")
}

pub fn write() {
    println!("cargo:rerun-if-changed=Cargo.lock");
    println!("cargo:rerun-if-changed=build_licenses.rs");
    println!("cargo:rerun-if-changed=../licenses");
    let meta = metadata();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();

    // What's reachable through normal dependencies: build and dev ones
    // aren't in the app.
    let nodes: HashMap<String, Value> =
        list(&meta["resolve"]["nodes"]).into_iter().map(|n| (text(&n["id"]), n)).collect();
    let root = text(&meta["resolve"]["root"]);
    let mut seen = HashSet::from([root.clone()]);
    let mut todo = vec![root.clone()];
    while let Some(id) = todo.pop() {
        for dep in list(&nodes[&id]["deps"]) {
            let id = text(&dep["pkg"]);
            if list(&dep["dep_kinds"]).iter().any(|k| k["kind"].is_null()) && seen.insert(id.clone()) {
                todo.push(id);
            }
        }
    }

    let mut all = Licenses::default();
    for p in list(&meta["packages"]) {
        let id = text(&p["id"]);
        if id == root || !seen.contains(&id) {
            continue;
        }
        let manifest = text(&p["manifest_path"]);
        let files = license_files(Path::new(&manifest).parent().expect("a crate's directory"));
        let name = text(&p["name"]);
        let url = p["repository"].as_str().map(str::to_string);
        let url = url.unwrap_or_else(|| format!("https://crates.io/crates/{name}"));
        all.add(&name, &text(&p["version"]), &text(&p["license"]), &url, files);
    }

    let read = |path: &str| vec![fs::read_to_string(path).unwrap_or_else(|e| panic!("{path}: {e}"))];
    all.add("Preact", "", "MIT", "https://preactjs.com", read("../src/vendor/LICENSE-preact"));
    all.add("htm", "", "Apache-2.0", "https://github.com/developit/htm", read("../src/vendor/LICENSE-htm"));
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("macos") => all.add("Sparkle", "", "MIT", "https://sparkle-project.org", read("../licenses/Sparkle.txt")),
        // The Flatpak carries its own build of it (flatpak/).
        Ok("linux") => {
            let text = read("../licenses/WebKitGTK.txt");
            all.add("WebKitGTK", "", "LGPL-2.1-or-later AND BSD-2-Clause", "https://webkitgtk.org/releases/", text)
        }
        _ => {}
    }

    let packages: Vec<Value> = all.packages.into_values().collect();
    let out = Path::new(&env::var("OUT_DIR").expect("OUT_DIR")).join("licenses.json");
    fs::write(out, json!({ "texts": all.texts, "packages": packages }).to_string()).expect("licenses.json");
}
