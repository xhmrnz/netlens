//! Mesin diagnosis: mengubah angka per hop menjadi kesimpulan yang bisa dimengerti.
//!
//! Prinsip utamanya: loss atau latensi tinggi di hop tengah hanya berarti masalah bila
//! berlanjut sampai ke target. Router sering membatasi balasan ping untuk dirinya sendiri
//! padahal trafik yang lewat tidak terganggu. Karena itu setiap hop dinilai dengan nilai
//! terkecil dari hop itu sampai target ("nilai efektif"), bukan angka mentahnya.

use crate::lang::num;
use crate::model::Mode;
use crate::{t, tf};
use crate::names::{HostInfo, is_public};
use crate::stats::Stats;
use std::net::IpAddr;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Level {
    #[default]
    Unknown,
    Good,
    Warning,
    Serious,
    Critical,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seg {
    Local,
    Isp,
    Transit,
    Target,
}

#[derive(Clone, Debug, Default)]
pub struct HopIn {
    pub addr: Option<IpAddr>,
    pub info: HostInfo,
    pub stats: Stats,
    /// Seberapa jauh loss hop ini naik bersamaan dengan loss di target (0 = tidak terkait, 1 = seirama).
    pub tied: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct Input {
    pub hops: Vec<HopIn>,
    pub dest: Stats,
    pub dest_addr: Option<IpAddr>,
    pub dest_info: HostInfo,
    pub mode: Option<Mode>,
    pub link_up: bool,
    pub wifi_dbm: Option<i32>,
    /// Jumlah probe hilang berturut-turut saat ini.
    pub losing_now: u32,
    pub ever_replied: bool,
    pub intercepted: bool,
    pub paused: bool,
    pub resolve_error: Option<crate::names::NoAddress>,
    /// Korelasi latensi dengan trafik komputer ini (-1..1) dan puncak trafiknya (Mbps).
    pub load: Option<(f32, f32)>,
    /// Target lain yang dipantau pada saat yang sama: (yang juga bermasalah, total).
    pub peers: (u32, u32),
}

#[derive(Clone, Debug)]
pub struct SegState {
    pub seg: Seg,
    pub label: String,
    pub level: Level,
    /// Tambahan latensi yang disumbangkan bagian ini.
    pub added_ms: f32,
    pub responding: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    None,
    Culprit(String),
    Harmless(String),
}

#[derive(Clone, Debug, Default)]
pub struct Verdict {
    pub level: Level,
    pub headline: String,
    pub detail: String,
    pub advice: Vec<String>,
    pub segs: Vec<SegState>,
    pub notes: Vec<Note>,
    pub hop_seg: Vec<Seg>,
}

struct Eff {
    loss: f32,
    p50: f32,
}

pub fn fmt_ms(v: f32) -> String {
    let s = if v < 10.0 { format!("{v:.1}") } else { format!("{v:.0}") };
    format!("{} ms", num(s))
}

pub fn fmt_pct(v: f32) -> String {
    let s = if v == 0.0 || v >= 10.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{}%", num(s))
}

pub fn segments(i: &Input) -> Vec<Seg> {
    // Alamat yang punya pemilik (ASN) pasti berada di internet.
    let public = |a: IpAddr, info: &HostInfo| is_public(a) || info.asn.is_some();
    let dest_private = i.dest_addr.is_some_and(|a| !public(a, &i.dest_info));
    let (mut cur, mut isp_asn, mut seen_public) = (Seg::Local, None, false);
    i.hops
        .iter()
        .map(|h| {
            if let (Some(a), false) = (h.addr, dest_private) {
                let cgnat = matches!(a, IpAddr::V4(v) if v.octets()[0] == 100 && !is_public(a));
                if public(a, &h.info) {
                    if !seen_public {
                        (seen_public, isp_asn, cur) = (true, h.info.asn, Seg::Isp);
                    } else if h.info.asn.is_some() && h.info.asn == i.dest_info.asn {
                        cur = Seg::Target;
                    } else if cur != Seg::Target && h.info.asn.is_some() && h.info.asn != isp_asn {
                        cur = Seg::Transit;
                    }
                } else if cgnat && cur == Seg::Local {
                    cur = Seg::Isp;
                }
            }
            cur
        })
        .collect()
}

fn seg_label(seg: Seg, i: &Input, segs: &[Seg]) -> String {
    let org = |s: Seg| {
        i.hops.iter().zip(segs).filter(|(_, x)| **x == s).find_map(|(h, _)| h.info.org.clone())
    };
    match seg {
        Seg::Local => t!("Local network", "Jaringan lokal").into(),
        Seg::Isp => org(seg).unwrap_or_else(|| t!("Internet provider", "Penyedia internet").into()),
        Seg::Transit => org(seg).unwrap_or_else(|| "Internet".into()),
        Seg::Target => i.dest_info.org.clone().unwrap_or_else(|| "Target".into()),
    }
}

fn seg_place(seg: Seg) -> &'static str {
    match seg {
        Seg::Local => t!("in the local network", "di jaringan lokal"),
        Seg::Isp => t!("at the internet provider (ISP)", "di penyedia internet (ISP)"),
        Seg::Transit => t!("on the internet path between providers", "di jalur internet antar-penyedia"),
        Seg::Target => t!("on the target's side", "di sisi target"),
    }
}

fn seg_advice(seg: Seg, i: &Input) -> Vec<String> {
    let mut v = Vec::new();
    match seg {
        Seg::Local => {
            if i.wifi_dbm.is_some() {
                v.push(t!("Move closer to the Wi-Fi access point or use a LAN cable, then compare.", "Coba dekatkan ke titik Wi-Fi atau pakai kabel LAN, lalu bandingkan.").into());
            } else {
                v.push(t!("Check the LAN cable, the switch port, and the router or firewall at this site.", "Periksa kabel LAN, port switch, dan router/firewall di lokasi ini.").into());
            }
            v.push(t!("If many people are affected, check the load on the main router or switch.", "Bila banyak orang mengalaminya, periksa beban router atau switch utama.").into());
        }
        Seg::Isp => {
            v.push(t!("Save the report and send it to your internet provider as evidence.", "Simpan laporan lalu kirim ke penyedia internet Anda sebagai bukti.").into());
        }
        Seg::Transit => {
            v.push(t!("This is outside your control. Report it to your ISP; they may be able to change the route.", "Masalah di luar kendali Anda. Laporkan ke ISP; mereka bisa mengalihkan rute.").into());
        }
        Seg::Target => {
            v.push(t!("Contact whoever runs the target server, or check its load and network.", "Hubungi pengelola server target, atau cek beban dan jaringan server itu.").into());
        }
    }
    v
}

pub fn run(i: &Input) -> Verdict {
    let hop_seg = segments(i);
    let eff = effective(i);
    let d = &i.dest;
    let dest_eff = Eff { loss: d.loss(), p50: d.p50 };

    let mut v = Verdict { hop_seg: hop_seg.clone(), notes: vec![Note::None; i.hops.len()], ..Default::default() };

    // Sumbangan tiap bagian jalur.
    let mut order: Vec<Seg> = hop_seg.clone();
    order.dedup();
    if order.last() != Some(&Seg::Target) {
        order.push(Seg::Target);
    }
    let mut prev_ms = 0.0f32;
    for &seg in &order {
        let last = if seg == Seg::Target {
            Some(&dest_eff)
        } else {
            hop_seg.iter().rposition(|&s| s == seg).and_then(|k| eff[..=k].iter().rev().flatten().next())
        };
        let responding = if seg == Seg::Target {
            d.ok() > 0
        } else {
            i.hops.iter().zip(&hop_seg).any(|(h, s)| *s == seg && h.stats.ok() > 0)
        };
        let ms = last.map_or(prev_ms, |e| e.p50.max(prev_ms));
        v.segs.push(SegState {
            seg,
            label: seg_label(seg, i, &hop_seg),
            level: if responding { Level::Good } else { Level::Unknown },
            added_ms: ms - prev_ms,
            responding,
        });
        prev_ms = ms;
    }

    // Catatan untuk hop yang tampak buruk tetapi tidak berpengaruh.
    for (k, h) in i.hops.iter().enumerate() {
        let s = &h.stats;
        if s.n < 5 || d.ok() == 0 {
            continue;
        }
        v.notes[k] = match &eff[k] {
            _ if s.ok() == 0 => Note::Harmless(t!("This router simply does not answer pings. Traffic still passes.", "Router ini memang tidak menjawab ping. Trafik tetap lewat.").into()),
            Some(e) if s.loss() > e.loss + 5.0 && s.lost >= 2 => Note::Harmless(tf!(
                "The {} loss here is only this router limiting its ping replies. Packets to the target still get through.", "Loss {} di sini hanya pembatasan balasan ping. Paket ke target tetap lolos.",
                fmt_pct(s.loss())
            )),
            Some(e) if s.p50 > e.p50 + 10.0 => {
                Note::Harmless(t!("This router is slow to answer pings, but it does not slow down traffic.", "Router ini lambat membalas ping, tetapi tidak memperlambat trafik.").into())
            }
            _ => Note::None,
        };
    }

    conclude(i, &eff, &hop_seg, &mut v);
    v
}

/// Nilai efektif per hop: minimum dari hop itu sampai target, mengabaikan hop yang diam.
fn effective(i: &Input) -> Vec<Option<Eff>> {
    let d = &i.dest;
    let (mut loss, mut p50) = if d.ok() > 0 { (d.loss(), d.p50) } else { (100.0, f32::MAX) };
    let mut out: Vec<Option<Eff>> = Vec::with_capacity(i.hops.len());
    for h in i.hops.iter().rev() {
        out.push((h.stats.ok() > 0).then(|| {
            loss = loss.min(h.stats.loss());
            p50 = p50.min(h.stats.p50);
            Eff { loss, p50 }
        }));
    }
    out.reverse();
    out
}

/// Tandai bagian dan hop tempat masalah bermula, lalu kembalikan bagiannya.
fn blame(v: &mut Verdict, hop_seg: &[Seg], origin: Option<usize>, level: Level, why: String) -> Seg {
    let seg = origin.map_or(Seg::Target, |k| hop_seg[k]);
    if let Some(s) = v.segs.iter_mut().find(|s| s.seg == seg) {
        s.level = level;
    }
    if let Some(k) = origin {
        v.notes[k] = Note::Culprit(why);
    }
    seg
}

fn conclude(i: &Input, eff: &[Option<Eff>], hop_seg: &[Seg], v: &mut Verdict) {
    let d = &i.dest;
    let direct = i.hops.is_empty();
    let set = |v: &mut Verdict, l: Level, h: &str, t: String, a: Vec<String>| {
        (v.level, v.headline, v.detail, v.advice) = (l, h.to_string(), t, a);
    };

    if let Some(e) = &i.resolve_error {
        return set(v, Level::Critical, t!("Target address not found", "Alamat target tidak ditemukan"), format!("{e}."), vec![
            t!("Check the spelling, or try the IP address instead.", "Periksa ejaan alamatnya, atau coba pakai alamat IP langsung.").into(),
        ]);
    }
    if !i.link_up && d.ok() == 0 {
        return set(v, Level::Critical, t!("This PC is not connected to a network", "Komputer ini tidak terhubung ke jaringan"),
            t!("No network adapter has a way out.", "Tidak ada adapter jaringan yang punya jalur keluar.").into(),
            vec![t!("Check the LAN cable or the Wi-Fi connection.", "Periksa kabel LAN atau sambungan Wi-Fi.").into()]);
    }
    if i.paused && d.n == 0 {
        return set(v, Level::Unknown, t!("Monitoring is paused", "Pemantauan dijeda"), t!("There is no data in this time range.", "Tidak ada data pada rentang waktu ini.").into(), vec![]);
    }
    if d.n < 3 {
        return set(v, Level::Unknown, t!("Collecting data", "Mengumpulkan data"), t!("The first results appear in a few seconds.", "Hasil pertama muncul dalam beberapa detik.").into(), vec![]);
    }
    if i.intercepted {
        return set(v, Level::Warning, t!("These TCP numbers are not from the target", "Angka TCP ini bukan dari target"),
            t!("Something on the path (a firewall, proxy, or antivirus) answers the connection, not the target. \
                The latency shown only reaches that device.",
                "Koneksi dijawab oleh perantara di jalur (firewall, proxy, atau antivirus), bukan oleh target. \
                Latensi yang tampil hanya sampai perantara itu.").into(),
            vec![t!("Use Ping mode to measure the real distance to the target.", "Pakai mode Ping untuk mengukur jarak sebenarnya ke target.").into()]);
    }

    // Target sama sekali tidak menjawab.
    if d.ok() == 0 {
        let last = i.hops.iter().rposition(|h| h.stats.ok() > 0);
        if !i.ever_replied && (last.is_some() || direct) {
            let tcp = matches!(i.mode, Some(Mode::Tcp(_)));
            let what = if tcp { t!("on this TCP port", "port TCP ini") } else { t!("a ping", "ping") };
            let path = match last {
                Some(k) => tf!("The path works up to hop {}, but the target", "Jalur menuju target hidup sampai hop {}, tetapi target", k + 1),
                None => t!("The target", "Target").to_string(),
            };
            return set(v, Level::Warning, t!("The target does not answer", "Target tidak menjawab"),
                tf!("{path} has never answered {what}. It may be blocked, the address may be wrong, or the server may be off.", "{path} belum pernah menjawab {what}. Mungkin memang diblokir, alamatnya salah, atau servernya mati."),
                vec![if tcp { t!("Try another port or Ping mode.", "Coba port lain atau mode Ping.") } else { t!("Try TCP mode, for example port 443.", "Coba ganti ke mode TCP, misalnya port 443.") }.into()]);
        }
        for s in &mut v.segs {
            s.level = if s.responding { Level::Good } else { Level::Critical };
        }
        let (text, seg) = match last {
            Some(k) => {
                let next = hop_seg.get(k + 1).copied().unwrap_or(Seg::Target);
                (tf!("The path works up to hop {}, then breaks {}.", "Jalur masih hidup sampai hop {}, setelah itu terputus {}.", k + 1, seg_place(next)), next)
            }
            None if direct => (t!("The target is on the same network but does not answer.", "Target ada di jaringan yang sama tetapi tidak menjawab.").into(), Seg::Target),
            None => (t!("No device on the path answers, not even the nearest router.", "Tidak ada satu pun perangkat di jalur yang menjawab, termasuk router terdekat.").into(), Seg::Local),
        };
        return set(v, Level::Critical, t!("Connection to the target is down", "Koneksi ke target terputus"), text, seg_advice(seg, i));
    }
    if i.losing_now >= 3 {
        let last = i.hops.iter().rposition(|h| h.stats.ok() > 0);
        v.segs.last_mut().unwrap().level = Level::Critical;
        return set(v, Level::Critical, t!("The target just stopped answering", "Target baru saja berhenti menjawab"),
            tf!("The last {} pings got no reply.{}", "{} ping terakhir tidak dibalas.{}", i.losing_now,
                if last.is_none() && !direct { t!(" The nearest router is not answering either.", " Router terdekat juga tidak menjawab.") } else { "" }),
            vec![t!("Wait a moment; the location of the break is recorded in the event list.", "Tunggu sebentar; lokasi putusnya dicatat di daftar kejadian.").into()]);
    }

    // Loss yang benar-benar sampai ke target.
    let (loss, sure) = (d.loss(), d.loss_lower());
    let lvl = if sure >= 5.0 {
        Level::Critical
    } else if sure >= 1.0 {
        Level::Serious
    } else if sure >= 0.2 && d.lost >= 2 {
        Level::Warning
    } else {
        Level::Good
    };
    if lvl > Level::Good {
        // Router yang memang membatasi balasan ping punya loss sendiri yang jauh lebih besar daripada
        // loss di target. Angkanya baru menjadi bukti bila naiknya bersamaan dengan loss di target.
        let unclear = |k: usize| {
            i.hops[k].stats.loss() > loss * 2.0 + 2.0 && i.hops[k].tied.is_none_or(|t| t < 0.5)
        };
        let reaches = |k: usize| eff[k].as_ref().is_some_and(|e| e.loss >= loss * 0.5);
        let origin = (0..eff.len()).find(|&k| reaches(k) && !unclear(k));
        let skipped = (0..origin.unwrap_or(eff.len())).rfind(|&k| reaches(k));
        let seg = blame(v, hop_seg, origin, lvl, tf!("Loss starts here and continues to the target ({}).", "Loss mulai di sini dan berlanjut sampai target ({}).", fmt_pct(loss)));
        let head = if lvl == Level::Warning { t!("Some packet loss", "Ada sedikit paket hilang") } else { t!("Heavy packet loss", "Banyak paket hilang") };
        let (place, mut advice) = if direct {
            match i.peers {
                (b, n) if n > 0 && b == n => (
                    t!("All other targets are losing packets too, so the cause is on this PC's side.", "Semua target lain juga kehilangan paket, jadi penyebabnya ada di sisi komputer ini.").to_string(),
                    seg_advice(Seg::Local, i),
                ),
                (0, n) if n > 0 => (
                    t!("Other targets are fine, so the cause is this server or the network near it.", "Target lain normal, jadi penyebabnya ada di server ini atau jaringan di dekatnya.").to_string(),
                    vec![t!("Check that server's load, cable, and switch port.", "Periksa beban server, kabel, dan port switch server itu.").into()],
                ),
                _ => (
                    t!("The target is on the same network as this PC, so the cause is the cable, the switch, the Wi-Fi, or that server.", "Target satu jaringan dengan komputer ini, jadi penyebabnya kabel, switch, Wi-Fi, atau server itu.").to_string(),
                    vec![t!("Add another target on the same network to find out which side is at fault.", "Tambahkan target lain di jaringan yang sama untuk memastikan sisi mana yang bermasalah.").into()],
                ),
            }
        } else {
            let at = origin.map_or(t!("right at the target", "tepat di target").to_string(), |k| tf!("starting at hop {}", "mulai hop {}", k + 1));
            let hedge = skipped.map_or(String::new(), |k| {
                tf!(" Hop {} limits its ping replies, so it is not used as evidence.", " Hop {} membatasi balasan ping, jadi tidak ikut dijadikan bukti.", k + 1)
            });
            (tf!("The problem is {}, {at}.{hedge}", "Masalahnya {}, {at}.{hedge}", seg_place(seg)), seg_advice(seg, i))
        };
        if seg == Seg::Local && i.wifi_dbm.is_some_and(|s| s < -70) {
            advice.insert(0, tf!("The Wi-Fi signal is weak ({} dBm). This is the most likely cause.", "Sinyal Wi-Fi lemah ({} dBm). Ini penyebab yang paling mungkin.", i.wifi_dbm.unwrap_or(0)));
        }
        return set(v, lvl, head, tf!("{} of {} pings lost ({}). {place}", "{} dari {} ping hilang ({}). {place}", d.lost, d.n, fmt_pct(loss)), advice);
    }

    // Latensi naik dibanding kondisi terbaiknya sendiri.
    let excess = d.p50 - d.min;
    let spiky = d.p95 - d.p50 > 50f32.max(d.p50);
    let slow = excess > 30f32.max(d.min * 0.5);
    if slow || d.jitter > 30.0 || spiky {
        let lvl = if excess > 100.0 || d.jitter > 60.0 { Level::Serious } else { Level::Warning };
        // Kelebihan latensi dihitung dengan cara yang sama: harus bertahan sampai target.
        let measure = |s: &Stats| if slow { s.p50 - s.min } else { s.p95 - s.p50 };
        let total = measure(d);
        let mut low = total;
        let mut origin = None;
        for (k, h) in i.hops.iter().enumerate().rev() {
            if h.stats.ok() == 0 {
                continue;
            }
            low = low.min(measure(&h.stats));
            if low >= total * 0.5 {
                origin = Some(k);
            } else {
                break;
            }
        }
        let seg = blame(v, hop_seg, origin, lvl, t!("The rise in latency first shows here.", "Kenaikan latensi mulai terlihat di sini.").into());
        let head = if slow { t!("The connection is slow", "Koneksi sedang lambat") } else { t!("Latency is unstable", "Latensi tidak stabil") };
        let what = if slow {
            tf!("Latency can be as low as {}, but is now {}.", "Latensi biasanya bisa {}, sekarang {}.", fmt_ms(d.min), fmt_ms(d.p50))
        } else {
            tf!("Usually {}, but it often spikes to {}.", "Umumnya {}, tetapi sering melonjak sampai {}.", fmt_ms(d.p50), fmt_ms(d.p95))
        };
        if let Some((c, mbps)) = i.load
            && c > 0.5
            && mbps > 1.0
        {
            return set(v, lvl, head,
                tf!("{what} The rise happens together with this PC's own traffic (peak {mbps:.0} Mbps).", "{what} Lonjakannya terjadi bersamaan dengan trafik komputer ini (puncak {mbps:.0} Mbps)."),
                vec![t!("The connection is fully used. Pause downloads, uploads, or cloud sync and see if it helps.", "Koneksi sedang penuh dipakai. Jeda unduhan, unggahan, atau sinkronisasi cloud lalu lihat hasilnya.").into()]);
        }
        let place = if direct { String::new() } else { tf!(" The source is {}.", " Sumbernya {}.", seg_place(seg)) };
        return set(v, lvl, head, format!("{what}{place}"), seg_advice(seg, i));
    }

    if d.p50 > 200.0 {
        return set(v, Level::Warning, t!("Stable, but far away", "Stabil, tetapi jauh"),
            tf!("Latency is {} and steady. This is usually due to the distance to the server, not a fault.", "Latensi {} dan tidak berubah-ubah. Ini biasanya karena jarak ke server, bukan gangguan.", fmt_ms(d.p50)),
            vec![t!("Choose a closer server if there is one.", "Pilih server yang lebih dekat bila ada.").into()]);
    }
    let noisy = v.notes.iter().any(|n| matches!(n, Note::Harmless(_)));
    let mut t = if d.lost == 0 {
        tf!("No loss in {} pings, latency {}.", "Tidak ada paket hilang dari {} ping, latensi {}.", d.n, fmt_ms(d.p50))
    } else {
        tf!("{} of {} pings lost, not enough to call it a problem. Latency {}.", "{} dari {} ping hilang, belum cukup untuk disebut gangguan. Latensi {}.", d.lost, d.n, fmt_ms(d.p50))
    };
    if noisy {
        t.push_str(t!(" Loss at the middle hops can be ignored.", " Angka merah di hop tengah bisa diabaikan."));
    }
    set(v, Level::Good, t!("The connection is healthy", "Koneksi sehat"), t, vec![]);
}

/// Perkiraan kelayakan untuk kegiatan sehari-hari.
pub fn suitability(s: &Stats) -> [(&'static str, Level); 4] {
    let grade = |loss: [f32; 2], p95: [f32; 2], jit: [f32; 2]| {
        // Pakai loss yang sudah pasti, supaya satu ping hilang di awal tidak langsung memvonis.
        let lost = if s.lost < 2 { 0.0 } else { s.loss_lower() };
        if s.ok() == 0 {
            Level::Critical
        } else if lost <= loss[0] && s.p95 <= p95[0] && s.jitter <= jit[0] {
            Level::Good
        } else if lost <= loss[1] && s.p95 <= p95[1] && s.jitter <= jit[1] {
            Level::Warning
        } else {
            Level::Critical
        }
    };
    [
        (t!("Video calls", "Rapat video"), grade([1.0, 3.0], [150.0, 300.0], [30.0, 50.0])),
        ("Remote desktop", grade([1.0, 3.0], [100.0, 200.0], [30.0, 60.0])),
        (t!("Online games", "Game online"), grade([0.5, 2.0], [60.0, 120.0], [10.0, 25.0])),
        ("Streaming", grade([2.0, 5.0], [400.0, 800.0], [100.0, 200.0])),
    ]
}

/// Korelasi Pearson.
pub fn correlation(a: &[f32], b: &[f32]) -> Option<f32> {
    let n = a.len().min(b.len());
    if n < 30 {
        return None;
    }
    let mean = |x: &[f32]| x[..n].iter().sum::<f32>() / n as f32;
    let (ma, mb) = (mean(a), mean(b));
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for k in 0..n {
        let (x, y) = (a[k] - ma, b[k] - mb);
        sab += x * y;
        saa += x * x;
        sbb += y * y;
    }
    (saa > 0.0 && sbb > 0.0).then(|| sab / (saa * sbb).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(n: u32, lost: u32, min: f32, p50: f32, p95: f32, jitter: f32) -> Stats {
        Stats { n, lost, min, avg: p50, p50, p95, max: p95, jitter }
    }
    fn hop(ip: &str, asn: Option<u32>, stats: Stats) -> HopIn {
        HopIn { addr: Some(ip.parse().unwrap()), info: HostInfo { asn, ..Default::default() }, stats, tied: None }
    }
    fn silent() -> HopIn {
        HopIn { stats: st(300, 300, 0.0, 0.0, 0.0, 0.0), ..Default::default() }
    }
    /// Rute yang bentuknya seperti rute nyata: LAN, ISP (sebagian beralamat privat), Cloudflare.
    fn path(hops: Vec<HopIn>, dest: Stats) -> Input {
        Input {
            hops,
            dest,
            dest_addr: Some("1.1.1.1".parse().unwrap()),
            dest_info: HostInfo { asn: Some(13335), ..Default::default() },
            mode: Some(Mode::Icmp),
            link_up: true,
            ever_replied: true,
            ..Default::default()
        }
    }
    fn ok(ms: f32) -> Stats {
        st(300, 0, ms * 0.9, ms, ms * 1.2, 1.0)
    }
    fn lossy(ms: f32, lost: u32) -> Stats {
        Stats { lost, ..ok(ms) }
    }

    #[test]
    fn segments_follow_owner_not_private_ranges() {
        let i = path(vec![
            hop("192.168.1.1", None, ok(3.0)),
            hop("8.8.4.4", Some(1), ok(5.0)),
            hop("10.0.0.2", None, ok(5.0)),
            hop("9.9.9.9", Some(2), ok(12.0)),
            hop("162.158.43.45", Some(13335), ok(9.0)),
        ], ok(7.0));
        assert_eq!(segments(&i), [Seg::Local, Seg::Isp, Seg::Isp, Seg::Transit, Seg::Target]);
    }

    #[test]
    fn mid_hop_loss_alone_is_harmless() {
        let i = path(vec![hop("192.168.1.1", None, ok(3.0)), hop("8.8.4.4", Some(1), lossy(5.0, 150)), silent()], ok(7.0));
        let v = run(&i);
        assert_eq!(v.level, Level::Good, "{v:?}");
        assert!(matches!(&v.notes[1], Note::Harmless(s) if s.contains("50%")));
        assert!(matches!(v.notes[2], Note::Harmless(_)));
    }

    #[test]
    fn loss_that_continues_is_blamed_on_first_hop() {
        let i = path(vec![
            hop("192.168.1.1", None, ok(3.0)),
            hop("8.8.4.4", Some(1), lossy(5.0, 30)),
            silent(),
            hop("162.158.43.45", Some(13335), lossy(9.0, 33)),
        ], lossy(9.0, 28));
        let v = run(&i);
        assert_eq!(v.level, Level::Critical);
        assert!(matches!(v.notes[1], Note::Culprit(_)), "{:?}", v.notes);
        assert!(v.detail.contains("ISP"), "{}", v.detail);
        assert_eq!(v.segs.iter().find(|s| s.seg == Seg::Isp).unwrap().level, Level::Critical);
        assert_eq!(v.segs[0].level, Level::Good);
    }

    #[test]
    fn rate_limited_router_is_not_blamed_for_a_fault_behind_it() {
        // Router lokal selalu kehilangan ~30% balasan; gangguan sebenarnya mulai di ISP.
        let mut i = path(vec![
            hop("192.168.1.1", None, lossy(3.0, 90)),
            hop("8.8.4.4", Some(1), lossy(5.0, 12)),
        ], lossy(9.0, 12));
        i.hops[0].tied = Some(0.05);
        let v = run(&i);
        assert!(matches!(v.notes[1], Note::Culprit(_)), "{v:?}");
        assert!(v.detail.contains("ISP") && v.detail.contains("Hop 1 membatasi"), "{}", v.detail);
        // Bila loss-nya seirama dengan target, router itulah sumbernya.
        i.hops[0].tied = Some(0.9);
        assert!(matches!(run(&i).notes[0], Note::Culprit(_)));
    }

    #[test]
    fn local_loss_mentions_weak_wifi() {
        let mut i = path(vec![hop("192.168.1.1", None, lossy(3.0, 30))], lossy(9.0, 30));
        i.wifi_dbm = Some(-78);
        let v = run(&i);
        assert!(v.detail.contains("jaringan lokal"));
        assert!(v.advice[0].contains("Wi-Fi lemah"));
    }

    #[test]
    fn one_lost_ping_is_not_an_alarm() {
        let v = run(&path(vec![], st(60, 1, 5.0, 6.0, 8.0, 1.0)));
        assert_eq!(v.level, Level::Good, "{v:?}");
    }

    #[test]
    fn lan_target_uses_peers_to_pick_a_side() {
        let mut i = path(vec![], lossy(5.0, 20));
        i.dest_addr = Some("192.168.1.10".parse().unwrap());
        i.peers = (0, 2);
        assert!(run(&i).detail.contains("server ini"));
        i.peers = (2, 2);
        assert!(run(&i).detail.contains("sisi komputer ini"));
        i.peers = (0, 0);
        assert!(run(&i).advice[0].contains("Tambahkan target lain"));
    }

    #[test]
    fn slow_link_under_load_is_explained() {
        let busy = |ms: f32| st(300, 0, ms, ms + 80.0, ms + 200.0, 20.0);
        let mut i = path(vec![hop("192.168.1.1", None, ok(1.0)), hop("8.8.4.4", Some(1), busy(5.0))], busy(9.0));
        let v = run(&i);
        assert!(v.level >= Level::Warning && v.detail.contains("ISP"), "{v:?}");
        assert!(matches!(v.notes[1], Note::Culprit(_)));
        i.load = Some((0.8, 45.0));
        assert!(run(&i).advice[0].contains("penuh dipakai"));
    }

    #[test]
    fn outage_location() {
        let dead = st(100, 100, 0.0, 0.0, 0.0, 0.0);
        let v = run(&path(vec![hop("192.168.1.1", None, ok(2.0)), hop("8.8.4.4", Some(1), dead)], dead));
        assert_eq!(v.level, Level::Critical);
        assert!(v.detail.contains("hop 1") && v.detail.contains("ISP"), "{}", v.detail);
        let v = run(&path(vec![hop("192.168.1.1", None, dead)], dead));
        assert!(v.detail.contains("router terdekat"));
    }

    #[test]
    fn silent_target_is_not_called_an_outage() {
        let mut i = path(vec![hop("192.168.1.1", None, ok(2.0))], st(50, 50, 0.0, 0.0, 0.0, 0.0));
        i.ever_replied = false;
        let v = run(&i);
        assert_eq!(v.level, Level::Warning);
        assert!(v.advice[0].contains("TCP"));
    }

    #[test]
    fn far_but_steady_is_distance() {
        assert_eq!(run(&path(vec![], st(300, 0, 238.0, 240.0, 245.0, 2.0))).headline, "Stabil, tetapi jauh");
    }

    #[test]
    fn added_latency_sums_to_total() {
        let i = path(vec![
            hop("192.168.1.1", None, ok(3.0)),
            hop("8.8.4.4", Some(1), ok(80.0)),
            hop("162.158.43.45", Some(13335), ok(9.0)),
        ], ok(7.0));
        let v = run(&i);
        let sum: f32 = v.segs.iter().map(|s| s.added_ms).sum();
        assert!((sum - 7.0).abs() < 0.01, "{sum}");
        assert!(matches!(v.notes[1], Note::Harmless(_)), "80 ms hanya di router itu sendiri");
    }

    #[test]
    fn suitability_agrees_with_verdict_on_thin_evidence() {
        let s = st(26, 1, 5.0, 7.0, 19.0, 5.0);
        assert!(suitability(&s).iter().all(|x| x.1 == Level::Good));
        let s = Stats { n: 600, lost: 60, ..s };
        assert_eq!(suitability(&s)[0].1, Level::Critical);
    }

    #[test]
    fn correlation_basics() {
        let a: Vec<f32> = (0..50).map(|x| x as f32).collect();
        let b: Vec<f32> = a.iter().map(|x| -2.0 * x).collect();
        assert!((correlation(&a, &a).unwrap() - 1.0).abs() < 1e-3);
        assert!((correlation(&a, &b).unwrap() + 1.0).abs() < 1e-3);
        assert!(correlation(&a[..10], &b[..10]).is_none());
    }
}
