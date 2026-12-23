//! Ekspor laporan HTML mandiri (bisa langsung dikirim ke ISP) dan CSV.

use crate::diagnose::{Level, Note, fmt_ms, fmt_pct};
use crate::{t, tf};
use crate::model::{EventKind, Mode, Target};
use crate::stats::{Col, MINUTE};
use crate::ui::chart::{date_clock, duration, y_scale};
use crate::view::Snapshot;
use std::fmt::Write;
use std::path::PathBuf;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn folder() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join("Pingcardia")
}

fn file(t: &Target, ext: &str) -> std::io::Result<PathBuf> {
    let safe: String = t.name.chars().map(|c| if c.is_alphanumeric() || "-.".contains(c) { c } else { '_' }).collect();
    std::fs::create_dir_all(folder())?;
    Ok(folder().join(format!("{safe} {}.{ext}", stamp())))
}

/// Waktu sekarang untuk nama file. Titik dua tidak boleh dipakai di nama file Windows.
pub fn stamp() -> String {
    let l = crate::ui::chart::local(crate::stats::now_ms());
    format!("{}-{:02}-{:02} {:02}.{:02}.{:02}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, l.wSecond)
}

pub fn open(path: &std::path::Path) {
    let p = crate::notify::wide(&path.to_string_lossy());
    let verb = crate::notify::wide("open");
    // SAFETY: membuka file/folder buatan aplikasi ini dengan program bawaan pengguna.
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

pub fn csv_text(t: &Target, from: i64, to: i64) -> String {
    let a = from / MINUTE * MINUTE;
    let n = ((to - a + MINUTE - 1) / MINUTE).clamp(1, 60 * 1440) as usize;
    let mut out = String::from(t!("time,hop,address,sent,lost,min_ms,median_ms,p95_ms,max_ms\n", "waktu,hop,alamat,terkirim,hilang,min_ms,median_ms,p95_ms,maks_ms\n"));
    let mut cols = vec![Col::default(); n];
    let last = t.mid_hops().len() + 1;
    let rows = t.mid_hops().iter().map(|h| (h.addr, &h.series)).chain([(t.addr, &t.dest)]);
    for (k, (addr, s)) in rows.enumerate() {
        s.columns(a, MINUTE, &mut cols, None);
        let addr = addr.map(|x| x.to_string()).unwrap_or_default();
        let hop = if k + 1 == last { "target".to_string() } else { (k + 1).to_string() };
        for (i, c) in cols.iter().enumerate().filter(|c| c.1.n > 0) {
            let l = crate::ui::chart::local(a + i as i64 * MINUTE);
            let _ = write!(out, "{}-{:02}-{:02} {:02}:{:02},{hop},{addr},{},{}", l.wYear, l.wMonth, l.wDay, l.wHour, l.wMinute, c.n, c.lost);
            if c.has_reply() {
                let _ = writeln!(out, ",{:.2},{:.2},{:.2},{:.2}", c.min, c.p50, c.p95, c.max);
            } else {
                out.push_str(",,,,\n");
            }
        }
    }
    out
}

pub fn csv(t: &Target, from: i64, to: i64) -> std::io::Result<PathBuf> {
    let p = file(t, "csv")?;
    std::fs::write(&p, csv_text(t, from, to))?;
    Ok(p)
}

pub fn html(t: &Target, s: &Snapshot, from: i64, to: i64) -> std::io::Result<PathBuf> {
    let p = file(t, "html")?;
    std::fs::write(&p, html_text(t, s, from, to))?;
    Ok(p)
}

pub fn html_text(t: &Target, s: &Snapshot, from: i64, to: i64) -> String {
    let v = &s.verdict;
    let color = match v.level {
        Level::Good => "#0a8f1e",
        Level::Warning => "#c98500",
        Level::Serious => "#d9622b",
        Level::Critical => "#d23133",
        Level::Unknown => "#6d7784",
    };
    let mode = match t.mode {
        Mode::Icmp => "Ping (ICMP)".to_string(),
        Mode::Tcp(p) => format!("TCP port {p}"),
    };
    let mut h = String::with_capacity(64 * 1024);
    let _ = write!(h, r#"<!DOCTYPE html><html lang="{7}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>{8}: {0}</title><style>
body{{font:14px/1.5 "Segoe UI",system-ui,sans-serif;color:#171b21;max-width:960px;margin:32px auto;padding:0 20px}}
h1{{font-size:22px;margin:0}}h2{{font-size:16px;margin:28px 0 8px}}.sub{{color:#56606d}}
.v{{border-left:5px solid {color};background:#f4f6f8;padding:12px 16px;margin:18px 0;border-radius:4px}}.v b{{font-size:17px}}
table{{border-collapse:collapse;width:100%}}th,td{{text-align:left;padding:6px 8px;border-bottom:1px solid #dde2e8;vertical-align:top}}
th{{color:#56606d;font-weight:600}}.n{{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}}.note{{color:#56606d;font-size:12.5px}}
.bad{{color:#d23133;font-weight:600}}svg{{width:100%;height:auto}}@media print{{body{{margin:0}}}}
</style></head><body><h1>{8}: {0}</h1><div class="sub">{1} &middot; {mode}, {2}<br>{3} - {4} ({9})</div>
<div class="v"><b>{5}</b><br>{6}</div>"#,
        esc(&t.name), t.addr.map(|a| a.to_string()).unwrap_or_else(|| esc(&t.host)), tf!("every {} ms", "setiap {} ms", t.interval_ms),
        date_clock(from), date_clock(to), esc(&v.headline), esc(&v.detail), t!("en", "id"), t!("Network report", "Laporan jaringan"), t!("local time", "waktu setempat"));

    h.push_str(t!("<h2>Latency to the target</h2>", "<h2>Latensi ke target</h2>"));
    svg(&mut h, t, from, to);

    let _ = write!(h, r#"<h2>{}</h2><table><tr><th>Hop</th><th>{}</th><th class="n">{}</th><th class="n">Median</th><th class="n">P95</th><th class="n">Jitter</th></tr>"#,
        t!("Route", "Rute"), t!("Device", "Perangkat"), t!("Loss", "Hilang"));
    let row = |h: &mut String, k: String, ip: Option<std::net::IpAddr>, i: &crate::names::HostInfo, st: &crate::stats::Stats, n: &Note| {
        let ip = ip.map_or(t!("no answer", "tidak menjawab").into(), |a| a.to_string());
        let who: Vec<String> = [i.name.clone(), i.org.clone(), i.asn.map(|a| format!("AS{a}"))].into_iter().flatten().map(|x| esc(&x)).collect();
        let note = match n {
            Note::None => String::new(),
            Note::Culprit(s) => format!(r#"<div class="bad">{}</div>"#, esc(s)),
            Note::Harmless(s) => format!(r#"<div class="note">{}</div>"#, esc(s)),
        };
        let ms = |x: f32| if st.ok() > 0 { fmt_ms(x) } else { "-".into() };
        let _ = write!(h, r#"<tr><td>{k}</td><td>{ip} <span class="note">{}</span>{note}</td><td class="n">{} ({}/{})</td><td class="n">{}</td><td class="n">{}</td><td class="n">{}</td></tr>"#,
            who.join(" &middot; "), fmt_pct(st.loss()), st.lost, st.n, ms(st.p50), ms(st.p95), ms(st.jitter));
    };
    for (k, hop) in s.hops.iter().enumerate() {
        row(&mut h, (k + 1).to_string(), hop.addr, &hop.info, &hop.stats, &v.notes[k]);
    }
    row(&mut h, "Target".into(), t.addr, &s.input.dest_info, &s.dest, &Note::None);
    h.push_str("</table>");

    let ev: Vec<_> = t.events.iter().filter(|e| e.t < to && e.end.unwrap_or(to) >= from).collect();
    let _ = write!(h, "<h2>{} ({})</h2>", t!("Events", "Kejadian"), ev.len());
    if ev.is_empty() {
        h.push_str(t!("<p>No problems recorded in this range.</p>", "<p>Tidak ada gangguan tercatat pada rentang ini.</p>"));
    } else {
        h.push_str(t!("<table><tr><th>Start</th><th>Type</th><th>Duration</th><th>Details</th></tr>", "<table><tr><th>Mulai</th><th>Jenis</th><th>Lama</th><th>Keterangan</th></tr>"));
        for e in ev.iter().rev().take(500) {
            let (kind, dur) = match e.kind {
                EventKind::Outage => (t!("Down", "Terputus"), e.end.map_or(t!("ongoing", "masih berlangsung").into(), |x| duration(x - e.t))),
                EventKind::Latency => (t!("High latency", "Latensi naik"), e.end.map_or(t!("ongoing", "masih berlangsung").into(), |x| duration(x - e.t))),
                EventKind::Route => (t!("Route changed", "Rute berubah"), "-".into()),
            };
            let _ = write!(h, "<tr><td>{}</td><td>{kind}</td><td>{dur}</td><td>{}</td></tr>", date_clock(e.t), esc(&e.detail.to_string()));
        }
        h.push_str("</table>");
    }
    h.push_str(t!(r#"<h2>How to read this</h2><p class="note">Loss at a middle hop is a problem only if it continues to the target.
Many routers limit their own ping replies while the traffic passing through is unaffected. The median is the middle value,
and P95 is the level that 95% of measurements stay under. Made with Pingcardia.</p></body></html>"#,
        r#"<h2>Cara membaca</h2><p class="note">Paket hilang di hop tengah hanya berarti masalah bila berlanjut sampai ke target.
Banyak router membatasi balasan ping untuk dirinya sendiri, sementara trafik yang lewat tidak terganggu. Median adalah nilai tengah,
P95 adalah batas yang tidak dilampaui 95% pengukuran. Dibuat dengan Pingcardia.</p></body></html>"#));
    h
}

fn svg(h: &mut String, t: &Target, from: i64, to: i64) {
    const W: f32 = 900.0;
    const H: f32 = 200.0;
    let n = 450usize;
    let step = ((to - from) / n as i64).max(1);
    let mut cols = vec![Col::default(); n];
    t.dest.columns(from, step, &mut cols, Some(&t.hist));
    let top = y_scale(&cols);
    let (x, y) = (|i: usize| 50.0 + (i as f32 + 0.5) * (W - 50.0) / n as f32, |v: f32| 10.0 + (H - 10.0) * (1.0 - (v / top).min(1.0)));
    let _ = write!(h, r#"<svg viewBox="0 0 {W} {}" role="img" aria-label="{}">"#, H + 34.0, t!("Latency chart", "Grafik latensi"));
    let tick = crate::ui::chart::tick(top);
    for k in 0..=(top / tick).round() as i32 {
        let v = tick * k as f32;
        let _ = write!(h, r##"<line x1="50" x2="{W}" y1="{0}" y2="{0}" stroke="#e7eaee"/><text x="44" y="{1}" text-anchor="end" font-size="11" fill="#56606d">{2} ms</text>"##, y(v), y(v) + 4.0, v.round());
    }
    let (mut band, mut line, mut prev) = (String::new(), String::new(), usize::MAX);
    let gap = (t.interval_ms as i64 * 5 / 2 / step).max(1) as usize + 1;
    for (i, c) in cols.iter().enumerate() {
        if c.lost > 0 {
            let _ = write!(h, r##"<rect x="{:.1}" y="10" width="2" height="{}" fill="#d23133" opacity="{:.2}"/>"##, x(i) - 1.0, H - 10.0, 0.25 + 0.6 * c.lost as f32 / c.n as f32);
        }
        if c.has_reply() {
            let cmd = if prev != usize::MAX && i - prev <= gap { 'L' } else { 'M' };
            let _ = write!(line, "{cmd}{:.1} {:.1}", x(i), y(c.p50));
            let _ = write!(band, "M{0:.1} {1:.1}V{2:.1}", x(i), y(c.min), y(c.max));
            prev = i;
        }
    }
    let _ = write!(h, r##"<path d="{band}" stroke="#257de0" stroke-width="2" opacity=".25"/><path d="{line}" fill="none" stroke="#257de0" stroke-width="1.6"/>
<text x="50" y="{0}" font-size="11" fill="#56606d">{1}</text><text x="{W}" y="{0}" font-size="11" fill="#56606d" text-anchor="end">{2}</text></svg>
<div class="note">{3}</div>"##, H + 26.0, date_clock(from), date_clock(to),
        t!("Blue line: median. Blue shade: lowest to highest. Red: packet loss.", "Garis biru: median. Bayangan biru: terendah sampai tertinggi. Merah: paket hilang."));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::{LOST, now_ms};

    #[test]
    fn exports_are_complete_and_escaped() {
        let mut t = Target::new(1, "<b>Uji</b>".into(), "x".into(), Mode::Icmp, 1000, false);
        t.path_len = Some(1);
        let a = now_ms() / MINUTE * MINUTE - 5 * MINUTE;
        for i in 0..120 {
            t.dest.push(a + i * 1000, if i == 70 { LOST } else { 5000 });
        }
        let c = csv_text(&t, a, a + 2 * MINUTE);
        assert_eq!(c.lines().count(), 3, "{c}");
        assert!(c.lines().nth(2).unwrap().contains(",target,,60,1,5.00"), "{c}");
        let dest = t.dest.stats(a, a + 2 * MINUTE);
        let input = crate::diagnose::Input { dest, link_up: true, ever_replied: true, ..Default::default() };
        let s = Snapshot { hops: vec![], dest, verdict: crate::diagnose::run(&input), input };
        let h = html_text(&t, &s, a, a + 2 * MINUTE);
        assert!(h.contains("&lt;b&gt;Uji") && !h.contains("<b>Uji") && h.ends_with("</html>") && !h.contains("NaN"));
    }
}
