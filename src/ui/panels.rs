//! Jendela Setelan, Tentang, hapus target, dan pilihan bahasa. Semuanya memakai kerangka yang sama:
//! bilah judul dengan tombol X di pojok kanan atas, lalu isi berbentuk lembar data.

use super::theme::{Pal, bold, fade, font, ico, icons, mix, tech};
use super::{App, chart, logo, theme};
use crate::about::{self, Update};
use crate::install::{Place, State};
use crate::lang::{Lang, num};
use crate::speed::{self, Outcome, Phase, Test};
use crate::view::selected_or_first;
use crate::{t, tf};
use eframe::egui::{
    self, Align, Align2, Button, Color32, Context, CornerRadius, CursorIcon, Frame, Layout, Margin, Painter, Rect, Response, RichText, Sense,
    Shadow, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;

const PAD: f32 = 20.0;
const BAR: f32 = 40.0;
/// Lebar kolom nama kelompok di Setelan.
const SIDE: f32 = 106.0;

/// Jendela Setelan dan Tentang: satu jendela, dua tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Settings,
    About,
}

/// Lebar kedua tab, dan tinggi tab yang paling tinggi (Tentang).
const W: f32 = 600.0;
const TALLEST: f32 = 586.0;

enum Head<'a> {
    Title(&'a str),
    Tabs(&'a mut Tab),
}

/// Kerangka jendela. Bernilai `true` bila ditutup: tombol X, Esc, atau klik di luar.
fn window(ctx: &Context, p: &Pal, id: &str, head: Head, width: f32, body: impl FnOnce(&mut Ui)) -> bool {
    let frame = Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(5)
        .shadow(Shadow { offset: [0, 12], blur: 40, spread: 0, color: Color32::from_black_alpha(if p.dark { 150 } else { 60 }) });
    let mut close = false;
    let id = egui::Id::unique(id);
    let mut area = egui::Modal::default_area(id);
    if let Head::Tabs(_) = head {
        // Tepi atas tetap, supaya tab dan tombol X tidak bergeser saat berpindah tab.
        let y = ((ctx.content_rect().height() - TALLEST) / 2.0).max(8.0);
        area = area.anchor(Align2::CENTER_TOP, vec2(0.0, y));
    }
    let m = egui::Modal::new(id).area(area).frame(frame).backdrop_color(Color32::from_black_alpha(if p.dark { 150 } else { 90 })).show(ctx, |ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(width, BAR), Sense::hover());
        let x = Rect::from_min_max(pos2(r.right() - 46.0, r.top()), r.max);
        let b = ui.interact(x, ui.scope_id().with("tutup"), Sense::click()).on_hover_text(t!("Close", "Tutup"));
        let q = ui.painter();
        if b.hovered() || b.has_focus() {
            q.rect_filled(x, CornerRadius { ne: 4, ..CornerRadius::ZERO }, Color32::from_rgb(0xc4, 0x2b, 0x1c));
        }
        q.text(x.center(), Align2::CENTER_CENTER, ico::CLOSE, icons(10.0), if b.hovered() || b.has_focus() { Color32::WHITE } else { p.ink2 });
        close = b.clicked();
        match head {
            Head::Title(s) => {
                q.text(pos2(r.left() + PAD, r.center().y), Align2::LEFT_CENTER, s, tech(14.5), p.ink);
            }
            Head::Tabs(tab) => tabs(ui, p, r, tab),
        }
        rule(ui, p);
        body(ui);
    });
    close || m.should_close()
}

fn tabs(ui: &Ui, p: &Pal, bar: Rect, tab: &mut Tab) {
    let mut x = bar.left() + PAD - 14.0;
    for (t, s) in [(Tab::Settings, t!("Settings", "Setelan")), (Tab::About, t!("About", "Tentang"))] {
        let w = ui.painter().layout_no_wrap(s.into(), tech(14.5), p.ink).size().x + 28.0;
        let c = Rect::from_min_size(pos2(x, bar.top()), vec2(w, bar.height()));
        let b = ui.interact(c, ui.scope_id().with(("tab", s)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let q = ui.painter();
        let on = *tab == t;
        if on {
            q.hline(c.left() + 14.0..=c.right() - 14.0, c.bottom() - 1.0, Stroke::new(2.0, p.blue));
        }
        focus_ring(q, p, c.shrink2(vec2(6.0, 6.0)), &b);
        q.text(c.center(), Align2::CENTER_CENTER, s, tech(14.5), if on || b.hovered() { p.ink } else { p.ink2 });
        if b.clicked() {
            *tab = t;
        }
        x += w;
    }
}

pub(super) fn rule(ui: &mut Ui, p: &Pal) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, p.border));
}

/// Satu kelompok: namanya di kolom kiri, barisnya di kanan.
fn group(ui: &mut Ui, p: &Pal, title: &str, body: impl FnOnce(&mut Ui)) {
    let r = Frame::new().inner_margin(Margin { left: (PAD + SIDE) as i8, right: PAD as i8, top: 8, bottom: 8 }).show(ui, body).response.rect;
    ui.painter().text(pos2(r.left() + PAD, r.top() + 8.0 + 21.0), Align2::LEFT_CENTER, title, tech(13.0), p.blue);
}

/// Baris pengaturan: keterangan di kiri, kontrol rata kanan.
pub(super) fn row<R>(ui: &mut Ui, p: &Pal, label: &str, hint: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let w = ui.available_width();
    let text_w = w - 170.0;
    let note = (!hint.is_empty()).then(|| ui.painter().layout(hint.into(), font(12.0), p.ink3, text_w));
    let h = 42.0 + note.as_ref().map_or(0.0, |g| g.size().y - 2.0);
    let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let q = ui.painter();
    q.text(pos2(r.left(), r.top() + 21.0), Align2::LEFT_CENTER, label, font(13.5), p.ink);
    if let Some(g) = note {
        q.galley(pos2(r.left(), r.top() + 32.0), g, p.ink3);
    }
    let area = Rect::from_min_size(pos2(r.right() - 230.0, r.top()), vec2(230.0, 42.0));
    let mut c = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    c.spacing_mut().item_spacing.x = 4.0;
    control(&mut c)
}

/// Pilihan berdampingan; yang aktif diberi garis bawah biru.
fn segmented<T: Copy + PartialEq>(ui: &mut Ui, p: &Pal, id: &str, value: &mut T, items: &[(T, &str)]) {
    let widths: Vec<f32> = items.iter().map(|x| ui.painter().layout_no_wrap(x.1.into(), font(13.0), p.ink).size().x + 26.0).collect();
    let (r, _) = ui.allocate_exact_size(vec2(widths.iter().sum(), 28.0), Sense::hover());
    ui.painter().rect(r, 3.0, p.page, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let mut x = r.left();
    for ((v, s), w) in items.iter().zip(widths) {
        let c = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
        let b = ui.interact(c, ui.scope_id().with((id, *s)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = *value == *v;
        let q = ui.painter();
        if on {
            q.rect_filled(c.shrink(1.0), 2.0, mix(p.card, p.blue, 0.22));
            q.hline(c.left() + 1.0..=c.right() - 1.0, c.bottom() - 1.5, Stroke::new(2.0, p.blue));
        } else if b.hovered() {
            q.rect_filled(c.shrink(1.0), 2.0, p.raised);
        }
        focus_ring(q, p, c, &b);
        q.text(c.center(), Align2::CENTER_CENTER, *s, font(13.0), if on || b.hovered() { p.ink } else { p.ink2 });
        if b.clicked() {
            *value = *v;
        }
        x += w;
    }
}

pub(super) fn toggle(ui: &mut Ui, p: &Pal, on: &mut bool) {
    let (r, b) = ui.allocate_exact_size(vec2(44.0, 22.0), Sense::click());
    if b.clicked() {
        *on = !*on;
    }
    let k = ui.ctx().animate_bool(b.id, *on);
    let q = ui.painter();
    q.rect(r, 3.0, mix(p.page, p.blue, k), Stroke::new(1.0, mix(if b.hovered() { p.ink3 } else { p.border }, p.blue, k)), StrokeKind::Inside);
    let knob = Rect::from_min_size(pos2(r.left() + 3.0 + k * 20.0, r.top() + 3.0), vec2(18.0, 16.0));
    q.rect_filled(knob, 2.0, mix(p.ink3, Color32::WHITE, k));
    focus_ring(q, p, r, &b);
    b.on_hover_cursor(CursorIcon::PointingHand);
}

fn focus_ring(q: &Painter, p: &Pal, r: Rect, b: &Response) {
    if b.has_focus() {
        q.rect_stroke(r.expand(2.0), 4.0, Stroke::new(1.5, p.ink), StrokeKind::Inside);
    }
}

pub(super) fn mb(bytes: u64) -> String {
    format!("{} MB", num(format!("{:.1}", bytes as f32 / 1e6)))
}

fn thousands(n: u64) -> String {
    let d = n.to_string();
    let mut s = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            s.push_str(t!(",", "."));
        }
        s.push(c);
    }
    s
}

const KEEP: [u32; 8] = [7, 14, 30, 60, 90, 180, 365, 730];

/// Pemakaian sumber daya Pingcardia sendiri: angka sekarang, puncak, dan jejak dua menit terakhir.
fn trace(q: &Painter, p: &Pal, r: Rect, label: &str, unit: &str, data: &[f32], floor: f32) {
    let now = data.last().copied().unwrap_or(0.0);
    let peak = data.iter().copied().fold(0.0, f32::max);
    let f = |v: f32| num(format!("{v:.1}"));
    q.text(r.left_top(), Align2::LEFT_TOP, label, font(12.0), p.ink2);
    let n = q.text(pos2(r.left() - 1.0, r.top() + 46.0), Align2::LEFT_BOTTOM, f(now), tech(25.0), p.ink);
    q.text(pos2(n.right() + 4.0, r.top() + 47.0), Align2::LEFT_BOTTOM, unit, font(12.0), p.ink2);
    q.text(pos2(r.right(), r.top()), Align2::RIGHT_TOP, tf!("peak {}", "puncak {}", f(peak)), font(11.5), p.ink3);
    let g = Rect::from_min_max(pos2(r.left(), r.top() + 56.0), r.max);
    // Garis tiap 30 detik.
    for i in 0..=4 {
        let x = g.left() + g.width() * i as f32 / 4.0;
        q.vline(x, g.y_range(), Stroke::new(1.0, fade(p.grid, 0.9)));
    }
    q.hline(g.x_range(), g.bottom(), Stroke::new(1.0, p.border));
    area(q, g, data, SAMPLES - data.len().min(SAMPLES), SAMPLES, (peak * 1.2).max(floor), p.blue);
}

/// Garis berisi di dalam `g`. `skip` = kotak kosong di kiri, `slots` = banyaknya titik selebar penuh.
fn area(q: &Painter, g: Rect, data: &[f32], skip: usize, slots: usize, top: f32, c: Color32) {
    let at = |i: usize| pos2(g.left() + (skip + i) as f32 / (slots - 1) as f32 * g.width(), g.bottom() - data[i] / top * g.height());
    for i in 1..data.len() {
        let (a, b) = (at(i - 1), at(i));
        q.add(Shape::convex_polygon(vec![a, b, pos2(b.x, g.bottom()), pos2(a.x, g.bottom())], fade(c, 0.16), Stroke::NONE));
    }
    if data.len() > 1 {
        q.line((0..data.len()).map(at).collect(), Stroke::new(1.5, c));
    }
    if !data.is_empty() {
        q.circle_filled(at(data.len() - 1), 2.5, c);
    }
}

/// Laju satu arah: angka besar dan jejaknya selama tes. `top` sama untuk kedua arah supaya bisa dibandingkan.
fn flow(q: &Painter, p: &Pal, r: Rect, (label, c): (&str, Color32), value: Option<f32>, curve: &[f32], top: f32) {
    q.circle_filled(pos2(r.left() + 4.0, r.top() + 8.0), 4.0, c);
    q.text(pos2(r.left() + 14.0, r.top()), Align2::LEFT_TOP, label, font(12.0), p.ink2);
    let s = value.map_or("-".into(), |v| num(if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }));
    let n = q.text(pos2(r.left() - 1.0, r.top() + 54.0), Align2::LEFT_BOTTOM, s, tech(32.0), if value.is_some() { p.ink } else { p.ink3 });
    q.text(pos2(n.right() + 5.0, r.top() + 53.0), Align2::LEFT_BOTTOM, "Mbps", font(12.5), p.ink2);
    let g = Rect::from_min_max(pos2(r.left(), r.top() + 66.0), r.max);
    // Garis tiap 2 detik.
    for i in 0..=4 {
        q.vline(g.left() + g.width() * i as f32 / 4.0, g.y_range(), Stroke::new(1.0, fade(p.grid, 0.9)));
    }
    q.hline(g.x_range(), g.bottom(), Stroke::new(1.0, p.border));
    area(q, g, curve, 0, speed::POINTS, top, c);
}

/// Dua menit, satu sampel per detik.
pub const SAMPLES: usize = 121;

/// Satu blok lembar data: judul lalu pasangan nama dan nilai.
fn block(q: &Painter, p: &Pal, r: Rect, title: &str, rows: &[(&str, String)]) {
    q.text(r.left_top(), Align2::LEFT_TOP, title, tech(13.0), p.blue);
    for (i, (k, v)) in rows.iter().enumerate() {
        let y = r.top() + 34.0 + i as f32 * 25.0;
        q.text(pos2(r.left(), y), Align2::LEFT_CENTER, k, font(13.0), p.ink2);
        q.text(pos2(r.right(), y), Align2::RIGHT_CENTER, v, tech(13.5), p.ink);
        if i + 1 < rows.len() {
            q.hline(r.x_range(), y + 12.5, Stroke::new(1.0, p.grid));
        }
    }
}

impl App {
    pub(super) fn windows(&mut self, ctx: &Context, p: &Pal) {
        if self.ask_lang {
            self.language_window(ctx, p);
        }
        if let Some(id) = self.confirm_delete {
            self.delete_window(ctx, p, id);
        }
        if self.speed_open {
            self.speed_window(ctx, p);
        }
        if let Some(tab) = self.panel {
            let mut next = tab;
            let close = window(ctx, p, "setelan", Head::Tabs(&mut next), W, |ui| match tab {
                Tab::Settings => self.settings_page(ui, p),
                Tab::About => self.about_page(ui, p),
            });
            self.panel = (!close).then_some(next);
        }
    }

    fn language_window(&mut self, ctx: &Context, p: &Pal) {
        let hint = crate::lang::detect();
        let mut pick = None;
        let close = window(ctx, p, "bahasa", Head::Title("Choose a language / Pilih bahasa"), 380.0, |ui| {
            for (i, l) in Lang::ALL.into_iter().enumerate() {
                if i > 0 {
                    rule(ui, p);
                }
                let (r, b) = ui.allocate_exact_size(vec2(380.0, 54.0), Sense::click());
                let q = ui.painter();
                if b.hovered() || b.has_focus() {
                    q.rect_filled(r, 0.0, p.raised);
                    q.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 0.0, p.blue);
                }
                q.text(pos2(r.left() + PAD, r.center().y), Align2::LEFT_CENTER, l.name(), bold(14.5), p.ink);
                let note = match l {
                    _ if hint != Some(l) => "",
                    Lang::En => "suggested",
                    Lang::Id => "disarankan",
                };
                q.text(pos2(r.right() - PAD - 18.0, r.center().y), Align2::RIGHT_CENTER, note, font(12.5), p.blue);
                q.text(pos2(r.right() - PAD, r.center().y), Align2::RIGHT_CENTER, ico::NEXT, icons(10.0), p.ink3);
                if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    pick = Some(l);
                }
            }
        });
        // Ditutup tanpa memilih: pakai bahasa Inggris, dan tidak ditanya lagi.
        if let Some(l) = pick.or(close.then_some(Lang::En)) {
            self.set_lang(l);
        }
    }

    fn speed_window(&mut self, ctx: &Context, p: &Pal) {
        let mut now = self.speed.as_ref().map(|t| t.state.lock().clone());
        if let Some(s) = now.take_if(|s| s.phase == Phase::Done) {
            self.core().shared.settings.write().speed = Some(s.out);
            self.save_settings();
            self.speed = None;
        }
        let failed = now.take_if(|s| s.phase == Phase::Failed).is_some();
        let live = now.is_some();
        let phase = now.as_ref().map(|s| s.phase);
        let last = self.core().shared.settings.read().speed.clone();
        let done = !live && last.is_some();
        let o: Outcome = now.map(|s| s.out).or(last).unwrap_or_default();
        let demo = self.core().demo;
        let (mut start, mut stop) = (false, false);
        let close = window(ctx, p, "kecepatan", Head::Title(t!("Speed test", "Tes kecepatan")), W, |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(W, 168.0), Sense::hover());
            let q = ui.painter();
            q.rect_filled(r, 0.0, p.page);
            q.vline(r.center().x, r.y_range(), Stroke::new(1.0, p.border));
            let half = |i: f32| Rect::from_min_size(pos2(r.left() + PAD + i * W / 2.0, r.top() + 16.0), vec2(W / 2.0 - 2.0 * PAD, r.height() - 34.0));
            let top = o.down_curve.iter().chain(&o.up_curve).copied().fold(1.0, f32::max) * 1.15;
            // Selama tahapnya berjalan yang tampil adalah laju saat itu; sesudahnya rata-ratanya.
            let value = |v: f32, curve: &[f32]| if done || v > 0.0 { Some(v) } else { curve.last().copied() };
            flow(q, p, half(0.0), (t!("Download", "Unduh"), p.blue), value(o.down, &o.down_curve), &o.down_curve, top);
            flow(q, p, half(1.0), (t!("Upload", "Unggah"), p.orange), value(o.up, &o.up_curve), &o.up_curve, top);
            rule(ui, p);

            let (r, _) = ui.allocate_exact_size(vec2(W, 136.0), Sense::hover());
            let q = ui.painter();
            let cell = |i: f32| Rect::from_min_size(pos2(r.left() + PAD + i * W / 2.0, r.top() + 18.0), vec2(W / 2.0 - 2.0 * PAD, 104.0));
            let ms = |v: Option<f32>| v.map_or("-".into(), |x| format!("{} ms", num(if x < 10.0 { format!("{x:.1}") } else { format!("{x:.0}") })));
            block(q, p, cell(0.0), t!("Latency", "Latensi"), &[
                (t!("Line idle", "Jaringan sepi"), ms(o.idle)),
                (t!("While downloading", "Saat mengunduh"), ms(o.busy_down)),
                (t!("While uploading", "Saat mengunggah"), ms(o.busy_up)),
            ]);
            block(q, p, cell(1.0), t!("Last test", "Tes terakhir"), &[
                (t!("Time", "Waktu"), if done { chart::date_clock(o.t) } else { "-".into() }),
                (t!("Server", "Server"), speed::SERVER.into()),
                (t!("Data used", "Kuota terpakai"), if o.bytes > 0 { format!("{} MB", (o.bytes as f64 / 1e6).round()) } else { "-".into() }),
            ]);
            rule(ui, p);

            let (r, _) = ui.allocate_exact_size(vec2(W, 66.0), Sense::hover());
            let (ic, col, text) = match (phase, o.bloat().filter(|_| done)) {
                _ if failed => (ico::ERR, p.bad, t!("Could not reach the test server", "Server uji tidak terjangkau").to_string()),
                (Some(Phase::Latency), _) => (ico::PULSE, p.blue, t!("Measuring latency", "Mengukur latensi").into()),
                (Some(Phase::Download), _) => (ico::PULSE, p.blue, t!("Measuring download", "Mengukur unduhan").into()),
                (Some(_), _) => (ico::PULSE, p.blue, t!("Measuring upload", "Mengukur unggahan").into()),
                (None, Some(b)) if b < 30.0 => (ico::OK, p.good, t!("Latency stays steady when the line is busy", "Latensi tetap stabil saat jaringan sibuk").into()),
                (None, Some(b)) => (ico::WARN, if b < 100.0 { p.warn } else { p.bad },
                    tf!("Latency rises by {b:.0} ms when the line is busy", "Latensi naik {b:.0} ms saat jaringan sibuk")),
                (None, None) => (ico::INFO, p.ink3, t!("Pause other downloads first", "Jeda dulu unduhan lain").into()),
            };
            let q = ui.painter();
            q.text(pos2(r.left() + PAD, r.top() + 23.0), Align2::LEFT_CENTER, ic, icons(14.0), col);
            q.text(pos2(r.left() + PAD + 24.0, r.top() + 23.0), Align2::LEFT_CENTER, text, font(13.5), p.ink);
            let note = tf!("{} server, up to {} MB of data", "Server {}, kuota paling banyak {} MB", speed::SERVER, speed::CAP_MB);
            q.text(pos2(r.left() + PAD + 24.0, r.top() + 44.0), Align2::LEFT_CENTER, note, font(12.0), p.ink3);
            let spot = Rect::from_min_max(pos2(r.right() - PAD - 120.0, r.top()), pos2(r.right() - PAD, r.bottom()));
            let mut c = ui.new_child(UiBuilder::new().max_rect(spot).layout(Layout::right_to_left(Align::Center)));
            let size = vec2(108.0, 32.0);
            if live {
                stop = c.add(Button::new(t!("Stop", "Hentikan")).corner_radius(3).min_size(size)).clicked();
            } else {
                let s = if done { t!("Test again", "Tes lagi") } else { t!("Start", "Mulai") };
                let b = Button::new(RichText::new(s).color(Color32::WHITE)).fill(p.blue).corner_radius(3).min_size(size);
                start = c.add_enabled(!demo, b).clicked();
            }
        });
        if start {
            let ctx = ctx.clone();
            self.speed = Some(Test::start(move || ctx.request_repaint()));
        }
        // Membuang tesnya juga menghentikannya.
        if stop || close {
            self.speed = None;
        }
        self.speed_open = !close;
    }

    fn delete_window(&mut self, ctx: &Context, p: &Pal, id: i64) {
        let name = self.core().shared.find(id).map(|t| t.read().name.clone()).unwrap_or_default();
        let mut delete = false;
        let close = window(ctx, p, "hapus", Head::Title(t!("Delete target", "Hapus target")), 400.0, |ui| {
            Frame::new().inner_margin(Margin::symmetric(PAD as i8, 18)).show(ui, |ui| {
                ui.label(RichText::new(&name).font(bold(15.0)).color(p.ink));
                ui.add_space(6.0);
                ui.label(RichText::new(t!("All of its history and events are deleted too. This cannot be undone.", "Seluruh riwayat dan kejadiannya ikut terhapus dan tidak bisa dikembalikan.")).color(p.ink2));
                ui.add_space(18.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = Button::new(RichText::new(t!("Delete", "Hapus")).color(Color32::WHITE)).fill(p.bad).corner_radius(3).min_size(vec2(96.0, 30.0));
                    delete = ui.add(b).clicked();
                });
            });
        });
        if delete {
            self.core().remove(id);
            if id == self.sel {
                let s = self.core().shared.settings.read().clone();
                self.select(selected_or_first(&self.core().shared, &s));
            }
        }
        if close || delete {
            self.confirm_delete = None;
        }
    }

    fn settings_page(&mut self, ui: &mut Ui, p: &Pal) {
        let mut s = self.core().shared.settings.read().clone();
        let before = serde_json::to_string(&s).unwrap_or_default();
        let (owner, lang) = (s.lookup_owner, s.lang);
        let db = self.core().db.clone();
        let small = |s: &str| Button::new(RichText::new(s).size(13.0)).corner_radius(3);
        group(ui, p, t!("Display", "Tampilan"), |ui| {
            row(ui, p, t!("Language", "Bahasa"), "", |ui| {
                segmented(ui, p, "bahasa", &mut s.lang, &[(Some(Lang::En), "English"), (Some(Lang::Id), "Indonesia")]);
            });
            row(ui, p, t!("Theme", "Tema"), "", |ui| {
                segmented(ui, p, "tema", &mut s.dark, &[(true, t!("Dark", "Gelap")), (false, t!("Light", "Terang"))]);
            });
        });
        rule(ui, p);
        group(ui, p, t!("Monitoring", "Pemantauan"), |ui| {
            row(ui, p, t!("Notifications", "Notifikasi"), t!("When a target goes down or comes back", "Saat target terputus atau tersambung lagi"), |ui| toggle(ui, p, &mut s.notify));
            row(ui, p, t!("Network owner", "Pemilik jaringan"),
                t!("Looks up public addresses in Team Cymru's DNS. Local addresses are never sent.", "Mencari alamat publik di DNS Team Cymru. Alamat lokal tidak pernah dikirim."),
                |ui| toggle(ui, p, &mut s.lookup_owner));
        });
        rule(ui, p);
        group(ui, p, t!("History", "Riwayat"), |ui| {
            row(ui, p, t!("Keep for", "Simpan selama"), t!("Every ping for 14 days, then per minute", "Tiap ping 14 hari, lalu per menit"), |ui| {
                let step = |s: &str| Button::new(RichText::new(s).font(tech(15.0))).corner_radius(3).min_size(vec2(28.0, 28.0));
                if ui.add_enabled(s.keep_days < 730, step("+")).clicked() {
                    s.keep_days = KEEP.into_iter().find(|d| *d > s.keep_days).unwrap_or(730);
                }
                ui.scope(|ui| {
                    ui.style_mut().override_font_id = Some(tech(13.5));
                    ui.add_sized([86.0, 28.0], egui::DragValue::new(&mut s.keep_days).range(7..=730).suffix(t!(" days", " hari")));
                });
                if ui.add_enabled(s.keep_days > 7, step("-")).clicked() {
                    s.keep_days = KEEP.into_iter().rev().find(|d| *d < s.keep_days).unwrap_or(7);
                }
            });
            row(ui, p, t!("Stored now", "Tersimpan"), "", |ui| {
                if ui.add(small(t!("Open folder", "Buka folder"))).clicked()
                    && let Some(d) = db.parent()
                {
                    crate::report::open(d);
                }
                ui.add_space(8.0);
                ui.label(RichText::new(mb(std::fs::metadata(&db).map_or(0, |m| m.len()))).font(tech(13.5)).color(p.ink));
            });
            row(ui, p, t!("Saved reports", "Laporan"), "", |ui| {
                if ui.add(small(t!("Open folder", "Buka folder"))).clicked() {
                    let _ = std::fs::create_dir_all(crate::report::folder());
                    crate::report::open(&crate::report::folder());
                }
            });
        });
        if let Some(place) = self.place.clone() {
            rule(ui, p);
            group(ui, p, t!("Program", "Program"), |ui| self.program_row(ui, p, &place));
        }
        if serde_json::to_string(&s).unwrap_or_default() != before {
            theme::apply(ui.ctx(), s.dark);
            if owner != s.lookup_owner {
                self.core().shared.names.clear();
            }
            let new = s.lang.filter(|_| s.lang != lang);
            *self.core().shared.settings.write() = s;
            match new {
                Some(l) => self.set_lang(l),
                None => self.save_settings(),
            }
        }
    }

    /// Pasang, perbarui, atau hapus Pingcardia di komputer ini.
    fn program_row(&mut self, ui: &mut Ui, p: &Pal, place: &Place) {
        let (label, hint, action) = match place.state() {
            State::Absent => (t!("Not installed", "Belum terpasang"),
                t!("Adds it to the Start menu and Windows' app list", "Agar muncul di menu Start dan daftar aplikasi").to_string(),
                t!("Install", "Pasang")),
            State::Old(v) => (t!("Installed", "Terpasang"), tf!("Version {v}. You opened {}.", "Versi {v}. Yang Anda buka {}.", about::VERSION), t!("Update", "Perbarui")),
            State::Installed(v) => (t!("Installed", "Terpasang"), tf!("Version {v}", "Versi {v}"), t!("Uninstall", "Hapus")),
        };
        let installed = matches!(place.state(), State::Installed(_));
        let busy = self.setup.is_some();
        let clicked = row(ui, p, label, &hint, |ui| {
            let b = if installed {
                Button::new(RichText::new(action).size(13.0))
            } else {
                Button::new(RichText::new(action).size(13.0).color(Color32::WHITE)).fill(p.blue)
            };
            ui.add_enabled(!busy, b.corner_radius(3).min_size(vec2(86.0, 28.0))).clicked()
        });
        if !clicked {
            return;
        }
        if installed {
            if let Err(e) = std::process::Command::new(place.exe()).arg("--uninstall").spawn() {
                self.toast = Some((e.to_string(), None, std::time::Instant::now()));
            }
            return;
        }
        let (tx, rx) = channel();
        let (place, ctx) = (place.clone(), ui.ctx().clone());
        // Di thread sendiri: antivirus bisa menahan file program yang baru ditulis.
        std::thread::spawn(move || {
            let _ = tx.send(std::env::current_exe().map_err(|e| e.to_string()).and_then(|me| place.install(&me)));
            ctx.request_repaint();
        });
        self.setup = Some(rx);
    }

    fn about_page(&mut self, ui: &mut Ui, p: &Pal) {
        if let Some(u) = self.update_rx.as_ref().and_then(|r| r.try_recv().ok()) {
            (self.update, self.update_rx) = (u, None);
        }
        let sh = self.core().shared.clone();
        let history = std::fs::metadata(&self.core().db).map_or(0, |m| m.len());
        let (r, _) = ui.allocate_exact_size(vec2(W, 92.0), Sense::hover());
        let q = ui.painter();
        logo(q, Rect::from_min_size(pos2(r.left() + PAD, r.top() + 20.0), vec2(52.0, 52.0)));
        let x = r.left() + PAD + 68.0;
        q.text(pos2(x, r.top() + 35.0), Align2::LEFT_CENTER, "Pingcardia", tech(26.0), p.ink);
        q.text(pos2(x, r.top() + 61.0), Align2::LEFT_CENTER, tf!("Made by {}", "Dibuat oleh {}", about::AUTHOR), font(13.0), p.ink2);
        let mut c = ui.new_child(UiBuilder::new()
            .max_rect(Rect::from_min_max(pos2(r.center().x, r.top() + 20.0), pos2(r.right() - PAD, r.bottom() - 16.0)))
            .layout(Layout::top_down(Align::Max)));
        self.update_control(&mut c, p);
        rule(ui, p);

        let (r, _) = ui.allocate_exact_size(vec2(W, 144.0), Sense::hover());
        let q = ui.painter();
        q.rect_filled(r, 0.0, p.page);
        q.vline(r.center().x, r.y_range(), Stroke::new(1.0, p.border));
        let half = |i: f32| Rect::from_min_size(pos2(r.left() + PAD + i * W / 2.0, r.top() + 14.0), vec2(W / 2.0 - 2.0 * PAD, r.height() - 30.0));
        let (mem, cpu): (Vec<f32>, Vec<f32>) = self.usage.iter().copied().unzip();
        // Rata-rata 5 detik: jam prosesor Windows terlalu kasar untuk satu detik.
        let cpu: Vec<f32> = (0..cpu.len()).map(|i| {
            let w = &cpu[i.saturating_sub(4)..=i];
            w.iter().sum::<f32>() / w.len() as f32
        }).collect();
        trace(q, p, half(0.0), t!("Memory", "Memori"), "MB", &mem, 1.0);
        trace(q, p, half(1.0), t!("Processor, one core", "Prosesor, satu inti"), "%", &cpu, 2.0);
        rule(ui, p);

        let (r, _) = ui.allocate_exact_size(vec2(W, 260.0), Sense::hover());
        let q = ui.painter();
        let cell = |i: f32, j: f32| Rect::from_min_size(pos2(r.left() + PAD + i * W / 2.0, r.top() + 18.0 + j * 122.0), vec2(W / 2.0 - 2.0 * PAD, 104.0));
        let day = about::updated();
        block(q, p, cell(0.0, 0.0), t!("Release", "Rilis"), &[
            (t!("Version", "Versi"), about::VERSION.into()),
            (t!("Last update", "Pembaruan terakhir"), format!("{} {}", chart::date(day), chart::local(day).wYear)),
            (t!("License", "Lisensi"), "MIT".into()),
        ]);
        block(q, p, cell(1.0, 0.0), t!("Built with", "Dibuat dengan"), &[
            ("Rust", env!("PINGCARDIA_RUSTC").into()),
            ("egui", env!("PINGCARDIA_EGUI").into()),
            ("SQLite", rusqlite::version().into()),
        ]);
        block(q, p, cell(0.0, 1.0), t!("This session", "Sesi ini"), &[
            (t!("Running for", "Berjalan"), chart::duration(self.started.elapsed().as_millis() as i64)),
            (t!("Probes sent", "Probe terkirim"), thousands(sh.probes_sent.load(Ordering::Relaxed))),
            (t!("Targets", "Target"), sh.targets.read().len().to_string()),
        ]);
        block(q, p, cell(1.0, 1.0), t!("On disk", "Di penyimpanan"), &[
            (t!("Program size", "Ukuran program"), mb(about::program_size())),
            (t!("History size", "Ukuran riwayat"), mb(history)),
            (t!("Total", "Total"), mb(about::program_size() + history)),
        ]);
        rule(ui, p);

        let (r, b) = ui.allocate_exact_size(vec2(W, 46.0), Sense::click());
        let q = ui.painter();
        if b.hovered() || b.has_focus() {
            q.rect_filled(r, CornerRadius { sw: 4, se: 4, ..CornerRadius::ZERO }, p.raised);
        }
        q.text(pos2(r.left() + PAD, r.center().y), Align2::LEFT_CENTER, t!("Source code", "Kode sumber"), font(13.5), p.ink);
        q.text(pos2(r.right() - PAD - 20.0, r.center().y), Align2::RIGHT_CENTER, about::REPO.trim_start_matches("https://"), tech(13.5), p.blue);
        q.text(pos2(r.right() - PAD, r.center().y), Align2::RIGHT_CENTER, ico::LINK, icons(11.0), p.ink3);
        if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            crate::report::open(Path::new(about::REPO));
        }
    }

    fn update_control(&mut self, ui: &mut Ui, p: &Pal) {
        let btn = |s: &str| Button::new(RichText::new(s).size(13.0)).corner_radius(3).min_size(vec2(0.0, 30.0));
        let (msg, col) = match &self.update {
            Update::Unknown => (t!("Only checks when you click", "Hanya mengecek saat diklik").into(), p.ink3),
            Update::Checking => (t!("Checking...", "Mengecek...").into(), p.ink2),
            Update::Latest => (t!("You have the latest version", "Sudah versi terbaru").into(), p.good),
            Update::New(v) => (tf!("Version {v} is available", "Versi {v} tersedia"), p.warn),
            Update::Failed => (t!("Could not reach GitHub", "GitHub tidak bisa dihubungi").into(), p.bad),
        };
        if let Update::New(_) = self.update {
            if ui.add(btn(t!("Download", "Unduh"))).clicked() {
                crate::report::open(Path::new(&format!("{}/releases/latest", about::REPO)));
            }
        } else if ui.add_enabled(!self.core().demo && self.update != Update::Checking, btn(t!("Check for updates", "Cek pembaruan"))).clicked() {
            let (tx, rx) = channel();
            (self.update, self.update_rx) = (Update::Checking, Some(rx));
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(about::check());
                ctx.request_repaint();
            });
        }
        ui.add_space(7.0);
        ui.label(RichText::new(msg).color(col).size(12.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_grouped_by_language() {
        crate::lang::set(Lang::En);
        assert_eq!([0, 999, 1000, 1234567].map(thousands), ["0", "999", "1,000", "1,234,567"]);
        crate::lang::set(Lang::Id);
        assert_eq!(thousands(12345), "12.345");
    }
}
