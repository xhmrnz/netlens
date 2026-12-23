use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn git(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(o.stdout).ok()?.trim().to_string())
}

/// When this version last changed: the commit time, or now if there are uncommitted changes or no git.
fn updated() -> String {
    git(&["status", "--porcelain", "--untracked-files=no"])
        .filter(|s| s.is_empty())
        .and_then(|_| git(&["log", "-1", "--format=%ct"]))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs().to_string())
}

/// Version of a dependency, as locked in Cargo.lock.
fn locked(name: &str) -> String {
    let lock = std::fs::read_to_string("Cargo.lock").unwrap_or_default().replace('\r', "");
    let after = lock.split_once(&format!("name = \"{name}\"\nversion = \"")).map_or("", |x| x.1);
    after.split('"').next().unwrap_or_default().to_string()
}

fn rustc() -> String {
    let o = Command::new(std::env::var("RUSTC").unwrap_or("rustc".into())).arg("--version").output();
    let s = o.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    s.split(' ').nth(1).unwrap_or_default().to_string()
}

fn main() {
    for p in ["src", "assets", "Cargo.toml", "Cargo.lock", ".git/HEAD", ".git/logs/HEAD"] {
        if Path::new(p).exists() {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    println!("cargo:rustc-env=PINGCARDIA_UPDATED={}", updated());
    println!("cargo:rustc-env=PINGCARDIA_RUSTC={}", rustc());
    println!("cargo:rustc-env=PINGCARDIA_EGUI={}", locked("egui"));
    let mut r = winresource::WindowsResource::new();
    r.set_icon_with_id("assets/icon.ico", "1");
    r.set("ProductName", "Pingcardia");
    r.set("FileDescription", "Pingcardia - network monitor");
    r.set("CompanyName", "xhmrnz");
    r.set("LegalCopyright", "Copyright 2026 xhmrnz, MIT license");
    r.compile().expect("resource Windows");
}
