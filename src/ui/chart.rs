//! Grafik yang digambar langsung: garis waktu, trafik, pita panas, dan sparkline.

use crate::lang::{Lang, get, num};
use crate::{t, tf};
use super::theme::{Pal, fade, font, icons, ico};
use crate::diagnose::{fmt_ms, fmt_pct};
use crate::link::LinkSample;
use crate::model::{Event, EventKind};
use crate::stats::{Col, MINUTE};
use eframe::egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

pub const GUTTER: f32 = 54.0;

/// Waktu setempat menurut aturan zona waktu Windows.
pub fn local(ms: i64) -> SYSTEMTIME {
    let ticks = (ms.max(0) as u64 + 11_644_473_600_000) * 10_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    // SAFETY: konversi murni antar-struct.
    unsafe {
        let (mut utc, mut loc) = (std::mem::zeroed::<SYSTEMTIME>(), std::mem::zeroed::<SYSTEMTIME>());
        FileTimeToSystemTime(&ft, &mut utc);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc);
        loc
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const BULAN: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];

pub fn clock(ms: i64, secs: bool) -> String {
    let t = local(ms);
    let c = t!(":", ".");
    if secs { format!("{:02}{c}{:02}{c}{:02}", t.wHour, t.wMinute, t.wSecond) } else { format!("{:02}{c}{:02}", t.wHour, t.wMinute) }
}
pub fn date(ms: i64) -> String {
    let t = local(ms);
    format!("{} {}", t.wDay, if get() == Lang::En { MONTHS } else { BULAN }[(t.wMonth as usize).clamp(1, 12) - 1])
}
pub fn date_clock(ms: i64) -> String {
    format!("{} {}", date(ms), clock(ms, true))
}

pub fn duration(ms: i64) -> String {
    let s = ms / 1000;
    match s {
        ..60 => tf!("{s} sec", "{s} detik"),
        60..3600 => tf!("{} min {} sec", "{} mnt {} dtk", s / 60, s % 60),
        3600..86400 => tf!("{} h {} min", "{} jam {} mnt", s / 3600, s % 3600 / 60),
        _ => tf!("{} d {} h", "{} hari {} jam", s / 86400, s % 86400 / 3600),
    }
}

/// Batas atas sumbu yang bulat (1/2/5 x 10^n).
pub fn nice(v: f32) -> f32 {
    let e = 10f32.powf(v.max(0.001).log10().floor());
    [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 8.0, 10.0].into_iter().map(|k| k * e).find(|x| *x >= v * 0.999).unwrap_or(10.0 * e)
}

/// Jarak garis bantu: 1/2/5 x 10^n, sekitar 3-5 garis.
pub fn tick(top: f32) -> f32 {
    let raw = top / 5.0;
    let e = 10f32.powf(raw.max(0.0001).log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * e).find(|x| *x >= raw * 0.999).unwrap_or(10.0 * e)
}

/// Batas sumbu yang jatuh tepat di garis bantu.
pub fn nice_top(v: f32) -> f32 {
    let t = tick(v);
    (v / t - 0.001).ceil() * t
}

/// Skala Y: mengikuti persentil 98 supaya satu lonjakan tidak meratakan sisanya.
pub fn y_scale(cols: &[Col]) -> f32 {
    let mut m: Vec<f32> = cols.iter().filter(|c| c.has_reply()).map(|c| c.max).collect();
    if m.is_empty() {
        return 20.0;
    }
    m.sort_by(f32::total_cmp);
    let top = m[((m.len() - 1) as f32 * 0.98) as usize];
    nice_top((top * 1.2).max(8.0))
}

fn quad(m: &mut Mesh, a: [Pos2; 4], c: Color32) {
    let i = m.vertices.len() as u32;
    for p in a {
        m.colored_vertex(p, c);
    }
    m.add_triangle(i, i + 1, i + 2);
    m.add_triangle(i, i + 2, i + 3);
}

pub struct Timeline<'a> {
    pub cols: &'a [Col],
    pub start: i64,
    pub step: i64,
    pub interval: i64,
    pub events: &'a [Event],
    pub hover: Option<i64>,
}

impl Timeline<'_> {
    pub fn end(&self) -> i64 {
        self.start + self.step * self.cols.len() as i64
    }
    fn x(&self, r: Rect, t: i64) -> f32 {
        r.left() + (t - self.start) as f32 / (self.end() - self.start) as f32 * r.width()
    }

    pub fn latency(&self, p: &Painter, full: Rect, pal: &Pal) {
        let r = Rect::from_min_max(pos2(full.left() + GUTTER, full.top() + 6.0), pos2(full.right(), full.bottom() - 42.0));
        let lane = Rect::from_min_max(pos2(r.left(), r.bottom() + 11.0), pos2(r.right(), r.bottom() + 18.0));
        let top = y_scale(self.cols);
        let y = |v: f32| r.bottom() - v / top * r.height();
        let tick = tick(top);
        for k in 0..=(top / tick).round() as i32 {
            let v = tick * k as f32;
            p.hline(r.x_range(), y(v), Stroke::new(1.0, pal.grid));
            p.text(pos2(r.left() - 8.0, y(v)), Align2::RIGHT_CENTER, axis_ms(v), font(11.0), pal.ink3);
        }
        self.time_axis(p, r, full.bottom(), pal);
        p.rect_filled(lane, 2.0, pal.grid);
        p.text(pos2(lane.left() - 8.0, lane.center().y), Align2::RIGHT_CENTER, t!("Lost", "Hilang"), font(11.0), pal.ink3);

        let clip = p.with_clip_rect(r.expand2(vec2(0.0, 1.0)));
        let w = r.width() / self.cols.len() as f32;
        for e in self.events.iter().filter(|e| e.kind == EventKind::Outage) {
            let (a, b) = (self.x(r, e.t).max(r.left()), self.x(r, e.end.unwrap_or(self.end())).min(r.right()));
            if b > a {
                clip.rect_filled(Rect::from_x_y_ranges(a..=b.max(a + 2.0), r.y_range()), 0.0, fade(pal.bad, 0.22));
            }
        }
        let (mut band, mut loss) = (Mesh::default(), Mesh::default());
        let mut line: Vec<Pos2> = Vec::new();
        let mut last: Option<(usize, Col)> = None;
        let max_gap = (self.interval * 5 / 2 / self.step).max(1) as usize + 1;
        let cx = |i: usize| r.left() + (i as f32 + 0.5) * w;
        let mut lines = Vec::new();
        for (i, c) in self.cols.iter().enumerate() {
            if c.lost > 0 {
                // Lebar minimal 2 piksel supaya satu paket hilang pun terlihat.
                let half = (w / 2.0).max(1.0);
                let a = 0.45 + 0.55 * c.lost as f32 / c.n as f32;
                let (l, rr) = (cx(i) - half, cx(i) + half);
                quad(&mut loss, [pos2(l, lane.top()), pos2(rr, lane.top()), pos2(rr, lane.bottom()), pos2(l, lane.bottom())], fade(pal.bad, a));
                if !c.has_reply() {
                    quad(&mut loss, [pos2(l, r.top()), pos2(rr, r.top()), pos2(rr, r.bottom()), pos2(l, r.bottom())], fade(pal.bad, 0.16));
                }
            }
            if !c.has_reply() {
                continue;
            }
            match last {
                Some((j, q)) if i - j <= max_gap => {
                    quad(&mut band, [pos2(cx(j), y(q.p95)), pos2(cx(i), y(c.p95)), pos2(cx(i), y(c.min)), pos2(cx(j), y(q.min))], fade(pal.blue, 0.30));
                    // Lonjakan tertinggi digambar tipis supaya tidak menutupi keadaan umumnya.
                    quad(&mut band, [pos2(cx(j), y(q.max)), pos2(cx(i), y(c.max)), pos2(cx(i), y(c.p95)), pos2(cx(j), y(q.p95))], fade(pal.blue, 0.10));
                }
                _ => {
                    if !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                    }
                }
            }
            line.push(pos2(cx(i), y(c.p50)));
            last = Some((i, *c));
        }
        lines.push(line);
        clip.add(Shape::mesh(band));
        p.with_clip_rect(Rect::from_min_max(r.min, lane.max)).add(Shape::mesh(loss));
        for l in lines {
            match l.len() {
                0 => {}
                1 => { clip.circle_filled(l[0], 2.0, pal.blue); }
                _ => { clip.line(l, Stroke::new(1.8, pal.blue)); }
            }
        }
        for e in self.events.iter().filter(|e| e.kind != EventKind::Outage && e.t >= self.start && e.t < self.end()) {
            let x = self.x(r, e.t);
            let (ic, col) = if e.kind == EventKind::Route { (ico::SWAP, pal.ink2) } else { (ico::CLOCK, pal.warn) };
            p.vline(x, r.y_range(), Stroke::new(1.0, fade(col, 0.5)));
            p.text(pos2(x, r.top() + 7.0), Align2::CENTER_CENTER, ic, icons(12.0), col);
        }
        if let Some(t) = self.hover {
            let i = ((t - self.start) / self.step).clamp(0, self.cols.len() as i64 - 1) as usize;
            p.vline(cx(i), r.y_range(), Stroke::new(1.0, pal.ink2));
            let c = self.cols[i];
            if c.has_reply() {
                clip.circle(pos2(cx(i), y(c.p50)), 4.0, pal.blue, Stroke::new(2.0, pal.card));
            }
        }
    }

    fn time_axis(&self, p: &Painter, r: Rect, bottom: f32, pal: &Pal) {
        let span = self.end() - self.start;
        let every = [10_000, 30_000, MINUTE, 2 * MINUTE, 5 * MINUTE, 10 * MINUTE, 30 * MINUTE, 60 * MINUTE, 180 * MINUTE,
            360 * MINUTE, 720 * MINUTE, 1440 * MINUTE, 5 * 1440 * MINUTE]
            .into_iter()
            .find(|s| span / s <= (r.width() / 90.0) as i64)
            .unwrap_or(7 * 1440 * MINUTE);
        let l = local(self.start);
        let day = (l.wHour as i64 * 60 + l.wMinute as i64) * MINUTE + l.wSecond as i64 * 1000 + self.start.rem_euclid(1000);
        let mut t = self.start - day; // tengah malam setempat
        t += (self.start - t + every - 1) / every * every;
        while t < self.end() {
            let x = self.x(r, t);
            let s = if every >= 1440 * MINUTE {
                date(t)
            } else if span > 1440 * MINUTE {
                format!("{} {}", date(t), clock(t, false))
            } else {
                clock(t, every < MINUTE)
            };
            if x > r.left() + 14.0 && x < r.right() - 14.0 {
                p.text(pos2(x, bottom - 1.0), Align2::CENTER_BOTTOM, s, font(11.0), pal.ink3);
            }
            t += every;
        }
    }

    /// Trafik komputer ini pada sumbu waktu yang sama.
    pub fn traffic(&self, p: &Painter, full: Rect, hist: &std::collections::VecDeque<LinkSample>, pal: &Pal) {
        let r = Rect::from_min_max(pos2(full.left() + GUTTER, full.top() + 4.0), pos2(full.right(), full.bottom() - 2.0));
        let (n, span) = ((r.width() / 2.0) as usize, self.end() - self.start);
        let step = (span as f32 / n as f32).max(1.0);
        let mut v = vec![(0f32, 0f32, false); n];
        for s in hist.iter().filter(|s| s.t >= self.start && s.t < self.end()) {
            let c = &mut v[(((s.t - self.start) as f32 / step) as usize).min(n - 1)];
            *c = (c.0.max(s.rx_bps), c.1.max(s.tx_bps), true);
        }
        if v.iter().all(|c| !c.2) {
            p.text(r.center(), Align2::CENTER_CENTER, t!("Nothing recorded in this range", "Tidak ada rekaman pada rentang ini"), font(12.0), pal.ink3);
            return;
        }
        let top = nice(v.iter().map(|c| c.0.max(c.1)).fold(1e5, f32::max) / 1e6) * 1e6;
        p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, pal.grid));
        p.hline(r.x_range(), r.top(), Stroke::new(1.0, pal.grid));
        p.text(pos2(r.left() - 8.0, r.top() + 5.0), Align2::RIGHT_CENTER, rate(top), font(11.0), pal.ink3);
        let gap = ((3000.0 / step) as usize).max(1) + 1;
        for (pick, col) in [(0, pal.blue), (1, pal.orange)] {
            let (mut line, mut last) = (Vec::new(), 0usize);
            let flush = |l: &mut Vec<Pos2>| {
                if l.len() > 1 { p.line(std::mem::take(l), Stroke::new(1.4, col)); } else { l.clear(); }
            };
            for (i, c) in v.iter().enumerate().filter(|c| c.1.2) {
                if i - last > gap { flush(&mut line); }
                let val = if pick == 0 { c.0 } else { c.1 };
                line.push(pos2(r.left() + (i as f32 + 0.5) * r.width() / n as f32, r.bottom() - val / top * (r.height() - 2.0)));
                last = i;
            }
            flush(&mut line);
        }
        if let Some(t) = self.hover {
            p.vline(self.x(r, t), r.y_range(), Stroke::new(1.0, pal.ink2));
        }
    }
}

fn axis_ms(v: f32) -> String {
    let s = if v < 10.0 && v.fract() > 0.01 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{} ms", num(s))
}

pub fn rate(bps: f32) -> String {
    let s = match bps {
        x if x >= 1e9 => format!("{:.1} Gbps", x / 1e9),
        x if x >= 1e7 => format!("{:.0} Mbps", x / 1e6),
        x if x >= 1e6 => format!("{:.1} Mbps", x / 1e6),
        x => format!("{:.0} kbps", x / 1e3),
    };
    num(s)
}

/// Pita panas per hop. `calm`: loss di hop ini tidak berpengaruh, jadi tidak digambar merah.
pub fn heat(p: &Painter, r: Rect, cols: &[Col], scale: f32, calm: bool, pal: &Pal) {
    p.rect_filled(r, 3.0, pal.raised);
    let (mut m, w) = (Mesh::default(), r.width() / cols.len() as f32);
    for (i, c) in cols.iter().enumerate().filter(|c| c.1.n > 0) {
        let x = r.left() + i as f32 * w;
        let cell = |a: f32, b: f32| [pos2(x, a), pos2(x + w + 0.3, a), pos2(x + w + 0.3, b), pos2(x, b)];
        if c.has_reply() {
            quad(&mut m, cell(r.top(), r.bottom()), pal.heat((c.p50 / scale).powf(0.8)));
        }
        if c.lost > 0 {
            let part = if c.has_reply() { (c.lost as f32 / c.n as f32).max(0.3) } else { 1.0 };
            let col = if calm { fade(pal.ink3, 0.55) } else { pal.bad };
            quad(&mut m, cell(r.bottom() - r.height() * part, r.bottom()), col);
        }
    }
    p.add(Shape::mesh(m));
}

pub fn spark(p: &Painter, r: Rect, cols: &[Col], pal: &Pal) {
    let top = y_scale(cols);
    let w = r.width() / cols.len() as f32;
    let mut line = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        let x = r.left() + (i as f32 + 0.5) * w;
        if c.lost > 0 {
            p.vline(x, r.y_range(), Stroke::new(2.0, fade(pal.bad, 0.8)));
        }
        if c.has_reply() {
            line.push(pos2(x, (r.bottom() - c.p50 / top * r.height()).max(r.top())));
        }
    }
    if line.len() > 1 {
        p.line(line, Stroke::new(1.4, pal.blue));
    }
}

/// Isi tooltip untuk satu kolom.
pub fn describe(c: &Col, t: i64, step: i64) -> Vec<String> {
    let mut v = vec![if step >= MINUTE { tf!("{} {} ({} per column)", "{} {} ({} per kolom)", date(t), clock(t, false), duration(step)) } else { date_clock(t) }];
    if c.n == 0 {
        v.push(t!("No data", "Tidak ada data").into());
        return v;
    }
    if c.has_reply() {
        v.push(if c.n == 1 { tf!("Latency {}", "Latensi {}", fmt_ms(c.p50)) } else {
            tf!("Median {}  (lowest {}, highest {})", "Median {}  (terendah {}, tertinggi {})", fmt_ms(c.p50), fmt_ms(c.min), fmt_ms(c.max))
        });
    }
    if c.lost > 0 {
        v.push(tf!("{} of {} pings lost ({})", "{} dari {} ping hilang ({})", c.lost, c.n, fmt_pct(c.lost as f32 * 100.0 / c.n as f32)));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_numbers() {
        assert_eq!(nice(12.0), 20.0);
        assert_eq!(nice(20.0), 20.0);
        assert!((nice(0.13) - 0.2).abs() < 1e-6);
        assert_eq!((nice_top(27.0), tick(30.0)), (30.0, 10.0));
        assert_eq!((nice_top(8.0), tick(8.0)), (8.0, 2.0));
    }

    #[test]
    fn one_spike_does_not_flatten_the_chart() {
        let mut v = vec![Col { n: 1, max: 6.0, p50: 6.0, min: 6.0, ..Default::default() }; 200];
        v[3].max = 900.0;
        assert!(y_scale(&v) <= 10.0);
    }

    #[test]
    fn durations() {
        assert_eq!(duration(59_999), "59 detik");
        assert_eq!(duration(3_661_000), "1 jam 1 mnt");
    }
}
