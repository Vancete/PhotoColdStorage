//! Visor de fotos completas. Original y copia comparten coordenadas y escala, y el divisor permanece en
//! su sitio de la ventana al mover o ampliar la imagen.
use crate::format;
use crate::theme::*;
use egui::{
    pos2, vec2, Color32, ColorImage, CursorIcon, Key, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use image::RgbImage;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Una foto y sus reducciones a la mitad, para mostrarla nítida a cualquier escala.
pub struct Picture {
    levels: Vec<RgbImage>,
    serial: u64,
}
fn half(im: &RgbImage) -> RgbImage {
    let (w, h) = im.dimensions();
    let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
    let src = im.as_raw();
    let stride = w as usize * 3;
    let mut out = Vec::with_capacity(nw as usize * nh as usize * 3);
    for y in 0..nh as usize {
        let a = &src[2 * y * stride..][..stride];
        let b = &src[(2 * y + 1).min(h as usize - 1) * stride..][..stride];
        for x in 0..nw as usize {
            let (l, r) = (6 * x, (2 * x + 1).min(w as usize - 1) * 3);
            for c in 0..3 {
                let s = a[l + c] as u16 + a[r + c] as u16 + b[l + c] as u16 + b[r + c] as u16;
                out.push(((s + 2) / 4) as u8);
            }
        }
    }
    RgbImage::from_raw(nw, nh, out).expect("tamaño")
}
impl Picture {
    pub fn new(im: RgbImage) -> Picture {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let mut levels = vec![im];
        while levels.last().is_some_and(|l| l.width().max(l.height()) > 256) {
            levels.push(half(&levels[levels.len() - 1]));
        }
        Picture { levels, serial: NEXT.fetch_add(1, Ordering::Relaxed) }
    }
    pub fn image(&self) -> &RgbImage {
        &self.levels[0]
    }
    pub fn size(&self) -> Vec2 {
        vec2(self.levels[0].width() as f32, self.levels[0].height() as f32)
    }
}

const TILE: u32 = 512;
/// Trozos de foto ya enviados a la gráfica. Una foto entera puede superar el tamaño máximo de textura.
#[derive(Default)]
pub struct Tiles {
    cache: HashMap<(u64, usize, u32, u32, bool), (TextureHandle, u64)>,
    frame: u64,
}
impl Tiles {
    pub fn next_frame(&mut self) {
        self.frame += 1;
        let now = self.frame;
        self.cache.retain(|_, t| now - t.1 < 90);
    }
    /// Pinta la foto ocupando `at`, visible solo dentro de `clip`.
    pub fn paint(&mut self, painter: &Painter, pic: &Picture, at: Rect, clip: Rect) {
        let clip = clip.intersect(painter.clip_rect());
        let shown = at.intersect(clip);
        if !shown.is_positive() {
            return;
        }
        let painter = painter.with_clip_rect(clip);
        let scale = at.width() * painter.pixels_per_point() / pic.size().x;
        let nearest = scale >= 0.9999;
        let level = if nearest { 0 } else { (1.0 / scale).log2().floor() as usize }.min(pic.levels.len() - 1);
        let im = &pic.levels[level];
        let (w, h) = im.dimensions();
        let k = vec2(at.width() / w as f32, at.height() / h as f32);
        let range = |a: f32, b: f32, k: f32, n: u32| {
            let first = (a / k / TILE as f32).floor().max(0.0) as u32;
            let last = (b / k / TILE as f32).ceil().max(0.0) as u32;
            first..last.min(n.div_ceil(TILE))
        };
        for ty in range(shown.top() - at.top(), shown.bottom() - at.top(), k.y, h) {
            for tx in range(shown.left() - at.left(), shown.right() - at.left(), k.x, w) {
                let (x0, y0) = (tx * TILE, ty * TILE);
                let (cw, ch) = (TILE.min(w - x0), TILE.min(h - y0));
                let now = self.frame;
                let slot = self.cache.entry((pic.serial, level, tx, ty, nearest)).or_insert_with(|| {
                    let options = if nearest { TextureOptions::NEAREST } else { TextureOptions::LINEAR };
                    (painter.ctx().load_texture("tile", cut(im, x0, y0, cw, ch), options), now)
                });
                slot.1 = now;
                let min = at.min + vec2(x0 as f32 * k.x, y0 as f32 * k.y);
                let max = at.min + vec2((x0 + cw) as f32 * k.x, (y0 + ch) as f32 * k.y);
                let (u, v) = (1.0 / (cw + 2) as f32, 1.0 / (ch + 2) as f32);
                let mut mesh = Mesh::with_texture(slot.0.id());
                mesh.add_rect_with_uv(
                    Rect::from_min_max(min, max),
                    Rect::from_min_max(pos2(u, v), pos2(1.0 - u, 1.0 - v)),
                    Color32::WHITE,
                );
                painter.add(Shape::mesh(mesh));
            }
        }
    }
}
/// Un trozo con un píxel de margen, para que no se noten las uniones al reducir.
fn cut(im: &RgbImage, x0: u32, y0: u32, cw: u32, ch: u32) -> ColorImage {
    let (w, h) = im.dimensions();
    let src = im.as_raw();
    let mut out = Vec::with_capacity(((cw + 2) * (ch + 2) * 3) as usize);
    let mut push = |x: u32, y: u32, n: u32| {
        let i = (y as usize * w as usize + x as usize) * 3;
        out.extend_from_slice(&src[i..i + n as usize * 3]);
    };
    for y in 0..ch + 2 {
        let y = (y0 + y).saturating_sub(1).min(h - 1);
        push(x0.saturating_sub(1), y, 1);
        push(x0, y, cw);
        push((x0 + cw).min(w - 1), y, 1);
    }
    ColorImage::from_rgb([cw as usize + 2, ch as usize + 2], &out)
}

/// Rectángulo centrado que ocupa la foto dentro de otro.
pub fn contain(image: Vec2, r: Rect) -> Rect {
    let k = (r.width() / image.x).min(r.height() / image.y);
    Rect::from_center_size(r.center(), image * k)
}

pub struct Canvas {
    first: Arc<Picture>,
    second: Option<Arc<Picture>>,
    pub difference: Option<Arc<Picture>>,
    pub showing_difference: bool,
    /// Empezar a tamaño real en lugar de ajustada.
    native: bool,
    /// Puntos por píxel de la foto. Cero hasta conocer el espacio disponible.
    scale: f32,
    at: Vec2,
    split: f32,
    size: Vec2,
    ppp: f32,
    sliding: bool,
    grabbed: Option<(Pos2, Vec2)>,
}
const GRAB: f32 = 18.0;

impl Canvas {
    pub fn new(first: Arc<Picture>, second: Option<Arc<Picture>>) -> Canvas {
        Canvas {
            native: second.is_some(),
            first,
            second,
            difference: None,
            showing_difference: false,
            scale: 0.0,
            at: Vec2::ZERO,
            split: 0.5,
            size: Vec2::ZERO,
            ppp: 1.0,
            sliding: false,
            grabbed: None,
        }
    }
    fn fit_scale(&self) -> f32 {
        let p = self.first.size();
        (1.0 / self.ppp).min(self.size.y / p.y).min(self.size.x / p.x).max(0.0001)
    }
    fn comparing(&self) -> bool {
        self.second.is_some() && !self.showing_difference
    }
    fn center(&mut self) {
        self.at = (self.size - self.first.size() * self.scale) / 2.0;
        self.place();
    }
    fn place(&mut self) {
        let free = self.size - self.first.size() * self.scale;
        let fix = |at: f32, d: f32| if d > 0.0 { d / 2.0 } else { at.clamp(d, 0.0) };
        self.at = vec2(fix(self.at.x, free.x), fix(self.at.y, free.y));
    }
    fn zoom(&mut self, target: f32, anchor: Option<Vec2>) {
        if self.scale == 0.0 {
            return;
        }
        let anchor = anchor.unwrap_or(self.size / 2.0);
        let target = target.clamp(self.fit_scale(), 8.0 / self.ppp);
        self.at = anchor + (self.at - anchor) * (target / self.scale);
        self.scale = target;
        self.place();
    }
    pub fn fit(&mut self) {
        self.scale = self.fit_scale();
        self.center();
    }
    /// Píxeles de pantalla por cada píxel de la foto.
    pub fn pixels(&mut self, factor: f32) {
        self.zoom(factor / self.ppp, None);
    }
    /// Centra la vista en un punto de la foto, de 0 a 1.
    pub fn look(&mut self, x: f32, y: f32) {
        self.at = self.size / 2.0 - self.first.size() * self.scale * vec2(x, y);
        self.place();
    }
    pub fn divide(&mut self, at: f32) {
        self.split = at.clamp(0.0, 1.0);
    }
    pub fn status(&self) -> String {
        let p = self.first.size();
        let zoom = format::percent((self.scale * self.ppp) as f64, 1);
        format!("{} × {}    ·    {zoom}", p.x, p.y)
    }
    fn keys(&mut self, ui: &Ui) {
        if ui.memory(|m| m.focused().is_some()) {
            return;
        }
        let key = |k| ui.input(|i| i.key_pressed(k));
        if self.comparing() {
            if key(Key::ArrowLeft) {
                self.divide(self.split - 0.04);
            }
            if key(Key::ArrowRight) {
                self.divide(self.split + 0.04);
            }
        }
        if key(Key::Plus) || key(Key::Equals) {
            self.zoom(self.scale * 1.25, None);
        }
        if key(Key::Minus) {
            self.zoom(self.scale * 0.8, None);
        }
        if key(Key::Home) {
            self.fit();
        }
        if key(Key::Num1) {
            self.pixels(1.0);
        }
        if key(Key::Num2) {
            self.pixels(2.0);
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, r: Rect, tiles: &mut Tiles) -> Response {
        let resp = ui.interact(r, ui.id().with("canvas"), Sense::click_and_drag());
        let ppp = ui.pixels_per_point();
        if self.scale == 0.0 {
            (self.size, self.ppp) = (r.size(), ppp);
            self.scale = if self.native { 1.0 / ppp } else { self.fit_scale() };
            self.center();
        } else if self.size != r.size() || self.ppp != ppp {
            self.at += (r.size() - self.size) / 2.0;
            // La escala real se conserva al pasar a otro monitor.
            let scale = self.scale * self.ppp / ppp;
            (self.size, self.ppp) = (r.size(), ppp);
            self.zoom(scale.max(self.fit_scale()), None);
        }
        self.keys(ui);
        self.pointer(ui, r, &resp);

        let painter = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        painter.rect_filled(r, 0.0, Color32::from_rgb(13, 15, 17));
        let snap = |v: f32| (v * ppp).round() / ppp;
        let min = r.min + self.at;
        let at = Rect::from_min_size(pos2(snap(min.x), snap(min.y)), self.first.size() * self.scale);
        match (&self.difference, self.showing_difference) {
            (Some(d), true) => tiles.paint(&painter, d, at, r),
            _ => tiles.paint(&painter, &self.first, at, r),
        }
        if let (Some(second), true) = (&self.second, self.comparing()) {
            let cut = snap(r.left() + self.split * r.width());
            tiles.paint(&painter, second, at, Rect::from_min_max(pos2(cut, r.top()), r.max));
            painter.rect_filled(
                Rect::from_min_max(pos2(cut - 1.0, r.top()), pos2(cut + 1.0, r.bottom())),
                0.0,
                alpha(255, 255, 255, 240),
            );
            let grip = pos2(cut, r.center().y);
            painter.circle_filled(grip, 17.0, ACCENT);
            crate::icons::paint(ui, &painter, "arrow-left-right", grip, 16.0, INK);
        }
        resp
    }
    fn pointer(&mut self, ui: &Ui, r: Rect, resp: &Response) {
        let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else { return };
        let local = pos - r.min;
        let near = |c: &Canvas, x: f32| c.comparing() && (x - c.split * c.size.x).abs() <= GRAB;
        if resp.contains_pointer() {
            // Se consume el desplazamiento para que no mueva también el diálogo.
            let (wheel, pinch) = ui.input_mut(|i| (std::mem::take(&mut i.smooth_scroll_delta).y, i.zoom_delta()));
            if wheel != 0.0 || pinch != 1.0 {
                let factor = if pinch != 1.0 { pinch } else { 1.25f32.powf(wheel / 40.0) };
                self.zoom(self.scale * factor, Some(local));
            }
        }
        if resp.double_clicked() {
            if near(self, local.x) {
                self.divide(0.5);
            } else {
                let fit = self.fit_scale();
                let target = if self.scale > fit + 0.001 { fit } else { 1.0 / self.ppp };
                self.zoom(target, Some(local));
            }
            self.grabbed = None;
        } else if resp.is_pointer_button_down_on() {
            let shift = ui.input(|i| i.modifiers.shift);
            if self.grabbed.is_none() {
                self.sliding = near(self, local.x) || self.comparing() && (shift || self.scale <= self.fit_scale());
                self.grabbed = Some((pos, self.at));
            }
            if self.sliding {
                self.divide(local.x / self.size.x);
            } else if let Some((from, start)) = self.grabbed {
                self.at = start + (pos - from);
                self.place();
            }
        } else {
            self.grabbed = None;
            self.sliding = false;
        }
        if resp.hovered() || resp.is_pointer_button_down_on() {
            ui.ctx().set_cursor_icon(if self.sliding || near(self, local.x) {
                CursorIcon::ResizeHorizontal
            } else if self.scale > self.fit_scale() {
                if self.grabbed.is_some() {
                    CursorIcon::Grabbing
                } else {
                    CursorIcon::Grab
                }
            } else {
                CursorIcon::Crosshair
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reducciones_y_trozos() {
        let im = RgbImage::from_fn(1301, 701, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 7]));
        let p = Picture::new(im.clone());
        assert_eq!(
            p.levels.iter().map(|l| l.dimensions()).collect::<Vec<_>>(),
            [(1301, 701), (651, 351), (326, 176), (163, 88)]
        );
        assert_eq!(p.levels[1].get_pixel(10, 20).0, [21, 41, 7]);
        assert_eq!(p.levels[1].get_pixel(650, 350).0, [(1300 % 256) as u8, (700 % 256) as u8, 7]);
        let c = cut(&im, 1024, 512, 277, 189);
        assert_eq!(c.size, [279, 191]);
        assert_eq!(c.pixels[0], Color32::from_rgb((1023 % 256) as u8, (511 % 256) as u8, 7));
        assert_eq!(c.pixels[279 * 191 - 1], Color32::from_rgb((1300 % 256) as u8, (700 % 256) as u8, 7));
    }

    #[test]
    fn ampliar_y_mover() {
        let p = Arc::new(Picture::new(RgbImage::new(3000, 2000)));
        let mut c = Canvas::new(p.clone(), Some(p));
        (c.size, c.ppp, c.scale) = (vec2(900.0, 500.0), 1.0, 1.0);
        c.center();
        assert_eq!(c.at, vec2(-1050.0, -750.0));
        c.zoom(20.0, Some(vec2(0.0, 0.0)));
        assert_eq!((c.scale, c.at), (8.0, vec2(-8400.0, -6000.0)));
        c.fit();
        assert_eq!((c.scale, c.at), (0.25, vec2(75.0, 0.0)));
        c.zoom(0.01, None);
        assert_eq!(c.scale, 0.25);
        c.divide(1.4);
        assert_eq!(c.split, 1.0);
    }
}
