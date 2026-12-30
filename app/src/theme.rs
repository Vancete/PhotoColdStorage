//! Colores y letra de la aplicación. Son los mismos valores en Windows y en Mac.
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, Vec2, Visuals};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x12, 0x15, 0x17);
pub const PANEL: Color32 = Color32::from_rgb(0x1c, 0x20, 0x23);
pub const SIDE: Color32 = Color32::from_rgb(0x18, 0x1c, 0x1f);
pub const RAISED: Color32 = Color32::from_rgb(0x26, 0x2b, 0x2f);
pub const LINE: Color32 = Color32::from_rgb(0x34, 0x3a, 0x3f);
pub const BORDER: Color32 = Color32::from_rgb(0x3a, 0x41, 0x45);
pub const TEXT: Color32 = Color32::from_rgb(0xf5, 0xf6, 0xf6);
pub const SUB: Color32 = Color32::from_rgb(0xaf, 0xb7, 0xbd);
pub const FAINT: Color32 = Color32::from_rgb(0x90, 0x9a, 0xa2);
pub const ACCENT: Color32 = Color32::from_rgb(0x3f, 0xb8, 0xd6);
pub const ACCENT_SURFACE: Color32 = Color32::from_rgb(0x1c, 0x39, 0x44);
pub const MINT: Color32 = Color32::from_rgb(0x85, 0xdb, 0xc6);
pub const INK: Color32 = Color32::from_rgb(0x06, 0x1f, 0x29);

/// Color con transparencia, con los canales sin premultiplicar.
pub fn alpha(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn semi() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, semi())
}

fn definitions() -> FontDefinitions {
    let mut d = FontDefinitions::default();
    let mut add = |name: &str, data: &'static [u8]| {
        d.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
    };
    add("inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add("inter-semibold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    let base = d.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let with = |first: &str| [vec![first.to_owned()], base.clone()].concat();
    d.families.insert(FontFamily::Proportional, with("inter"));
    d.families.insert(semi(), with("inter-semibold"));
    d
}

/// Letras del sistema para los nombres de fichero en alfabetos que Inter no tiene.
const SYSTEM: &[&str] = &[
    // Windows
    "C:/Windows/Fonts/segoeui.ttf",
    "C:/Windows/Fonts/YuGothM.ttc",
    "C:/Windows/Fonts/msyh.ttc",
    "C:/Windows/Fonts/malgun.ttf",
    "C:/Windows/Fonts/LeelawUI.ttf",
    "C:/Windows/Fonts/Nirmala.ttc",
    // macOS
    "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
    "/System/Library/Fonts/Hiragino Sans GB.ttc",
    "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    // Linux
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];
static EXTENDED: AtomicBool = AtomicBool::new(false);

fn covered(c: char) -> bool {
    matches!(c as u32, 0..=0x058f | 0x1e00..=0x22ff | 0x2500..=0x27bf | 0xfe00..=0xfe0f | 0xfffd)
}
/// Carga las letras del sistema la primera vez que hace falta mostrar un texto que las necesita.
pub fn ensure_glyphs<'a>(ctx: &egui::Context, mut names: impl Iterator<Item = &'a str>) {
    if EXTENDED.load(Ordering::Relaxed) || names.all(|n| n.is_ascii() || n.chars().all(covered)) {
        return;
    }
    EXTENDED.store(true, Ordering::Relaxed);
    let mut d = definitions();
    for (i, path) in SYSTEM.iter().enumerate() {
        if let Ok(b) = std::fs::read(path) {
            let name = format!("system-{i}");
            d.font_data.insert(name.clone(), Arc::new(FontData::from_owned(b)));
            for f in [FontFamily::Proportional, semi()] {
                d.families.entry(f).or_default().push(name.clone());
            }
        }
    }
    ctx.set_fonts(d);
}

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions());
    ctx.set_theme(egui::Theme::Dark);
    ctx.options_mut(|o| {
        // La escala depende del tamaño de la ventana, no de Ctrl y +.
        o.zoom_with_keyboard = false;
    });
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.override_text_color = Some(TEXT);
    v.window_fill = Color32::from_rgb(0x27, 0x2d, 0x30);
    v.window_stroke = Stroke::new(1.0, Color32::from_rgb(0x3b, 0x43, 0x48));
    v.menu_corner_radius = CornerRadius::same(5);
    v.window_corner_radius = CornerRadius::same(5);
    v.popup_shadow = egui::Shadow { offset: [0, 3], blur: 10, spread: 0, color: Color32::from_black_alpha(90) };
    v.selection.bg_fill = Color32::from_rgb(0x2a, 0x6b, 0x7e);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    v.text_cursor.stroke = Stroke::new(1.5, ACCENT);
    v.text_cursor.blink = true;
    v.extreme_bg_color = Color32::TRANSPARENT;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
        w.corner_radius = CornerRadius::same(4);
        w.bg_fill = Color32::from_rgb(0x53, 0x5b, 0x60);
        w.expansion = 0.0;
    }
    v.widgets.hovered.bg_fill = Color32::from_rgb(0x67, 0x71, 0x77);
    v.widgets.active.bg_fill = Color32::from_rgb(0x77, 0x82, 0x88);
    ctx.set_visuals_of(egui::Theme::Dark, v);
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        for (style, id) in &mut s.text_styles {
            *id = match style {
                egui::TextStyle::Heading => semibold(20.0),
                egui::TextStyle::Small => regular(11.0),
                egui::TextStyle::Monospace => FontId::monospace(13.0),
                _ => regular(13.0),
            };
        }
        s.spacing.item_spacing = Vec2::ZERO;
        s.spacing.window_margin = Margin::same(0);
        s.spacing.menu_margin = Margin::symmetric(10, 7);
        s.spacing.tooltip_width = 420.0;
        s.interaction.tooltip_delay = 0.45;
        s.interaction.selectable_labels = false;
        let b = &mut s.spacing.scroll;
        *b = egui::style::ScrollStyle::solid();
        b.bar_width = 7.0;
        b.bar_inner_margin = 2.0;
        b.bar_outer_margin = 1.0;
        b.handle_min_length = 26.0;
    });
}
