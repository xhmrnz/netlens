//! Penjadwal probe: satu thread mengatur semua target, mengirim, menerima, dan mencatat.

use crate::model::{Event, EventKind, Mode, Shared, Target, TargetRef};
use crate::names::Resolved;
use crate::probe::icmp::IcmpProber;
use crate::probe::tcp::{self, TcpProbe};
use crate::probe::{Outcome, Reply, Tag};
use crate::stats::{Bucket, LOST, MINUTE, TIMEOUT_MS, now_ms};
use crate::store::Msg;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading as th;

pub const MAX_HOPS: u8 = 30;
pub const HOP_KEEP: usize = 7 * 1440;
const DEST_KEEP: usize = 30 * 1440;
/// Penanda uji "apakah koneksi TCP dijawab perantara".
const CHECK_TTL: u8 = 255;

/// Event Windows untuk membangunkan thread mesin dari thread lain.
#[derive(Clone, Copy)]
pub struct Waker(isize);

impl Waker {
    pub fn new() -> Self {
        // SAFETY: event tanpa nama, hidup selama proses.
        Waker(unsafe { th::CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as isize)
    }
    pub fn wake(self) {
        // SAFETY: handle valid selama proses.
        unsafe { th::SetEvent(self.0 as HANDLE) };
    }
    fn wait(self, ms: u32) {
        // SAFETY: menunggu dalam keadaan alertable supaya APC ICMP bisa berjalan.
        unsafe { th::WaitForSingleObjectEx(self.0 as HANDLE, ms, 1) };
    }
}

pub enum Alert {
    Down { name: String, detail: String },
    Up { name: String, secs: i64 },
}

#[derive(Default)]
struct Sched {
    gen_: Option<u32>,
    next_dest: Option<Instant>,
    next_trace: Option<Instant>,
    next_resolve: Option<Instant>,
    resolving: bool,
    round: u32,
    checks: u32,
    slow_minutes: u8,
    fast_minutes: u8,
}

struct Job {
    target: i64,
    gen_: u32,
    ttl: u8,
    addr: IpAddr,
}

/// Geseran waktu tiap target (0 sampai 1). Bila semua target diukur pada milidetik yang sama,
/// satu gangguan sesaat akan tercatat sebagai paket hilang di semuanya.
fn phase_of(id: i64) -> f64 {
    (id.rem_euclid(1_000_000) as f64 * 0.618_033_988_75).fract()
}

struct Engine {
    shared: Arc<Shared>,
    icmp: IcmpProber,
    tcp: Sender<TcpProbe>,
    store: Sender<Msg>,
    alert: Box<dyn Fn(Alert) + Send>,
    sched: HashMap<i64, Sched>,
    // (waktu, nomor urut) menentukan giliran; isinya di `jobs`.
    queue: BinaryHeap<Reverse<(Instant, u64)>>,
    jobs: HashMap<u64, Job>,
    seq: u64,
}

pub fn spawn(
    shared: Arc<Shared>,
    waker: Waker,
    resolved: Receiver<Resolved>,
    store: Sender<Msg>,
    alert: Box<dyn Fn(Alert) + Send>,
) -> std::io::Result<std::thread::JoinHandle<()>> {
    let (tcp_tx, tcp_rx) = channel::<TcpProbe>();
    let (res_tx, res_rx) = channel::<Reply>();
    std::thread::Builder::new().name("tcp".into()).stack_size(256 * 1024).spawn(move || {
        tcp::run(tcp_rx, |r| {
            let _ = res_tx.send(r);
            waker.wake();
        })
    })?;
    std::thread::Builder::new().name("probe".into()).spawn(move || {
        // SAFETY: menaikkan prioritas thread ini supaya beban CPU lain tidak mengotori pengukuran.
        unsafe { th::SetThreadPriority(th::GetCurrentThread(), th::THREAD_PRIORITY_HIGHEST) };
        let icmp = match IcmpProber::new() {
            Ok(i) => i,
            Err(e) => {
                *shared.store_error.write() = Some(format!("ICMP Windows tidak bisa dibuka: {e}"));
                return;
            }
        };
        let mut e = Engine {
            shared, icmp, tcp: tcp_tx, store, alert,
            sched: HashMap::new(), queue: BinaryHeap::new(), jobs: HashMap::new(), seq: 0,
        };
        e.run(waker, &resolved, &res_rx);
    })
}

impl Engine {
    fn run(&mut self, waker: Waker, resolved: &Receiver<Resolved>, tcp_rx: &Receiver<Reply>) {
        let mut replies = Vec::new();
        let mut next_maintain = Instant::now();
        loop {
            if self.shared.quitting() {
                self.shutdown();
                return;
            }
            for r in resolved.try_iter() {
                self.on_resolved(r);
            }
            let now = Instant::now();
            if now >= next_maintain {
                next_maintain = now + Duration::from_secs(2);
                self.maintain();
            }
            let mut next = self.plan(now).min(next_maintain);
            self.send_due(Instant::now());
            if let Some(Reverse((t, _))) = self.queue.peek() {
                next = next.min(*t);
            }
            // Pembulatan ke atas: jangan berputar kosong menunggu sisa di bawah 1 ms.
            let ms = next.saturating_duration_since(Instant::now()).as_micros().div_ceil(1000) as u32;
            waker.wait(ms.clamp(1, 2000));
            self.icmp.drain(&mut replies);
            replies.extend(tcp_rx.try_iter());
            for r in replies.drain(..) {
                self.on_reply(r);
            }
        }
    }

    /// Jadwalkan putaran berikutnya untuk setiap target; kembalikan waktu terdekat berikutnya.
    fn plan(&mut self, now: Instant) -> Instant {
        let mut next = now + Duration::from_secs(2);
        let list = self.shared.targets.read().clone();
        self.sched.retain(|id, _| list.iter().any(|t| t.read().id == *id));
        for t in &list {
            let t = t.read();
            let s = self.sched.entry(t.id).or_default();
            if s.gen_ != Some(t.gen_) {
                *s = Sched { gen_: Some(t.gen_), ..Default::default() };
            }
            if t.paused {
                (s.next_dest, s.next_trace) = (None, None);
                continue;
            }
            let Some(addr) = t.addr else {
                if !s.resolving && s.next_resolve.is_none_or(|x| now >= x) {
                    s.resolving = true;
                    self.shared.names.resolve(t.id, t.gen_, t.host.clone());
                }
                continue;
            };
            let every = Duration::from_millis(t.interval_ms.max(100) as u64);
            let phase = phase_of(t.id);
            if s.next_dest.is_none_or(|x| now >= x) {
                push(&mut self.queue, &mut self.jobs, &mut self.seq, now, Job { target: t.id, gen_: t.gen_, ttl: 0, addr });
                // Setelah komputer tidur, mulai lagi dari sekarang, bukan mengejar ketinggalan.
                s.next_dest = Some(match s.next_dest {
                    Some(x) if now - x < every * 2 => x + every,
                    _ => now + every + every.mul_f64(phase),
                });
                if matches!(t.mode, Mode::Tcp(_)) {
                    if s.checks % 60 == 2 {
                        push(&mut self.queue, &mut self.jobs, &mut self.seq, now, Job { target: t.id, gen_: t.gen_, ttl: CHECK_TTL, addr });
                    }
                    s.checks += 1;
                }
            }
            // Router tengah cukup ditanya paling cepat 1x per detik supaya tidak memicu pembatasan.
            let hop_every = every.max(Duration::from_secs(1));
            if s.next_trace.is_none_or(|x| now >= x) {
                let seen = t.hops.iter().rposition(|h| h.addr.is_some()).map_or(0, |i| i as u8 + 1);
                let n = match t.path_len {
                    Some(k) if s.round.is_multiple_of(20) => k,
                    Some(k) => k - 1,
                    None if s.round.is_multiple_of(30) => MAX_HOPS,
                    None => (seen + 1).min(MAX_HOPS),
                };
                s.round += 1;
                let shift = if s.next_trace.is_none() { hop_every.mul_f64(phase) } else { Duration::ZERO };
                s.next_trace = Some(now + hop_every + shift);
                // Sebar pengiriman supaya probe tidak saling mengantre.
                let gap = (hop_every * 8 / 10 / n.max(1) as u32).min(Duration::from_millis(50));
                for ttl in 1..=n {
                    let job = Job { target: t.id, gen_: t.gen_, ttl, addr };
                    push(&mut self.queue, &mut self.jobs, &mut self.seq, now + gap * ttl as u32, job);
                }
            }
            for x in [s.next_dest, s.next_trace].into_iter().flatten() {
                next = next.min(x);
            }
        }
        next
    }

    fn send_due(&mut self, now: Instant) {
        while let Some(Reverse((t, id))) = self.queue.peek().copied() {
            if t > now {
                break;
            }
            self.queue.pop();
            let Some(j) = self.jobs.remove(&id) else { continue };
            let Some(tr) = self.shared.find(j.target) else { continue };
            let (stale, mode) = {
                let t = tr.read();
                (t.gen_ != j.gen_ || t.paused, t.mode)
            };
            if stale {
                continue;
            }
            let tag = Tag { target: j.target, gen_: j.gen_, ttl: j.ttl, sent_ms: now_ms() };
            self.shared.probes_sent.fetch_add(1, Ordering::Relaxed);
            let err = match mode {
                Mode::Tcp(port) if j.ttl == 0 || j.ttl == CHECK_TTL => {
                    let ttl = if j.ttl == 0 { 0 } else { 1 };
                    let _ = self.tcp.send(TcpProbe { tag, addr: SocketAddr::new(j.addr, port), ttl });
                    None
                }
                _ => {
                    let ttl = if j.ttl == 0 { 128 } else { j.ttl };
                    self.icmp.send(j.addr, ttl, TIMEOUT_MS as u32, tag).err()
                }
            };
            if j.ttl == 0 {
                tr.write().send_error = err;
            }
            if err.is_some() {
                self.on_reply(Reply { tag, outcome: Outcome::Unreachable, from: None, rtt_us: 0 });
            }
        }
    }

    fn on_resolved(&mut self, r: Resolved) {
        let Some(tr) = self.shared.find(r.target) else { return };
        let mut t = tr.write();
        if t.gen_ != r.gen_ {
            return;
        }
        if let Some(s) = self.sched.get_mut(&r.target) {
            s.resolving = false;
            s.next_resolve = Some(Instant::now() + Duration::from_secs(10));
        }
        match r.result {
            Ok(ip) => {
                (t.addr, t.resolve_error) = (Some(ip), None);
                self.shared.names.want(ip, self.shared.settings.read().lookup_owner);
            }
            Err(e) => t.resolve_error = Some(e),
        }
        t.version += 1;
    }

    fn on_reply(&mut self, r: Reply) {
        let Some(tr) = self.shared.find(r.tag.target) else { return };
        let mut t = tr.write();
        if t.gen_ != r.tag.gen_ {
            return;
        }
        t.version += 1;
        let us = if matches!(r.outcome, Outcome::Reply | Outcome::Expired) { r.rtt_us } else { LOST };
        match r.tag.ttl {
            0 => {
                let us = if r.outcome == Outcome::Reply { us } else { LOST };
                t.dest.push(r.tag.sent_ms, us);
                t.ever_replied |= us != LOST;
                if let Some(ip) = t.addr {
                    self.shared.names.want(ip, self.shared.settings.read().lookup_owner);
                }
                self.track_outage(&mut t, r.tag.sent_ms, us != LOST);
            }
            CHECK_TTL => {
                let far = t.hops.first().is_some_and(|h| h.addr.is_some()) && t.path_len != Some(1);
                t.intercepted = r.outcome == Outcome::Reply && far;
            }
            ttl => self.on_hop(&mut t, ttl, r, us),
        }
    }

    fn on_hop(&self, t: &mut Target, ttl: u8, r: Reply, us: u32) {
        match r.outcome {
            Outcome::Reply => {
                // Probe ber-TTL ini sudah sampai ke target, jadi panjang rute paling banyak segini.
                if t.path_len.is_none_or(|k| ttl < k) {
                    t.path_len = Some(ttl);
                }
                return;
            }
            Outcome::Expired if t.path_len.is_some_and(|k| ttl >= k) => {
                // Rute memanjang: telusuri ulang.
                t.path_len = None;
                return;
            }
            Outcome::Timeout | Outcome::Unreachable => {
                let seen = t.hops.iter().rposition(|h| h.addr.is_some()).map_or(0, |i| i as u8 + 1);
                if t.path_len.map_or(ttl > seen, |k| ttl >= k) {
                    return;
                }
            }
            Outcome::Expired => {}
        }
        while t.hops.len() < ttl as usize {
            t.hops.push(Default::default());
        }
        let owner = self.shared.settings.read().lookup_owner;
        let h = &mut t.hops[ttl as usize - 1];
        h.series.push(r.tag.sent_ms, us);
        if us == LOST {
            return;
        }
        h.last_reply_ms = h.last_reply_ms.max(r.tag.sent_ms);
        let Some(ip) = r.from else { return };
        let mut changed = None;
        match h.addr {
            None => (h.addr, h.candidate) = (Some(ip), None),
            Some(cur) if cur == ip => h.candidate = None,
            Some(cur) => {
                let n = match h.candidate {
                    Some((c, n)) if c == ip => n + 1,
                    _ => 1,
                };
                h.candidate = Some((ip, n));
                // Baru dianggap pindah rute bila bertahan; selang-seling berarti jalur bercabang.
                if n >= 5 {
                    (h.addr, h.candidate) = (Some(ip), None);
                    if !h.seen.contains(&ip) || h.seen.len() == 1 {
                        changed = Some(cur);
                    }
                }
            }
        }
        if !h.seen.contains(&ip) && h.seen.len() < 16 {
            h.seen.push(ip);
        }
        self.shared.names.want(ip, owner);
        if let Some(old) = changed {
            let e = Event {
                t: r.tag.sent_ms,
                end: Some(r.tag.sent_ms),
                kind: EventKind::Route,
                detail: format!("Hop {ttl} berpindah dari {old} ke {ip}"),
            };
            let _ = self.store.send(Msg::Event { target: t.id, e: e.clone() });
            t.push_event(e);
        }
    }

    fn track_outage(&self, t: &mut Target, sent: i64, ok: bool) {
        let id = t.id;
        let name = t.name.clone();
        if ok {
            if let Some(e) = t.open_event(EventKind::Outage)
                && sent > e.t
            {
                e.end = Some(sent);
                let (e, secs) = (e.clone(), (sent - e.t) / 1000);
                let _ = self.store.send(Msg::Event { target: id, e });
                (self.alert)(Alert::Up { name, secs });
            }
            return;
        }
        if !t.ever_replied || t.open_event(EventKind::Outage).is_some() {
            return;
        }
        let (n, since) = t.dest.trailing_lost();
        if n < 3 || sent - since < 1000 {
            return;
        }
        let last = t.mid_hops().iter().rposition(|h| h.last_reply_ms >= since);
        let detail = match last {
            _ if t.send_error.is_some() => "Komputer ini kehilangan sambungan jaringan".to_string(),
            Some(k) => format!("Jalur hidup sampai hop {} ({}), putus setelahnya", k + 1,
                t.hops[k].addr.map(|a| a.to_string()).unwrap_or_default()),
            None if t.mid_hops().is_empty() => "Target satu jaringan, tidak menjawab".to_string(),
            None => "Router terdekat pun tidak menjawab: masalah di jaringan lokal".to_string(),
        };
        let e = Event { t: since, end: None, kind: EventKind::Outage, detail: detail.clone() };
        let _ = self.store.send(Msg::Event { target: id, e: e.clone() });
        t.push_event(e);
        (self.alert)(Alert::Down { name, detail });
    }

    /// Tutup menit yang lengkap, simpan ke disk, dan nilai perubahan latensi.
    fn maintain(&mut self) {
        let now = now_ms();
        let list = self.shared.targets.read().clone();
        for tr in list {
            self.maintain_one(&tr, now);
        }
    }

    fn maintain_one(&mut self, tr: &TargetRef, now: i64) {
        let mut t = tr.write();
        let id = t.id;
        let closed = t.dest.close_minutes(now, DEST_KEEP);
        for b in &closed {
            let samples = t.dest.raw_minute(b.minute);
            let _ = self.store.send(Msg::Raw { target: id, minute: b.minute, samples });
            let _ = self.store.send(Msg::Minute { target: id, ttl: 0, b: *b });
            self.track_latency(&mut t, *b);
        }
        for (i, h) in t.hops.iter_mut().enumerate() {
            for b in h.series.close_minutes(now, HOP_KEEP) {
                let _ = self.store.send(Msg::Minute { target: id, ttl: i as u8 + 1, b });
            }
        }
    }

    fn track_latency(&mut self, t: &mut Target, b: Bucket) {
        let n = t.dest.minutes.len();
        // Pembanding: median 30 menit sebelumnya.
        let mut base: Vec<u32> =
            t.dest.minutes.range(n.saturating_sub(31)..n.saturating_sub(1)).filter(|m| m.n > m.lost).map(|m| m.p50).collect();
        if base.len() < 5 || b.n == b.lost {
            return;
        }
        base.sort_unstable();
        let normal = base[base.len() / 2];
        let high = b.p50 > normal + normal / 2 + 15_000;
        let Some(s) = self.sched.get_mut(&t.id) else { return };
        let end = (b.minute as i64 + 1) * MINUTE;
        let id = t.id;
        if let Some(e) = t.open_event(EventKind::Latency) {
            s.fast_minutes = if high { 0 } else { s.fast_minutes + 1 };
            // Setelah 30 menit, tingkat baru ini dianggap kondisi normal yang baru.
            if s.fast_minutes >= 2 || end - e.t > 30 * MINUTE {
                e.end = Some(end);
                (s.fast_minutes, s.slow_minutes) = (0, 0);
                let _ = self.store.send(Msg::Event { target: id, e: e.clone() });
            }
            return;
        }
        s.slow_minutes = if high { s.slow_minutes + 1 } else { 0 };
        if s.slow_minutes >= 2 {
            (s.slow_minutes, s.fast_minutes) = (0, 0);
            let e = Event {
                t: end - 2 * MINUTE,
                end: None,
                kind: EventKind::Latency,
                detail: format!(
                    "Latensi naik dari {} menjadi {}",
                    crate::diagnose::fmt_ms(normal as f32 / 1000.0),
                    crate::diagnose::fmt_ms(b.p50 as f32 / 1000.0)
                ),
            };
            let _ = self.store.send(Msg::Event { target: id, e: e.clone() });
            t.push_event(e);
        }
    }

    fn shutdown(&mut self) {
        for tr in self.shared.targets.read().iter() {
            let mut t = tr.write();
            let id = t.id;
            for b in t.dest.flush() {
                let samples = t.dest.raw_minute(b.minute);
                let _ = self.store.send(Msg::Raw { target: id, minute: b.minute, samples });
                let _ = self.store.send(Msg::Minute { target: id, ttl: 0, b });
            }
            for (i, h) in t.hops.iter_mut().enumerate() {
                for b in h.series.flush() {
                    let _ = self.store.send(Msg::Minute { target: id, ttl: i as u8 + 1, b });
                }
            }
            let last = t.dest.last().map_or(0, |s| s.t);
            for kind in [EventKind::Outage, EventKind::Latency] {
                if let Some(e) = t.open_event(kind) {
                    e.end = Some(last.max(e.t));
                    let _ = self.store.send(Msg::Event { target: id, e: e.clone() });
                }
            }
        }
    }
}

fn push(q: &mut BinaryHeap<Reverse<(Instant, u64)>>, jobs: &mut HashMap<u64, Job>, seq: &mut u64, at: Instant, j: Job) {
    *seq += 1;
    q.push(Reverse((at, *seq)));
    jobs.insert(*seq, j);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_targets_are_spread_over_the_interval() {
        for first in [1i64, 1_797_912_339] {
            let mut p: Vec<f64> = (0..10).map(|k| phase_of(first + k)).collect();
            p.sort_by(f64::total_cmp);
            let wrap = p[0] + 1.0 - p[9];
            let gap = p.windows(2).map(|w| w[1] - w[0]).fold(wrap, f64::min);
            assert!(gap > 0.03, "{p:?}");
        }
    }
}
