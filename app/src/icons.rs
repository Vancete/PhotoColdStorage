//! Iconos Lucide (ISC) y algunos dibujados con el mismo trazo. Se tiñen al pintarlos.
use egui::{load::Bytes, Color32, Painter, Rect, Vec2};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

macro_rules! icons {
    ($($name:literal),* $(,)?) => { &[$(($name, include_str!(concat!("../assets/icons/", $name, ".svg")))),*] };
}
const SOURCES: &[(&str, &str)] = icons![
    "arrow-left-right",
    "check",
    "chevron-down",
    "chevron-left",
    "chevron-right",
    "copy",
    "cpu",
    "file-text",
    "folder",
    "folder-plus",
    "history",
    "house",
    "image",
    "open-file",
    "plus",
    "rows",
    "search",
    "settings",
    "shield",
    "sort",
    "tiles",
    "upload",
    "video",
    "x",
];

fn white() -> &'static HashMap<&'static str, Arc<[u8]>> {
    static MAP: OnceLock<HashMap<&'static str, Arc<[u8]>>> = OnceLock::new();
    MAP.get_or_init(|| {
        let line =
            |s: &str| s.replace("currentColor", "#ffffff").replace("stroke-width=\"2\"", "stroke-width=\"1.75\"");
        SOURCES.iter().map(|(n, s)| (*n, Arc::from(line(s).into_bytes()))).collect()
    })
}
/// Pinta el icono centrado en `at`. El dibujo ocupa unos `size` puntos, sin contar el margen que
/// Lucide deja alrededor.
pub fn paint(ui: &egui::Ui, painter: &Painter, name: &str, at: egui::Pos2, size: f32, tint: Color32) {
    let Some(bytes) = white().get(name) else { return };
    let k = ui.pixels_per_point();
    let size = (size * 1.2 * k).round() / k;
    let min = at - Vec2::splat(size / 2.0);
    let min = egui::pos2((min.x * k).round() / k, (min.y * k).round() / k);
    let r = Rect::from_min_size(min, Vec2::splat(size));
    let image = egui::Image::from_bytes(format!("bytes://icons/{name}.svg"), Bytes::Shared(bytes.clone()));
    if let Ok(egui::load::TexturePoll::Ready { texture }) = image.load_for_size(ui.ctx(), Vec2::splat(size)) {
        painter.image(texture.id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
    }
}
