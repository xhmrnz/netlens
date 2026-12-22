//! Struktur data bersama antara mesin probe dan tampilan.

use crate::lang::Lang;
use crate::names::Names;
use crate::stats::{RawHist, Series};
use crate::tf;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Icmp,
    Tcp(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventKind {
    Outage,
    Latency,
    Route,
}

/// Isi kejadian disimpan sebagai data, bukan kalimat, supaya riwayat lama ikut berganti bahasa.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Detail {
    LinkLost,
    LanSilent,
    RouterSilent,
    AliveUntil { hop: usize, addr: String },
    Latency { from_ms: f32, to_ms: f32 },
    Route { hop: u8, from: String, to: String },
    /// Kalimat dari versi lama.
    Text(String),
}

impl std::fmt::Display for Detail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use crate::diagnose::fmt_ms;
        f.write_str(&match self {
            Detail::LinkLost => tf!("This PC lost its network connection", "Komputer ini kehilangan sambungan jaringan"),
            Detail::LanSilent => tf!("Target on the same network, not answering", "Target satu jaringan, tidak menjawab"),
            Detail::RouterSilent => tf!("Not even the nearest router answers: the problem is in the local network",
                "Router terdekat pun tidak menjawab: masalah di jaringan lokal"),
            Detail::AliveUntil { hop, addr } => tf!("The path works up to hop {hop} ({addr}), then breaks", "Jalur hidup sampai hop {hop} ({addr}), putus setelahnya"),
            Detail::Latency { from_ms, to_ms } => tf!("Latency rose from {} to {}", "Latensi naik dari {} menjadi {}", fmt_ms(*from_ms), fmt_ms(*to_ms)),
            Detail::Route { hop, from, to } => tf!("Hop {hop} moved from {from} to {to}", "Hop {hop} berpindah dari {from} ke {to}"),
            Detail::Text(s) => s.clone(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub t: i64,
    /// `None` selama masih berlangsung.
    pub end: Option<i64>,
    pub kind: EventKind,
    pub detail: Detail,
}

#[derive(Default)]
pub struct Hop {
    pub addr: Option<IpAddr>,
    /// Semua alamat yang pernah menjawab di posisi ini (jalur bercabang/load balancing).
    pub seen: Vec<IpAddr>,
    /// Alamat calon pengganti dan berapa kali berturut-turut muncul.
    pub candidate: Option<(IpAddr, u8)>,
    pub last_reply_ms: i64,
    pub series: Series,
}

pub struct Target {
    pub id: i64,
    pub name: String,
    pub host: String,
    pub mode: Mode,
    pub interval_ms: u32,
    pub paused: bool,
    pub gen_: u32,

    pub addr: Option<IpAddr>,
    pub resolve_error: Option<crate::names::NoAddress>,
    /// Indeks = TTL - 1. Hop target sendiri tidak disimpan di sini.
    pub hops: Vec<Hop>,
    pub path_len: Option<u8>,
    pub dest: Series,
    pub ever_replied: bool,
    /// Mode TCP: koneksi dijawab perantara, bukan oleh target.
    pub intercepted: bool,
    /// Kode galat Windows bila probe bahkan tidak bisa dikirim.
    pub send_error: Option<u32>,
    pub events: VecDeque<Event>,
    pub hist: RawHist,
    /// Naik setiap ada data baru; dipakai tampilan untuk memutuskan perlu hitung ulang atau tidak.
    pub version: u64,
}

impl Target {
    pub fn new(id: i64, name: String, host: String, mode: Mode, interval_ms: u32, paused: bool) -> Self {
        Target {
            id,
            name,
            host,
            mode,
            interval_ms,
            paused,
            gen_: 0,
            addr: None,
            resolve_error: None,
            hops: Vec::new(),
            path_len: None,
            dest: Series::default(),
            ever_replied: false,
            intercepted: false,
            send_error: None,
            events: VecDeque::new(),
            hist: RawHist::default(),
            version: 0,
        }
    }

    /// Buang hasil probe yang sedang berjalan dan telusuri rute dari awal.
    pub fn restart(&mut self) {
        self.gen_ += 1;
        self.path_len = None;
        self.intercepted = false;
        self.ever_replied = false;
        self.version += 1;
    }

    /// Hop perantara yang relevan (tanpa target).
    pub fn mid_hops(&self) -> &[Hop] {
        let last_seen = self.hops.iter().rposition(|h| h.addr.is_some()).map_or(0, |i| i + 1);
        let n = match self.path_len {
            Some(k) => (k as usize - 1).min(self.hops.len()),
            None => last_seen,
        };
        &self.hops[..n]
    }

    pub fn open_event(&mut self, kind: EventKind) -> Option<&mut Event> {
        self.events.iter_mut().rev().take(50).find(|e| e.kind == kind && e.end.is_none())
    }

    pub fn push_event(&mut self, e: Event) {
        self.events.push_back(e);
        while self.events.len() > 2000 {
            self.events.pop_front();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` = belum pernah dipilih, jadi ditanyakan saat dibuka.
    pub lang: Option<Lang>,
    pub dark: bool,
    pub notify: bool,
    /// Cari pemilik jaringan (ASN) lewat DNS publik Team Cymru.
    pub lookup_owner: bool,
    pub keep_days: u32,
    pub range_ms: i64,
    pub selected: i64,
    /// Pertanyaan di layar awal sudah dilewati pengguna.
    pub skip_welcome: bool,
    /// Hasil tes kecepatan terakhir.
    pub speed: Option<crate::speed::Outcome>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { lang: None, dark: true, notify: true, lookup_owner: true, keep_days: 90, range_ms: 15 * 60_000, selected: 0, skip_welcome: false, speed: None }
    }
}

pub type TargetRef = Arc<RwLock<Target>>;

pub struct Shared {
    pub targets: RwLock<Vec<TargetRef>>,
    pub names: Names,
    pub link: RwLock<crate::link::Link>,
    pub settings: RwLock<Settings>,
    /// Pesan kesalahan penyimpanan untuk ditampilkan ke pengguna.
    pub store_error: RwLock<Option<String>>,
    pub quit: AtomicBool,
    pub probes_sent: AtomicU64,
}

impl Shared {
    pub fn find(&self, id: i64) -> Option<TargetRef> {
        self.targets.read().iter().find(|t| t.read().id == id).cloned()
    }
    pub fn quitting(&self) -> bool {
        self.quit.load(Ordering::Relaxed)
    }
}
