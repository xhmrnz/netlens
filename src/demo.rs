//! `pingcardia --demo`: tampilan dengan data contoh. Tidak ada satu paket pun yang dikirim ke jaringan.
//!
//! Alamatnya diambil dari rentang khusus dokumentasi (RFC 5737), nomor AS dari RFC 5398.
//! Alurnya: sekitar 40 menit lalu ISP kehilangan paket selama 20 menit, lalu pulih.

use crate::link::{Link, LinkKind, LinkSample};
use crate::model::{Detail, Event, EventKind, Mode, Settings, Shared, Target};
use crate::names::HostInfo;
use crate::stats::{LOST, MINUTE, now_ms};
use parking_lot::RwLock;
use std::sync::Arc;
use std::time::Duration;

const PAST: i64 = 24 * 60 * MINUTE;
const FAULT: std::ops::Range<i64> = 20 * MINUTE..40 * MINUTE;

/// (alamat, nama, ASN, pemilik, latensi ms, loss bawaan %)
type Row = (&'static str, &'static str, u32, &'static str, f32, f32);

const WEB: &[Row] = &[
    ("192.168.1.1", "router.lan", 0, "", 0.8, 24.0),
    ("203.0.113.1", "gw1.isp.example", 64496, "Example ISP", 4.1, 0.0),
    ("203.0.113.9", "core2.isp.example", 64496, "Example ISP", 5.2, 0.0),
    ("198.51.100.4", "ix3.transit.example", 64497, "Example Transit", 9.6, 38.0),
    ("198.51.100.21", "edge7.transit.example", 64497, "Example Transit", 11.4, 0.0),
    ("192.0.2.10", "www.example.com", 64498, "Example Hosting", 12.3, 0.0),
];
const FILES: &[Row] = &[("192.168.1.10", "fileserver.lan", 0, "", 0.6, 0.0)];
const VOICE: &[Row] = &[
    ("192.168.1.1", "router.lan", 0, "", 0.8, 24.0),
    ("203.0.113.1", "gw1.isp.example", 64496, "Example ISP", 4.1, 0.0),
    ("192.0.2.77", "voice.example.net", 64499, "Example Telecom", 18.7, 0.0),
];

/// Pembangkit angka acak kecil supaya demo selalu tampil sama.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn sample(&mut self, r: &Row, shared_loss: bool) -> u32 {
        if shared_loss || self.next() * 100.0 < r.5 {
            return LOST;
        }
        let spike = if self.next() < 0.004 { 1.0 + self.next() * 2.0 } else { 1.0 };
        (r.4 * spike * (0.93 + 0.1 * self.next() + 0.25 * self.next().powi(6)) * 1000.0) as u32
    }
}

fn push(t: &mut Target, rows: &[Row], rng: &mut Rng, at: i64, now: i64) {
    let faulty = rows.len() > 1 && FAULT.contains(&(now - at)) && rng.next() < 0.11;
    let last = rows.len() - 1;
    for (i, r) in rows.iter().enumerate() {
        let us = rng.sample(r, faulty && i > 0);
        if i == last { t.dest.push(at, us) } else { t.hops[i].series.push(at, us) }
    }
    t.version += 1;
}

fn close(t: &mut Target, at: i64) {
    t.dest.close_minutes(at, 1440);
    t.hops.iter_mut().for_each(|h| drop(h.series.close_minutes(at, 1440)));
}

fn traffic(rng: &mut Rng, t: i64) -> LinkSample {
    let wave = ((t / 1000 % 900) as f32 / 900.0 * std::f32::consts::TAU).sin() + 1.2;
    LinkSample { t, rx_bps: wave * 2.4e6 * (0.6 + rng.next()), tx_bps: wave * 4.0e5 * (0.6 + rng.next()) }
}

/// Isi semua data contoh, lalu tambahkan satu sampel per detik sampai aplikasi ditutup.
pub fn start(shared: Arc<Shared>) -> std::io::Result<std::thread::JoinHandle<()>> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let now = now_ms();
    *shared.settings.write() = Settings { notify: false, lookup_owner: false, range_ms: 60 * MINUTE, selected: 1, speed: Some(crate::speed::Outcome::sample(crate::stats::now_ms() - 12 * MINUTE)), ..Default::default() };
    let all = [("example.com", WEB), ("fileserver.lan", FILES), ("voice.example.net", VOICE)];
    let mut list = Vec::new();
    for (k, (name, rows)) in all.iter().enumerate() {
        let mut t = Target::new(k as i64 + 1, name.to_string(), name.to_string(), Mode::Icmp, 1000, false);
        for r in rows.iter() {
            let ip = r.0.parse().expect("alamat contoh");
            let known = |s: &str| (!s.is_empty()).then(|| s.to_string());
            shared.names.set(ip, HostInfo { name: known(r.1), asn: (r.2 > 0).then_some(r.2), org: known(r.3) });
            t.addr = Some(ip);
            t.hops.push(crate::model::Hop { addr: Some(ip), seen: vec![ip], last_reply_ms: now, ..Default::default() });
        }
        t.hops.pop();
        (t.path_len, t.ever_replied) = (Some(rows.len() as u8), true);
        for s in 0..PAST / 1000 {
            let at = now - PAST + s * 1000;
            push(&mut t, rows, &mut rng, at, now);
            if s % 1800 == 0 {
                close(&mut t, at);
            }
        }
        close(&mut t, now);
        if k == 0 {
            t.push_event(Event {
                t: now - 9 * 60 * MINUTE,
                end: Some(now - 9 * 60 * MINUTE),
                kind: EventKind::Route,
                detail: Detail::Route { hop: 5, from: "198.51.100.20".into(), to: "198.51.100.21".into() },
            });
            t.push_event(Event {
                t: now - 52 * MINUTE,
                end: Some(now - 52 * MINUTE),
                kind: EventKind::Route,
                detail: Detail::Route { hop: 3, from: "203.0.113.8".into(), to: "203.0.113.9".into() },
            });
        }
        list.push(Arc::new(RwLock::new(t)));
    }
    *shared.targets.write() = list;
    *shared.link.write() = Link {
        up: true,
        kind: LinkKind::Ethernet,
        name: "Ethernet".into(),
        speed_bps: 1_000_000_000,
        gateway: "192.168.1.1".parse().ok(),
        local: "192.168.1.23".parse().ok(),
        rssi: None,
        history: (0..3 * 3600).map(|s| traffic(&mut rng, now - (3 * 3600 - s) * 1000)).collect(),
    };
    std::thread::Builder::new().name("demo".into()).spawn(move || {
        while !shared.quitting() {
            std::thread::sleep(Duration::from_secs(1));
            let at = now_ms();
            for t in shared.targets.read().iter() {
                let mut t = t.write();
                if let Some((_, rows)) = all.get(t.id as usize - 1).filter(|_| !t.paused) {
                    push(&mut t, rows, &mut rng, at, at);
                    close(&mut t, at);
                }
            }
            let mut l = shared.link.write();
            l.history.push_back(traffic(&mut rng, at));
            l.history.pop_front();
        }
    })
}
