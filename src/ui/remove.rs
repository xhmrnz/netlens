//! Jendela kecil untuk menghapus Pingcardia, dibuka oleh Windows lewat `Pingcardia.exe --uninstall`.

use super::panels::{mb, row, rule, toggle};
use super::theme::{self, Pal, bold};
use super::{Shot, logo, png};
use crate::install::Place;
use crate::{t, tf};
use eframe::egui::{self, Align, Button, Color32, Frame, Layout, Margin, RichText, Sense, Ui, vec2};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub const SIZE: [f32; 2] = [440.0, 236.0];

enum Step {
    Ask,
    Busy(Receiver<Result<(), String>>),
    Failed(String),
    Done(Instant),
}

pub struct Remove {
    place: Place,
    data: PathBuf,
    /// Ukuran riwayat, dibaca sekali saat dibuka.
    size: u64,
    history: bool,
    step: Step,
    dark: bool,
    shot: Option<Shot>,
}

impl Remove {
    pub fn new(ctx: &egui::Context, place: Place, data: PathBuf, dark: bool, shot: Option<Shot>) -> Self {
        theme::install_fonts(ctx);
        theme::apply(ctx, dark);
        let size = std::fs::metadata(data.join("pingcardia.db")).map_or(0, |m| m.len());
        Remove { place, data, size, history: false, step: Step::Ask, dark, shot }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (place, data, ctx) = (self.place.clone(), self.history.then(|| self.data.clone()), ctx.clone());
        // Di thread sendiri, karena menunggu Pingcardia yang masih terbuka bisa makan beberapa detik.
        std::thread::spawn(move || {
            let _ = tx.send(place.remove(data.as_deref()));
            ctx.request_repaint();
        });
        self.step = Step::Busy(rx);
    }
}

impl eframe::App for Remove {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl Remove {
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let p = Pal::get(self.dark);
        if let Step::Busy(rx) = &self.step
            && let Ok(r) = rx.try_recv()
        {
            self.step = r.map_or_else(Step::Failed, |_| Step::Done(Instant::now()));
        }
        if let Step::Done(at) = self.step {
            if at.elapsed() > Duration::from_secs(2) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        let busy = matches!(self.step, Step::Busy(_));
        let done = matches!(self.step, Step::Done(_));
        let mut go = false;
        egui::CentralPanel::default().frame(Frame::new().fill(p.card)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            Frame::new().inner_margin(Margin::symmetric(20, 18)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                    logo(ui.painter(), r);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.add_space(2.0);
                        let (a, b, c) = match &self.step {
                            Step::Done(_) => (t!("Pingcardia was removed", "Pingcardia sudah dihapus").into(), String::new(), p.ink2),
                            Step::Failed(e) => (t!("Could not remove Pingcardia", "Pingcardia tidak bisa dihapus").into(), e.clone(), p.bad),
                            Step::Busy(_) => (t!("Removing Pingcardia", "Menghapus Pingcardia").into(), String::new(), p.ink2),
                            Step::Ask => (t!("Remove Pingcardia from this PC?", "Hapus Pingcardia dari komputer ini?").to_string(),
                                tf!("Version {}", "Versi {}", crate::about::VERSION), p.ink2),
                        };
                        ui.label(RichText::new(a).font(bold(15.5)).color(p.ink));
                        ui.add_space(4.0);
                        ui.label(RichText::new(b).size(12.5).color(c));
                    });
                });
            });
            if done {
                return;
            }
            rule(ui, p);
            Frame::new().inner_margin(Margin::symmetric(20, 10)).show(ui, |ui| {
                let hint = tf!("{}. Saved reports are kept.", "{}. Laporan tersimpan tetap ada.", mb(self.size));
                row(ui, p, t!("Delete history too", "Hapus riwayat juga"), &hint, |ui| {
                    ui.add_enabled_ui(!busy, |ui| toggle(ui, p, &mut self.history));
                });
            });
            rule(ui, p);
            ui.add_space(16.0);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                ui.add_space(20.0);
                let s = if matches!(self.step, Step::Failed(_)) { t!("Try again", "Coba lagi") } else { t!("Remove", "Hapus") };
                let b = Button::new(RichText::new(s).color(Color32::WHITE)).fill(p.bad).corner_radius(3).min_size(vec2(108.0, 32.0));
                go = ui.add_enabled(!busy, b).clicked();
            });
        });
        if go {
            self.start(&ctx);
        }
        if let Some(s) = self.shot.as_mut().filter(|s| !s.sent && Instant::now() >= s.at) {
            s.sent = true;
            let (path, c2) = (s.path.clone(), ctx.clone());
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let _ = png(&path, &img);
                c2.send_viewport_cmd(egui::ViewportCommand::Close);
            })));
        }
        if self.shot.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::State;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    fn frame(ctx: &egui::Context, a: &mut Remove, events: Vec<Event>) -> Vec<(String, Rect)> {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE.into())), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| a.draw(ui));
        out.textures_delta.clear();
        let mut v = vec![];
        for s in &out.shapes {
            crate::ui::tests::collect(&s.shape, s.clip_rect, &mut v);
        }
        v
    }

    fn click(ctx: &egui::Context, a: &mut Remove, pos: Pos2) {
        frame(ctx, a, vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            frame(ctx, a, vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
        }
    }

    /// Riwayat hanya hilang bila tombolnya dinyalakan.
    #[test]
    fn history_goes_only_when_asked() {
        crate::lang::set(crate::lang::Lang::En);
        for wipe in [false, true] {
            let d = std::env::temp_dir().join(format!("pingcardia-uji-hapus-{wipe}-{}", std::process::id()));
            let (place, data) = (Place::test(&d), d.join("data"));
            std::fs::create_dir_all(&data).unwrap();
            std::fs::write(data.join("pingcardia.db"), b"x").unwrap();
            place.install(&data.join("pingcardia.db")).unwrap();
            let ctx = egui::Context::default();
            let mut a = Remove::new(&ctx, place.clone(), data.clone(), true, None);
            frame(&ctx, &mut a, vec![]);
            let text = frame(&ctx, &mut a, vec![]);
            let at = |s: &str| text.iter().find(|t| t.0 == s).unwrap_or_else(|| panic!("tidak ada {s:?} di {text:?}")).1.center();
            // Semua isi muat di jendela yang ukurannya tetap.
            assert!(text.iter().all(|t| t.1.right() <= SIZE[0] && t.1.bottom() <= SIZE[1]), "{text:?}");
            if wipe {
                click(&ctx, &mut a, egui::pos2(SIZE[0] - 40.0, at("Delete history too").y));
                assert!(a.history);
            }
            click(&ctx, &mut a, at("Remove"));
            let t = Instant::now();
            while !matches!(a.step, Step::Done(_)) {
                // Riwayat tes ini tidak terkait Pingcardia yang mungkin sedang dibuka di komputer yang sama.
                if let Step::Failed(e) = &a.step {
                    assert!(wipe && e.contains("still open"), "{e}");
                    break;
                }
                assert!(t.elapsed().as_secs() < 20);
                std::thread::sleep(Duration::from_millis(20));
                frame(&ctx, &mut a, vec![]);
            }
            if matches!(a.step, Step::Done(_)) {
                assert_eq!((data.join("pingcardia.db").exists(), place.state()), (!wipe, State::Absent));
            }
            let _ = place.remove(None);
            while place.exe().exists() && t.elapsed().as_secs() < 30 {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}
