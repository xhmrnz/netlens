//! Riwayat permanen di SQLite. Semua penulisan lewat satu thread dan digabung per transaksi,
//! jadi disk hanya disentuh beberapa kali per menit.

use crate::model::{Detail, Event, EventKind, Hop, Mode, Settings, Shared, Target};
use crate::stats::{Bucket, MINUTE, RawHist, Sample, now_ms};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

const RAW_DAYS: i64 = 14;

pub enum Msg {
    Target { id: i64, name: String, host: String, mode: Mode, interval_ms: u32, paused: bool },
    Remove(i64),
    Minute { target: i64, ttl: u8, b: Bucket },
    Raw { target: i64, minute: u32, samples: Vec<Sample> },
    Event { target: i64, e: Event },
    Settings(Settings),
    LoadRaw { target: i64, from: i64, to: i64 },
    Quit,
}

impl Msg {
    pub fn target(t: &Target) -> Msg {
        Msg::Target {
            id: t.id,
            name: t.name.clone(),
            host: t.host.clone(),
            mode: t.mode,
            interval_ms: t.interval_ms,
            paused: t.paused,
        }
    }
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = Connection::open(path)?;
    c.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA cache_size=-2000; PRAGMA temp_store=MEMORY;
         CREATE TABLE IF NOT EXISTS targets(id INTEGER PRIMARY KEY, name TEXT, host TEXT, mode TEXT, interval_ms INT, paused INT);
         CREATE TABLE IF NOT EXISTS minutes(target INT, ttl INT, minute INT, n INT, lost INT, min INT, avg INT,
            p50 INT, p95 INT, max INT, jit INT, PRIMARY KEY(target, ttl, minute)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS raw(target INT, minute INT, data BLOB, PRIMARY KEY(target, minute)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS events(target INT, t INT, kind TEXT, tend INT, detail TEXT,
            PRIMARY KEY(target, t, kind)) WITHOUT ROWID;
         CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT);",
    )?;
    Ok(c)
}

pub fn load_settings(c: &Connection) -> Settings {
    c.query_row("SELECT json FROM settings WHERE id=1", [], |r| r.get::<_, String>(0))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn load_targets(c: &Connection) -> rusqlite::Result<Vec<Target>> {
    let now_min = now_ms() / MINUTE;
    let mut q = c.prepare("SELECT id,name,host,mode,interval_ms,paused FROM targets ORDER BY id")?;
    let mut out: Vec<Target> = q
        .query_map([], |r| {
            let mode = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(Mode::Icmp);
            Ok(Target::new(r.get(0)?, r.get(1)?, r.get(2)?, mode, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut qm = c.prepare(
        "SELECT minute,n,lost,min,avg,p50,p95,max,jit FROM minutes WHERE target=?1 AND ttl=?3 AND minute>=?2 ORDER BY minute",
    )?;
    let mut qe = c.prepare("SELECT t,kind,tend,detail FROM events WHERE target=?1 ORDER BY t DESC LIMIT 500")?;
    for t in &mut out {
        let mut minutes = |ttl: u8, days: i64| -> rusqlite::Result<_> {
            qm.query_map(params![t.id, now_min - days * 1440, ttl], |r| {
                Ok(Bucket {
                    minute: r.get(0)?, n: r.get(1)?, lost: r.get(2)?, min: r.get(3)?, avg: r.get(4)?,
                    p50: r.get(5)?, p95: r.get(6)?, max: r.get(7)?, jit: r.get(8)?,
                })
            })?
            .collect()
        };
        t.dest.minutes = minutes(0, 30)?;
        let hops: u8 = c.query_row("SELECT coalesce(max(ttl),0) FROM minutes WHERE target=?1", [t.id], |r| r.get(0))?;
        for ttl in 1..=hops {
            let mut h = Hop::default();
            h.series.minutes = minutes(ttl, 7)?;
            t.hops.push(h);
        }
        let ev = qe
            .query_map([t.id], |r| {
                let t: i64 = r.get(0)?;
                Ok(Event {
                    t,
                    kind: serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or(EventKind::Route),
                    // Kejadian yang belum selesai saat aplikasi ditutup tidak bisa diketahui akhirnya.
                    end: Some(r.get::<_, Option<i64>>(2)?.unwrap_or(t)),
                    detail: r.get::<_, String>(3).map(|s| serde_json::from_str(&s).unwrap_or(Detail::Text(s)))?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        t.events = ev.into_iter().rev().collect();
    }
    Ok(out)
}

pub fn encode(samples: &[Sample], minute: u32) -> Vec<u8> {
    let base = minute as i64 * MINUTE;
    let mut v = Vec::with_capacity(samples.len() * 6);
    for s in samples {
        v.extend(((s.t - base).clamp(0, 59_999) as u16).to_le_bytes());
        v.extend(s.us.to_le_bytes());
    }
    v
}

pub fn decode(data: &[u8], minute: u32, out: &mut Vec<Sample>) {
    let base = minute as i64 * MINUTE;
    for c in data.as_chunks::<6>().0 {
        out.push(Sample {
            t: base + u16::from_le_bytes([c[0], c[1]]) as i64,
            us: u32::from_le_bytes([c[2], c[3], c[4], c[5]]),
        });
    }
}

pub fn load_raw(c: &Connection, target: i64, from: i64, to: i64) -> rusqlite::Result<RawHist> {
    let (a, b) = (from / MINUTE, (to + MINUTE - 1) / MINUTE);
    let mut h = RawHist { from: a * MINUTE, to: b * MINUTE, samples: Vec::new() };
    let mut q = c.prepare("SELECT minute,data FROM raw WHERE target=?1 AND minute>=?2 AND minute<?3 ORDER BY minute")?;
    let mut rows = q.query(params![target, a, b])?;
    let mut any = false;
    while let Some(r) = rows.next()? {
        any = true;
        decode(r.get_ref(1)?.as_blob().unwrap_or(&[]), r.get(0)?, &mut h.samples);
    }
    if !any {
        // Tidak ada detail: biarkan ringkasan per menit yang tampil.
        h.to = h.from;
    }
    Ok(h)
}

pub struct Store {
    pub tx: Sender<Msg>,
    pub join: std::thread::JoinHandle<()>,
}

/// `rx` dibuat pemanggil karena mesin probe sudah butuh pengirimnya lebih dulu.
pub fn spawn(c: Connection, shared: Arc<Shared>, tx: Sender<Msg>, rx: Receiver<Msg>) -> Store {
    let join = std::thread::Builder::new()
        .name("store".into())
        .spawn(move || writer(c, &shared, &rx))
        .expect("thread store");
    Store { tx, join }
}

pub fn pipe() -> (Sender<Msg>, Receiver<Msg>) {
    channel()
}

fn writer(mut c: Connection, shared: &Shared, rx: &Receiver<Msg>) {
    let mut next_clean = Instant::now() + Duration::from_secs(20);
    loop {
        let first = match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut quit = false;
        let mut batch: Vec<Msg> = first.into_iter().chain(rx.try_iter()).collect();
        batch.retain(|m| match m {
            Msg::Quit => {
                quit = true;
                false
            }
            Msg::LoadRaw { target, from, to } => {
                if let (Ok(h), Some(t)) = (load_raw(&c, *target, *from, *to), shared.find(*target)) {
                    let mut t = t.write();
                    t.hist = h;
                    t.version += 1;
                }
                false
            }
            _ => true,
        });
        if !batch.is_empty() {
            let r = write(&mut c, &batch);
            *shared.store_error.write() = r.err().map(|e| e.to_string());
        }
        if quit {
            let _ = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
            return;
        }
        if Instant::now() >= next_clean {
            next_clean = Instant::now() + Duration::from_secs(6 * 3600);
            let _ = cleanup(&c, shared.settings.read().keep_days as i64);
        }
    }
}

fn write(c: &mut Connection, batch: &[Msg]) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let js = |k: &EventKind| serde_json::to_string(k).unwrap_or_default();
    // Target yang sudah dihapus tidak boleh meninggalkan data yatim.
    let mut known: HashMap<i64, bool> = HashMap::new();
    let exists = |tx: &rusqlite::Transaction, known: &mut HashMap<i64, bool>, id: i64| -> rusqlite::Result<bool> {
        if let Some(k) = known.get(&id) {
            return Ok(*k);
        }
        let k = tx.query_row("SELECT 1 FROM targets WHERE id=?1", [id], |_| Ok(())).optional()?.is_some();
        known.insert(id, k);
        Ok(k)
    };
    for m in batch {
        match m {
            Msg::Target { id, name, host, mode, interval_ms, paused } => {
                known.insert(*id, true);
                tx.prepare_cached("INSERT OR REPLACE INTO targets VALUES(?1,?2,?3,?4,?5,?6)")?.execute(params![
                    id, name, host, serde_json::to_string(mode).unwrap_or_default(), interval_ms, paused
                ])?;
            }
            Msg::Remove(id) => {
                known.insert(*id, false);
                for s in ["minutes", "raw", "events"] {
                    tx.execute(&format!("DELETE FROM {s} WHERE target=?1"), [id])?;
                }
                tx.execute("DELETE FROM targets WHERE id=?1", [id])?;
            }
            Msg::Minute { target, ttl, b } if exists(&tx, &mut known, *target)? => {
                // Bila aplikasi dibuka ulang di menit yang sama, simpan potongan yang sampelnya lebih banyak.
                tx.prepare_cached(
                    "INSERT INTO minutes VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
                     ON CONFLICT DO UPDATE SET n=excluded.n,lost=excluded.lost,min=excluded.min,avg=excluded.avg,
                       p50=excluded.p50,p95=excluded.p95,max=excluded.max,jit=excluded.jit WHERE excluded.n>n",
                )?
                .execute(params![target, ttl, b.minute, b.n, b.lost, b.min, b.avg, b.p50, b.p95, b.max, b.jit])?;
            }
            Msg::Raw { target, minute, samples } if exists(&tx, &mut known, *target)? => {
                tx.prepare_cached("INSERT INTO raw VALUES(?1,?2,?3) ON CONFLICT DO UPDATE SET data=data||excluded.data")?
                    .execute(params![target, minute, encode(samples, *minute)])?;
            }
            Msg::Event { target, e } if exists(&tx, &mut known, *target)? => {
                tx.prepare_cached("INSERT OR REPLACE INTO events VALUES(?1,?2,?3,?4,?5)")?
                    .execute(params![target, e.t, js(&e.kind), e.end, serde_json::to_string(&e.detail).unwrap_or_default()])?;
            }
            Msg::Settings(s) => {
                tx.execute("INSERT OR REPLACE INTO settings VALUES(1,?1)", [serde_json::to_string(s).unwrap_or_default()])?;
            }
            _ => {}
        }
    }
    tx.commit()
}

fn cleanup(c: &Connection, keep_days: i64) -> rusqlite::Result<()> {
    let min = now_ms() / MINUTE;
    c.execute("DELETE FROM minutes WHERE minute<?1", [min - keep_days * 1440])?;
    c.execute("DELETE FROM raw WHERE minute<?1", [min - RAW_DAYS.min(keep_days) * 1440])?;
    c.execute("DELETE FROM events WHERE t<?1", [now_ms() - keep_days * 1440 * MINUTE])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::LOST;

    #[test]
    fn roundtrip_and_no_orphans() {
        let mut c = open(Path::new(":memory:")).unwrap();
        let m = (now_ms() / MINUTE) as u32 - 5;
        let t = m as i64 * MINUTE;
        let samples = vec![Sample { t, us: 1234 }, Sample { t: t + 59_990, us: LOST }];
        let b = Bucket { minute: m, n: 2, lost: 1, min: 1234, avg: 1234, p50: 1234, p95: 1234, max: 1234, jit: 0 };
        write(&mut c, &[
            Msg::Target { id: 7, name: "A".into(), host: "a".into(), mode: Mode::Tcp(443), interval_ms: 500, paused: true },
            Msg::Minute { target: 7, ttl: 0, b },
            Msg::Minute { target: 7, ttl: 0, b: Bucket { n: 1, lost: 0, ..b } },
            Msg::Minute { target: 7, ttl: 2, b },
            Msg::Raw { target: 7, minute: m, samples: samples.clone() },
            Msg::Event { target: 7, e: Event { t, end: None, kind: EventKind::Outage, detail: Detail::Route { hop: 3, from: "a".into(), to: "b".into() } } },
            Msg::Minute { target: 99, ttl: 0, b },
        ])
        .unwrap();
        let l = load_targets(&c).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].mode, l[0].interval_ms, l[0].paused), (Mode::Tcp(443), 500, true));
        assert_eq!(l[0].dest.minutes[0], b, "potongan yang lebih lengkap dipertahankan");
        assert_eq!(l[0].events[0].end, Some(t));
        assert_eq!(load_raw(&c, 7, t, t + 1).unwrap().samples, samples);
        let orphans: i64 = c.query_row("SELECT count(*) FROM minutes WHERE target=99", [], |r| r.get(0)).unwrap();
        assert_eq!(orphans, 0);
        assert_eq!(l[0].hops.len(), 2);
        assert_eq!(l[0].hops[1].series.minutes[0], b);
        write(&mut c, &[Msg::Remove(7)]).unwrap();
        assert!(load_targets(&c).unwrap().is_empty());
        assert!(load_raw(&c, 7, t, t + 1).unwrap().samples.is_empty());
    }
}
