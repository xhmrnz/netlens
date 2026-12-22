//! Struktur data bersama antara mesin probe dan tampilan.

use crate::names::Names;
use crate::stats::{RawHist, Series};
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

#[derive(Clone, Debug)]
pub struct Event {
    pub t: i64,
    /// `None` selama masih berlangsung.
    pub end: Option<i64>,
    pub kind: EventKind,
    pub detail: String,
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
    pub resolve_error: Option<String>,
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
    pub dark: bool,
    pub notify: bool,
    /// Cari pemilik jaringan (ASN) lewat DNS publik Team Cymru.
    pub lookup_owner: bool,
    pub keep_days: u32,
    pub range_ms: i64,
    pub selected: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { dark: true, notify: true, lookup_owner: true, keep_days: 90, range_ms: 15 * 60_000, selected: 0 }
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
