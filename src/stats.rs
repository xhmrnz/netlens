//! Penyimpanan sampel di memori dan perhitungan statistik.
//!
//! Setiap `Series` menyimpan sampel mentah 3 jam terakhir (8 byte per sampel) dan
//! ringkasan per menit untuk rentang yang lebih panjang, sehingga pemakaian memori
//! tetap terbatas berapa pun lamanya aplikasi berjalan.

use std::collections::VecDeque;
use std::sync::OnceLock;

pub const LOST: u32 = u32::MAX;
pub const MINUTE: i64 = 60_000;
pub const RAW_KEEP: i64 = 3 * 60 * MINUTE;
/// Batas tunggu balasan; menit baru ditutup setelah semua probe di dalamnya pasti selesai.
pub const TIMEOUT_MS: i64 = 2_000;
const CLOSE_LAG: i64 = TIMEOUT_MS + 3_000;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn base() -> i64 {
    static B: OnceLock<i64> = OnceLock::new();
    // Mundur 2 hari supaya sampel lama (mis. pada pengujian) tetap muat. Dibulatkan ke menit
    // supaya sampel di batas menit tidak bergeser ke menit sebelumnya.
    *B.get_or_init(|| now_ms() / MINUTE * MINUTE - 2 * 24 * 60 * MINUTE)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// Waktu kirim, unix ms.
    pub t: i64,
    /// RTT dalam mikrodetik, atau `LOST`.
    pub us: u32,
}

impl Sample {
    pub fn lost(&self) -> bool {
        self.us == LOST
    }
}

/// Waktu disimpan dalam satuan 10 ms sejak awal proses: cukup untuk 497 hari nonstop.
#[derive(Clone, Copy)]
struct Packed {
    dt: u32,
    us: u32,
}

impl Packed {
    fn new(s: Sample) -> Self {
        Packed { dt: ((s.t - base()).max(0) / 10) as u32, us: s.us }
    }
    fn get(self) -> Sample {
        Sample { t: base() + self.dt as i64 * 10, us: self.us }
    }
}

/// Ringkasan satu menit. Satuan mikrodetik.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bucket {
    pub minute: u32,
    pub n: u16,
    pub lost: u16,
    pub min: u32,
    pub avg: u32,
    pub p50: u32,
    pub p95: u32,
    pub max: u32,
    pub jit: u32,
}

/// Statistik satu rentang waktu. Satuan milidetik.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub n: u32,
    pub lost: u32,
    pub min: f32,
    pub avg: f32,
    pub p50: f32,
    pub p95: f32,
    pub max: f32,
    pub jitter: f32,
}

impl Stats {
    pub fn ok(&self) -> u32 {
        self.n - self.lost
    }
    pub fn loss(&self) -> f32 {
        if self.n == 0 { 0.0 } else { self.lost as f32 * 100.0 / self.n as f32 }
    }
    /// Batas bawah interval Wilson 95% untuk loss, dalam persen. Mencegah kesimpulan
    /// terburu-buru dari sampel yang masih sedikit.
    pub fn loss_lower(&self) -> f32 {
        if self.n == 0 {
            return 0.0;
        }
        let (n, p, z) = (self.n as f32, self.lost as f32 / self.n as f32, 1.96f32);
        let z2 = z * z;
        let c = p + z2 / (2.0 * n);
        let m = z * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
        ((c - m) / (1.0 + z2 / n)).max(0.0) * 100.0
    }
    /// Perkiraan MOS (1..4,4) dengan model-E yang disederhanakan.
    pub fn mos(&self) -> f32 {
        if self.ok() == 0 {
            return 1.0;
        }
        let eff = self.avg + self.jitter * 2.0 + 10.0;
        let mut r = if eff < 160.0 { 93.2 - eff / 40.0 } else { 93.2 - (eff - 120.0) / 10.0 };
        r = (r - self.loss() * 2.5).clamp(0.0, 100.0);
        (1.0 + 0.035 * r + 0.000_007 * r * (r - 60.0) * (100.0 - r)).clamp(1.0, 4.5)
    }
}

/// Satu kolom piksel pada grafik.
#[derive(Clone, Copy, Debug, Default)]
pub struct Col {
    pub n: u32,
    pub lost: u32,
    pub min: f32,
    pub p50: f32,
    pub p95: f32,
    pub max: f32,
}

impl Col {
    pub fn has_reply(&self) -> bool {
        self.n > self.lost
    }
    fn merge(&mut self, n: u32, lost: u32, min: f32, p50: f32, p95: f32, max: f32) {
        let (old_ok, new_ok) = (self.n - self.lost, n - lost);
        self.n += n;
        self.lost += lost;
        if new_ok == 0 {
            return;
        }
        if old_ok == 0 {
            (self.min, self.p50, self.p95, self.max) = (min, p50, p95, max);
            return;
        }
        let w = new_ok as f32 / (old_ok + new_ok) as f32;
        self.min = self.min.min(min);
        self.max = self.max.max(max);
        self.p50 += (p50 - self.p50) * w;
        self.p95 = self.p95.max(p95);
    }
}

fn pct(sorted: &[u32], p: f32) -> u32 {
    match sorted.len() {
        0 => 0,
        n => sorted[(((n - 1) as f32) * p).round() as usize],
    }
}

/// Hitung ringkasan persis dari sampel berurutan waktu.
fn exact(samples: impl Iterator<Item = Sample>) -> (Bucket, u32, u32) {
    let (mut v, mut n, mut lost, mut prev, mut jsum, mut jn) =
        (Vec::new(), 0u32, 0u32, None::<u32>, 0u64, 0u64);
    for s in samples {
        n += 1;
        if s.lost() {
            lost += 1;
            continue;
        }
        if let Some(p) = prev {
            jsum += s.us.abs_diff(p) as u64;
            jn += 1;
        }
        prev = Some(s.us);
        v.push(s.us);
    }
    let sum: u64 = v.iter().map(|&x| x as u64).sum();
    let cnt = v.len() as u64;
    v.sort_unstable();
    let b = Bucket {
        minute: 0,
        n: n.min(u16::MAX as u32) as u16,
        lost: lost.min(u16::MAX as u32) as u16,
        min: v.first().copied().unwrap_or(0),
        avg: sum.checked_div(cnt).unwrap_or(0) as u32,
        p50: pct(&v, 0.5),
        p95: pct(&v, 0.95),
        max: v.last().copied().unwrap_or(0),
        jit: jsum.checked_div(jn).unwrap_or(0) as u32,
    };
    (b, n, lost)
}

/// Potongan riwayat detail yang dimuat ulang dari disk saat pengguna melihat ke masa lalu.
#[derive(Default, Clone)]
pub struct RawHist {
    pub from: i64,
    pub to: i64,
    pub samples: Vec<Sample>,
}

#[derive(Default)]
pub struct Series {
    raw: VecDeque<Packed>,
    pub minutes: VecDeque<Bucket>,
    next_close: u32,
}

impl Series {
    pub fn push(&mut self, t: i64, us: u32) {
        let p = Packed::new(Sample { t, us });
        if self.next_close == 0 {
            self.next_close = (t / MINUTE) as u32;
        }
        // Balasan bisa tiba lebih dulu daripada timeout probe sebelumnya; jaga urutan waktu kirim.
        let mut i = self.raw.len();
        while i > 0 && self.raw[i - 1].dt > p.dt {
            i -= 1;
        }
        self.raw.insert(i, p);
    }

    pub fn first_raw(&self) -> Option<i64> {
        self.raw.front().map(|p| p.get().t)
    }
    /// Waktu data tertua yang tersedia di memori.
    pub fn first_seen(&self) -> Option<i64> {
        let m = self.minutes.front().map(|m| m.minute as i64 * MINUTE);
        self.first_raw().into_iter().chain(m).min()
    }
    pub fn last(&self) -> Option<Sample> {
        self.raw.back().map(|p| p.get())
    }
    pub fn last_reply(&self) -> Option<Sample> {
        self.raw.iter().rev().take(600).map(|p| p.get()).find(|s| !s.lost())
    }
    pub fn is_empty(&self) -> bool {
        self.raw.is_empty() && self.minutes.is_empty()
    }

    /// Sampel mentah dengan waktu di [a, b).
    pub fn range(&self, a: i64, b: i64) -> impl Iterator<Item = Sample> + '_ {
        let lo = self.raw.partition_point(|p| p.get().t < a);
        let hi = self.raw.partition_point(|p| p.get().t < b).max(lo);
        self.raw.range(lo..hi).map(|p| p.get())
    }

    /// Rentetan probe hilang paling akhir: (jumlah, waktu probe hilang pertama).
    pub fn trailing_lost(&self) -> (u32, i64) {
        let (mut n, mut t) = (0, 0);
        for s in self.raw.iter().rev().map(|p| p.get()) {
            if !s.lost() {
                break;
            }
            n += 1;
            t = s.t;
        }
        (n, t)
    }

    /// Tutup menit yang sudah lengkap, buang data lama, kembalikan menit yang baru ditutup.
    pub fn close_minutes(&mut self, now: i64, keep_minutes: usize) -> Vec<Bucket> {
        let mut out = Vec::new();
        if self.next_close == 0 {
            return out;
        }
        let limit = ((now - CLOSE_LAG) / MINUTE) as u32; // menit < limit sudah lengkap
        while self.next_close < limit {
            let a = self.next_close as i64 * MINUTE;
            let i = self.raw.partition_point(|p| p.get().t < a);
            let Some(m) = self.raw.get(i).map(|p| (p.get().t / MINUTE) as u32) else {
                self.next_close = limit;
                break;
            };
            if m >= limit {
                self.next_close = limit;
                break;
            }
            let a = m as i64 * MINUTE;
            let (mut b, _, _) = exact(self.range(a, a + MINUTE));
            b.minute = m;
            self.minutes.push_back(b);
            out.push(b);
            self.next_close = m + 1;
        }
        while self.minutes.len() > keep_minutes {
            self.minutes.pop_front();
        }
        // Buang per menit utuh supaya sambungan mentah/ringkasan rapi.
        let cut = (now - RAW_KEEP) / MINUTE * MINUTE;
        while self.raw.front().is_some_and(|p| p.get().t < cut) {
            self.raw.pop_front();
        }
        out
    }

    /// Ringkas sisa menit yang belum ditutup (dipakai saat aplikasi ditutup).
    pub fn flush(&mut self) -> Vec<Bucket> {
        self.close_minutes(now_ms() + 2 * MINUTE + CLOSE_LAG, usize::MAX)
    }

    pub fn raw_minute(&self, minute: u32) -> Vec<Sample> {
        let a = minute as i64 * MINUTE;
        self.range(a, a + MINUTE).collect()
    }

    fn raw_minute_start(&self) -> u32 {
        self.first_raw().map_or(u32::MAX, |t| (t / MINUTE) as u32)
    }

    fn old_minutes(&self, a: i64, b: i64) -> impl Iterator<Item = &Bucket> + '_ {
        let raw_from = self.raw_minute_start();
        let lo = self.minutes.partition_point(|m| (m.minute as i64) * MINUTE + MINUTE <= a);
        self.minutes
            .range(lo..)
            .take_while(move |m| (m.minute as i64) * MINUTE < b && m.minute < raw_from)
    }

    pub fn stats(&self, a: i64, b: i64) -> Stats {
        let ms = |x: u32| x as f32 / 1000.0;
        let (r, rn, rlost) = exact(self.range(a, b));
        let mut s = Stats {
            n: rn,
            lost: rlost,
            min: ms(r.min),
            avg: ms(r.avg),
            p50: ms(r.p50),
            p95: ms(r.p95),
            max: ms(r.max),
            jitter: ms(r.jit),
        };
        let mut w = s.ok() as f64;
        let mut acc = [s.avg as f64 * w, s.p50 as f64 * w, s.p95 as f64 * w, s.jitter as f64 * w];
        let mut any_old = false;
        for m in self.old_minutes(a, b) {
            any_old = true;
            s.n += m.n as u32;
            s.lost += m.lost as u32;
            let ok = (m.n - m.lost) as f64;
            if ok == 0.0 {
                continue;
            }
            s.min = if w == 0.0 { ms(m.min) } else { s.min.min(ms(m.min)) };
            s.max = s.max.max(ms(m.max));
            for (a, v) in acc.iter_mut().zip([m.avg, m.p50, m.p95, m.jit]) {
                *a += ms(v) as f64 * ok;
            }
            w += ok;
        }
        if any_old && w > 0.0 {
            [s.avg, s.p50, s.p95, s.jitter] = acc.map(|a| (a / w) as f32);
        }
        s
    }

    /// Isi `out` dengan kolom grafik mulai `start`, masing-masing selebar `step` ms.
    pub fn columns(&self, start: i64, step: i64, out: &mut [Col], hist: Option<&RawHist>) {
        out.fill(Col::default());
        let end = start + step * out.len() as i64;
        let (hf, ht) = hist.map_or((0, 0), |h| (h.from, h.to));
        let ms = |x: u32| x as f32 / 1000.0;
        for m in self.old_minutes(start, end) {
            let a = m.minute as i64 * MINUTE;
            if a >= hf && a < ht {
                continue;
            }
            let c0 = ((a - start).max(0) / step) as usize;
            let c1 = (((a + MINUTE - 1 - start) / step) as usize).min(out.len() - 1);
            for c in &mut out[c0..=c1] {
                c.merge(m.n as u32, m.lost as u32, ms(m.min), ms(m.p50), ms(m.p95), ms(m.max));
            }
        }
        let raw_from = self.first_raw().unwrap_or(i64::MAX);
        if let Some(h) = hist {
            let it = h.samples.iter().copied().filter(|s| s.t >= start && s.t < end && s.t < raw_from);
            fill(it, start, step, out);
        }
        fill(self.range(start, end), start, step, out);
    }
}

fn fill(it: impl Iterator<Item = Sample>, start: i64, step: i64, out: &mut [Col]) {
    let mut cur = usize::MAX;
    let (mut v, mut lost): (Vec<u32>, u32) = (Vec::with_capacity(64), 0);
    let mut flush = |i: usize, v: &mut Vec<u32>, lost: &mut u32| {
        if i != usize::MAX {
            v.sort_unstable();
            let ms = |x: u32| x as f32 / 1000.0;
            out[i].merge(
                v.len() as u32 + *lost,
                *lost,
                ms(v.first().copied().unwrap_or(0)),
                ms(pct(v, 0.5)),
                ms(pct(v, 0.95)),
                ms(v.last().copied().unwrap_or(0)),
            );
        }
        v.clear();
        *lost = 0;
    };
    for s in it {
        let i = ((s.t - start) / step) as usize;
        if i != cur {
            flush(cur, &mut v, &mut lost);
            cur = i;
        }
        if s.lost() { lost += 1 } else { v.push(s.us) }
    }
    flush(cur, &mut v, &mut lost);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> i64 {
        now_ms() / MINUTE * MINUTE - 10 * MINUTE
    }

    #[test]
    fn out_of_order_samples_stay_sorted() {
        let (mut s, t) = (Series::default(), t0());
        s.push(t, 1000);
        s.push(t + 2000, 3000);
        s.push(t + 1000, LOST);
        let v: Vec<_> = s.range(t, t + 9999).map(|x| x.us).collect();
        assert_eq!(v, vec![1000, LOST, 3000]);
        assert_eq!(s.trailing_lost().0, 0);
        s.push(t + 3000, LOST);
        s.push(t + 4000, LOST);
        assert_eq!(s.trailing_lost(), (2, t + 3000));
    }

    #[test]
    fn stats_are_exact_on_raw() {
        let (mut s, t) = (Series::default(), t0());
        for i in 0..100 {
            s.push(t + i * 100, if i % 10 == 0 { LOST } else { (i as u32 + 1) * 1000 });
        }
        let st = s.stats(t, t + 10_000);
        assert_eq!((st.n, st.lost), (100, 10));
        assert_eq!(st.loss(), 10.0);
        assert_eq!((st.min, st.max), (2.0, 100.0));
        assert!((st.p50 - 51.0).abs() <= 1.0, "{}", st.p50);
        assert!(st.p95 >= 95.0);
    }

    #[test]
    fn minutes_close_once_and_match_raw() {
        let (mut s, t) = (Series::default(), t0());
        for i in 0..180 {
            s.push(t + i * 1000, 5000 + (i as u32 % 7) * 100);
        }
        assert_eq!(s.close_minutes(t + 2 * MINUTE + 1000, 99).len(), 1, "menit ke-2 belum boleh ditutup");
        assert_eq!(s.close_minutes(t + 3 * MINUTE + CLOSE_LAG, 99).len(), 2);
        assert!(s.close_minutes(t + 3 * MINUTE + CLOSE_LAG, 99).is_empty());
        assert_eq!(s.minutes[0].n, 60);
        // Menit yang masih punya sampel mentah tidak boleh terhitung dua kali.
        assert_eq!(s.stats(t, t + 3 * MINUTE).n, 180);
    }

    #[test]
    fn raw_is_trimmed_but_history_remains() {
        let (mut s, now) = (Series::default(), t0());
        let t = now - RAW_KEEP - 5 * MINUTE;
        for i in 0..(10 * 60) {
            s.push(t + i * 1000, 4000);
        }
        s.close_minutes(now, 9999);
        assert!(s.first_raw().unwrap() >= (now - RAW_KEEP) / MINUTE * MINUTE);
        assert_eq!(s.stats(t, t + 10 * MINUTE).n, 600);
        let mut c = vec![Col::default(); 10];
        s.columns(t, MINUTE, &mut c, None);
        assert_eq!(c.iter().map(|c| c.n).sum::<u32>(), 600);
    }

    #[test]
    fn columns_count_every_sample_once() {
        let (mut s, t) = (Series::default(), t0());
        for i in 0..300 {
            s.push(t + i * 1000, if i == 150 { LOST } else { 2000 });
        }
        let mut c = vec![Col::default(); 30];
        s.columns(t, 10_000, &mut c, None);
        assert_eq!(c.iter().map(|c| (c.n, c.lost)).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1)), (300, 1));
        assert_eq!(c[15].lost, 1);
    }

    #[test]
    fn wilson_is_cautious_with_few_samples() {
        let few = Stats { n: 20, lost: 1, ..Default::default() };
        let many = Stats { n: 2000, lost: 100, ..Default::default() };
        assert!(few.loss_lower() < 1.0);
        assert!(many.loss_lower() > 4.0);
    }

    #[test]
    fn mos_drops_with_loss() {
        let good = Stats { n: 100, lost: 0, avg: 10.0, jitter: 1.0, ..Default::default() };
        let bad = Stats { lost: 15, avg: 250.0, ..good };
        assert!(good.mos() > 4.3 && bad.mos() < 3.0, "{} {}", good.mos(), bad.mos());
    }
}
