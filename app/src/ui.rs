//! Controles dibujados a mano con las medidas del diseño. Todos reciben su rectángulo, sin que el
//! contenido vecino los desplace.
use crate::icons;
use crate::theme::*;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, FontId, Galley, Id, Painter, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::Arc;

/// Alto de una línea simple de texto de tamaño `size`.
pub fn line_height(size: f32) -> f32 {
    (size * 1.21).round()
}

pub fn galley(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap =
        TextWrapping { max_width: width.max(0.0), max_rows: rows, break_anywhere: rows == 1, ..Default::default() };
    ui.painter().layout_job(job)
}
pub fn text_width(ui: &Ui, text: &str, font: FontId) -> f32 {
    galley(ui, text, font, TEXT, f32::INFINITY, 1).size().x
}
/// Una línea con su borde superior izquierdo en `at`, recortada con puntos suspensivos.
pub fn text(ui: &Ui, at: Pos2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let g = galley(ui, text, font, color, width, 1);
    let r = Rect::from_min_size(at, g.size());
    ui.painter().galley(at, g, color);
    r
}
/// Una línea centrada en vertical en `y`, pegada a la izquierda (`Align::Min`), al centro o a la derecha.
pub fn text_mid(ui: &Ui, at: Pos2, s: &str, font: FontId, color: Color32, width: f32, align: Align) -> Rect {
    paint_mid(ui, ui.painter(), at, s, font, color, width, align)
}
fn paint_mid(ui: &Ui, p: &Painter, at: Pos2, s: &str, font: FontId, color: Color32, width: f32, align: Align) -> Rect {
    let g = galley(ui, s, font, color, width, 1);
    let x = at.x - g.size().x * align.to_factor();
    let r = Rect::from_min_size(snap(ui, pos2(x, at.y - g.size().y / 2.0)), g.size());
    p.galley(r.min, g, color);
    r
}
fn snap(ui: &Ui, p: Pos2) -> Pos2 {
    let k = ui.pixels_per_point();
    pos2((p.x * k).round() / k, (p.y * k).round() / k)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Normal,
    Primary,
    Ghost,
}
#[derive(Clone)]
pub struct Button<'a> {
    pub text: &'a str,
    pub icon: Option<(&'a str, f32)>,
    pub tail: Option<(&'a str, f32)>,
    pub kind: Kind,
    pub size: f32,
    pub gap: f32,
    /// El texto a la izquierda y el icono final a la derecha, en vez de centrados.
    pub spread: bool,
    pub pad: Vec2,
    pub radius: u8,
    pub fill: Option<Color32>,
    pub border: Option<Color32>,
    pub color: Option<Color32>,
    pub enabled: bool,
    pub tip: String,
    pub label: &'a str,
}
impl<'a> Button<'a> {
    pub fn new(text: &'a str) -> Self {
        Button {
            text,
            icon: None,
            tail: None,
            kind: Kind::Normal,
            size: 13.0,
            gap: 9.0,
            spread: false,
            pad: vec2(16.0, 10.0),
            radius: 9,
            fill: None,
            border: None,
            color: None,
            enabled: true,
            tip: String::new(),
            label: text,
        }
    }
    pub fn ghost(text: &'a str) -> Self {
        Button { kind: Kind::Ghost, pad: vec2(10.0, 8.0), ..Self::new(text) }
    }
    pub fn icon(icon: &'a str, size: f32, label: &'a str) -> Self {
        Button { icon: Some((icon, size)), pad: Vec2::ZERO, label, tip: label.to_owned(), ..Self::ghost("") }
    }
    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }
    pub fn with(mut self, icon: &'a str, size: f32) -> Self {
        self.icon = Some((icon, size));
        self
    }
    pub fn pad(mut self, x: f32, y: f32) -> Self {
        self.pad = vec2(x, y);
        self
    }
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }
    pub fn fill(mut self, c: Color32) -> Self {
        self.fill = Some(c);
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn tip(mut self, s: impl Into<String>) -> Self {
        self.tip = s.into();
        self
    }
    fn content(&self, ui: &Ui, width: f32) -> (Option<Arc<Galley>>, f32) {
        let extra = [self.icon, self.tail].iter().flatten().map(|i| i.1).sum::<f32>()
            + self.gap * (!self.text.is_empty()) as u8 as f32 * [self.icon, self.tail].iter().flatten().count() as f32;
        let g = (!self.text.is_empty())
            .then(|| galley(ui, self.text, semibold(self.size), Color32::PLACEHOLDER, (width - extra).max(0.0), 1));
        let w = extra + g.as_ref().map_or(0.0, |g| g.size().x);
        (g, w)
    }
    /// Tamaño con sus márgenes interiores.
    pub fn measure(&self, ui: &Ui) -> Vec2 {
        let (_, w) = self.content(ui, f32::INFINITY);
        let h = [self.icon, self.tail].iter().flatten().map(|i| i.1).fold(0.0, f32::max);
        let h = if self.text.is_empty() { h } else { h.max(line_height(self.size)) };
        vec2((w + 2.0 * self.pad.x).ceil(), (h + 2.0 * self.pad.y).round())
    }
    pub fn show(&self, ui: &mut Ui, rect: Rect) -> Response {
        let sense = if self.enabled { Sense::click() } else { Sense::hover() };
        let id = ui.id().with(("button", self.label, self.icon.map(|i| i.0), rect.min.x as i32, rect.min.y as i32));
        self.show_id(ui, rect, id, sense)
    }
    fn show_id(&self, ui: &mut Ui, rect: Rect, id: Id, sense: Sense) -> Response {
        let r = ui.interact(rect, id, sense);
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, self.enabled, self.label));
        let mut p = ui.painter().clone();
        if !self.enabled {
            p.multiply_opacity(0.42);
        }
        let (fill, border, color) = match self.kind {
            Kind::Normal => (RAISED, BORDER, TEXT),
            Kind::Primary => (ACCENT, ACCENT, INK),
            Kind::Ghost => (Color32::TRANSPARENT, Color32::TRANSPARENT, SUB),
        };
        let (fill, color) = (self.fill.unwrap_or(fill), self.color.unwrap_or(color));
        let border = if r.has_focus() { ACCENT } else { self.border.unwrap_or(border) };
        let radius = CornerRadius::same(self.radius);
        p.rect(rect, radius, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        if self.enabled {
            if r.is_pointer_button_down_on() {
                p.rect_filled(rect, radius, alpha(0, 0, 0, 0x28));
            } else if r.hovered() {
                p.rect_filled(rect, radius, alpha(255, 255, 255, 0x14));
            }
        }
        let (g, w) = self.content(ui, rect.width() - 2.0 * self.pad.x);
        let mut x = if self.spread { rect.left() + self.pad.x } else { rect.center().x - w / 2.0 };
        if let Some((name, s)) = self.icon {
            icons::paint(ui, &p, name, snap(ui, pos2(x + s / 2.0, rect.center().y)), s, color);
            x += s + self.gap;
        }
        if let Some(g) = g {
            let at = snap(ui, pos2(x, rect.center().y - g.size().y / 2.0));
            x += g.size().x + self.gap;
            p.galley(at, g, color);
        }
        if let Some((name, s)) = self.tail {
            if self.spread {
                x = rect.right() - self.pad.x - s;
            }
            icons::paint(ui, &p, name, snap(ui, pos2(x + s / 2.0, rect.center().y)), s, color);
        }
        self.hint(r)
    }
    fn hint(&self, r: Response) -> Response {
        let r = if self.enabled { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
        if self.tip.is_empty() {
            r
        } else {
            r.on_hover_text(egui::RichText::new(&self.tip).size(12.0))
        }
    }
}

fn dropdown_button(current: &str) -> Button<'_> {
    let b = Button { spread: true, tail: Some(("chevron-down", 13.0)), ..Button::new(current) };
    b.pad(13.0, 6.0)
}
/// Ancho justo de una lista desplegable que muestra `current`.
pub fn dropdown_width(ui: &Ui, current: &str) -> f32 {
    dropdown_button(current).measure(ui).x
}
/// Lista desplegable que ocupa `r`. Devuelve la opción que se elija.
pub fn dropdown<T: Copy + PartialEq>(ui: &mut Ui, r: Rect, options: &[(T, &str)], chosen: T) -> Option<T> {
    let current = options.iter().find(|o| o.0 == chosen).map_or("", |o| o.1);
    let resp = dropdown_button(current).show(ui, r);
    let popup = egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).gap(5.0);
    let frame = egui::Frame::NONE
        .fill(Color32::from_rgb(0x27, 0x2d, 0x30))
        .stroke(Stroke::new(1.0, Color32::from_rgb(0x3b, 0x43, 0x48)));
    let mut picked = None;
    popup.frame(frame.corner_radius(9).inner_margin(5).shadow(ui.visuals().popup_shadow)).show(|ui| {
        let w = options.iter().map(|o| text_width(ui, o.1, semibold(13.0))).fold(0.0, f32::max) + 48.0;
        // Al menos como el botón, contando el margen y el borde.
        let w = w.max(r.width() - 12.0);
        for &(value, name) in options {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
            let on = value == chosen;
            resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, name));
            if resp.hovered() || resp.has_focus() {
                ui.painter().rect_filled(r, 6.0, alpha(255, 255, 255, 0x14));
            }
            text_mid(ui, pos2(r.left() + 10.0, r.center().y), name, regular(13.0), TEXT, w, Align::Min);
            if on {
                icons::paint(ui, ui.painter(), "check", pos2(r.right() - 16.0, r.center().y), 14.0, ACCENT);
            }
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                picked = Some(value);
                ui.close();
            }
        }
    });
    picked
}

/// Interruptor con su etiqueta a la izquierda. Devuelve la respuesta de toda la fila.
pub fn toggle(ui: &mut Ui, rect: Rect, label: &str, font: FontId, on: &mut bool, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let mut r = ui.interact(rect, ui.id().with(("toggle", label)), sense);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, *on, label));
    let mut p = ui.painter().clone();
    if !enabled {
        p.multiply_opacity(0.4);
    }
    paint_mid(ui, &p, rect.left_center(), label, font, TEXT, rect.width() - 46.0, Align::Min);
    let track = Rect::from_min_size(pos2(rect.right() - 34.0, rect.center().y - 10.0), vec2(34.0, 20.0));
    let t = ui.ctx().animate_bool_with_time(r.id, *on, 0.12);
    let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, t);
    p.rect_filled(track, 10.0, mix(Color32::from_rgb(0x46, 0x4e, 0x53), ACCENT));
    if r.has_focus() {
        p.rect_stroke(track.expand(2.0), 12.0, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
    }
    let x = egui::lerp(track.left() + 10.0..=track.right() - 10.0, t);
    p.circle_filled(pos2(x, track.center().y), 7.0, mix(Color32::from_rgb(0xe3, 0xe7, 0xe8), INK));
    if enabled {
        r.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        r
    }
}

/// Campo de texto sin marco propio dentro de un recuadro redondeado.
pub struct Field<'a> {
    pub id: &'a str,
    pub hint: &'a str,
    pub icon: bool,
    pub fill: Color32,
    pub radius: f32,
    pub size: f32,
    pub password: bool,
    pub limit: usize,
    pub accent_on_focus: bool,
    pub right: f32,
}
impl Field<'_> {
    pub fn id(ui: &Ui, name: &str) -> Id {
        ui.id().with(("field", name))
    }
    pub fn show(&self, ui: &mut Ui, rect: Rect, value: &mut String) -> Response {
        let id = Field::id(ui, self.id);
        let focused = ui.memory(|m| m.has_focus(id));
        let border = if focused && self.accent_on_focus { ACCENT } else { LINE };
        ui.painter().rect(rect, self.radius, self.fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let mut inner = rect.shrink2(vec2(12.0, 1.0));
        inner.max.x -= self.right;
        if self.icon {
            icons::paint(ui, ui.painter(), "search", pos2(inner.left() + 7.5, inner.center().y), 15.0, FAINT);
            inner.min.x += 25.0;
        }
        if value.is_empty() {
            text_mid(ui, inner.left_center(), self.hint, regular(self.size), FAINT, inner.width(), Align::Min);
        }
        let h = line_height(self.size) + 2.0;
        let edit = egui::TextEdit::singleline(value)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .font(regular(self.size))
            .text_color(TEXT)
            .password(self.password)
            .char_limit(self.limit)
            .desired_width(inner.width());
        let at = Rect::from_center_size(inner.center(), vec2(inner.width(), h));
        let r = ui.put(at, edit);
        // Un clic en el margen del recuadro también lleva al campo.
        if ui.interact(rect, id.with("frame"), Sense::CLICK).on_hover_cursor(CursorIcon::Text).clicked() {
            r.request_focus();
        }
        r
    }
}

/// Anuncia un texto pintado a los lectores de pantalla.
pub fn spoken(ui: &mut Ui, r: Rect, s: &str) {
    let id = ui.next_auto_id();
    ui.skip_ahead_auto_ids(1);
    ui.interact(r, id, Sense::hover()).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, s));
}

/// Coloca textos y controles de arriba abajo, como el cuerpo de un diálogo.
pub struct Flow<'u> {
    pub ui: &'u mut Ui,
    pub x: f32,
    pub w: f32,
    pub y: f32,
    top: f32,
}
#[derive(Clone, Copy)]
pub struct Tone(pub f32, pub Color32, pub bool);
impl<'u> Flow<'u> {
    pub fn new(ui: &'u mut Ui) -> Self {
        let r = ui.available_rect_before_wrap();
        Flow { x: r.left(), w: r.width(), y: r.top(), top: r.top(), ui }
    }
    pub fn gap(&mut self, h: f32) {
        self.y += h;
    }
    pub fn take(&mut self, h: f32) -> Rect {
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, h));
        self.y += h;
        r
    }
    fn job(&self, s: &str, tone: Tone, width: f32) -> Arc<Galley> {
        let Tone(size, color, bold) = tone;
        let font = if bold { semibold(size) } else { regular(size) };
        let mut f = TextFormat::simple(font, color);
        f.line_height = Some((size * 1.48).round());
        let mut job = LayoutJob::single_section(s.to_owned(), f);
        job.wrap.max_width = width;
        self.ui.painter().layout_job(job)
    }
    /// Párrafo con el interlineado de los diálogos, separado `top` puntos de lo anterior.
    pub fn line(&mut self, s: &str, tone: Tone, top: f32) -> Rect {
        self.gap(top);
        let g = self.job(s, tone, self.w);
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, g.size().y));
        self.ui.painter().galley(r.min, g, tone.1);
        spoken(self.ui, r, s);
        self.y = r.bottom();
        r
    }
    /// Párrafo con un interlineado concreto. Lo que sobra queda debajo de cada línea.
    pub fn text(&mut self, s: &str, size: f32, color: Color32, height: f32) -> Rect {
        let bold = color == TEXT;
        let mut f = TextFormat::simple(if bold { semibold(size) } else { regular(size) }, color);
        f.line_height = Some(height);
        let mut job = LayoutJob::single_section(s.to_owned(), f);
        job.wrap.max_width = self.w;
        let g = self.ui.painter().layout_job(job);
        let r = Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, g.size().y));
        self.ui.painter().galley(r.min, g, color);
        spoken(self.ui, r, s);
        self.y = r.bottom();
        r
    }
    pub fn centered(&mut self, s: &str, tone: Tone, rect: Rect) {
        let g = self.job(s, tone, rect.width());
        let at = rect.center() - g.size() / 2.0;
        self.ui.painter().galley(at, g, tone.1);
    }
    /// Dos textos en la misma línea, uno a cada lado.
    pub fn pair(&mut self, left: (&str, Tone), right: (&str, Tone)) -> Rect {
        let b = self.job(right.0, right.1, self.w * 0.7);
        let a = self.job(left.0, left.1, (self.w - b.size().x - 10.0).max(20.0));
        let r = self.take(a.size().y.max(b.size().y));
        let p = self.ui.painter();
        p.galley(pos2(r.left(), r.center().y - a.size().y / 2.0), a, left.1 .1);
        p.galley(pos2(r.right() - b.size().x, r.center().y - b.size().y / 2.0), b, right.1 .1);
        r
    }
    pub fn rule(&mut self, margin: f32) {
        self.gap(margin);
        let r = self.take(1.0);
        self.ui.painter().rect_filled(r, 0.0, LINE);
        self.gap(margin);
    }
    pub fn button(&mut self, text: &str, primary: bool) -> Response {
        self.button_with(Button::new(text), primary, 9.0)
    }
    pub fn button_with(&mut self, mut b: Button, primary: bool, top: f32) -> Response {
        self.gap(top);
        let r = self.take(41.0);
        if primary {
            b.kind = Kind::Primary;
        }
        b.show(self.ui, r)
    }
    /// Fila de botones del mismo ancho.
    pub fn row(&mut self, buttons: &[(&str, bool, bool, &str)], top: f32, gap: f32) -> Option<usize> {
        self.gap(top);
        let r = self.take(41.0);
        let n = buttons.len() as f32;
        let w = (r.width() - gap * (n - 1.0)) / n;
        let mut hit = None;
        for (i, (text, primary, enabled, tip)) in buttons.iter().enumerate() {
            let at = Rect::from_min_size(pos2(r.left() + i as f32 * (w + gap), r.top()), vec2(w, r.height()));
            let mut b = Button::new(text).enabled(*enabled).tip(*tip).pad(6.0, 10.0);
            if *primary {
                b.kind = Kind::Primary;
            }
            if b.show(self.ui, at).clicked() {
                hit = Some(i);
            }
        }
        hit
    }
    pub fn toggle(&mut self, label: &str, info: &str, on: &mut bool, enabled: bool) -> Response {
        self.gap(15.0);
        let r = self.take(20.0);
        let r = toggle(self.ui, r, label, regular(14.0), on, enabled);
        if !info.is_empty() {
            self.line(info, Tone(12.0, SUB, false), 4.0);
        }
        r
    }
    /// Reserva en el contenedor todo lo pintado. Devuelve el alto usado.
    pub fn end(self) -> f32 {
        let h = self.y - self.top;
        self.ui.advance_cursor_after_rect(Rect::from_min_size(pos2(self.x, self.top), vec2(self.w, h)));
        h
    }
}

/// Imagen que cubre todo el rectángulo, recortada por igual a ambos lados.
pub fn cover_uv(image: Vec2, rect: Vec2) -> Rect {
    let k = (rect.x / image.x).max(rect.y / image.y);
    let half = vec2(rect.x / (image.x * k), rect.y / (image.y * k)) / 2.0;
    Rect::from_min_max(pos2(0.5 - half.x, 0.5 - half.y), pos2(0.5 + half.x, 0.5 + half.y))
}
/// Pinta una textura con las esquinas redondeadas.
pub fn picture(p: &Painter, rect: Rect, radius: f32, texture: egui::TextureId, uv: Rect, tint: Color32) {
    p.add(egui::epaint::RectShape::filled(rect, CornerRadius::same(radius as u8), tint).with_texture(texture, uv));
}
