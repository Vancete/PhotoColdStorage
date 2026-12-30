//! El icono de la aplicación, el de los archivos .pcs y la foto de la portada, al tamaño exacto de pantalla.
use crate::pixels;
use egui::{Color32, ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2};
use image::RgbaImage;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    App,
    Archive,
}
#[derive(Default)]
pub struct Art {
    icons: HashMap<Icon, RgbaImage>,
    sizes: HashMap<(Icon, u32), TextureHandle>,
    cover: Option<(u32, TextureHandle)>,
}
fn source(icon: Icon) -> RgbaImage {
    let b: &[u8] = match icon {
        Icon::App => include_bytes!("../assets/images/app.png"),
        Icon::Archive => include_bytes!("../assets/images/archive.png"),
    };
    image::load_from_memory(b).map(|i| i.into_rgba8()).unwrap_or_default()
}
/// Icono de la ventana.
pub fn window_icon() -> egui::IconData {
    let im = source(Icon::App);
    egui::IconData { width: im.width(), height: im.height(), rgba: im.into_raw() }
}
impl Art {
    /// Pinta un icono centrado en `at` con `size` puntos de lado.
    pub fn icon(&mut self, p: &Painter, icon: Icon, at: Pos2, size: f32) {
        let ppp = p.pixels_per_point();
        let px = (size * ppp).round() as u32;
        let im = self.icons.entry(icon).or_insert_with(|| source(icon));
        let t = self.sizes.entry((icon, px)).or_insert_with(|| {
            // Reducir con el color ya multiplicado por la transparencia evita bordes oscuros.
            let mut a = im.clone();
            for p in a.pixels_mut() {
                let [r, g, b, k] = p.0;
                let m = |c: u8| ((c as u16 * k as u16 + 127) / 255) as u8;
                p.0 = [m(r), m(g), m(b), k];
            }
            let a = image::imageops::resize(&a, px, px, image::imageops::FilterType::CatmullRom);
            let pixels = a.pixels().map(|p| {
                let [r, g, b, k] = p.0;
                Color32::from_rgba_premultiplied(r.min(k), g.min(k), b.min(k), k)
            });
            let c = ColorImage::new([px as usize, px as usize], pixels.collect());
            p.ctx().load_texture("icon", c, TextureOptions::LINEAR)
        });
        let side = px as f32 / ppp;
        let min = at - Vec2::splat(side / 2.0);
        let min = Pos2::new((min.x * ppp).round() / ppp, (min.y * ppp).round() / ppp);
        let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
        p.image(t.id(), Rect::from_min_size(min, Vec2::splat(side)), uv, Color32::WHITE);
    }
    /// La portada, algo mayor que los píxeles que va a ocupar.
    pub fn cover(&mut self, ctx: &Context, need: u32) -> Option<&TextureHandle> {
        let step = need.div_ceil(400).clamp(2, 6) * 400;
        if self.cover.as_ref().map(|c| c.0) != Some(step) {
            let im = pixels::full(include_bytes!("../assets/images/cover.jpg"))?;
            let im = crate::thumbs::to_color(&pixels::reduce(im, step, 1, true));
            self.cover = Some((step, ctx.load_texture("cover", im, TextureOptions::LINEAR)));
        }
        self.cover.as_ref().map(|c| &c.1)
    }
}
