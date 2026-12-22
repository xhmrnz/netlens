//! Menyusun masukan diagnosis dari keadaan target untuk satu rentang waktu.

use crate::diagnose::{HopIn, Input, Level, Verdict, correlation, run};
use crate::link::Link;
use crate::model::{Settings, Shared, Target};
use crate::stats::{Col, MINUTE, Series, Stats};
use crate::ui::chart::{clock, date};
use crate::{t, tf};

pub struct Snapshot {
    pub hops: Vec<HopIn>,
    pub dest: Stats,
    pub verdict: Verdict,
    pub input: Input,
}

/// `live`: rentang berakhir di "sekarang", jadi keadaan saat ini ikut dinilai.
pub fn snapshot(sh: &Shared, t: &Target, link: &Link, from: i64, to: i64, live: bool, peers: (u32, u32)) -> Snapshot {
    let info = |ip: Option<std::net::IpAddr>| ip.and_then(|a| sh.names.get(&a)).unwrap_or_default();
    let dest = t.dest.stats(from, to);
    let hops: Vec<HopIn> = t
        .mid_hops()
        .iter()
        .map(|h| HopIn {
            addr: h.addr,
            info: info(h.addr),
            stats: h.series.stats(from, to),
            tied: if dest.lost >= 2 { tied(&t.dest, &h.series, from, to) } else { None },
        })
        .collect();
    let input = Input {
        hops: hops.clone(),
        dest,
        dest_addr: t.addr,
        dest_info: info(t.addr),
        mode: Some(t.mode),
        link_up: link.up || !live,
        wifi_dbm: link.rssi.filter(|_| live),
        losing_now: if live && !t.paused { t.dest.trailing_lost().0 } else { 0 },
        ever_replied: t.ever_replied || t.dest.minutes.iter().rev().take(1440).any(|m| m.n > m.lost),
        intercepted: t.intercepted,
        paused: t.paused,
        resolve_error: t.resolve_error.clone(),
        load: load(t, link, from, to),
        peers,
    };
    let mut verdict = run(&input);
    if verdict.level > Level::Good
        && dest.ok() > 0
        && input.losing_now < 3
        && let Some(s) = when(t, from, to, live)
    {
        verdict.detail.push_str(&s);
    }
    Snapshot { hops, dest, verdict, input }
}

fn grid(s: &Series, from: i64, step: i64, n: usize) -> Vec<Col> {
    let mut c = vec![Col::default(); n];
    s.columns(from, step, &mut c, None);
    c
}

/// Bandingkan loss hop saat target kehilangan paket dengan saat target baik-baik saja.
fn tied(dest: &Series, hop: &Series, from: i64, to: i64) -> Option<f32> {
    let step = ((to - from) / 200).max(5000);
    let n = ((to - from) / step) as usize;
    let (d, h) = (grid(dest, from, step, n), grid(hop, from, step, n));
    // [saat target baik, saat target kehilangan paket] = (terkirim, hilang)
    let (mut hop_n, mut dest_bad) = ([(0u32, 0u32); 2], (0u32, 0u32));
    for (d, h) in d.iter().zip(&h).filter(|(d, h)| d.n > 0 && h.n > 0) {
        let k = (d.lost > 0) as usize;
        hop_n[k] = (hop_n[k].0 + h.n, hop_n[k].1 + h.lost);
        if k == 1 {
            dest_bad = (dest_bad.0 + d.n, dest_bad.1 + d.lost);
        }
    }
    if hop_n[0].0 < 20 || hop_n[1].0 < 10 {
        return None;
    }
    let rate = |x: (u32, u32)| x.1 as f32 / x.0 as f32;
    let (good, bad, target) = (rate(hop_n[0]), rate(hop_n[1]), rate(dest_bad));
    (good < 0.95).then(|| (bad - good) / ((1.0 - good) * target))
}

/// Keterangan waktu: kapan loss terjadi bila terpusat, dan apakah sekarang sudah pulih.
fn when(t: &Target, from: i64, to: i64, live: bool) -> Option<String> {
    let step = ((to - from) / 200).max(1000);
    let c = grid(&t.dest, from, step, ((to - from) / step) as usize);
    let total: u32 = c.iter().map(|c| c.lost).sum();
    if total < 3 {
        return None;
    }
    let mut out = String::new();
    // Buang 5% loss tercecer di tiap ujung, lalu lihat selebar apa sisanya.
    let (mut acc, mut a, mut b) = (0, None, 0);
    for (i, x) in c.iter().enumerate() {
        acc += x.lost;
        if a.is_none() && acc * 20 >= total {
            a = Some(i);
        }
        if x.lost > 0 && (acc - x.lost) * 20 < total * 19 {
            b = i;
        }
    }
    let a = a?;
    if (b - a + 1) * 2 < c.len() {
        let (ta, tb) = (from + a as i64 * step, from + (b as i64 + 1) * step);
        let secs = to - from < 30 * MINUTE;
        let day = if to - from > 20 * 60 * MINUTE { format!(" ({})", date(ta)) } else { String::new() };
        out = tf!(" Mostly between {} and {}{day}.", " Terjadi terutama antara {} dan {}{day}.", clock(ta, secs), clock(tb, secs));
    }
    if live && !t.paused {
        let s = t.dest.stats(to - 2 * MINUTE, to);
        if s.n >= 30 && s.lost == 0 {
            out.push_str(t!(" The last two minutes were normal.", " Dua menit terakhir sudah normal."));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Seberapa erat latensi mengikuti trafik komputer ini.
fn load(t: &Target, link: &Link, from: i64, to: i64) -> Option<(f32, f32)> {
    let (mut lat, mut bw) = (Vec::new(), Vec::new());
    let mut it = t.dest.range(from, to).filter(|s| !s.lost()).peekable();
    for l in link.history.iter().filter(|l| l.t >= from && l.t < to) {
        let (mut sum, mut n) = (0.0f32, 0);
        while let Some(s) = it.peek() {
            if s.t > l.t {
                break;
            }
            if s.t > l.t - 1000 {
                sum += s.us as f32;
                n += 1;
            }
            it.next();
        }
        if n > 0 {
            lat.push(sum / n as f32);
            bw.push(l.rx_bps.max(l.tx_bps));
        }
    }
    let peak = bw.iter().copied().fold(0.0, f32::max) / 1e6;
    correlation(&lat, &bw).map(|c| (c, peak))
}

/// Berapa target aktif lain yang juga kehilangan paket pada rentang yang sama.
/// Mengunci setiap target, jadi pemanggil tidak boleh sedang memegang kunci target mana pun.
pub fn peers(sh: &Shared, me: i64, from: i64, to: i64) -> (u32, u32) {
    let (mut bad, mut all) = (0, 0);
    for t in sh.targets.read().iter() {
        let t = t.read();
        if t.id == me || t.paused {
            continue;
        }
        let s = t.dest.stats(from, to);
        if s.n >= 10 && t.ever_replied {
            all += 1;
            bad += (s.loss_lower() >= 0.2 && s.lost >= 2) as u32;
        }
    }
    (bad, all)
}

pub fn selected_or_first(sh: &Shared, s: &Settings) -> i64 {
    let l = sh.targets.read();
    let ids: Vec<i64> = l.iter().map(|t| t.read().id).collect();
    if ids.contains(&s.selected) { s.selected } else { ids.first().copied().unwrap_or(0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Mode;
    use crate::stats::{LOST, now_ms};

    /// 10 menit, gangguan 30% selama menit ke-4 dan ke-5; hop punya loss bawaan 1 dari 4.
    fn series(own: bool, fault: bool) -> (Series, i64) {
        let from = now_ms() / MINUTE * MINUTE - 12 * MINUTE;
        let mut s = Series::default();
        for i in 0..600i64 {
            let hit = fault && (240..360).contains(&i) && i % 10 < 3;
            let lost = hit || own && i % 4 == 1;
            s.push(from + i * 1000, if lost { LOST } else { 5000 });
        }
        (s, from)
    }

    #[test]
    fn timing_separates_rate_limit_from_real_loss() {
        let (dest, from) = series(false, true);
        let to = from + 10 * MINUTE;
        let limited = tied(&dest, &series(true, false).0, from, to).unwrap();
        let faulty = tied(&dest, &series(true, true).0, from, to).unwrap();
        assert!(limited.abs() < 0.3 && faulty > 0.6, "{limited} {faulty}");
    }

    #[test]
    fn says_when_it_happened() {
        let (dest, from) = series(false, true);
        let mut t = Target::new(1, "x".into(), "x".into(), Mode::Icmp, 1000, false);
        t.dest = dest;
        let s = when(&t, from, from + 10 * MINUTE, true).unwrap();
        assert!(s.contains(&clock(from + 4 * MINUTE, true)) && s.contains("sudah normal"), "{s}");
    }
}
