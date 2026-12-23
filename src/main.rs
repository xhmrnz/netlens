#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod demo;
mod diagnose;
mod engine;
mod http;
mod install;
mod lang;
mod link;
mod model;
mod names;
mod notify;
mod probe;
mod report;
mod speed;
mod stats;
mod store;
mod ui;
mod view;

use eframe::egui;
use engine::Waker;
use model::{Mode, Shared, Target};
use parking_lot::RwLock;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;
use store::Msg;

/// Semua bagian yang berjalan di belakang layar.
pub struct Core {
    pub shared: Arc<Shared>,
    pub waker: Waker,
    pub store: Sender<Msg>,
    pub db: PathBuf,
    /// Data contoh, bukan pengukuran.
    pub demo: bool,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Core {
    pub fn start(dir: PathBuf, alert: Box<dyn Fn(engine::Alert) + Send>) -> Result<Core, String> {
        Self::launch(dir, alert, false)
    }

    pub fn start_demo() -> Result<Core, String> {
        // Tiap sesi demo punya folder sendiri, juga bila ada beberapa dalam satu proses (tes).
        static DEMOS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        Self::launch(std::env::temp_dir().join(format!("Pingcardia-demo-{}-{}", std::process::id(), DEMOS.fetch_add(1, std::sync::atomic::Ordering::Relaxed))), Box::new(|_| {}), true)
    }

    fn launch(dir: PathBuf, alert: Box<dyn Fn(engine::Alert) + Send>, demo: bool) -> Result<Core, String> {
        std::fs::create_dir_all(&dir).map_err(|e| tf!("Cannot create the data folder {}: {e}", "Folder data {} tidak bisa dibuat: {e}", dir.display()))?;
        let db = dir.join("pingcardia.db");
        let conn = store::open(&db).map_err(|e| tf!("Cannot open the database {}: {e}", "Database {} tidak bisa dibuka: {e}", db.display()))?;
        let settings = store::load_settings(&conn);
        if let Some(l) = settings.lang {
            lang::set(l);
        }
        let targets = store::load_targets(&conn).map_err(|e| tf!("Cannot read the history: {e}", "Riwayat tidak bisa dibaca: {e}"))?;

        let waker = Waker::new();
        let (res_tx, res_rx) = channel();
        let names = names::Names::start(move |r| {
            let _ = res_tx.send(r);
            waker.wake();
        });
        let shared = Arc::new(Shared {
            targets: RwLock::new(targets.into_iter().map(|t| Arc::new(RwLock::new(t))).collect()),
            names,
            link: RwLock::default(),
            settings: RwLock::new(settings),
            store_error: RwLock::new(None),
            quit: AtomicBool::new(false),
            probes_sent: AtomicU64::new(0),
        });
        let (store_tx, store_rx) = store::pipe();
        let st = store::spawn(conn, shared.clone(), store_tx, store_rx);
        if demo {
            let feed = demo::start(shared.clone()).map_err(|e| e.to_string())?;
            return Ok(Core { shared, waker, store: st.tx, db, demo, threads: vec![feed, st.join] });
        }
        let probe = engine::spawn(shared.clone(), waker, res_rx, st.tx.clone(), alert).map_err(|e| e.to_string())?;
        let sh = shared.clone();
        let (first_tx, first) = channel();
        std::thread::Builder::new()
            .name("link".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                let mut s = link::Sampler::new();
                while !sh.quitting() {
                    s.sample(&sh.link);
                    let _ = first_tx.send(());
                    std::thread::sleep(Duration::from_secs(1));
                }
            })
            .map_err(|e| e.to_string())?;
        // Tunggu pembacaan pertama, supaya tombol router tidak muncul belakangan dan menggeser tombol lain.
        let _ = first.recv_timeout(Duration::from_millis(500));
        drop(first);
        Ok(Core { shared, waker, store: st.tx, db, demo, threads: vec![probe, st.join] })
    }

    pub fn add(&self, name: &str, host: &str, mode: Mode, interval_ms: u32) -> i64 {
        let mut l = self.shared.targets.write();
        let id = l.iter().map(|t| t.read().id).max().unwrap_or(0).max(stats::now_ms() / 1000) + 1;
        let t = Target::new(id, name.into(), host.into(), mode, interval_ms, false);
        let _ = self.store.send(Msg::target(&t));
        l.push(Arc::new(RwLock::new(t)));
        drop(l);
        self.waker.wake();
        id
    }

    pub fn remove(&self, id: i64) {
        self.shared.targets.write().retain(|t| t.read().id != id);
        let _ = self.store.send(Msg::Remove(id));
        self.waker.wake();
    }

    /// Simpan sisa data lalu hentikan semua thread.
    pub fn stop(mut self) {
        self.shared.quit.store(true, Ordering::Relaxed);
        self.waker.wake();
        let store = self.threads.pop();
        if let Some(p) = self.threads.pop() {
            let _ = p.join();
        }
        let _ = self.store.send(Msg::Quit);
        if let Some(s) = store {
            let _ = s.join();
        }
        if self.demo && let Some(d) = self.db.parent() {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

fn data_dir(args: &[String]) -> PathBuf {
    if let Some(i) = args.iter().position(|a| a == "--data")
        && let Some(p) = args.get(i + 1)
    {
        return p.into();
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Pingcardia")
}

/// `pingcardia --check host[:port] [detik] [--report file.html]`: ukur sebentar tanpa jendela.
fn check(core: Core, host: &str, secs: u64, report: Option<String>) {
    let (h, mode) = parse_target(host);
    let known = core.shared.targets.read().iter().find(|t| t.read().host == h).map(|t| t.read().id);
    let id = known.unwrap_or_else(|| core.add(&h, &h, mode, 1000));
    std::thread::sleep(Duration::from_secs(secs));
    let t = core.shared.find(id).expect("target");
    let now = stats::now_ms();
    let (t, link) = (t.read(), core.shared.link.read().clone());
    let s = view::snapshot(&core.shared, &t, &link, now - secs as i64 * 1000 - 5000, now, true, (0, 0));
    let line = |k: String, ip: String, i: &names::HostInfo, s: &stats::Stats| {
        println!("{k:>4}  {ip:<18} {:<34} loss {:>5.1}%  min {:>7.2}  med {:>7.2}  p95 {:>7.2}  jit {:>6.2}  n {:<4} {}",
            i.name.clone().unwrap_or_default(), s.loss(), s.min, s.p50, s.p95, s.jitter, s.n,
            i.org.clone().unwrap_or_default());
    };
    for (k, h) in s.hops.iter().enumerate() {
        line((k + 1).to_string(), h.addr.map(|a| a.to_string()).unwrap_or("-".into()), &h.info, &h.stats);
    }
    line("DEST".into(), t.addr.map(|a| a.to_string()).unwrap_or("-".into()), &s.input.dest_info, &s.dest);
    println!("[{:?}] {} | {}", s.verdict.level, s.verdict.headline, s.verdict.detail);
    for (k, n) in s.verdict.notes.iter().enumerate() {
        if *n != diagnose::Note::None {
            println!("  hop {}: {n:?}", k + 1);
        }
    }
    println!("adapter {} {:?} {} Mbps gw {:?} rssi {:?} probe {}", link.name, link.kind, link.speed_bps / 1_000_000,
        link.gateway, link.rssi, core.shared.probes_sent.load(Ordering::Relaxed));
    if let Some(f) = report {
        let from = now - core.shared.settings.read().range_ms;
        let s = view::snapshot(&core.shared, &t, &link, from, now, true, (0, 0));
        match std::fs::write(&f, report::html_text(&t, &s, from, now)) {
            Ok(()) => println!("report: {f}"),
            Err(e) => println!("report failed: {e}"),
        }
    }
    drop(t);
    core.stop();
}

/// "server:443" berarti TCP; selain itu ping biasa. Alamat IPv6 tidak dianggap punya port.
pub fn parse_target(s: &str) -> (String, Mode) {
    let s = s.trim();
    let s = s.split_once("://").map_or(s, |x| x.1);
    let s = if s.parse::<std::net::IpAddr>().is_ok() { s } else { s.split('/').next().unwrap_or(s) };
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') && !h.is_empty() => match p.parse() {
            Ok(p) if p > 0 => (h.into(), Mode::Tcp(p)),
            _ => (s.into(), Mode::Icmp),
        },
        _ => (s.into(), Mode::Icmp),
    }
}

fn error_box(msg: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let (m, t) = (notify::wide(msg), notify::wide(notify::TITLE));
    // SAFETY: kotak pesan biasa.
    unsafe { MessageBoxW(std::ptr::null_mut(), m.as_ptr(), t.as_ptr(), MB_ICONERROR) };
}

/// Dua Pingcardia pada folder data yang sama akan saling menimpa; cukup satu.
fn already_running() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    // SAFETY: mutex bernama sengaja dibiarkan terbuka sampai proses selesai.
    unsafe {
        CreateMutexW(std::ptr::null(), 0, notify::wide(install::MUTEX).as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    }
}

fn icon() -> egui::IconData {
    let mut r = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icon.png"))).read_info().expect("ikon");
    let mut rgba = vec![0; r.output_buffer_size().expect("ikon")];
    let i = r.next_frame(&mut rgba).expect("ikon");
    egui::IconData { rgba, width: i.width, height: i.height }
}

/// Ambil alih riwayat dari nama lama. Selama program lama masih terbuka, datanya tidak boleh disentuh.
fn take_over_history() -> Result<(), String> {
    let new = data_dir(&[]);
    if !new.join("pingcardia.db").exists() && install::running(install::OLD_NAME) {
        return Err(t!("Pingcardia is the new name of NetLens. Close NetLens first, then open Pingcardia again.",
            "Pingcardia adalah nama baru NetLens. Tutup NetLens dulu, lalu buka lagi Pingcardia.").into());
    }
    install::adopt_history(&new.with_file_name(install::OLD_NAME), &new)
}

/// `Pingcardia.exe --uninstall [--quiet]`, dijalankan oleh Windows dari daftar aplikasi.
fn uninstall(quiet: bool, lang: Option<String>, shot: Option<ui::Shot>) {
    let Some(place) = install::Place::user() else { return };
    let data = data_dir(&[]);
    // Tanpa SQLITE_OPEN_CREATE: riwayat tidak boleh dibuat bila belum ada.
    let s = rusqlite::Connection::open_with_flags(data.join("pingcardia.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map(|c| store::load_settings(&c)).unwrap_or_default();
    lang::set(lang.and_then(|l| lang::Lang::parse(&l)).or(s.lang).unwrap_or_default());
    if quiet {
        std::process::exit(place.remove(None).is_err() as i32);
    }
    let title = t!("Remove Pingcardia", "Hapus Pingcardia");
    let mut vp = egui::ViewportBuilder::default().with_title(title).with_icon(icon())
        .with_inner_size(ui::remove::SIZE).with_resizable(false).with_maximize_button(false).with_minimize_button(false);
    if shot.is_some() {
        vp = vp.with_position([-6000.0, -6000.0]).with_active(false).with_taskbar(false);
    }
    let opts = eframe::NativeOptions { centered: shot.is_none(), viewport: vp, multisampling: 0, ..Default::default() };
    let r = eframe::run_native(title, opts, Box::new(move |cc| Ok(Box::new(ui::remove::Remove::new(&cc.egui_ctx, place, data, s.dark, shot)))));
    if let Err(e) = r {
        error_box(&tf!("Cannot open the window: {e}", "Tampilan tidak bisa dibuka: {e}"));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str, n: usize| args.iter().position(|a| a == k).and_then(|i| args.get(i + n)).cloned();
    let own_data = arg("--data", 1).is_some();
    if args.iter().any(|a| a == "--check") {
        if !own_data && let Err(e) = take_over_history() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        let core = Core::start(data_dir(&args), Box::new(|_| {})).expect("mulai");
        check(core, &arg("--check", 1).unwrap_or("1.1.1.1".into()), arg("--check", 2).and_then(|s| s.parse().ok()).unwrap_or(10), arg("--report", 1));
        return;
    }
    let shot = arg("--shot", 1).map(|f| {
        let num = |n| arg("--shot", n).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        ui::Shot::new(f.into(), num(2) as u64, num(3))
    });
    // Folder data khusus dipakai pengujian dan boleh berjalan berdampingan.
    let hidden = args.iter().any(|a| a == "--hidden") || shot.is_some();
    let demo = args.iter().any(|a| a == "--demo");
    let uninstalling = args.iter().any(|a| a == "--uninstall");
    let installing = args.iter().any(|a| a == "--install");
    if !uninstalling && !installing && !demo && !own_data && already_running() {
        notify::focus_main();
        return;
    }
    if installing {
        // Untuk skrip: hasilnya hanya kode keluar.
        let done = install::Place::user().zip(std::env::current_exe().ok()).is_some_and(|(p, me)| p.install(&me).is_ok());
        std::process::exit(!done as i32);
    }
    if uninstalling {
        return uninstall(args.iter().any(|a| a == "--quiet"), arg("--lang", 1), shot);
    }
    if !demo && !own_data && let Err(e) = take_over_history() {
        return error_box(&e);
    }
    let tray = notify::Tray::start();
    let quiet = Arc::new(RwLock::new(None::<Arc<Shared>>));
    let q2 = quiet.clone();
    let alert = Box::new(move |a| {
        if q2.read().as_ref().is_some_and(|s| s.settings.read().notify) {
            tray.alert(a);
        }
    });
    let core = match if demo { Core::start_demo() } else { Core::start(data_dir(&args), alert) } {
        Ok(c) => c,
        Err(e) => return error_box(&e),
    };
    *quiet.write() = Some(core.shared.clone());
    // `--lang en|id`; nilai lain (mis. `ask`) menampilkan pilihan bahasa.
    if let Some(s) = arg("--lang", 1) {
        let l = lang::Lang::parse(&s);
        core.shared.settings.write().lang = l;
        lang::set(l.unwrap_or_default());
    } else if shot.is_some() {
        // Potret otomatis tidak bisa menjawab pertanyaan bahasa.
        core.shared.settings.write().lang.get_or_insert_default();
    }
    tray.relabel();
    if demo && args.iter().any(|a| a == "--light") {
        core.shared.settings.write().dark = false;
    }
    if let Some(h) = arg("--target", 1) {
        for h in h.split(',').filter(|h| !core.shared.targets.read().iter().any(|t| t.read().name == *h)) {
            let (host, mode) = parse_target(h);
            core.add(h, &host, mode, 1000);
        }
    }
    let mut vp = egui::ViewportBuilder::default()
        .with_title(notify::TITLE)
        .with_icon(icon())
        .with_inner_size([1280.0, 860.0])
        .with_min_inner_size([980.0, 620.0]);
    if hidden {
        // Di luar layar dan tanpa mengambil fokus, supaya tidak mengganggu pekerjaan pengguna.
        vp = vp.with_position([-6000.0, -6000.0]).with_active(false).with_taskbar(false);
    }
    let has = |f: &str| args.iter().any(|a| a == f);
    use ui::panels::Tab;
    let panel = if has("--about") { Some(Tab::About) } else { has("--settings").then_some(Tab::Settings) };
    let (diagnosis, speed) = (has("--diagnose"), has("--speed"));
    let opts = eframe::NativeOptions { viewport: vp, centered: false, multisampling: 0, ..Default::default() };
    let r = eframe::run_native(notify::TITLE, opts, Box::new(move |cc| {
        let mut app = ui::App::new(&cc.egui_ctx, core, tray, shot);
        (app.panel, app.diagnosis, app.speed_open) = (panel, diagnosis, speed);
        Ok(Box::new(app))
    }));
    if let Err(e) = r {
        error_box(&tf!("Cannot open the window: {e}", "Tampilan tidak bisa dibuka: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_parsing() {
        let p = |s| parse_target(s);
        assert_eq!(p(" google.com "), ("google.com".into(), Mode::Icmp));
        assert_eq!(p("https://example.com/login"), ("example.com".into(), Mode::Icmp));
        assert_eq!(p("192.168.1.2:443"), ("192.168.1.2".into(), Mode::Tcp(443)));
        assert_eq!(p("2606:4700::1111"), ("2606:4700::1111".into(), Mode::Icmp));
        assert_eq!(p("host:0"), ("host:0".into(), Mode::Icmp));
    }
}
