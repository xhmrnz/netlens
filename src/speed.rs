//! Tes kecepatan internet: unduh, unggah, dan latensi saat jaringan sibuk.
//!
//! Beberapa koneksi berjalan bersamaan ke server uji Cloudflare. Kecepatan dihitung dari data yang benar-benar
//! sampai: unggahan baru dihitung setelah server mengakuinya, karena proxy atau antivirus bisa menampungnya dulu.
//! Awal tiap tahap dibuang karena TCP masih menaikkan lajunya.

use crate::http::Conn;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::NetworkManagement::IpHelper::{ICMP_ECHO_REPLY, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho};

pub const SERVER: &str = "Cloudflare";
const HOST: &str = "speed.cloudflare.com";
/// Batas data tiap tahap, supaya koneksi cepat tidak menghabiskan kuota.
const CAP_DOWN: u64 = 200_000_000;
const CAP_UP: u64 = 100_000_000;
pub const CAP_MB: u64 = (CAP_DOWN + CAP_UP) / 1_000_000;
const SECS: f64 = 8.0;
const STEP: f64 = 0.2;
/// Banyaknya titik grafik satu tahap penuh.
pub const POINTS: usize = (SECS / STEP) as usize;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    /// Waktu tes (ms).
    pub t: i64,
    /// Mbps.
    pub down: f32,
    pub up: f32,
    /// Latensi (ms) saat sepi, saat mengunduh, dan saat mengunggah. `None` = ping tidak dibalas.
    pub idle: Option<f32>,
    pub busy_down: Option<f32>,
    pub busy_up: Option<f32>,
    pub bytes: u64,
    pub down_curve: Vec<f32>,
    pub up_curve: Vec<f32>,
}

impl Outcome {
    /// Hasil contoh untuk mode demo.
    pub fn sample(t: i64) -> Outcome {
        let wave = |v: f32, n: f32| (0..POINTS).map(|i| {
            let x = i as f32;
            v * (1.0 - (-x / 4.0).exp()) * (1.0 + 0.05 * (x * n).sin() + 0.03 * (x * n * 2.7).cos())
        }).collect();
        Outcome {
            t, down: 94.2, up: 38.6, idle: Some(11.8), busy_down: Some(31.4), busy_up: Some(54.0), bytes: 132_400_000,
            down_curve: wave(94.2, 0.9), up_curve: wave(38.6, 0.6),
        }
    }

    /// Kenaikan latensi terburuk saat jaringan sibuk.
    pub fn bloat(&self) -> Option<f32> {
        let busy = self.busy_down.into_iter().chain(self.busy_up).reduce(f32::max)?;
        Some((busy - self.idle?).max(0.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Latency,
    Download,
    Upload,
    Done,
    Failed,
}

#[derive(Clone)]
pub struct State {
    pub phase: Phase,
    pub out: Outcome,
}

/// Tes yang sedang berjalan. Dibatalkan begitu nilai ini dibuang.
pub struct Test {
    pub state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Test {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

impl Test {
    pub fn start(changed: impl Fn() + Send + 'static) -> Test {
        let state = Arc::new(Mutex::new(State { phase: Phase::Latency, out: Outcome::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, q) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            let ok = run(&s, &q, &changed);
            s.lock().phase = if ok.is_some() { Phase::Done } else { Phase::Failed };
            changed();
        });
        Test { state, stop }
    }

    #[cfg(test)]
    pub fn fake(phase: Phase, out: Outcome) -> (Test, Arc<AtomicBool>) {
        let stop = Arc::new(AtomicBool::new(false));
        (Test { state: Arc::new(Mutex::new(State { phase, out })), stop: stop.clone() }, stop)
    }
}

/// `bytes` yang berpindah antara detik `a` dan `b`.
struct Seg {
    a: f64,
    b: f64,
    bytes: u64,
}

/// Laju rata-rata (Mbps) antara detik `a` dan `b`; tiap potongan dianggap mengalir merata.
fn mean(segs: &[Seg], a: f64, b: f64) -> f32 {
    let bits: f64 = segs.iter().map(|s| {
        let len = (s.b - s.a).max(1e-6);
        ((s.b.min(b) - s.a.max(a)).max(0.0) / len).min(1.0) * s.bytes as f64 * 8.0
    }).sum();
    (bits / (b - a).max(1e-6) / 1e6) as f32
}

fn median(v: &mut [f32]) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Satu ping (ms), menunggu balasan paling lama satu detik.
fn ping(ip: Ipv4Addr) -> Option<f32> {
    // SAFETY: buffer balasan cukup untuk satu balasan plus data dan pesan galat; handle ditutup sebelum kembali.
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let data = [0u8; 32];
        let mut buf = [0u64; 32];
        let t = Instant::now();
        let n = IcmpSendEcho(h, u32::from_ne_bytes(ip.octets()), data.as_ptr().cast(), 32, std::ptr::null(), buf.as_mut_ptr().cast(), size_of_val(&buf) as u32, 1000);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        IcmpCloseHandle(h);
        (n > 0 && (*buf.as_ptr().cast::<ICMP_ECHO_REPLY>()).Status == 0).then_some(ms)
    }
}

fn run(state: &Mutex<State>, cancel: &Arc<AtomicBool>, changed: &impl Fn()) -> Option<()> {
    // Pastikan servernya terjangkau sebelum menampilkan angka apa pun.
    Conn::open(HOST)?.get("/__down?bytes=0", |_| true)?;
    let ip = (HOST, 443).to_socket_addrs().ok()?.find_map(|a| match a.ip() {
        IpAddr::V4(v) => Some(v),
        IpAddr::V6(_) => None,
    });
    let mut idle: Vec<f32> = Vec::new();
    for _ in 0..10 {
        if cancel.load(Relaxed) {
            return None;
        }
        idle.extend(ip.and_then(ping));
        std::thread::sleep(Duration::from_millis(100));
    }
    state.lock().out.idle = median(&mut idle);
    for up in [false, true] {
        state.lock().phase = if up { Phase::Upload } else { Phase::Download };
        changed();
        stage(state, cancel, changed, up, ip)?;
    }
    state.lock().out.t = crate::stats::now_ms();
    Some(())
}

fn stage(state: &Mutex<State>, cancel: &Arc<AtomicBool>, changed: &impl Fn(), up: bool, ip: Option<Ipv4Addr>) -> Option<()> {
    let segs: Mutex<Vec<Seg>> = Mutex::new(Vec::new());
    let (total, halt) = (AtomicU64::new(0), AtomicBool::new(false));
    let (cap, t0) = (if up { CAP_UP } else { CAP_DOWN }, Instant::now());
    let secs = || t0.elapsed().as_secs_f64();
    let go = || !halt.load(Relaxed) && !cancel.load(Relaxed) && total.load(Relaxed) < cap;
    let add = |a: f64, b: f64, bytes: u64| segs.lock().push(Seg { a, b, bytes });
    let mut busy: Vec<f32> = Vec::new();
    let mut end = SECS;
    std::thread::scope(|s| {
        for i in 0..6 {
            let (go, add, total, secs) = (&go, &add, &total, &secs);
            // Cloudflare menyediakan t0 sampai t3 untuk permintaan bersamaan.
            let host = format!("t{}.{HOST}", i % 4);
            s.spawn(move || {
                let Some(c) = Conn::open(&host) else { return };
                if up { upload(&c, go, cancel, add, total, secs) } else { download(&c, go, add, total, secs) }
            });
        }
        let pinger = s.spawn(|| {
            let mut v = Vec::new();
            while go() {
                // Setengah detik pertama jaringannya belum penuh.
                if let Some(ms) = ip.and_then(ping).filter(|_| secs() > 0.5) {
                    v.push(ms);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            v
        });
        while go() && secs() < SECS {
            std::thread::sleep(Duration::from_secs_f64(STEP));
            let c = curve(&segs.lock(), secs() - 0.6);
            let out = &mut state.lock().out;
            *(if up { &mut out.up_curve } else { &mut out.down_curve }) = c;
            changed();
        }
        end = secs().min(SECS);
        halt.store(true, Relaxed);
        busy = pinger.join().unwrap_or_default();
    });
    let segs = segs.into_inner();
    if cancel.load(Relaxed) || segs.is_empty() {
        return None;
    }
    let speed = mean(&segs, (end * 0.3).min(2.0), end);
    let out = &mut state.lock().out;
    out.bytes += segs.iter().map(|s| s.bytes).sum::<u64>();
    let c = curve(&segs, end - 0.3);
    if up {
        (out.up, out.up_curve, out.busy_up) = (speed, c, median(&mut busy));
    } else {
        (out.down, out.down_curve, out.busy_down) = (speed, c, median(&mut busy));
    }
    Some(())
}

/// Titik grafik tiap `STEP` detik, masing-masing rata-rata 0,6 detik di sekitarnya.
fn curve(segs: &[Seg], until: f64) -> Vec<f32> {
    (0..POINTS).map(|i| i as f64 * STEP).take_while(|t| *t <= until).map(|t| mean(segs, (t - 0.3).max(0.0), t + 0.3)).collect()
}

fn download(c: &Conn, go: &impl Fn() -> bool, add: &impl Fn(f64, f64, u64), total: &AtomicU64, secs: &impl Fn() -> f64) {
    let mut fails = 0;
    while go() && fails < 3 {
        let (mut a, mut n) = (secs(), 0u64);
        let r = c.get("/__down?bytes=25000000", |b| {
            n += b.len() as u64;
            total.fetch_add(b.len() as u64, Relaxed);
            let now = secs();
            if now - a > 0.1 {
                add(a, now, n);
                (a, n) = (now, 0);
            }
            go()
        });
        if n > 0 {
            add(a, secs(), n);
        }
        fails = if r.is_some() { 0 } else { fails + 1 };
    }
}

fn upload(c: &Conn, go: &impl Fn() -> bool, cancel: &AtomicBool, add: &impl Fn(f64, f64, u64), total: &AtomicU64, secs: &impl Fn() -> f64) {
    // Isi acak semu supaya tidak bisa dimampatkan di jalan.
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    let data: Vec<u8> = (0..64 * 1024).map(|_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x as u8
    }).collect();
    let (mut size, mut fails) = (128 * 1024usize, 0);
    while go() && fails < 3 {
        // Jatah kuota dipesan sebelum dikirim, supaya batasnya tidak terlampaui.
        if total.fetch_add(size as u64, Relaxed) + size as u64 > CAP_UP {
            break;
        }
        let a = secs();
        // Permintaan yang sudah berjalan diselesaikan (paling lama 3 detik lagi) supaya datanya ikut terhitung.
        if c.post("/__up", &data, size, || go() || (!cancel.load(Relaxed) && secs() - a < 3.0)).is_some() {
            let b = secs();
            add(a, b, size as u64);
            // Ukuran berikutnya kira-kira setengah detik.
            size = ((size as f64 * (0.5 / (b - a).max(0.01)).clamp(0.25, 4.0)) as usize).clamp(64 * 1024, 8_000_000);
            fails = 0;
        } else {
            fails += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_counts_only_the_part_inside_the_window() {
        // 1 MB per detik selama 4 detik = 8 Mbps, dipotong di mana pun.
        let segs: Vec<Seg> = (0..4).map(|i| Seg { a: i as f64, b: i as f64 + 1.0, bytes: 1_000_000 }).collect();
        for (a, b) in [(0.0, 4.0), (0.5, 1.25), (3.0, 3.5)] {
            assert!((mean(&segs, a, b) - 8.0).abs() < 0.01, "{a}..{b}");
        }
        assert!((mean(&segs, 3.0, 5.0) - 4.0).abs() < 0.01, "setengah jendela kosong");
        // Dua koneksi bersamaan dijumlahkan.
        let two = [Seg { a: 0.0, b: 2.0, bytes: 1_000_000 }, Seg { a: 0.0, b: 2.0, bytes: 1_000_000 }];
        assert!((mean(&two, 0.0, 2.0) - 8.0).abs() < 0.01);
        assert_eq!(curve(&segs, 100.0).len(), POINTS);
        assert_eq!(curve(&segs, 1.0).len(), 6);
    }

    #[test]
    fn worst_latency_rise_is_reported() {
        let mut o = Outcome { idle: Some(10.0), busy_down: Some(45.0), busy_up: Some(30.0), ..Default::default() };
        assert_eq!(o.bloat(), Some(35.0));
        o.idle = None;
        assert_eq!(o.bloat(), None);
        assert!(ping(Ipv4Addr::LOCALHOST).is_some());
    }

    /// Butuh internet dan memakai sampai 300 MB: `cargo test real_speed_test -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_speed_test() {
        let t = Test::start(|| {});
        let t0 = Instant::now();
        while !matches!(t.state.lock().phase, Phase::Done | Phase::Failed) {
            assert!(t0.elapsed().as_secs() < 40);
            std::thread::sleep(Duration::from_millis(100));
        }
        let s = t.state.lock().clone();
        println!("{:.1}s {:?}", t0.elapsed().as_secs_f32(), s.out);
        assert!(s.phase == Phase::Done && s.out.down > 0.0 && s.out.up > 0.0);
        assert!(s.out.bytes < CAP_MB * 1_050_000);
    }
}
