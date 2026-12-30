//! Pantalla de inicio.
use crate::app::{shortcut, shortcut_shift, Action, App};
use crate::art::Icon;
use crate::format;
use crate::i18n::*;
use crate::theme::*;
use crate::ui::*;
use egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Mesh, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
};

/// Degradado horizontal con las esquinas ya recortadas por la foto.
fn shade(ui: &Ui, r: Rect, radius: f32) {
    const STOPS: [(f32, u8); 5] = [(0.0, 0xf0), (0.31, 0xc4), (0.59, 0x46), (0.88, 0x06), (1.0, 0x06)];
    let color = |t: f32| {
        let i = STOPS.iter().rposition(|s| s.0 <= t).unwrap_or(0).min(STOPS.len() - 2);
        let ((a, x), (b, y)) = (STOPS[i], STOPS[i + 1]);
        alpha(0x09, 0x15, 0x1f, egui::lerp(x as f32..=y as f32, ((t - a) / (b - a)).clamp(0.0, 1.0)).round() as u8)
    };
    // Cortes en los cambios de pendiente y a lo largo de las esquinas.
    let mut xs: Vec<f32> = STOPS.iter().map(|s| r.left() + s.0 * r.width()).collect();
    for i in 0..=24 {
        let d = radius * (1.0 - (i as f32 / 24.0 * std::f32::consts::FRAC_PI_2).cos());
        xs.extend([r.left() + d, r.right() - d]);
    }
    xs.sort_by(f32::total_cmp);
    xs.dedup();
    let mut m = Mesh::default();
    for x in xs {
        let d = (r.left() + radius - x).max(x - r.right() + radius).max(0.0);
        let dy = radius - (radius * radius - d * d).max(0.0).sqrt();
        let c = color((x - r.left()) / r.width());
        m.colored_vertex(pos2(x, r.top() + dy), c);
        m.colored_vertex(pos2(x, r.bottom() - dy), c);
        let n = m.vertices.len() as u32;
        if n >= 4 {
            m.add_triangle(n - 4, n - 3, n - 2);
            m.add_triangle(n - 3, n - 2, n - 1);
        }
    }
    ui.painter().add(egui::Shape::mesh(m));
}

impl App {
    pub(crate) fn home(&mut self, ui: &mut Ui, out: &mut Vec<Action>) {
        let r = ui.max_rect();
        let r = Rect::from_min_max(r.min + vec2(36.0, 24.0), r.max - vec2(36.0, 14.0));
        let w = r.width().min(1530.0);
        let r = Rect::from_center_size(r.center(), vec2(w, r.height()));
        // Portada y lista se reparten el alto sobrante.
        let some = !self.prefs.recent.is_empty();
        let head = if some { 33.0 } else { 27.0 };
        let free = r.height() - 19.0 - 77.0 - 25.0 - head - 12.0;
        let mut top = (free * 1.7 / 2.7).clamp(225.0, 410.0);
        if free - top < 62.0 {
            top = (free - 62.0).max(225.0);
        }
        let hero = Rect::from_min_size(r.min, vec2(w, top.round()));
        self.hero(ui, hero, out);
        let y = hero.bottom() + 19.0;
        let tile = (w - 30.0) / 3.0;
        let tiles = [
            (
                TILE_OPEN,
                TILE_OPEN_SUB,
                "open-file",
                Color32::from_rgb(0x24, 0x34, 0x3a),
                Color32::from_rgb(0x8e, 0xd5, 0xec),
                Action::PickArchive { check: false },
            ),
            (
                TILE_VERIFY,
                TILE_VERIFY_SUB,
                "shield",
                Color32::from_rgb(0x22, 0x36, 0x31),
                MINT,
                Action::PickArchive { check: true },
            ),
            (LOSSY, TILE_LOSSY_SUB, "copy", ACCENT_SURFACE, ACCENT, Action::Copies),
        ];
        for (i, (title, detail, icon, back, tone, action)) in tiles.into_iter().enumerate() {
            let at = Rect::from_min_size(pos2(r.left() + i as f32 * (tile + 15.0), y), vec2(tile, 77.0));
            let b = Button { label: title.s(), border: Some(Color32::from_rgb(0x2c, 0x32, 0x36)), ..Button::new("") }
                .fill(PANEL);
            if b.show(ui, at).clicked() {
                out.push(action);
            }
            let c = at.center().y;
            let square = Rect::from_min_size(pos2(at.left() + 19.0, c - 21.0), vec2(42.0, 42.0));
            ui.painter().rect_filled(square, 10.0, back);
            crate::icons::paint(ui, ui.painter(), icon, square.center(), 21.0, tone);
            crate::icons::paint(ui, ui.painter(), "chevron-right", pos2(at.right() - 26.5, c), 14.0, FAINT);
            let (x, room) = (square.right() + 14.0, at.width() - 76.0 - 42.0);
            // Un título largo reduce la letra en lugar de cortarse.
            let size = (15.0 * room / text_width(ui, title.s(), semibold(15.0))).min(15.0);
            text_mid(ui, pos2(x, c - 11.0), title.s(), semibold(size), TEXT, room, Align::Min);
            text_mid(ui, pos2(x, c + 11.0), detail.s(), regular(13.0), SUB, room, Align::Min);
        }
        let y = y + 77.0 + 25.0;
        let head = Rect::from_min_size(pos2(r.left(), y), vec2(w, head));
        text_mid(ui, head.left_center(), RECENT.s(), semibold(20.0), TEXT, w - 160.0, Align::Min);
        if some {
            let b = Button::ghost(CLEAR_HISTORY.s());
            let size = b.measure(ui);
            if b.show(ui, Rect::from_min_size(pos2(head.right() - size.x, head.center().y - size.y / 2.0), size))
                .clicked()
            {
                out.push(Action::Forget);
            }
        }
        let list = Rect::from_min_max(pos2(r.left(), head.bottom() + 12.0), r.max);
        if some {
            self.recent(ui, list, out);
        } else {
            let h = (list.height() - 4.0).min(160.0);
            let at = Rect::from_center_size(list.center() - vec2(0.0, 2.0), vec2(w, h));
            ui.painter().rect(
                at,
                11.0,
                Color32::from_rgb(0x17, 0x1b, 0x1d),
                Stroke::new(1.0, Color32::from_rgb(0x2d, 0x34, 0x38)),
                StrokeKind::Inside,
            );
            let s = if self.prefs.remember { RECENT_EMPTY } else { RECENT_OFF }.s();
            let len = text_width(ui, s, regular(14.0));
            let x = at.center().x - (len + 39.0) / 2.0;
            crate::icons::paint(
                ui,
                ui.painter(),
                "history",
                pos2(x + 12.5, at.center().y),
                25.0,
                Color32::from_rgb(0x81, 0x8c, 0x91),
            );
            text_mid(ui, pos2(x + 39.0, at.center().y), s, regular(14.0), SUB, w, Align::Min);
        }
    }

    fn hero(&mut self, ui: &mut Ui, r: Rect, out: &mut Vec<Action>) {
        let need = (r.width().max(r.height() * 2400.0 / 1348.0) * ui.pixels_per_point()).ceil() as u32;
        if let Some(t) = self.art.cover(ui.ctx(), need) {
            picture(ui.painter(), r, 16.0, t.id(), cover_uv(t.size_vec2(), r.size()), Color32::WHITE);
        }
        shade(ui, r, 16.0);
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(16),
            Stroke::new(1.0, alpha(255, 255, 255, 0x1e)),
            StrokeKind::Inside,
        );
        let (x, w) = (r.left() + 41.0, r.width() - 80.0);
        // Insignia 19, título 48, explicación 23 y botones 44, con sus separaciones.
        let mut y = r.center().y - (19.0 + 12.0 + 47.0 + 9.0 + 23.0 + 23.0 + 44.0) / 2.0;
        crate::icons::paint(ui, ui.painter(), "check", pos2(x + 8.0, y + 9.5), 16.0, MINT);
        text_mid(ui, pos2(x + 24.0, y + 9.5), LOSSLESS_CAPS.s(), semibold(12.0), MINT, w, Align::Min);
        y += 31.0;
        text_mid(ui, pos2(x, y + 23.5), HERO.s(), semibold(39.0), Color32::WHITE, w, Align::Min);
        y += 56.0;
        text_mid(ui, pos2(x, y + 9.0), HERO_SUB.s(), regular(15.0), Color32::from_rgb(0xd2, 0xdc, 0xdb), w, Align::Min);
        y += 46.0;
        let a = Button { gap: 10.0, ..Button::new(CHOOSE_FOLDER.s()) }.primary().with("folder", 17.0).size(14.0);
        let a = a.tip(CHOOSE_FOLDER_TIP.f(&[&shortcut_shift("O")]));
        let mut b = Button { gap: 10.0, ..Button::new(CHOOSE_FILES.s()) }.with("image", 17.0).size(14.0);
        b = b.fill(alpha(0x1b, 0x29, 0x2b, 0xbc)).tip(CHOOSE_FILES_TIP.f(&[&shortcut("N")]));
        b.border = Some(alpha(255, 255, 255, 0x5e));
        let (wa, wb) = (a.measure(ui).x, b.measure(ui).x);
        if a.show(ui, Rect::from_min_size(pos2(x, y), vec2(wa, 44.0))).clicked() {
            out.push(Action::PickSource { folder: true, fresh: true, copies: false });
        }
        if b.show(ui, Rect::from_min_size(pos2(x + wa + 12.0, y), vec2(wb, 44.0))).clicked() {
            out.push(Action::PickSource { folder: false, fresh: true, copies: false });
        }
    }

    fn recent(&mut self, ui: &mut Ui, r: Rect, out: &mut Vec<Action>) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("recent"));
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        let (prefs, art) = (&self.prefs, &mut self.art);
        ScrollArea::vertical().auto_shrink(false).show(&mut ui, |ui| {
            for (i, f) in prefs.recent.iter().enumerate() {
                let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
                let name = f.path.file_name().unwrap_or_default().to_string_lossy();
                let resp = ui.interact(at, ui.id().with(("recent", i)), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &*name));
                if resp.hovered() || resp.has_focus() {
                    let border = if resp.has_focus() { ACCENT } else { Color32::TRANSPARENT };
                    ui.painter().rect(
                        at,
                        9.0,
                        alpha(255, 255, 255, 0x14),
                        Stroke::new(1.0, border),
                        StrokeKind::Inside,
                    );
                }
                let c = at.center().y;
                let at = at.shrink2(vec2(7.0, 0.0));
                art.icon(ui.painter(), Icon::Archive, pos2(at.left() + 18.0, c), 36.0);
                let x = at.left() + 48.0;
                let details = at.right() - 372.0;
                let room = details - x - 20.0;
                text_mid(ui, pos2(x, c - 10.5), &name, semibold(14.0), TEXT, room, Align::Min);
                let path = f.path.display().to_string();
                text_mid(ui, pos2(x, c + 10.0), &path, regular(12.0), SUB, room, Align::Min);
                let s = format!("{}    ·    {}", format::count(f.files, FILES), format::bytes(f.size));
                text_mid(ui, pos2(details, c), &s, regular(13.0), SUB, 205.0, Align::Min);
                text_mid(ui, pos2(details + 210.0, c), &format::seen(f.seen), regular(13.0), SUB, 125.0, Align::Min);
                crate::icons::paint(ui, ui.painter(), "chevron-right", pos2(at.right() - 16.0, c), 14.0, SUB);
                if resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(egui::RichText::new(path).size(12.0))
                    .clicked()
                {
                    out.push(Action::Open(f.path.clone(), None));
                }
            }
        });
    }
}
