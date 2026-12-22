pub mod chart;
pub mod theme;

use crate::Core;
use crate::diagnose::{HopIn, Level, Note, Seg, fmt_ms, fmt_pct, suitability};
use crate::link::LinkKind;
use crate::model::{Event, EventKind, Mode, Target};
use crate::notify::Tray;
use crate::stats::{Col, MINUTE, RAW_KEEP, now_ms};
use crate::store::Msg;
use crate::view::{Snapshot, peers, selected_or_first, snapshot};
use chart::{GUTTER, Timeline, date_clock, describe, duration, rate};
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, FontId, Frame, Key, Layout, Margin, Painter, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use theme::{Pal, bold, fade, font, ico, icons, level_icon};

const RANGES: [(&str, i64); 7] = [
    ("5 mnt", 5 * MINUTE), ("15 mnt", 15 * MINUTE), ("1 jam", 60 * MINUTE), ("6 jam", 360 * MINUTE),
    ("24 jam", 1440 * MINUTE), ("7 hari", 7 * 1440 * MINUTE), ("30 hari", 30 * 1440 * MINUTE),
];
const INTERVALS: [(&str, u32); 7] = [
    ("0,1 detik", 100), ("0,25 detik", 250), ("0,5 detik", 500), ("1 detik", 1000), ("2,5 detik", 2500), ("5 detik", 5000), ("15 detik", 15000),
];

/// Potret otomatis untuk pengujian tampilan: `--potret file.png detik`.
pub struct Shot {
    pub path: PathBuf,
    pub at: Instant,
    pub scroll: f32,
    sent: bool,
}

impl Shot {
    pub fn new(path: PathBuf, secs: u64, scroll: f32) -> Self {
        Shot { path, at: Instant::now() + Duration::from_secs(secs), scroll, sent: false }
    }
}

struct Cache {
    key: (i64, i64, i64, usize),
    at: Instant,
    snap: Snapshot,
    cols: Vec<Col>,
    hop_cols: Vec<Vec<Col>>,
    events: Vec<Event>,
    interval: i64,
}

pub struct App {
    core: Option<Core>,
    tray: Tray,
    sel: i64,
    range: i64,
    /// Akhir rentang yang dilihat; `None` = mengikuti waktu sekarang.
    end: Option<i64>,
    input: String,
    input_error: Option<String>,
    cache: Option<Cache>,
    hist_req: (i64, i64, i64),
    hover: Option<i64>,
    toast: Option<(String, Option<PathBuf>, Instant)>,
    confirm_delete: bool,
    settings_open: bool,
    port_text: String,
    shot: Option<Shot>,
    saved: Receiver<Result<PathBuf, String>>,
    saved_tx: std::sync::mpsc::Sender<Result<PathBuf, String>>,
}

fn fit(p: &Painter, pos: Pos2, anchor: Align2, s: &str, f: FontId, col: Color32, w: f32) -> Rect {
    let mut job = LayoutJob::simple_singleline(s.to_string(), f, col);
    job.wrap = TextWrapping::truncate_at_width(w.max(10.0));
    let g = p.layout_job(job);
    let r = anchor.anchor_size(pos, g.size());
    p.galley(r.min, g, col);
    r
}

fn icon_text(ic: char, s: &str, col: Color32) -> LayoutJob {
    let mut j = LayoutJob::default();
    j.append(&ic.to_string(), 0.0, TextFormat { font_id: icons(12.5), color: col, valign: Align::Center, ..Default::default() });
    if !s.is_empty() {
        j.append(s, 7.0, TextFormat { font_id: font(13.5), color: col, valign: Align::Center, ..Default::default() });
    }
    j
}

fn card(p: &Pal) -> Frame {
    Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(Margin::symmetric(16, 12))
}

fn png(path: &std::path::Path, img: &egui::ColorImage) -> Result<(), String> {
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut e = png::Encoder::new(std::io::BufWriter::new(f), img.resolution()[0] as u32, img.resolution()[1] as u32);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
    e.write_header().and_then(|mut w| w.write_image_data(&raw)).map_err(|e| e.to_string())
}

fn mode_text(m: Mode) -> String {
    match m {
        Mode::Icmp => "Ping".into(),
        Mode::Tcp(p) => format!("TCP {p}"),
    }
}

impl App {
    pub fn new(ctx: &egui::Context, core: Core, tray: Tray, shot: Option<Shot>) -> Self {
        theme::install_fonts(ctx);
        let s = core.shared.settings.read().clone();
        theme::apply(ctx, s.dark);
        let (saved_tx, saved) = channel();
        App {
            sel: selected_or_first(&core.shared, &s),
            core: Some(core),
            tray,
            range: s.range_ms,
            end: None,
            input: String::new(),
            input_error: None,
            cache: None,
            hist_req: (0, 0, 0),
            hover: None,
            toast: None,
            confirm_delete: false,
            settings_open: false,
            port_text: "443".into(),
            shot,
            saved,
            saved_tx,
        }
    }

    fn core(&self) -> &Core {
        self.core.as_ref().expect("core aktif selama jendela terbuka")
    }

    fn save_settings(&self) {
        let c = self.core();
        let s = {
            let mut s = c.shared.settings.write();
            (s.selected, s.range_ms) = (self.sel, self.range);
            s.clone()
        };
        let _ = c.store.send(Msg::Settings(s));
    }

    fn select(&mut self, id: i64) {
        self.sel = id;
        self.end = None;
        self.cache = None;
        self.save_settings();
    }

    fn add(&mut self) {
        let raw = self.input.trim().to_string();
        if raw.is_empty() {
            return;
        }
        let (host, mode) = crate::parse_target(&raw);
        if host.chars().any(|c| c.is_whitespace()) || host.is_empty() {
            self.input_error = Some("Isi satu alamat, tanpa spasi.".into());
            return;
        }
        let dup = self.core().shared.targets.read().iter().find_map(|t| {
            let t = t.read();
            (t.host.eq_ignore_ascii_case(&host) && t.mode == mode).then_some(t.id)
        });
        let id = dup.unwrap_or_else(|| self.core().add(&raw, &host, mode, 1000));
        self.input.clear();
        self.input_error = None;
        self.select(id);
    }

    /// Ubah target terpilih lalu simpan.
    fn edit(&mut self, f: impl FnOnce(&mut Target)) {
        let c = self.core();
        if let Some(t) = c.shared.find(self.sel) {
            let mut t = t.write();
            f(&mut t);
            t.version += 1;
            let _ = c.store.send(Msg::target(&t));
        }
        c.waker.wake();
        self.cache = None;
    }

    /// Rentang yang dilihat. Selama data belum memenuhi rentang pilihan, grafik mulai dari data pertama.
    fn window(&self) -> (i64, i64) {
        if let Some(end) = self.end {
            return (end - self.range, end);
        }
        let now = now_ms();
        let first = self.core().shared.find(self.sel).and_then(|t| t.read().dest.first_seen()).unwrap_or(now);
        let age = ((now - first) * 21 / 20).max(MINUTE);
        (now - self.range.min(age), now)
    }

    // ---------- Panel kiri ----------

    fn sidebar(&mut self, ui: &mut Ui, p: &Pal) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            logo(ui.painter(), r, p);
            ui.label(RichText::new("NetLens").font(bold(18.0)).color(p.ink));
            if self.core().demo {
                ui.label(RichText::new("data contoh").size(12.0).color(p.warn)).on_hover_text("Mode demo: tidak ada pengukuran");
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let w = ui.available_width() - 42.0;
            let e = ui.add_sized([w, 30.0], egui::TextEdit::singleline(&mut self.input).hint_text("google.com atau 10.0.0.5:443"));
            let enter = e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let b = ui.add_sized([34.0, 30.0], Button::new(RichText::new(ico::ADD).font(icons(13.0)))).on_hover_text("Tambah target");
            if enter || b.clicked() {
                self.add();
            }
        });
        if let Some(e) = &self.input_error {
            ui.label(RichText::new(e).color(p.bad).size(12.0));
        }
        ui.add_space(4.0);
        let list = self.core().shared.targets.read().clone();
        let mut pick = None;
        let foot = 118.0;
        ScrollArea::vertical().id_salt("targets").max_height(ui.available_height() - foot).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for t in &list {
                let t = t.read();
                if target_card(ui, p, &t, t.id == self.sel).clicked() {
                    pick = Some(t.id);
                }
            }
        });
        if let Some(id) = pick {
            self.select(id);
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(2.0);
            self.adapter(ui, p);
        });
    }

    fn adapter(&self, ui: &mut Ui, p: &Pal) {
        let l = self.core().shared.link.read().clone();
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 96.0), Sense::hover());
        let q = ui.painter();
        q.rect(r, 8.0, p.card, Stroke::new(1.0, p.border), StrokeKind::Inside);
        let x = r.left() + 12.0;
        let (ic, name) = match (l.up, l.kind) {
            (false, _) => (ico::ERR, "Tidak terhubung".to_string()),
            (_, LinkKind::Wifi) => (ico::WIFI, l.name.clone()),
            _ => (ico::ETH, l.name.clone()),
        };
        q.text(pos2(x, r.top() + 17.0), Align2::LEFT_CENTER, ic, icons(14.0), if l.up { p.ink } else { p.bad });
        fit(q, pos2(x + 22.0, r.top() + 17.0), Align2::LEFT_CENTER, &name, bold(13.0), p.ink, r.width() - 46.0);
        let mut info = Vec::new();
        if l.speed_bps > 0 && l.speed_bps < u64::MAX / 2 {
            info.push(rate(l.speed_bps as f32));
        }
        if let Some(d) = l.rssi {
            info.push(format!("sinyal {d} dBm ({})", if d >= -60 { "kuat" } else if d >= -70 { "cukup" } else { "lemah" }));
        }
        let gw = l.gateway.map_or("-".into(), |g| g.to_string());
        let ip = l.local.map_or("-".into(), |g| g.to_string());
        fit(q, pos2(x, r.top() + 37.0), Align2::LEFT_CENTER, &info.join(", "), font(12.0), p.ink2, r.width() - 24.0);
        fit(q, pos2(x, r.top() + 55.0), Align2::LEFT_CENTER, &format!("IP {ip}, router {gw}"), font(12.0), p.ink2, r.width() - 24.0);
        let (rx, tx) = l.history.back().map_or((0.0, 0.0), |s| (s.rx_bps, s.tx_bps));
        let y = r.top() + 77.0;
        q.circle_filled(pos2(x + 4.0, y), 4.0, p.blue);
        q.text(pos2(x + 14.0, y), Align2::LEFT_CENTER, format!("Unduh {}", rate(rx)), font(12.0), p.ink2);
        let x2 = r.center().x + 4.0;
        q.circle_filled(pos2(x2 + 4.0, y), 4.0, p.orange);
        q.text(pos2(x2 + 14.0, y), Align2::LEFT_CENTER, format!("Unggah {}", rate(tx)), font(12.0), p.ink2);
    }

    // ---------- Bagian utama ----------

    fn refresh(&mut self, width: f32) {
        let Some(tr) = self.core().shared.find(self.sel) else {
            self.cache = None;
            return;
        };
        let (from, to) = self.window();
        let t = tr.read();
        let n_max = ((width - GUTTER) / 2.0).clamp(60.0, 2000.0) as i64;
        let range = to - from;
        let step = (range / n_max).max(t.interval_ms as i64).max(50);
        let n = (range / step).max(1) as usize;
        let start = (to / step + 1) * step - n as i64 * step;
        let key = (self.sel, start, step, n);
        let fresh = Duration::from_millis(if self.end.is_some() { 1500 } else { 400 });
        if self.cache.as_ref().is_some_and(|c| c.key == key && c.at.elapsed() < fresh) {
            return;
        }
        // Detail per detik untuk masa lalu hanya ada di disk; minta bila belum dimuat.
        let need = t.dest.first_raw().unwrap_or(i64::MAX) > from;
        let (id, a, b) = self.hist_req;
        let want = need && range <= RAW_KEEP && !(id == self.sel && from >= a && to.min(b) == to.min(b).min(to) && to <= b);
        let sh = &self.core().shared;
        let link = sh.link.read().clone();
        let snap = snapshot(sh, &t, &link, from, to, self.end.is_none(), peers(sh, self.sel, from, to));
        let mut cols = vec![Col::default(); n];
        t.dest.columns(start, step, &mut cols, Some(&t.hist));
        let hn = (n / 3).max(1);
        let hstep = (n as i64 * step + hn as i64 - 1) / hn as i64;
        let hop_cols = t
            .mid_hops()
            .iter()
            .map(|h| (&h.series, None))
            .chain([(&t.dest, Some(&t.hist))])
            .map(|(s, hist)| {
                let mut c = vec![Col::default(); hn];
                s.columns(start, hstep, &mut c, hist);
                c
            })
            .collect();
        let events = t.events.iter().filter(|e| e.t < to && e.end.unwrap_or(to) >= from).cloned().collect();
        let interval = t.interval_ms as i64;
        drop(t);
        if want {
            let pad = range;
            let req = (self.sel, from - pad, to + if self.end.is_some() { pad } else { 10 * MINUTE });
            let _ = self.core().store.send(Msg::LoadRaw { target: req.0, from: req.1, to: req.2 });
            self.hist_req = req;
        }
        self.cache = Some(Cache { key, at: Instant::now(), snap, cols, hop_cols, events, interval });
    }

    #[allow(clippy::too_many_arguments)]
    fn header(&mut self, ui: &mut Ui, p: &Pal, name: &str, sub: &str, mode: Mode, interval: u32, paused: bool) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new(name).font(bold(20.0)).color(p.ink));
                ui.label(RichText::new(sub).color(p.ink2).size(12.5));
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(icon_text(ico::GEAR, "", p.ink)).on_hover_text("Setelan").clicked() {
                    self.settings_open = true;
                }
                if ui.button(icon_text(ico::DEL, "", p.ink)).on_hover_text("Hapus target").clicked() {
                    self.confirm_delete = true;
                }
                ui.menu_button(icon_text(ico::SAVE, "Simpan", p.ink), |ui| {
                    ui.set_min_width(230.0);
                    if ui.button("Laporan untuk ISP (HTML)").clicked() {
                        self.export(true);
                        ui.close();
                    }
                    if ui.button("Data per menit (CSV)").clicked() {
                        self.export(false);
                        ui.close();
                    }
                    if ui.button("Gambar jendela ini (PNG)").clicked() {
                        ui.close();
                        self.picture(ui.ctx(), None);
                    }
                });
                let (ic, s) = if paused { (ico::PLAY, "Lanjutkan") } else { (ico::PAUSE, "Jeda") };
                if ui.button(icon_text(ic, s, p.ink)).clicked() {
                    self.edit(|t| {
                        t.paused = !t.paused;
                        if !t.paused {
                            t.restart();
                            t.addr = None;
                        }
                    });
                }
                let label = INTERVALS.iter().find(|x| x.1 == interval).map_or(format!("{interval} ms"), |x| x.0.to_string());
                ui.menu_button(format!("Tiap {label}"), |ui| {
                    for (s, ms) in INTERVALS {
                        if ui.selectable_label(ms == interval, s).clicked() {
                            self.edit(|t| t.interval_ms = ms);
                            ui.close();
                        }
                    }
                });
                ui.menu_button(mode_text(mode), |ui| {
                    ui.set_min_width(190.0);
                    let set = |app: &mut App, m: Mode| app.edit(|t| {
                        t.mode = m;
                        t.restart();
                    });
                    if ui.selectable_label(mode == Mode::Icmp, "Ping (ICMP)").clicked() {
                        set(self, Mode::Icmp);
                        ui.close();
                    }
                    ui.horizontal(|ui| {
                        ui.label("TCP port");
                        ui.add(egui::TextEdit::singleline(&mut self.port_text).desired_width(54.0));
                        if ui.button("Pakai").clicked()
                            && let Ok(port @ 1..) = self.port_text.trim().parse::<u16>()
                        {
                            set(self, Mode::Tcp(port));
                            ui.close();
                        }
                    });
                }).response.on_hover_text("Cara mengukur. TCP dipakai bila target memblokir ping.");
            });
        });
    }

    fn body(&mut self, ui: &mut Ui, p: &Pal) {
        let Some(tr) = self.core().shared.find(self.sel) else {
            return welcome(ui, p, self);
        };
        let (name, sub, mode, interval, paused, live) = {
            let t = tr.read();
            let info = t.addr.and_then(|a| self.core().shared.names.get(&a)).unwrap_or_default();
            let mut sub = vec![t.addr.map_or_else(|| "mencari alamat...".into(), |a| a.to_string())];
            sub.extend(info.name.filter(|n| *n != t.name));
            sub.extend(info.org);
            (t.name.clone(), sub.join("  |  "), t.mode, t.interval_ms, t.paused, t.dest.last_reply())
        };
        self.header(ui, p, &name, &sub, mode, interval, paused);
        ui.add_space(4.0);
        let width = ui.available_width();
        self.refresh(width - 34.0);
        let Some(c) = self.cache.take() else { return };
        let mut area = ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(s) = &self.shot {
            area = area.vertical_scroll_offset(s.scroll);
        }
        area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            verdict(ui, p, &c.snap);
            path_strip(ui, p, &c.snap, &self.core().shared.link.read().name);
            tiles(ui, p, &c.snap, live.map(|s| s.us as f32 / 1000.0));
            self.timeline(ui, p, &c);
            self.routes(ui, p, &c);
            self.event_list(ui, p, &c);
            ui.add_space(8.0);
        });
        // Pemilihan ulang/zoom di atas bisa mengosongkan cache; simpan kembali hanya bila masih berlaku.
        if self.cache.is_none() && self.sel == c.key.0 {
            self.cache = Some(c);
        }
    }

    fn timeline(&mut self, ui: &mut Ui, p: &Pal, c: &Cache) {
        card(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Latensi ke target").font(bold(14.5)).color(p.ink));
                legend(ui, p, fade(p.blue, 1.0), "median");
                legend(ui, p, fade(p.blue, 0.45), "terendah sampai P95");
                legend(ui, p, p.bad, "paket hilang");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (s, ms) in RANGES.iter().rev() {
                        if ui.add(Button::new(*s).selected(self.range == *ms).small()).clicked() {
                            self.range = *ms;
                            self.save_settings();
                        }
                    }
                    if self.end.is_some() {
                        let b = Button::new(icon_text(ico::PLAY, "Kembali ke sekarang", Color32::WHITE)).fill(p.blue).small();
                        if ui.add(b).clicked() {
                            self.end = None;
                        }
                    }
                });
            });
            let w = ui.available_width();
            let (r, resp) = ui.allocate_exact_size(vec2(w, 212.0), Sense::click_and_drag());
            let tl = Timeline { cols: &c.cols, start: c.key.1, step: c.key.2, interval: c.interval, events: &c.events, hover: self.hover };
            tl.latency(ui.painter(), r, p);

            let sh = self.core().shared.clone();
            let link = sh.link.read();
            let hist = &link.history;
            ui.horizontal(|ui| {
                ui.label(RichText::new("Trafik komputer ini").font(bold(12.5)).color(p.ink2));
                legend(ui, p, p.blue, "unduh");
                legend(ui, p, p.orange, "unggah");
                if hist.front().is_none_or(|s| s.t > tl.start + 2 * MINUTE) {
                    ui.label(RichText::new("direkam selama aplikasi terbuka, 3 jam terakhir").color(p.ink3).size(11.5));
                }
            });
            let (r2, resp2) = ui.allocate_exact_size(vec2(w, 46.0), Sense::hover());
            tl.traffic(ui.painter(), r2, hist, p);

            // Geser untuk melihat masa lalu, roda + Ctrl untuk memperbesar.
            let plot = Rect::from_min_max(pos2(r.left() + GUTTER, r.top()), r.max);
            let span = tl.end() - tl.start;
            let at = |x: f32| tl.start + ((x - plot.left()) / plot.width() * span as f32) as i64;
            let hover = resp.hover_pos().or(resp2.hover_pos()).filter(|q| q.x >= plot.left());
            self.hover = hover.map(|q| at(q.x));
            if resp.dragged() && resp.drag_delta().x != 0.0 {
                let dt = (resp.drag_delta().x / plot.width() * self.range as f32) as i64;
                let e = self.end.unwrap_or_else(now_ms) - dt;
                self.end = (e < now_ms()).then_some(e);
            }
            if let Some(q) = hover {
                ui.ctx().set_cursor_icon(if resp.dragged() { CursorIcon::Grabbing } else { CursorIcon::Crosshair });
                let z = ui.input(|i| i.zoom_delta());
                if z != 1.0 {
                    let f = ((q.x - plot.left()) / plot.width()) as f64;
                    let pivot = at(q.x);
                    self.range = ((self.range as f64 / z as f64) as i64).clamp(MINUTE, 30 * 1440 * MINUTE);
                    let e = pivot + ((1.0 - f) * self.range as f64) as i64;
                    // Memperbesar di tepi kanan tetap mengikuti waktu sekarang.
                    self.end = if self.end.is_none() && f > 0.9 || e >= now_ms() { None } else { Some(e) };
                }
                let i = ((at(q.x) - tl.start) / tl.step).clamp(0, c.cols.len() as i64 - 1);
                let t0 = tl.start + i * tl.step;
                let mut lines = describe(&c.cols[i as usize], t0, tl.step);
                for e in c.events.iter().filter(|e| e.t < t0 + 6 * tl.step && e.end.unwrap_or(i64::MAX) >= t0 - 6 * tl.step).take(3) {
                    lines.push(e.detail.clone());
                }
                resp.clone().on_hover_ui_at_pointer(|ui| {
                    ui.label(RichText::new(&lines[0]).color(p.ink2).size(12.0));
                    for l in &lines[1..] {
                        ui.label(RichText::new(l).color(p.ink));
                    }
                });
            }
            ui.label(RichText::new("Geser grafik untuk melihat masa lalu. Ctrl + roda mouse untuk memperbesar.").color(p.ink3).size(11.5));
        });
    }

    fn routes(&mut self, ui: &mut Ui, p: &Pal, c: &Cache) {
        card(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Rute per hop").font(bold(14.5)).color(p.ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    legend(ui, p, fade(p.ink3, 0.55), "hilang, tidak berpengaruh");
                    legend(ui, p, p.bad, "hilang");
                    ui.label(RichText::new("tinggi").color(p.ink2).size(11.5));
                    let (r, _) = ui.allocate_exact_size(vec2(60.0, 9.0), Sense::hover());
                    for k in 0..30 {
                        let x = r.left() + k as f32 * 2.0;
                        ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2(2.0, 9.0)), 0.0, p.heat(k as f32 / 29.0));
                    }
                    ui.label(RichText::new("latensi rendah").color(p.ink2).size(11.5));
                });
            });
            let s = &c.snap;
            let all: Vec<(&HopIn, Option<usize>)> = s.hops.iter().enumerate().map(|(k, h)| (h, Some(k))).collect();
            let dest = HopIn { addr: s.input.dest_addr, info: s.input.dest_info.clone(), stats: s.dest, tied: None };
            let top = chart::nice_top(all.iter().map(|x| x.0).chain([&dest]).filter(|h| h.stats.ok() > 0)
                .map(|h| h.stats.p95.min(s.dest.p95.max(10.0) * 4.0)).fold(10.0, f32::max));
            let w = ui.available_width();
            let g = Grid::new(ui.next_widget_position().x, w);
            let (hr, _) = ui.allocate_exact_size(vec2(w, 20.0), Sense::hover());
            let q = ui.painter().clone();
            let head = |x: f32, a: Align2, s: &str| { q.text(pos2(x, hr.center().y), a, s, font(11.5), p.ink3); };
            head(g.name, Align2::LEFT_CENTER, "Perangkat");
            head(g.loss, Align2::RIGHT_CENTER, "Hilang");
            head(g.med, Align2::RIGHT_CENTER, "Median");
            head(g.p95, Align2::RIGHT_CENTER, "P95");
            head(g.bar.0, Align2::LEFT_CENTER, &format!("Sebaran, 0-{}", fmt_ms(top)));
            head(g.heat.0, Align2::LEFT_CENTER, "Sepanjang waktu");
            for (k, (h, hop)) in all.into_iter().chain([(&dest, None)]).enumerate() {
                let note = hop.map_or(&Note::None, |i| &s.verdict.notes[i]);
                self.hop_row(ui, p, &g, k, h, hop.is_none(), note, &c.hop_cols[k], top, c, w);
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn hop_row(&self, ui: &mut Ui, p: &Pal, g: &Grid, k: usize, h: &HopIn, is_dest: bool, note: &Note, cols: &[Col], top: f32, c: &Cache, w: f32) {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
        let q = ui.painter();
        q.hline(r.x_range(), r.top() - 3.0, Stroke::new(1.0, p.grid));
        if resp.hovered() {
            q.rect_filled(r.expand2(vec2(6.0, 2.0)), 4.0, fade(p.raised, 0.6));
        }
        let (y, st) = (r.center().y, &h.stats);
        let culprit = matches!(note, Note::Culprit(_));
        let silent = st.ok() == 0;
        let calm = matches!(note, Note::Harmless(_));
        let lvl = if is_dest || culprit { c.snap.verdict.level } else { Level::Good };
        let (ic, col) = match note {
            _ if is_dest => (ico::FLAG, p.level(lvl)),
            Note::Culprit(_) => (level_icon(lvl), p.level(lvl)),
            Note::Harmless(_) => (ico::INFO, p.ink3),
            Note::None if silent => (ico::WAIT, p.ink3),
            Note::None => (ico::OK, p.good),
        };
        q.text(pos2(r.left() + 8.0, y), Align2::CENTER_CENTER, ic, icons(13.0), col);
        q.text(pos2(r.left() + 34.0, y), Align2::CENTER_CENTER, k + 1, font(13.0), p.ink2);
        let ip = h.addr.map_or("Tidak menjawab".to_string(), |a| a.to_string());
        let title = h.info.name.clone().unwrap_or_else(|| ip.clone());
        let mut sub: Vec<String> = Vec::new();
        if is_dest {
            sub.push("Target".into());
        }
        if h.info.name.is_some() {
            sub.push(ip.clone());
        }
        sub.extend(h.info.org.clone());
        if culprit {
            sub.insert(0, "Masalah mulai di sini".into());
        } else if calm {
            sub.insert(0, "Aman diabaikan".into());
        }
        let nw = g.loss - 64.0 - g.name;
        if sub.is_empty() {
            sub.push(match c.snap.verdict.hop_seg.get(k) {
                _ if h.addr.is_some_and(crate::names::is_public) => "Pemilik tidak diketahui",
                Some(Seg::Local) => "Jaringan lokal",
                Some(Seg::Isp) => "Jaringan internal ISP",
                _ => "Perantara",
            }.into());
        }
        fit(q, pos2(g.name, y - 8.0), Align2::LEFT_CENTER, &title, if is_dest || culprit { bold(13.0) } else { font(13.0) }, if silent { p.ink3 } else { p.ink }, nw);
        fit(q, pos2(g.name, y + 9.0), Align2::LEFT_CENTER, &sub.join(", "), font(11.5), if culprit { p.level(lvl) } else { p.ink2 }, nw);
        let loss_col = if st.lost == 0 || calm { p.ink2 } else { p.bad };
        let num = |x: f32, s: String, col: Color32| { q.text(pos2(x, y), Align2::RIGHT_CENTER, s, font(13.0), col); };
        num(g.loss, if st.n == 0 { "-".into() } else { fmt_pct(st.loss()) }, loss_col);
        if !silent {
            num(g.med, fmt_ms(st.p50), p.ink);
            num(g.p95, fmt_ms(st.p95), p.ink2);
            let (a, b) = g.bar;
            let x = |v: f32| a + (v / top).min(1.0) * (b - a);
            q.hline(a..=b, y, Stroke::new(1.0, p.grid));
            q.rect_filled(Rect::from_min_max(pos2(x(st.min), y - 3.0), pos2(x(st.p95).max(x(st.min) + 3.0), y + 3.0)), 3.0, fade(p.blue, 0.4));
            q.circle(pos2(x(st.p50), y), 4.5, p.blue, Stroke::new(2.0, p.card));
        }
        let hr = Rect::from_min_max(pos2(g.heat.0, r.top() + 7.0), pos2(g.heat.1, r.bottom() - 7.0));
        chart::heat(q, hr, cols, top, calm, p);
        let span = (c.key.2 * c.key.3 as i64) as f32;
        if let Some(t) = self.hover {
            q.vline(hr.left() + (t - c.key.1) as f32 / span * hr.width(), hr.y_range(), Stroke::new(1.0, p.ink));
        }
        resp.on_hover_ui_at_pointer(|ui| {
            ui.set_max_width(360.0);
            ui.label(RichText::new(&title).font(bold(13.0)).color(p.ink));
            if let Note::Harmless(s) | Note::Culprit(s) = note {
                ui.label(RichText::new(s).color(p.ink));
            }
            if let Some(a) = h.info.asn {
                ui.label(RichText::new(format!("{} (AS{a})", h.info.org.clone().unwrap_or_default())).color(p.ink2));
            }
            ui.label(RichText::new(if silent { format!("{} ping, tidak ada balasan", st.n) } else {
                format!("Terendah {}, rata-rata {}, tertinggi {}\nJitter {}, {} dari {} ping hilang",
                    fmt_ms(st.min), fmt_ms(st.avg), fmt_ms(st.max), fmt_ms(st.jitter), st.lost, st.n)
            }).color(p.ink2));
            if !is_dest
                && let Some(t) = self.core().shared.find(self.sel)
                && let Some(hop) = t.read().hops.get(k)
                && hop.seen.len() > 1
            {
                let l: Vec<String> = hop.seen.iter().map(|a| a.to_string()).collect();
                ui.label(RichText::new(format!("Jalur bercabang: {}", l.join(", "))).color(p.ink2));
            }
            if let Some(m) = ui.ctx().pointer_latest_pos().filter(|m| hr.contains(*m)) {
                let i = (((m.x - hr.left()) / hr.width() * cols.len() as f32) as usize).min(cols.len() - 1);
                let step = (span / cols.len() as f32) as i64;
                for l in describe(&cols[i], c.key.1 + i as i64 * step, step) {
                    ui.label(RichText::new(l).color(p.ink));
                }
            }
        });
    }

    fn event_list(&mut self, ui: &mut Ui, p: &Pal, c: &Cache) {
        let mut jump = None;
        card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Kejadian pada rentang ini").font(bold(14.5)).color(p.ink));
            if c.events.is_empty() {
                ui.label(RichText::new("Belum ada gangguan tercatat.").color(p.ink2));
            }
            for e in c.events.iter().rev().take(50) {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                let q = ui.painter();
                if resp.hovered() {
                    q.rect_filled(r, 4.0, p.raised);
                }
                let (ic, col, kind) = match e.kind {
                    EventKind::Outage => (ico::ERR, p.bad, "Terputus"),
                    EventKind::Latency => (ico::WARN, p.warn, "Latensi naik"),
                    EventKind::Route => (ico::SWAP, p.ink2, "Rute berubah"),
                };
                let y = r.center().y;
                q.text(pos2(r.left() + 10.0, y), Align2::CENTER_CENTER, ic, icons(12.0), col);
                q.text(pos2(r.left() + 28.0, y), Align2::LEFT_CENTER, date_clock(e.t), font(12.5), p.ink2);
                q.text(pos2(r.left() + 140.0, y), Align2::LEFT_CENTER, kind, bold(12.5), p.ink);
                let dur = match (e.kind, e.end) {
                    (EventKind::Route, _) => String::new(),
                    (_, None) => "masih berlangsung".into(),
                    (_, Some(x)) => duration(x - e.t),
                };
                q.text(pos2(r.left() + 238.0, y), Align2::LEFT_CENTER, dur, font(12.5), p.ink);
                fit(q, pos2(r.left() + 356.0, y), Align2::LEFT_CENTER, &e.detail, font(12.5), p.ink2, r.width() - 366.0);
                if resp.on_hover_text("Klik untuk melihat saat kejadian").clicked() {
                    jump = Some((e.t + e.end.unwrap_or_else(now_ms)) / 2);
                }
            }
        });
        if let Some(t) = jump {
            self.range = self.range.min(15 * MINUTE);
            let e = t + self.range / 2;
            self.end = (e < now_ms()).then_some(e);
        }
    }

    // ---------- Ekspor, setelan, dialog ----------

    fn export(&mut self, html: bool) {
        let (from, to) = self.window();
        let sh = &self.core().shared;
        let Some(tr) = sh.find(self.sel) else { return };
        let t = tr.read();
        let r = if html {
            let link = sh.link.read().clone();
            let s = snapshot(sh, &t, &link, from, to, self.end.is_none(), peers(sh, self.sel, from, to));
            crate::report::html(&t, &s, from, to)
        } else {
            crate::report::csv(&t, from, to)
        };
        drop(t);
        self.toast = Some(match r {
            Ok(f) => {
                if html {
                    crate::report::open(&f);
                }
                (format!("Tersimpan: {}", f.file_name().unwrap_or_default().to_string_lossy()), Some(f), Instant::now())
            }
            Err(e) => (format!("Gagal menyimpan: {e}"), None, Instant::now()),
        });
    }

    fn picture(&self, ctx: &egui::Context, path: Option<PathBuf>) {
        let (tx, c2) = (self.saved_tx.clone(), ctx.clone());
        let path = path.unwrap_or_else(|| {
            let _ = std::fs::create_dir_all(crate::report::folder());
            crate::report::folder().join(format!("NetLens {}.png", date_clock(now_ms())))
        });
        let cb = egui::ScreenshotCallback::new(move |img| {
            let _ = tx.send(png(&path, &img).map(|()| path));
            c2.request_repaint();
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(cb));
        ctx.request_repaint();
    }

    fn dialogs(&mut self, ctx: &egui::Context, p: &Pal) {
        if self.confirm_delete {
            let name = self.core().shared.find(self.sel).map(|t| t.read().name.clone()).unwrap_or_default();
            let m = egui::Modal::new(egui::Id::unique("hapus")).show(ctx, |ui| {
                ui.set_width(340.0);
                ui.label(RichText::new(format!("Hapus {name}?")).font(bold(16.0)).color(p.ink));
                ui.label(RichText::new("Seluruh riwayat dan kejadiannya ikut terhapus dan tidak bisa dikembalikan.").color(p.ink2));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new(RichText::new("Hapus target").color(Color32::WHITE)).fill(p.bad)).clicked() {
                        self.core().remove(self.sel);
                        let s = self.core().shared.settings.read().clone();
                        self.select(selected_or_first(&self.core().shared, &s));
                        self.confirm_delete = false;
                    }
                    if ui.button("Batal").clicked() {
                        self.confirm_delete = false;
                    }
                });
            });
            if m.should_close() {
                self.confirm_delete = false;
            }
        }
        if self.settings_open {
            let mut s = self.core().shared.settings.read().clone();
            let before = serde_json::to_string(&s).unwrap_or_default();
            let owner = s.lookup_owner;
            let m = egui::Modal::new(egui::Id::unique("setelan")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("Setelan").font(bold(17.0)).color(p.ink));
                ui.add_space(4.0);
                ui.checkbox(&mut s.dark, "Tampilan gelap");
                ui.checkbox(&mut s.notify, "Beri tahu saat target terputus dan tersambung lagi");
                ui.checkbox(&mut s.lookup_owner, "Tampilkan pemilik jaringan tiap hop");
                ui.label(RichText::new("Alamat IP publik di rute ditanyakan ke DNS Team Cymru. Alamat jaringan lokal tidak pernah dikirim.").color(p.ink3).size(12.0));
                ui.horizontal(|ui| {
                    ui.label("Simpan riwayat selama");
                    ui.add(egui::DragValue::new(&mut s.keep_days).range(7..=730).suffix(" hari"));
                });
                ui.add_space(4.0);
                let db = &self.core().db;
                let mb = std::fs::metadata(db).map_or(0.0, |m| m.len() as f32 / 1e6);
                ui.label(RichText::new(format!("Riwayat memakai {} MB. {} probe terkirim sejak dibuka.",
                    format!("{mb:.1}").replace('.', ","), self.core().shared.probes_sent.load(Ordering::Relaxed))).color(p.ink2).size(12.5));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new(RichText::new("Selesai").color(Color32::WHITE)).fill(p.blue)).clicked() {
                        self.settings_open = false;
                    }
                    if ui.button("Buka folder laporan").clicked() {
                        let _ = std::fs::create_dir_all(crate::report::folder());
                        crate::report::open(&crate::report::folder());
                    }
                });
            });
            if m.should_close() {
                self.settings_open = false;
            }
            if serde_json::to_string(&s).unwrap_or_default() != before {
                theme::apply(ctx, s.dark);
                if owner != s.lookup_owner {
                    self.core().shared.names.clear();
                }
                *self.core().shared.settings.write() = s;
                self.save_settings();
            }
        }
        if let Some((msg, path, at)) = self.toast.clone() {
            if at.elapsed() > Duration::from_secs(8) {
                self.toast = None;
            } else {
                egui::Area::new(egui::Id::unique("toast")).anchor(Align2::RIGHT_BOTTOM, vec2(-20.0, -20.0)).order(egui::Order::Foreground).show(ctx, |ui| {
                    Frame::new().fill(p.raised).stroke(Stroke::new(1.0, p.border)).corner_radius(8).inner_margin(12).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&msg).color(p.ink));
                            if let Some(f) = &path
                                && ui.button("Buka folder").clicked()
                                && let Some(d) = f.parent()
                            {
                                crate::report::open(d);
                            }
                        });
                    });
                });
            }
        }
    }
}

struct Grid {
    name: f32,
    loss: f32,
    med: f32,
    p95: f32,
    bar: (f32, f32),
    heat: (f32, f32),
}

impl Grid {
    fn new(x: f32, w: f32) -> Self {
        let name = x + 54.0;
        let loss = name + (w * 0.26).max(190.0) + 64.0;
        let (med, p95) = (loss + 70.0, loss + 136.0);
        let bar = (p95 + 22.0, p95 + 22.0 + (w * 0.15).max(90.0));
        Grid { name, loss, med, p95, bar, heat: (bar.1 + 22.0, x + w) }
    }
}

fn legend(ui: &mut Ui, p: &Pal, c: Color32, s: &str) {
    ui.spacing_mut().item_spacing.x = 5.0;
    ui.add_space(6.0);
    // Di tata letak kanan-ke-kiri urutannya terbalik, jadi kotak dan teks digambar sekaligus.
    let g = ui.painter().layout_no_wrap(s.to_string(), font(11.5), p.ink2);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 16.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 5.0, r.center().y), vec2(9.0, 9.0)), 2.0, c);
    ui.painter().galley(pos2(r.left() + 14.0, r.center().y - g.size().y / 2.0), g, p.ink2);
}

fn logo(q: &Painter, r: Rect, p: &Pal) {
    q.rect_filled(r, 6.0, p.blue);
    let at = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
    q.line(vec![at(0.14, 0.58), at(0.34, 0.58), at(0.45, 0.24), at(0.6, 0.78), at(0.7, 0.5), at(0.86, 0.5)], Stroke::new(2.0, Color32::WHITE));
}

fn target_card(ui: &mut Ui, p: &Pal, t: &Target, selected: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let now = now_ms();
    let s = t.dest.stats(now - 60_000, now);
    let (lost_now, _) = t.dest.trailing_lost();
    let lvl = if t.resolve_error.is_some() && !t.paused {
        Level::Critical
    } else if t.paused || t.dest.is_empty() {
        Level::Unknown
    } else if lost_now >= 3 {
        Level::Critical
    } else if s.loss_lower() >= 1.0 {
        Level::Serious
    } else if s.lost >= 2 || t.intercepted {
        Level::Warning
    } else {
        Level::Good
    };
    let q = ui.painter();
    let bg = if selected { p.raised } else if resp.hovered() { theme::mix(p.card, p.raised, 0.6) } else { p.card };
    q.rect(r, 8.0, bg, Stroke::new(1.0, if selected { p.blue } else { p.border }), StrokeKind::Inside);
    let x = r.left() + 12.0;
    let ic = if t.paused { ico::PAUSE } else { level_icon(lvl) };
    q.text(pos2(x + 6.0, r.top() + 18.0), Align2::CENTER_CENTER, ic, icons(12.0), p.level(lvl));
    let val = if t.paused {
        "jeda".into()
    } else if t.resolve_error.is_some() {
        "tidak ada".into()
    } else if lost_now >= 3 {
        "putus".into()
    } else {
        t.dest.last_reply().map_or("...".into(), |s| fmt_ms(s.us as f32 / 1000.0))
    };
    let vr = q.text(pos2(r.right() - 12.0, r.top() + 18.0), Align2::RIGHT_CENTER, val, bold(13.5), if lvl == Level::Critical { p.bad } else { p.ink });
    fit(q, pos2(x + 20.0, r.top() + 18.0), Align2::LEFT_CENTER, &t.name, bold(13.0), p.ink, vr.left() - x - 28.0);
    let mut cols = [Col::default(); 60];
    let step = (t.interval_ms as i64).max(1000);
    t.dest.columns((now / step - 59) * step, step, &mut cols, None);
    let lw = if s.lost > 0 { 66.0 } else { 0.0 };
    chart::spark(q, Rect::from_min_max(pos2(x, r.top() + 34.0), pos2(r.right() - 12.0 - lw, r.bottom() - 9.0)), &cols, p);
    if s.lost > 0 {
        q.text(pos2(r.right() - 12.0, r.bottom() - 17.0), Align2::RIGHT_CENTER, format!("{} hilang", fmt_pct(s.loss())), font(11.0), p.ink2);
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn verdict(ui: &mut Ui, p: &Pal, s: &Snapshot) {
    let v = &s.verdict;
    let col = p.level(v.level);
    let r = Frame::new().fill(theme::mix(p.card, col, 0.10)).stroke(Stroke::new(1.0, theme::mix(p.border, col, 0.5))).corner_radius(8)
        .inner_margin(Margin { left: 60, right: 16, top: 12, bottom: 12 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.label(RichText::new(&v.headline).font(bold(18.0)).color(p.ink));
            ui.label(RichText::new(&v.detail).color(p.ink).size(14.0));
            for a in &v.advice {
                ui.label(RichText::new(format!("Saran: {a}")).color(p.ink2).size(13.0));
            }
        });
    let c = pos2(r.response.rect.left() + 32.0, r.response.rect.top() + 32.0);
    ui.painter().circle_filled(c, 16.0, col);
    let ink = if v.level == Level::Warning && p.dark { Color32::from_rgb(11, 11, 11) } else { Color32::WHITE };
    ui.painter().text(c, Align2::CENTER_CENTER, level_icon(v.level), icons(15.0), ink);
}

/// Jalur dari komputer ini ke target dalam bahasa sehari-hari.
fn path_strip(ui: &mut Ui, p: &Pal, s: &Snapshot, adapter: &str) {
    let segs = &s.verdict.segs;
    if segs.is_empty() {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
    let (n, gap) = (segs.len() + 1, 34.0);
    let w = (r.width() - gap * (n - 1) as f32) / n as f32;
    let q = ui.painter();
    let total = s.dest.p50.max(0.1);
    for i in 0..n {
        let b = Rect::from_min_size(pos2(r.left() + i as f32 * (w + gap), r.top()), vec2(w, r.height()));
        let (ic, title, name, value, lvl) = if i == 0 {
            (ico::PC, "Komputer ini", adapter.to_string(), String::new(), if s.input.link_up { Level::Good } else { Level::Critical })
        } else {
            let g = &segs[i - 1];
            let (ic, title) = match g.seg {
                Seg::Local => (ico::ROUTER, "Jaringan lokal"),
                Seg::Isp => (ico::CLOUD, "ISP"),
                Seg::Transit => (ico::GLOBE, "Internet"),
                Seg::Target => (ico::FLAG, "Target"),
            };
            let name = if g.label == title { String::new() } else { g.label.clone() };
            let v = if g.responding { format!("+{}", fmt_ms(g.added_ms)) } else { "tidak menjawab".into() };
            (ic, title, name, v, g.level)
        };
        let bad = lvl > Level::Good;
        let col = p.level(lvl);
        let fill = if bad { theme::mix(p.card, col, 0.12) } else { p.card };
        q.rect(b, 8.0, fill, Stroke::new(if bad { 1.8 } else { 1.0 }, if bad { col } else { p.border }), StrokeKind::Inside);
        q.text(pos2(b.left() + 22.0, b.top() + 22.0), Align2::CENTER_CENTER, ic, icons(17.0), p.ink2);
        fit(q, pos2(b.left() + 42.0, b.top() + 22.0), Align2::LEFT_CENTER, title, bold(13.5), p.ink, w - 72.0);
        q.text(pos2(b.right() - 16.0, b.top() + 22.0), Align2::CENTER_CENTER, level_icon(lvl), icons(12.0), col);
        let sub = [name, value].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>();
        if let Some(v) = sub.last() {
            let vr = q.text(pos2(b.right() - 12.0, b.top() + 47.0), Align2::RIGHT_CENTER, if sub.len() > 1 || i > 0 { v.as_str() } else { "" }, font(12.5), p.ink);
            let nm = if i == 0 || sub.len() > 1 { sub[0].as_str() } else { "" };
            fit(q, pos2(b.left() + 12.0, b.top() + 47.0), Align2::LEFT_CENTER, nm, font(12.0), p.ink2, vr.left() - b.left() - 20.0);
        }
        if i > 0 && s.dest.ok() > 0 {
            // Porsi bagian ini terhadap latensi total.
            let part = (segs[i - 1].added_ms / total).clamp(0.0, 1.0);
            let t = Rect::from_min_size(pos2(b.left() + 12.0, b.bottom() - 11.0), vec2(w - 24.0, 4.0));
            q.rect_filled(t, 2.0, p.grid);
            if part > 0.005 {
                q.rect_filled(Rect::from_min_size(t.min, vec2((t.width() * part).max(4.0), 4.0)), 2.0, p.blue);
            }
        }
        if i > 0 {
            let y = b.center().y;
            let (a, z) = (b.left() - gap + 5.0, b.left() - 5.0);
            let col = if bad { col } else { p.ink3 };
            q.hline(a..=z, y, Stroke::new(1.6, col));
            q.line_segment([pos2(z - 5.0, y - 4.5), pos2(z, y)], Stroke::new(1.6, col));
            q.line_segment([pos2(z - 5.0, y + 4.5), pos2(z, y)], Stroke::new(1.6, col));
        }
    }
}

fn tiles(ui: &mut Ui, p: &Pal, s: &Snapshot, live: Option<f32>) {
    let d = &s.dest;
    let ms = |v: f32| if d.ok() > 0 { fmt_ms(v) } else { "-".into() };
    let t: [(&str, String, &str); 6] = [
        ("Sekarang", live.map_or("-".into(), fmt_ms), "Balasan ping terakhir"),
        ("Median", ms(d.p50), "Nilai tengah: separuh ping lebih cepat dari ini"),
        ("P95", ms(d.p95), "95% ping lebih cepat dari ini. Jauh di atas median berarti sering melonjak"),
        ("Jitter", ms(d.jitter), "Rata-rata perubahan antar-ping. Suara dan video butuh angka kecil"),
        ("Paket hilang", if d.n > 0 { fmt_pct(d.loss()) } else { "-".into() }, "Ping yang tidak dibalas pada rentang ini"),
        ("Kualitas suara", if d.ok() > 0 { format!("{:.1} / 4,5", d.mos()).replace('.', ",") } else { "-".into() }, "Perkiraan MOS. Di atas 4 terdengar jernih, di bawah 3 mengganggu"),
    ];
    let (gap, n) = (10.0, t.len() as f32 + 2.25);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
    let w = (r.width() - gap * t.len() as f32) / n;
    let q = ui.painter().clone();
    for (i, (label, val, tip)) in t.iter().enumerate() {
        let b = Rect::from_min_size(pos2(r.left() + i as f32 * (w + gap), r.top()), vec2(w, r.height()));
        q.rect(b, 8.0, p.card, Stroke::new(1.0, p.border), StrokeKind::Inside);
        fit(&q, pos2(b.left() + 12.0, b.top() + 19.0), Align2::LEFT_CENTER, label, font(12.5), p.ink2, w - 20.0);
        let warn = i == 4 && s.verdict.level > Level::Good && d.lost > 0;
        fit(&q, pos2(b.left() + 12.0, b.top() + 46.0), Align2::LEFT_CENTER, val, bold(20.0), if warn { p.bad } else { p.ink }, w - 18.0);
        ui.interact(b, ui.scope_id().with(("tile", i)), Sense::hover()).on_hover_text(*tip);
    }
    let b = Rect::from_min_max(pos2(r.left() + t.len() as f32 * (w + gap), r.top()), r.max);
    q.rect(b, 8.0, p.card, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let half = b.width() / 2.0;
    for (i, (name, l)) in suitability(d).into_iter().enumerate() {
        let l = if d.n < 3 || s.input.intercepted { Level::Unknown } else { l };
        let o = pos2(b.left() + 14.0 + (i % 2) as f32 * half, b.top() + 22.0 + (i / 2) as f32 * 28.0);
        q.text(o + vec2(4.0, 0.0), Align2::CENTER_CENTER, level_icon(l), icons(11.0), p.level(l));
        fit(&q, o + vec2(18.0, 0.0), Align2::LEFT_CENTER, name, font(12.5), p.ink, half - 34.0);
    }
    ui.interact(b, ui.scope_id().with("suit"), Sense::hover())
        .on_hover_text("Perkiraan kelayakan koneksi ini: centang = lancar, segitiga = kadang terganggu, silang = terganggu");
}

fn welcome(ui: &mut Ui, p: &Pal, app: &mut App) {
    ui.add_space(ui.available_height() * 0.28);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new("Apa yang ingin Anda pantau?").font(bold(24.0)).color(p.ink));
        ui.label(RichText::new("Ketik alamat di kiri atas, atau mulai dari salah satu ini.").color(p.ink2).size(14.5));
        ui.add_space(12.0);
        let gw = app.core().shared.link.read().gateway;
        let mut opts = vec![("Internet (1.1.1.1)".to_string(), "1.1.1.1".to_string()), ("Google (google.com)".into(), "google.com".into())];
        if let Some(g) = gw {
            opts.insert(0, (format!("Router Anda ({g})"), g.to_string()));
        }
        for (s, h) in opts {
            if ui.add_sized([260.0, 34.0], Button::new(s)).clicked() {
                app.input = h;
                app.add();
            }
            ui.add_space(4.0);
        }
    });
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _: &mut eframe::Frame) {
        for r in self.saved.try_iter() {
            self.toast = Some(match r {
                Ok(f) => ("Gambar tersimpan".into(), Some(f), Instant::now()),
                Err(e) => (format!("Gagal menyimpan gambar: {e}"), None, Instant::now()),
            });
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.shutdown();
    }
}

impl App {
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = Pal::get(self.core().shared.settings.read().dark);
        egui::Panel::left("kiri").exact_size(262.0).resizable(false)
            .frame(Frame::new().fill(p.page).inner_margin(12)).show(ui, |ui| self.sidebar(ui, p));
        egui::CentralPanel::default().frame(Frame::new().fill(p.page).inner_margin(Margin { left: 8, right: 14, top: 12, bottom: 0 })).show(ui, |ui| {
            let err = self.core().shared.store_error.read().clone();
            if let Some(e) = err {
                ui.label(RichText::new(format!("Riwayat tidak bisa disimpan: {e}")).color(p.bad));
            }
            self.body(ui, p);
        });
        self.dialogs(&ctx, p);

        if let Some(s) = &mut self.shot {
            if s.sent && self.toast.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else if !s.sent && Instant::now() >= s.at {
                s.sent = true;
                let path = s.path.clone();
                self.picture(&ctx, Some(path));
            }
        }
        // Cukup sekali per detik: data datang per detik, dan CPU tetap nyaris diam.
        ctx.request_repaint_after(Duration::from_millis(1000));
    }

    fn shutdown(&mut self) {
        self.save_settings();
        self.tray.quit();
        if let Some(c) = self.core.take() {
            c.stop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::LOST;
    use eframe::egui::{Event as Ev, Modifiers, PointerButton, RawInput, Shape};

    /// Menjalankan tampilan tanpa jendela: input disuntikkan, teks yang tampil dibaca kembali.
    struct Rig {
        ctx: egui::Context,
        app: App,
        text: Vec<(String, Rect)>,
        time: f64,
    }

    fn collect(s: &Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, out)),
            Shape::Text(t) => {
                let r = t.galley.rect.translate(t.pos.to_vec2());
                if clip.intersects(r) {
                    out.push((t.galley.text().to_string(), r));
                }
            }
            _ => {}
        }
    }

    impl Rig {
        fn new(name: &str) -> Rig {
            let dir = std::env::temp_dir().join(format!("netlens-uji-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let core = Core::start(dir, Box::new(|_| {})).unwrap();
            let ctx = egui::Context::default();
            let app = App::new(&ctx, core, Tray::none(), None);
            let mut r = Rig { ctx, app, text: vec![], time: 0.0 };
            r.frame(vec![]);
            r.frame(vec![]);
            r
        }
        fn frame(&mut self, events: Vec<Ev>) {
            self.time += 0.05;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 1600.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            };
            let app = &mut self.app;
            let mut out = self.ctx.run_ui(input, |ui| app.draw(ui));
            out.textures_delta.clear();
            self.text.clear();
            for s in &out.shapes {
                collect(&s.shape, s.clip_rect, &mut self.text);
            }
        }
        fn has(&self, s: &str) -> bool {
            self.text.iter().any(|t| t.0.contains(s))
        }
        fn find(&self, s: &str) -> Pos2 {
            let all: Vec<&str> = self.text.iter().map(|t| t.0.as_str()).collect();
            self.text.iter().rev().find(|t| t.0.contains(s)).unwrap_or_else(|| panic!("tidak ada teks {s:?} di {all:?}")).1.center()
        }
        fn button(&mut self, p: Pos2, pressed: bool) {
            self.frame(vec![Ev::PointerMoved(p), Ev::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
        }
        fn click_at(&mut self, p: Pos2) {
            self.frame(vec![Ev::PointerMoved(p)]);
            self.button(p, true);
            self.button(p, false);
            self.frame(vec![]);
        }
        fn click(&mut self, s: &str) {
            let p = self.find(s);
            self.click_at(p);
        }
        fn target(&self) -> crate::model::TargetRef {
            self.app.core().shared.find(self.app.sel).unwrap()
        }
        fn close(mut self) {
            let db = self.app.core().db.clone();
            self.app.shutdown();
            let _ = std::fs::remove_dir_all(db.parent().unwrap());
        }
    }

    #[test]
    fn add_inspect_and_delete_a_target() {
        let mut r = Rig::new("alur");
        assert!(r.has("Apa yang ingin Anda pantau?"));
        r.click("google.com atau");
        r.frame(vec![Ev::Text("127.0.0.1".into())]);
        r.frame(vec![Ev::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        r.frame(vec![]);
        assert_eq!(r.target().read().host, "127.0.0.1");
        assert!(r.has("Latensi ke target"));

        // Isi riwayat dengan satu gangguan supaya semua bagian tampil.
        let now = now_ms();
        {
            let t = r.target();
            let mut t = t.write();
            t.paused = true;
            for i in 0..3000 {
                t.dest.push(now - (3000 - i) * 1000, if (2000..2030).contains(&i) { LOST } else { 7000 });
            }
            t.push_event(Event { t: now - 1_000_000, end: Some(now - 970_000), kind: EventKind::Outage, detail: "uji putus".into() });
        }
        r.click("1 jam");
        assert_eq!(r.app.range, 60 * MINUTE);
        assert!(r.has("uji putus") && r.has("Rute per hop"), "{:?}", r.text);

        // Klik kejadian melompat ke waktunya, lalu kembali ke sekarang.
        r.click("uji putus");
        assert!(r.app.end.is_some() && r.app.range == 15 * MINUTE);
        r.frame(vec![]);
        r.click("Kembali ke sekarang");
        assert!(r.app.end.is_none());

        // Geser grafik ke kanan = mundur ke masa lalu; Ctrl+roda memperbesar.
        let p = r.find("Latensi ke target") + vec2(300.0, 110.0);
        r.frame(vec![Ev::PointerMoved(p)]);
        r.button(p, true);
        for k in 1..6 {
            r.frame(vec![Ev::PointerMoved(p + vec2(30.0 * k as f32, 0.0))]);
        }
        r.button(p + vec2(150.0, 0.0), false);
        let end = r.app.end.expect("melihat masa lalu");
        assert!((60_000..400_000).contains(&(now_ms() - end)), "{}", now_ms() - end);
        let before = r.app.range;
        r.frame(vec![Ev::Zoom(2.0)]);
        r.frame(vec![]);
        assert!(r.app.range < before, "{before} -> {}", r.app.range);

        // Jeda, ganti interval dan mode.
        r.click("Lanjutkan");
        assert!(!r.target().read().paused);
        r.click("Tiap 1 detik");
        r.click("5 detik");
        assert_ne!(r.target().read().interval_ms, 1000);
        r.click("Ping");
        r.click("Pakai");
        assert_eq!(r.target().read().mode, Mode::Tcp(443));

        // Hapus harus melewati konfirmasi.
        let ic = ico::DEL.to_string();
        r.click(&ic);
        assert!(r.has("tidak bisa dikembalikan"));
        r.click("Batal");
        assert_eq!(r.app.core().shared.targets.read().len(), 1);
        r.click(&ic);
        r.click("Hapus target");
        assert!(r.app.core().shared.targets.read().is_empty());
        assert!(r.has("Apa yang ingin Anda pantau?"));
        r.close();
    }

    #[test]
    fn settings_apply_and_bad_input_is_explained() {
        let mut r = Rig::new("setelan");
        r.click(&ico::ADD.to_string());
        assert!(r.app.core().shared.targets.read().is_empty());
        r.app.input = "dua alamat".into();
        r.click(&ico::ADD.to_string());
        assert!(r.has("tanpa spasi"));
        r.app.input = "127.0.0.1".into();
        r.click(&ico::ADD.to_string());
        r.app.input = "127.0.0.1".into();
        r.click(&ico::ADD.to_string());
        assert_eq!(r.app.core().shared.targets.read().len(), 1, "alamat sama tidak digandakan");
        r.click(&ico::GEAR.to_string());
        r.click("Tampilan gelap");
        assert!(!r.app.core().shared.settings.read().dark);
        r.click("Selesai");
        assert!(!r.app.settings_open);
        r.close();
    }

    #[test]
    fn demo_blames_the_isp_and_never_probes() {
        let core = Core::start_demo().unwrap();
        let sh = core.shared.clone();
        let (now, link) = (now_ms(), sh.link.read().clone());
        let list = sh.targets.read().clone();
        let s = snapshot(&sh, &list[0].read(), &link, now - 60 * MINUTE, now, true, (0, 0));
        assert!(s.verdict.detail.contains("(Contoh ISP") || s.verdict.detail.contains("ISP"), "{:?}", s.verdict);
        assert!(s.verdict.detail.contains("hop 2"), "{:?}", s.verdict);
        assert_eq!(sh.probes_sent.load(Ordering::Relaxed), 0);
        core.stop();
    }
}
