use crate::diagnose::Level;
use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke};
use std::sync::Arc;

pub struct Pal {
    pub page: Color32,
    pub card: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub grid: Color32,
    pub ink: Color32,
    pub ink2: Color32,
    pub ink3: Color32,
    pub blue: Color32,
    pub orange: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub serious: Color32,
    pub bad: Color32,
    pub dark: bool,
}

const fn c(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

pub const DARK: Pal = Pal {
    page: c(0x0e1116),
    card: c(0x161a20),
    raised: c(0x1f252d),
    border: c(0x2a313b),
    grid: c(0x262c35),
    ink: c(0xeef1f5),
    ink2: c(0xa3adba),
    ink3: c(0x7c8795),
    blue: c(0x338ced),
    orange: c(0xe76624),
    good: c(0x0aac23),
    warn: c(0xfbb315),
    serious: c(0xf18a59),
    bad: c(0xe5484a),
    dark: true,
};

pub const LIGHT: Pal = Pal {
    page: c(0xf4f6f8),
    card: c(0xffffff),
    raised: c(0xeef1f4),
    border: c(0xdde2e8),
    grid: c(0xe7eaee),
    ink: c(0x171b21),
    ink2: c(0x56606d),
    ink3: c(0x6d7784),
    blue: c(0x257de0),
    orange: c(0xf47230),
    good: c(0x0a8f1e),
    warn: c(0xc98500),
    serious: c(0xd9622b),
    bad: c(0xd23133),
    dark: false,
};

impl Pal {
    pub fn get(dark: bool) -> &'static Pal {
        if dark { &DARK } else { &LIGHT }
    }
    pub fn level(&self, l: Level) -> Color32 {
        match l {
            Level::Unknown => self.ink3,
            Level::Good => self.good,
            Level::Warning => self.warn,
            Level::Serious => self.serious,
            Level::Critical => self.bad,
        }
    }
    /// Satu warna biru dari redup (rendah) ke kuat (tinggi), t = 0..1.
    pub fn heat(&self, t: f32) -> Color32 {
        const RAMP: [u32; 7] = [0x0e3d7e, 0x1757ac, 0x2370cd, 0x338ced, 0x6aabf1, 0x9dc8f7, 0xcce3fd];
        let t = t.clamp(0.0, 1.0);
        let x = if self.dark { t } else { 1.0 - t } * (RAMP.len() - 1) as f32;
        let i = (x as usize).min(RAMP.len() - 2);
        mix(c(RAMP[i]), c(RAMP[i + 1]), x - i as f32)
    }
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

pub fn fade(c: Color32, a: f32) -> Color32 {
    c.gamma_multiply(a)
}

// Kode Segoe MDL2 Assets, tersedia di Windows 10 dan 11.
pub mod ico {
    pub const OK: char = '\u{E73E}';
    pub const WARN: char = '\u{E7BA}';
    pub const ERR: char = '\u{E711}';
    pub const WAIT: char = '\u{E712}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const DEL: char = '\u{E74D}';
    pub const ADD: char = '\u{E710}';
    pub const GEAR: char = '\u{E713}';
    pub const SAVE: char = '\u{E74E}';
    pub const WIFI: char = '\u{E701}';
    pub const ETH: char = '\u{E839}';
    pub const PC: char = '\u{E7F4}';
    pub const ROUTER: char = '\u{E968}';
    pub const GLOBE: char = '\u{E774}';
    pub const CLOUD: char = '\u{E753}';
    pub const FLAG: char = '\u{E7C1}';
    pub const SWAP: char = '\u{E8AB}';
    pub const CLOCK: char = '\u{E823}';
    pub const INFO: char = '\u{E946}';
    pub const PULSE: char = '\u{E9D9}';
    pub const CLOSE: char = '\u{E8BB}';
    pub const NEXT: char = '\u{E76C}';
    pub const LINK: char = '\u{E8A7}';
    pub const SPEED: char = '\u{EC4A}';
}

pub fn level_icon(l: Level) -> char {
    match l {
        Level::Unknown => ico::WAIT,
        Level::Good => ico::OK,
        Level::Warning | Level::Serious => ico::WARN,
        Level::Critical => ico::ERR,
    }
}

pub fn font(s: f32) -> FontId {
    FontId::new(s, FontFamily::Proportional)
}
pub fn bold(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("bold".into()))
}
/// Bahnschrift (DIN), huruf bawaan Windows bergaya panel instrumen: judul jendela dan angka.
pub fn tech(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("tech".into()))
}
pub fn icons(s: f32) -> FontId {
    FontId::new(s, FontFamily::Name("icons".into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    let base = f.families[&FontFamily::Proportional].clone();
    let dir = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()) + "\\Fonts\\";
    let add = |f: &mut FontDefinitions, key: &str, file: &str, fam: FontFamily| {
        let mut list = base.clone();
        if let Ok(b) = std::fs::read(format!("{dir}{file}")) {
            f.font_data.insert(key.into(), Arc::new(FontData::from_owned(b)));
            list.insert(0, key.into());
        }
        f.families.insert(fam, list);
    };
    add(&mut f, "segoe", "segoeui.ttf", FontFamily::Proportional);
    add(&mut f, "segoe-semibold", "seguisb.ttf", FontFamily::Name("bold".into()));
    add(&mut f, "bahnschrift", "bahnschrift.ttf", FontFamily::Name("tech".into()));
    // Bahnschrift duduk lebih tinggi daripada Segoe UI; turunkan supaya sebaris.
    if let Some(d) = f.font_data.get_mut("bahnschrift") {
        Arc::make_mut(d).tweak.y_offset_factor = 0.19;
    }
    add(&mut f, "mdl2", "segmdl2.ttf", FontFamily::Name("icons".into()));
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = Pal::get(dark);
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.page;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.raised;
    v.faint_bg_color = p.raised;
    v.hyperlink_color = p.blue;
    v.selection.bg_fill = fade(p.blue, 0.45);
    v.selection.stroke = Stroke::new(1.0, p.ink);
    let r = CornerRadius::same(6);
    for (w, bg) in [
        (&mut v.widgets.noninteractive, p.card),
        (&mut v.widgets.inactive, p.raised),
        (&mut v.widgets.hovered, mix(p.raised, p.ink3, 0.25)),
        (&mut v.widgets.active, mix(p.raised, p.ink3, 0.4)),
        (&mut v.widgets.open, mix(p.raised, p.ink3, 0.25)),
    ] {
        w.bg_fill = bg;
        w.weak_bg_fill = bg;
        w.corner_radius = r;
        w.expansion = 0.0;
        w.bg_stroke = Stroke::new(1.0, p.border);
        w.fg_stroke = Stroke::new(1.0, p.ink);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.ink3);
    let theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_visuals_of(theme, v);
    ctx.style_mut_of(theme, |s| {
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        for (k, f) in s.text_styles.iter_mut() {
            f.size = match k {
                egui::TextStyle::Small => 11.5,
                egui::TextStyle::Heading => 19.0,
                _ => 13.5,
            };
        }
    });
}
