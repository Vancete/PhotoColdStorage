//! Diálogos sobre la ventana. Cada uno dibuja su contenido de arriba abajo y pide acciones.
use crate::app::{Action, Key};
use crate::collection::{profile_name, Collection, Difference, Folder};
use crate::format;
use crate::i18n::*;
use crate::jobs::{batch_sizes, largest_batch, Job, Op, Spec};
use crate::photo::Photo;
use crate::pixels::{self, Difference as Pixels};
use crate::prefs::{cores, Prefs};
use crate::shell;
use crate::theme::*;
use crate::ui::*;
use crate::viewer::{contain, Canvas, Picture, Tiles};
use egui::{
    pos2, vec2, Align, Color32, Context, CursorIcon, Key as K, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub enum Modal {
    Notice(Notice),
    Settings(Box<Settings>),
    Password(Password),
    Batches(Box<Batches>),
    Folders(Folders),
    Lightbox(Box<Lightbox>),
    Compare(Box<Compare>),
    Full(Arc<Photo>, Box<Canvas>),
}
impl Modal {
    pub fn width(&self, window: f32) -> f32 {
        match self {
            Modal::Notice(n) => n.width,
            Modal::Settings(_) | Modal::Batches(_) => 555.0,
            Modal::Password(_) => 470.0,
            Modal::Folders(_) => 625.0,
            Modal::Lightbox(_) => (window - 90.0).min(1110.0),
            Modal::Compare(_) | Modal::Full(..) => (window - 90.0).min(1680.0),
        }
    }
    pub fn ui(
        &mut self,
        f: &mut Flow,
        window: Vec2,
        c: Option<&Collection>,
        prefs: &Prefs,
        tiles: &mut Tiles,
        out: &mut Vec<Action>,
    ) {
        match self {
            Modal::Notice(n) => n.ui(f, window, out),
            Modal::Settings(s) => s.ui(f, prefs, out),
            Modal::Password(p) => p.ui(f, out),
            Modal::Batches(b) => b.ui(f, out),
            Modal::Folders(s) => s.ui(f, window, out),
            Modal::Lightbox(l) => l.ui(f, window, c, tiles, out),
            Modal::Compare(v) => v.ui(f, window, tiles, out),
            Modal::Full(p, v) => full(f, window, p, v, tiles, out),
        }
    }
}

/// Título con el botón de cerrar y, debajo, una explicación.
fn heading(f: &mut Flow, title: &str, message: &str, out: &mut Vec<Action>) {
    let (w, top) = (f.w, f.y);
    f.w -= 36.0;
    f.gap(3.5);
    let r = f.line(title, Tone(21.0, TEXT, true), 0.0);
    f.w = w;
    let h = (r.height() + 3.5).max(34.0);
    let close = Rect::from_min_size(pos2(f.x + w - 36.0, top + (h - 34.0) / 2.0), vec2(36.0, 34.0));
    if Button::icon("x", 15.0, CLOSE_TIP.s()).show(f.ui, close).clicked() {
        out.push(Action::Dismiss);
    }
    f.y = top + h;
    if !message.is_empty() {
        f.line(message, Tone(14.0, SUB, false), 12.0);
    }
    f.gap(10.0);
}

// ---------------------------------------------------------------- avisos y resultados
pub enum Item {
    Line(String, Tone, f32),
    Button(String, Action, bool),
    /// Recuentos en una fila que se parte si no cabe.
    Badges(Vec<String>),
    Differences(Vec<Difference>),
}
pub struct Notice {
    pub title: String,
    pub message: String,
    pub items: Vec<Item>,
    pub width: f32,
}
impl Notice {
    pub fn new(title: &str, message: impl Into<String>) -> Notice {
        Notice { title: title.into(), message: message.into(), items: vec![], width: 515.0 }
    }
    pub fn line(mut self, s: &str, tone: Tone, top: f32) -> Notice {
        self.items.push(Item::Line(s.into(), tone, top));
        self
    }
    pub fn button(mut self, s: &str, a: Action, primary: bool) -> Notice {
        self.items.push(Item::Button(s.into(), a, primary));
        self
    }
    fn ui(&mut self, f: &mut Flow, window: Vec2, out: &mut Vec<Action>) {
        heading(f, &self.title, &self.message, out);
        for item in &self.items {
            match item {
                Item::Line(s, tone, top) => {
                    f.line(s, *tone, *top);
                }
                Item::Button(s, a, primary) => {
                    if f.button(s, *primary).clicked() {
                        out.push(a.clone());
                    }
                }
                Item::Badges(v) => {
                    f.gap(12.0);
                    let (mut x, right) = (f.x, f.x + f.w);
                    for s in v {
                        let w = text_width(f.ui, s, semibold(12.0));
                        if x > f.x && x + w > right {
                            x = f.x;
                            f.gap(22.0);
                        }
                        text_mid(f.ui, pos2(x, f.y + 9.0), s, semibold(12.0), ACCENT, f.w, Align::Min);
                        x += w + 18.0;
                    }
                    f.gap(28.0);
                }
                Item::Differences(v) => {
                    let most = (window.y - 435.0).clamp(125.0, 255.0);
                    let r = f.take((v.len() as f32 * 42.0).min(most));
                    rows(f.ui, r, v.len(), None, None, |ui, i, r| {
                        let d = &v[i];
                        let label = text_mid(
                            ui,
                            pos2(r.right() - 9.0, r.center().y),
                            d.label(),
                            regular(12.0),
                            ACCENT,
                            260.0,
                            Align::Max,
                        );
                        text_mid(
                            ui,
                            pos2(r.left() + 9.0, r.center().y),
                            &d.name,
                            regular(13.0),
                            TEXT,
                            label.left() - r.left() - 19.0,
                            Align::Min,
                        );
                        if d.detail.is_empty() {
                            d.name.clone()
                        } else {
                            format!("{}\n{}", d.name, d.detail)
                        }
                    });
                }
            }
        }
    }
}
/// Lista de filas. Devuelve la pulsada y si fue con doble clic. Con `on` se puede elegir una.
fn rows(
    ui: &mut Ui,
    r: Rect,
    n: usize,
    on: Option<usize>,
    reveal: Option<usize>,
    mut draw: impl FnMut(&mut Ui, usize, Rect) -> String,
) -> Option<(usize, bool)> {
    let height = if on.is_some() { 52.0 } else { 42.0 };
    let mut hit = None;
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt("rows"));
    ui.set_clip_rect(r.intersect(ui.clip_rect()));
    ScrollArea::vertical().auto_shrink(false).show_viewport(&mut ui, |ui, view| {
        ui.set_height(n as f32 * height);
        let min = ui.max_rect().min;
        let w = ui.available_width();
        if let Some(i) = reveal {
            ui.scroll_to_rect(Rect::from_min_size(min + vec2(0.0, i as f32 * height), vec2(w, height)), None);
        }
        for i in (view.top() / height).max(0.0) as usize..((view.bottom() / height).ceil().max(0.0) as usize).min(n) {
            let at = Rect::from_min_size(min + vec2(0.0, i as f32 * height), vec2(w, height));
            let resp = ui.interact(at, ui.id().with(i), if on.is_some() { Sense::CLICK } else { Sense::hover() });
            if on == Some(i) {
                ui.painter().rect(at.shrink(0.5), 9.0, ACCENT_SURFACE, Stroke::new(1.0, ACCENT), StrokeKind::Inside);
            } else if resp.hovered() && on.is_some() {
                ui.painter().rect_filled(at.shrink(0.5), 9.0, RAISED);
            }
            let tip = draw(ui, i, at);
            if resp.double_clicked() || resp.clicked() {
                hit = Some((i, resp.double_clicked()));
            }
            resp.on_hover_text(egui::RichText::new(tip).size(12.0));
        }
    });
    hit
}

pub fn copies() -> Notice {
    let pick = |folder| Action::Then(Box::new(Action::PickSource { folder, fresh: true, copies: true }));
    Notice::new(LOSSY.s(), COPIES_TEXT.s()).button(CHOOSE_FOLDER.s(), pick(true), true).button(
        CHOOSE_PHOTOS.s(),
        pick(false),
        false,
    )
}
pub fn check(path: &Path) -> Notice {
    let run = |op| Action::Run(Spec::new(op, path));
    Notice::new(VERIFY_TITLE.s(), path.file_name().unwrap_or_default().to_string_lossy())
        .line(VERIFY_QUICK.s(), Tone(13.0, SUB, false), 9.0)
        .button(QUICK_CHECK.s(), run(Op::Quick), true)
        .line(VERIFY_FULL_TEXT.s(), Tone(13.0, SUB, false), 20.0)
        .button(VERIFY_FULL.s(), run(Op::Full), false)
}
pub fn space(target: &Path, spec: Spec, total: u64, free: u64, fat: bool) -> Notice {
    let numbers = SPACE_NUMBERS.f(&[&format::bytes(free), &format::bytes(total)]);
    let mut n =
        Notice::new(SPACE_TITLE.s(), target.display().to_string()).line(&numbers, Tone(16.0, ACCENT, true), 0.0);
    if fat {
        n = n.line(SPACE_FAT.s(), Tone(13.0, SUB, false), 9.0);
    }
    let text = match spec.op {
        Op::Create => SPACE_CREATE,
        Op::Batches => SPACE_BATCHES,
        Op::Copies => SPACE_COPIES,
        _ => SPACE_EXTRACT,
    };
    let change = match spec.op {
        Op::Extract => Action::Extract(spec.selected.clone()),
        Op::Batches => Action::Batches(Some(spec.batch)),
        _ => Action::Create,
    };
    n.line(text.s(), Tone(13.0, SUB, false), 9.0).button(SPACE_CHANGE.s(), Action::Then(Box::new(change)), true).button(
        SPACE_GO.s(),
        Action::Start(spec),
        false,
    )
}
pub fn audit(folder: &Path, total: u64, notes: &HashMap<usize, Difference>, originals: u64, copies: u64) -> Notice {
    let clean = notes.is_empty();
    let known = originals + copies == total;
    let (a, b) = (format::int(originals), format::int(copies));
    let (title, text): (String, String) = match (clean, known, copies > 0) {
        (true, ..) => (AUDIT_SAME.into(), AUDIT_SAME_TEXT.into()),
        (_, true, true) => (AUDIT_KNOWN.into(), AUDIT_KNOWN_TEXT.f(&[&a, &b])),
        (_, true, false) => (AUDIT_DATES.into(), AUDIT_DATES_TEXT.into()),
        _ => (AUDIT_SOME.f(&[&a, &format::int(total)]), AUDIT_SOME_TEXT.into()),
    };
    let mut n = Notice::new(AUDIT_TITLE.s(), "")
        .line(&title, Tone(26.0, if known { MINT } else { TEXT }, true), 0.0)
        .line(&text, Tone(13.0, SUB, false), 4.0)
        .line(&folder.display().to_string(), Tone(12.0, SUB, false), 5.0);
    n.width = 620.0;
    if !clean {
        let badge = |(status, label): (&str, Text)| {
            let k = notes.values().filter(|d| d.status == status).count() as u64;
            (k > 0).then(|| format!("{}  {}", label.s(), format::int(k)))
        };
        let all = [
            ("missing", B_MISSING),
            ("changed", B_CHANGED),
            ("copy95", B_COPY),
            ("date", B_DATE),
            ("unreadable", B_UNREADABLE),
        ];
        n.items.push(Item::Badges(all.into_iter().filter_map(badge).collect()));
        let mut v: Vec<_> = notes.iter().collect();
        v.sort_by_key(|x| x.0);
        n.items.push(Item::Differences(v.into_iter().map(|x| x.1.clone()).collect()));
    }
    n = n.line(AUDIT_NOTE.s(), Tone(12.0, SUB, false), 11.0);
    if !clean {
        n = n.button(AUDIT_REVIEW.s(), Action::Review(notes.clone()), true);
    }
    n.button(DONE.s(), Action::Dismiss, clean)
}

// ---------------------------------------------------------------- progreso
pub fn progress(f: &mut Flow, j: &Job, out: &mut Vec<Action>) {
    let tone = if j.paused { TEXT.gamma_multiply(0.6) } else { TEXT };
    f.line(&j.title, Tone(22.0, tone, true), 0.0);
    f.line(&j.step, Tone(14.0, SUB, false), 8.0);
    f.gap(20.0);
    f.pair((&j.percent(), Tone(28.0, ACCENT, true)), (&j.time(), Tone(13.0, SUB, false)));
    f.gap(8.0);
    let r = f.take(8.0);
    f.ui.painter().rect_filled(r, 4.0, LINE);
    let w = r.width() * j.fraction.clamp(0.0, 1.0) as f32;
    if w > 0.5 {
        f.ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(w, 8.0)), 4.0, ACCENT);
    }
    let r = f.ui.interact(r, f.ui.id().with("progress"), Sense::hover());
    r.widget_info(|| {
        let mut i = egui::WidgetInfo::new(egui::WidgetType::ProgressIndicator);
        i.value = Some(j.fraction * 100.0);
        i.label = Some(j.title.clone());
        i
    });
    // El nombre del fichero ocupa siempre una línea para que el diálogo no salte.
    f.gap(15.0);
    let r = f.take(19.0);
    text_mid(f.ui, r.left_center(), &j.detail, regular(13.0), SUB, r.width(), Align::Min);
    f.gap(2.0);
    let r = f.take(19.0);
    text_mid(f.ui, r.left_center(), &j.ratio, regular(13.0), MINT, r.width(), Align::Min);
    f.gap(6.0);
    let cancel = (if j.canceled { CANCELING } else { CANCEL }.s(), false, !j.canceled, "");
    let pause = (if j.paused { RESUME } else { PAUSE }.s(), false, j.pausable, "");
    if j.can_pause {
        match f.row(&[pause, cancel], 9.0, 10.0) {
            Some(0) => out.push(Action::Pause),
            Some(_) => out.push(Action::Cancel),
            None => (),
        }
    } else if f.row(&[cancel], 9.0, 0.0).is_some() {
        out.push(Action::Cancel);
    }
}

// ---------------------------------------------------------------- ajustes
pub struct Settings {
    prefs: Prefs,
    icon: Option<bool>,
    menu: Option<bool>,
    modern: shell::Modern,
    feedback: (String, Color32),
    installing: Option<Receiver<Result<(), String>>>,
}
impl Settings {
    pub fn new(prefs: &Prefs, testing: bool) -> Settings {
        // Las pruebas muestran la integración desactivada, sin consultar el equipo.
        let (icon, menu) = if testing { (false, false) } else { (shell::has_icon(), shell::installed()) };
        let on = shell::AVAILABLE;
        Settings {
            prefs: prefs.clone(),
            icon: on.then_some(icon),
            menu: (on && shell::EXTENSION).then_some(menu),
            modern: if testing { shell::Modern::Absent } else { shell::modern() },
            feedback: (EXPLORER_NOTE.into(), SUB),
            installing: None,
        }
    }
    fn change(&mut self, icon: bool, on: bool) {
        let done = if icon { shell::set_icon(on) } else { shell::set_menu(on) };
        let now = if icon { shell::has_icon() } else { shell::installed() };
        *if icon { &mut self.icon } else { &mut self.menu } = Some(now);
        self.feedback = match done {
            Ok(()) if now == on => {
                let s = match (icon, on) {
                    (true, true) => ICON_ON,
                    (true, false) => ICON_OFF,
                    (_, true) => MENU_ON,
                    _ => MENU_OFF,
                };
                (s.into(), MINT)
            }
            Ok(()) => (CHANGE_FAILED.f(&[REG_NOT_CONFIRMED.s()]), ACCENT),
            Err(e) => (CHANGE_FAILED.f(&[&e]), ACCENT),
        };
    }
    fn ui(&mut self, f: &mut Flow, live: &Prefs, out: &mut Vec<Action>) {
        heading(f, SETTINGS.s(), "", out);
        self.language(f, live, out);
        let p = &mut self.prefs;
        f.toggle(SET_PREVIEW.s(), SET_PREVIEW_TIP.s(), &mut p.preview, true);
        f.toggle(SET_EMBED.s(), SET_EMBED_TIP.s(), &mut p.include_model, true);
        f.toggle(SET_IGNORE.s(), SET_IGNORE_TIP.s(), &mut p.ignore_archives, true);
        f.toggle(SET_REMEMBER.s(), "", &mut p.remember, true);
        let busy = self.installing.is_some();
        if let Some(mut on) = self.icon {
            if f.toggle(SET_ICON.s(), "", &mut on, true).changed() {
                self.change(true, on);
            }
        }
        if let Some(mut on) = self.menu {
            if f.toggle(SET_MENU.s(), "", &mut on, !busy).changed() {
                self.change(false, on);
            }
        }
        if self.icon.is_some() {
            f.line(&self.feedback.0, Tone(12.0, self.feedback.1, false), 8.0);
        }
        self.windows_11(f);
        f.gap(19.0);
        let (n, max) = (self.prefs.threads, cores());
        let value = N_OF.f(&[&n.to_string(), &max.to_string()]);
        f.pair((CPU_THREADS.s(), Tone(14.0, TEXT, false)), (&value, Tone(14.0, ACCENT, true)));
        f.gap(8.0);
        let r = f.take(22.0);
        slider(f.ui, r, CPU_THREADS.s(), &mut self.prefs.threads, max);
        f.gap(4.0);
        f.line(CPU_TIP.s(), Tone(12.0, SUB, false), 3.0);
        if f.button(SAVE_SETTINGS.s(), true).clicked() {
            out.push(Action::SaveSettings(Box::new(self.prefs.clone())));
        }
    }
    fn language(&mut self, f: &mut Flow, live: &Prefs, out: &mut Vec<Action>) {
        f.gap(8.0);
        let r = f.take(32.0);
        text_mid(f.ui, r.left_center(), LANGUAGE.s(), regular(14.0), TEXT, r.width() - 200.0, Align::Min);
        let name = |l: Lang| LANGS.iter().find(|x| x.0 == l).map_or("", |x| x.2);
        let auto = LANGUAGE_AUTO.f(&[name(system())]);
        let chosen = parse(&live.language);
        let current = chosen.map_or(auto.as_str(), name);
        let mut b = Button { gap: 9.0, ..Button::new(current) }.pad(13.0, 6.0);
        b.tail = Some(("chevron-down", 13.0));
        let w = b.measure(f.ui).x;
        let resp = b.show(f.ui, Rect::from_min_max(pos2(r.right() - w, r.top()), r.max));
        let popup = egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).gap(5.0);
        let frame = egui::Frame::NONE
            .fill(Color32::from_rgb(0x27, 0x2d, 0x30))
            .stroke(Stroke::new(1.0, Color32::from_rgb(0x3b, 0x43, 0x48)));
        popup.frame(frame.corner_radius(9).inner_margin(5).shadow(f.ui.visuals().popup_shadow)).show(|ui| {
            let all = std::iter::once((None, auto.as_str())).chain(LANGS.iter().map(|l| (Some(l.0), l.2)));
            let w = all.clone().map(|l| text_width(ui, l.1, semibold(13.0))).fold(0.0, f32::max) + 48.0;
            for (l, name) in all {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, l == chosen, name)
                });
                if resp.hovered() || resp.has_focus() {
                    ui.painter().rect_filled(r, 6.0, alpha(255, 255, 255, 0x14));
                }
                text_mid(ui, pos2(r.left() + 10.0, r.center().y), name, regular(13.0), TEXT, w, Align::Min);
                if l == chosen {
                    crate::icons::paint(ui, ui.painter(), "check", pos2(r.right() - 16.0, r.center().y), 14.0, ACCENT);
                }
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    out.push(Action::Language(l));
                    ui.close();
                }
            }
        });
        f.gap(5.0);
    }
    fn windows_11(&mut self, f: &mut Flow) {
        if let Some(r) = self.installing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.installing = None;
            self.modern = shell::modern();
            self.feedback = match r {
                Ok(()) => (WIN11_DONE.into(), MINT),
                Err(e) => (e, ACCENT),
            };
        }
        if self.menu.is_none() || self.modern == shell::Modern::Unsupported {
            return;
        }
        let on = self.menu == Some(true);
        let (note, action) = match (on, &self.modern) {
            (false, _) => (WIN11_NEEDS, None),
            (_, shell::Modern::Ready) => (WIN11_READY, None),
            (_, shell::Modern::Old) => (WIN11_OLD, Some(WIN11_UPDATE)),
            _ => (WIN11_CLASSIC, Some(WIN11_ADD)),
        };
        f.line(note.s(), Tone(12.0, SUB, false), 3.0);
        let Some(label) = action else { return };
        f.gap(9.0);
        let r = f.take(35.0);
        if Button::new(label.s()).enabled(self.installing.is_none()).show(f.ui, r).clicked()
            && crate::app::confirm(None, WIN11_TITLE.s(), WIN11_ASK.s())
        {
            self.feedback = (WIN11_WORKING.into(), SUB);
            let (tx, rx) = channel();
            let ctx = f.ui.ctx().clone();
            std::thread::spawn(move || {
                let _ = tx.send(shell::install_modern());
                ctx.request_repaint();
            });
            self.installing = Some(rx);
        }
    }
}
fn slider(ui: &mut Ui, r: Rect, label: &str, value: &mut usize, max: usize) {
    let resp = ui.interact(r, ui.id().with(("slider", label)), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::slider(true, *value as f64, label));
    let line = Rect::from_center_size(r.center(), vec2(r.width() - 10.0, 4.0));
    if let Some(p) = resp.interact_pointer_pos() {
        let t = ((p.x - line.left()) / line.width()).clamp(0.0, 1.0);
        *value = 1 + (t * (max - 1) as f32).round() as usize;
    }
    if resp.has_focus() {
        let step = |k| ui.input_mut(|i| i.count_and_consume_key(egui::Modifiers::NONE, k));
        ui.memory_mut(|m| {
            let arrows = egui::EventFilter { horizontal_arrows: true, ..Default::default() };
            m.set_focus_lock_filter(resp.id, arrows);
        });
        *value = (*value + step(K::ArrowRight)).saturating_sub(step(K::ArrowLeft)).clamp(1, max);
    }
    let x = line.left() + line.width() * (*value - 1) as f32 / (max - 1).max(1) as f32;
    let p = ui.painter();
    p.rect_filled(line, 2.0, LINE);
    p.rect_filled(Rect::from_min_max(line.min, pos2(x, line.bottom())), 2.0, ACCENT);
    p.circle_filled(pos2(x, r.center().y), 8.0, Color32::from_rgb(0xe3, 0xe7, 0xe8));
    if resp.has_focus() {
        p.circle_stroke(pos2(x, r.center().y), 10.0, Stroke::new(1.0, ACCENT));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand);
}

// ---------------------------------------------------------------- contraseña
/// Se pide solo para un .pcs concreto. No se guarda en las preferencias ni en recientes.
pub struct Password {
    name: String,
    creating: bool,
    first: Key,
    again: Key,
    hint: Option<(String, Color32)>,
    next: Action,
    focus: Option<bool>,
    ids: Vec<egui::Id>,
}
impl Password {
    pub fn new(path: &Path, creating: bool, retry: bool, next: Action) -> Password {
        let hint = match (creating, retry) {
            (true, _) => None,
            (_, true) => Some((PW_WRONG.into(), ACCENT)),
            _ => Some((PW_NOTE.into(), SUB)),
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // Con sitio reservado, escribir no va dejando copias por la memoria.
        let empty = || Key::new(String::with_capacity(4096));
        Password { name, creating, first: empty(), again: empty(), hint, next, focus: Some(false), ids: vec![] }
    }
    /// Borra también lo que guarda el campo para deshacer.
    pub fn clear(&mut self, ctx: &Context) {
        use zeroize::Zeroize;
        self.first.zeroize();
        self.again.zeroize();
        ctx.data_mut(|d| self.ids.iter().for_each(|id| d.remove::<egui::text_edit::TextEditState>(*id)));
    }
    fn field(&mut self, f: &mut Flow, label: Text, again: bool) {
        f.line(label.s(), Tone(13.0, TEXT, true), 12.0);
        f.gap(5.0);
        let r = f.take(38.0);
        let name = if again { "again" } else { "password" };
        let field = Field {
            id: name,
            hint: "",
            icon: false,
            fill: BG,
            radius: 7.0,
            size: 16.0,
            password: true,
            limit: 1024,
            accent_on_focus: true,
            right: 0.0,
        };
        let resp = field.show(f.ui, r, if again { &mut self.again } else { &mut self.first });
        if self.focus == Some(again) {
            self.focus = None;
            resp.request_focus();
        }
        if self.ids.len() < 2 {
            self.ids.push(Field::id(f.ui, name));
        }
    }
    fn ui(&mut self, f: &mut Flow, out: &mut Vec<Action>) {
        heading(f, if self.creating { PROTECT } else { PW_OPEN_TITLE }.s(), &self.name.clone(), out);
        if self.creating {
            f.line(PW_CREATE_TEXT.s(), Tone(13.0, SUB, false), 0.0);
        }
        let enter = f.ui.input(|i| i.key_pressed(K::Enter));
        self.field(f, PASSWORD, false);
        if self.creating {
            self.field(f, PASSWORD_AGAIN, true);
        }
        if let Some((s, c)) = &self.hint {
            f.line(s, Tone(13.0, *c, false), 10.0);
        }
        let label = if self.creating { PW_CREATE } else { PW_OPEN }.s();
        if f.button_with(Button::new(label), true, 18.0).clicked() || enter {
            if self.first.trim().is_empty() {
                self.hint = Some((PW_EMPTY.into(), ACCENT));
                self.focus = Some(false);
            } else if self.creating && *self.first != *self.again {
                self.hint = Some((PW_DIFFERENT.into(), ACCENT));
                self.again.clear();
                self.focus = Some(true);
            } else {
                let key = Key::new(self.first.to_string());
                out.push(match self.next.clone() {
                    Action::Open(p, _) => Action::Open(p, Some(key)),
                    Action::Start(s) => Action::Start(Spec { password: Some(key), ..s }),
                    other => other,
                });
            }
        }
    }
}

// ---------------------------------------------------------------- lotes
pub struct Batches {
    sizes: Vec<u64>,
    profile: String,
    recode: bool,
    protect: bool,
    entry: String,
    focus: bool,
}
impl Batches {
    pub fn new(c: &Collection, size: Option<usize>) -> Batches {
        let n = c.items.len();
        Batches {
            sizes: batch_sizes(&c.items),
            profile: c.profile.clone(),
            recode: c.recode,
            protect: c.protect,
            entry: size.unwrap_or(n.div_ceil(2).min(256)).to_string(),
            focus: true,
        }
    }
    fn ui(&mut self, f: &mut Flow, out: &mut Vec<Action>) {
        heading(f, BATCH_TITLE.s(), BATCH_TEXT.s(), out);
        let n = self.sizes.len();
        let s = format!(
            "{}   ·   {}   ·   {}",
            format::count(n as u64, FILES),
            profile_name(&self.profile),
            QUICK_CHECK.s()
        );
        f.line(&s, Tone(13.0, TEXT, true), 3.0);
        f.gap(19.0);
        f.gap(-3.0);
        let r = f.take(51.0);
        text_mid(f.ui, r.left_center(), BATCH_SIZE.s(), semibold(15.0), TEXT, r.width() - 110.0, Align::Min);
        let at = Rect::from_min_max(pos2(r.right() - 97.0, r.top()), r.max);
        let field = Field {
            id: "batch",
            hint: "",
            icon: false,
            fill: PANEL,
            radius: 8.0,
            size: 17.0,
            password: false,
            limit: 7,
            accent_on_focus: false,
            right: 0.0,
        };
        let resp = field.show(f.ui, at, &mut self.entry);
        if std::mem::take(&mut self.focus) {
            resp.request_focus();
            select_all(f.ui, Field::id(f.ui, "batch"), &self.entry);
        }
        f.gap(11.0);
        let digits = self.entry.bytes().all(|b| b.is_ascii_digit());
        let size = self.entry.parse::<usize>().ok().filter(|s| digits && (1..n).contains(s));
        let (summary, detail) = match size {
            Some(s) => {
                let total = n.div_ceil(s);
                let last = format::count((n - (total - 1) * s) as u64, FILES);
                let largest = format::bytes(largest_batch(&self.sizes, s));
                (BATCH_COUNT.f(&[&format::count(total as u64, BATCHES), &last]), BATCH_LARGEST.f(&[&largest]))
            }
            _ if n == 2 => (BATCH_ONE.into(), BATCH_SINGLE.into()),
            _ => (BATCH_RANGE.f(&[&format::int(n as u64 - 1)]), BATCH_SINGLE.into()),
        };
        f.line(&summary, Tone(19.0, if size.is_some() { MINT } else { ACCENT }, true), 4.0);
        f.line(&detail, Tone(13.0, SUB, false), 4.0);
        let name = |i| format!("{} {i:04}.pcs", BATCH_PREFIX.s());
        f.line(&BATCH_NOTE_1.f(&[&name(1), &name(2)]), Tone(13.0, SUB, false), 13.0);
        f.line(BATCH_NOTE_2.s(), Tone(13.0, SUB, false), 9.0);
        if self.protect {
            f.line(BATCH_PASSWORD.s(), Tone(13.0, MINT, true), 10.0);
        }
        if self.recode {
            f.line(BATCH_LOSSY.s(), Tone(13.0, ACCENT, true), 12.0);
        }
        let label = if self.recode { BATCH_GO_LOSSY } else { BATCH_GO }.s();
        if f.button_with(Button::new(label).enabled(size.is_some()), true, 20.0).clicked() {
            out.extend(size.map(Action::BatchFolder));
        }
    }
}
fn select_all(ui: &Ui, id: egui::Id, s: &str) {
    let mut st = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let (a, b) = (egui::text::CCursor::new(0), egui::text::CCursor::new(s.chars().count()));
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(a, b)));
    egui::TextEdit::store_state(ui.ctx(), id, st);
}

// ---------------------------------------------------------------- carpetas
pub struct Folders {
    all: Vec<Folder>,
    matching: Vec<usize>,
    at: usize,
    query: String,
    focus: bool,
    reveal: bool,
}
impl Folders {
    pub fn new(c: &Collection) -> Folders {
        let current = c.prefix.trim_end_matches('/');
        let at = c.folders.iter().position(|f| f.path.eq_ignore_ascii_case(current)).unwrap_or(0);
        Folders {
            all: c.folders.clone(),
            matching: (0..c.folders.len()).collect(),
            at,
            query: String::new(),
            focus: true,
            reveal: true,
        }
    }
    fn ui(&mut self, f: &mut Flow, window: Vec2, out: &mut Vec<Action>) {
        heading(f, FOLDER_TITLE.s(), FOLDER_TEXT.s(), out);
        f.gap(4.0);
        let r = f.take(39.0);
        let field = Field {
            id: "folders",
            hint: FOLDER_SEARCH.s(),
            icon: true,
            fill: BG,
            radius: 8.0,
            size: 14.0,
            password: false,
            limit: 400,
            accent_on_focus: false,
            right: 0.0,
        };
        let resp = field.show(f.ui, r, &mut self.query);
        if std::mem::take(&mut self.focus) {
            resp.request_focus();
        }
        if resp.changed() {
            let q = self.query.trim().replace('\\', "/").to_lowercase();
            self.matching =
                (0..self.all.len()).filter(|&i| q.is_empty() || self.all[i].path.to_lowercase().contains(&q)).collect();
            (self.at, self.reveal) = (0, true);
        }
        let n = self.matching.len();
        let (down, up, enter) =
            f.ui.input(|i| (i.key_pressed(K::ArrowDown), i.key_pressed(K::ArrowUp), i.key_pressed(K::Enter)));
        if n > 0 && (down || up) {
            self.at = if down { (self.at + 1).min(n - 1) } else { self.at.saturating_sub(1) };
            self.reveal = true;
        }
        f.gap(10.0);
        let r = f.take((window.y - 405.0).clamp(165.0, 328.0));
        if n == 0 {
            text_mid(f.ui, r.center(), FOLDER_NONE.s(), regular(14.0), SUB, r.width(), Align::Center);
        }
        let reveal = std::mem::take(&mut self.reveal).then_some(self.at);
        let hit = rows(f.ui, r, n, Some(self.at), reveal, |ui, i, r| {
            let d = &self.all[self.matching[i]];
            let c = r.center().y;
            crate::icons::paint(ui, ui.painter(), "folder", pos2(r.left() + 20.0, c), 16.0, ACCENT);
            let s = format!("{}   ·   {}", format::count(d.files, FILES), format::bytes(d.bytes));
            let t = text_mid(ui, pos2(r.right() - 12.0, c), &s, regular(12.0), SUB, 240.0, Align::Max);
            text_mid(
                ui,
                pos2(r.left() + 38.0, c),
                d.label(),
                regular(13.0),
                TEXT,
                t.left() - r.left() - 53.0,
                Align::Min,
            );
            d.label().to_owned()
        });
        let mut accept = enter;
        if let Some((i, double)) = hit {
            self.at = i;
            accept |= double;
        }
        if f.button_with(Button::new(FOLDER_SHOW.s()).enabled(n > 0), true, 9.0).clicked() || accept {
            out.extend(self.matching.get(self.at).map(|&i| Action::Filter(self.all[i].path.clone())));
        }
    }
}

// ---------------------------------------------------------------- vista previa
pub struct Lightbox {
    pub photo: Arc<Photo>,
    picture: Option<Option<Picture>>,
    rx: Receiver<Option<Picture>>,
}
impl Lightbox {
    pub fn new(ctx: &Context, photo: Arc<Photo>) -> Lightbox {
        let (tx, rx) = channel();
        let (p, ctx) = (photo.clone(), ctx.clone());
        std::thread::spawn(move || {
            let im = match (&p.preview, &p.path) {
                (Some(b), _) => pixels::full(b),
                (_, Some(f)) if p.image() => pixels::full_file(f),
                _ => None,
            };
            let _ = tx.send(im.map(|im| Picture::new(pixels::reduce(im, 2400, 2400, false))));
            ctx.request_repaint();
        });
        Lightbox { photo, picture: None, rx }
    }
    pub fn loading(&self) -> bool {
        self.picture.is_none()
    }
    fn ui(&mut self, f: &mut Flow, window: Vec2, c: Option<&Collection>, tiles: &mut Tiles, out: &mut Vec<Action>) {
        let p = self.photo.clone();
        let reading = c.is_some_and(|c| c.read_only());
        let top = f.y;
        heading(f, p.file_name(), if p.file_name() == p.name { "" } else { &p.name }, out);
        let caption = [p.camera.clone(), p.dimensions(), p.shot(), p.date(), p.weight()];
        let caption: Vec<_> = caption.into_iter().filter(|s| !s.is_empty()).collect();
        // La foto ocupa lo que dejan libre el título, el pie y los botones.
        let mut below = 13.0 + 19.0;
        if reading && p.jpeg() && p.preview.is_some() {
            below += 22.0;
        }
        if reading || p.jpeg() {
            below += 50.0;
        }
        let room = (window.y - 112.0).max(390.0) - 54.0;
        let r = f.take((room - (f.y - top) - below).clamp(180.0, 640.0).floor());
        f.ui.painter().rect_filled(r, 0.0, BG);
        if self.picture.is_none() {
            self.picture = self.rx.try_recv().ok();
        }
        match &self.picture {
            Some(Some(im)) => tiles.paint(f.ui.painter(), im, contain(im.size(), r), r),
            state => {
                let s = if state.is_some() { NO_PREVIEW } else { LOADING }.s();
                f.centered(s, Tone(14.0, SUB, false), r);
            }
        }
        for (icon, tip, x, by) in
            [("chevron-left", PREVIOUS, r.left() + 27.0, -1), ("chevron-right", NEXT, r.right() - 27.0, 1)]
        {
            let at = Rect::from_center_size(pos2(x, r.center().y), vec2(36.0, 34.0));
            let b = Button::icon(icon, 16.0, tip.s()).fill(alpha(23, 26, 27, 197)).color(TEXT);
            if b.show(f.ui, at).clicked() {
                out.push(Action::Step(by));
            }
        }
        f.gap(13.0);
        let line = f.take(19.0);
        text_mid(f.ui, line.left_center(), &caption.join("   ·   "), regular(13.0), SUB, line.width(), Align::Min);
        if !reading {
            if p.jpeg() && f.button(COMPARE_RECODED.s(), false).clicked() {
                out.push(Action::Compare(p));
            }
            return;
        }
        let extract = Action::Then(Box::new(Action::Extract(vec![p.clone()])));
        if p.jpeg() {
            if p.preview.is_some() {
                f.line(THUMB_NOTE.s(), Tone(12.0, FAINT, false), 4.0);
            }
            match f.row(&[(VIEW_FULL.s(), true, true, ""), (EXTRACT_THIS.s(), false, true, "")], 9.0, 10.0) {
                Some(0) => out.push(Action::Full(p)),
                Some(_) => out.push(extract),
                None => (),
            }
        } else if f.button(EXTRACT_THIS.s(), true).clicked() {
            out.push(extract);
        }
    }
}

// ---------------------------------------------------------------- comparador y foto completa
pub struct Compare {
    photo: Arc<Photo>,
    copy: u64,
    images: (Arc<Picture>, Arc<Picture>),
    pub canvas: Canvas,
    difference: Option<String>,
    computing: Option<Receiver<Option<(Picture, String)>>>,
}
impl Compare {
    pub fn new(photo: Arc<Photo>, copy: u64, a: Picture, b: Picture) -> Compare {
        let (a, b) = (Arc::new(a), Arc::new(b));
        let canvas = Canvas::new(a.clone(), Some(b.clone()));
        Compare { photo, copy, images: (a, b), canvas, difference: None, computing: None }
    }
    pub fn computing(&self) -> bool {
        self.computing.is_some()
    }
    fn ui(&mut self, f: &mut Flow, window: Vec2, tiles: &mut Tiles, out: &mut Vec<Action>) {
        if let Some(r) = self.computing.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.computing = None;
            if let Some((p, s)) = r {
                self.canvas.difference = Some(Arc::new(p));
                self.canvas.showing_difference = true;
                self.difference = Some(s);
            }
        }
        heading(f, self.photo.file_name(), "", out);
        let size = self.photo.size;
        let less = LESS.f(&[&format::ratio(size.saturating_sub(self.copy), size)]);
        let right = format!("{}   ·   {}   ·   {less}", RECODED_ONE.s(), format::bytes(self.copy));
        let left = format!("{}   ·   {}", ORIGINAL.s(), self.photo.weight());
        f.pair((&left, Tone(13.0, TEXT, true)), (&right, Tone(13.0, ACCENT, true)));
        f.gap(10.0);
        let r = f.take((window.y - 347.0).clamp(210.0, 1050.0));
        self.canvas.ui(f.ui, r, tiles);
        let showing = self.canvas.showing_difference;
        let hint = if showing { self.difference.as_deref().unwrap_or("") } else { CMP_HINT.s() };
        f.gap(10.0);
        let line = f.take(18.0);
        let s = format!("{}    ·    {hint}", self.canvas.status());
        text_mid(f.ui, line.left_center(), &s, regular(12.0), SUB, line.width(), Align::Min);
        let busy = self.computing.is_some();
        let (label, tip) = match (busy, showing) {
            (true, _) => (COMPUTING, CHANGES_TIP),
            (_, true) => (BACK_TO_LINE, BACK_TO_LINE_TIP),
            _ => (CHANGES, CHANGES_TIP),
        };
        let (one, two) = (format::percent(1.0, 0), format::percent(2.0, 0));
        let buttons = [
            (FIT.s(), false, true, ""),
            (one.as_str(), false, true, ""),
            (two.as_str(), false, true, ""),
            (CENTER_LINE.s(), false, !showing, ""),
            (label.s(), false, !busy, tip.s()),
        ];
        match f.row(&buttons, 10.0, 6.0) {
            Some(0) => self.canvas.fit(),
            Some(1) => self.canvas.pixels(1.0),
            Some(2) => self.canvas.pixels(2.0),
            Some(3) => self.canvas.divide(0.5),
            Some(_) if self.difference.is_some() => self.canvas.showing_difference = !showing,
            Some(_) => {
                let (tx, rx) = channel();
                let ((a, b), ctx) = (self.images.clone(), f.ui.ctx().clone());
                std::thread::spawn(move || {
                    let d = Pixels::new(a.image(), b.image()).map(|d| {
                        let s = d.describe();
                        (Picture::new(d.image), s)
                    });
                    let _ = tx.send(d);
                    ctx.request_repaint();
                });
                self.computing = Some(rx);
            }
            None => (),
        }
    }
}
fn full(f: &mut Flow, window: Vec2, p: &Arc<Photo>, canvas: &mut Canvas, tiles: &mut Tiles, out: &mut Vec<Action>) {
    heading(f, p.file_name(), "", out);
    let r = f.take((window.y - 318.0).clamp(205.0, 1050.0));
    canvas.ui(f.ui, r, tiles);
    f.gap(9.0);
    let line = f.take(18.0);
    let kind = if p.before > 0 { RECODED_ONE } else { FROM_ARCHIVE }.s();
    let s = format!("{}    ·    {kind}    ·    {}", canvas.status(), VIEW_HINT.s());
    text_mid(f.ui, Pos2::new(line.left(), line.center().y), &s, regular(12.0), SUB, line.width(), Align::Min);
    let one = format::percent(1.0, 0);
    let buttons = [
        (FIT.s(), false, true, ""),
        (one.as_str(), false, true, ""),
        (BACK_TO_VIEWER.s(), false, true, ""),
        (EXTRACT_PHOTO.s(), true, true, ""),
    ];
    match f.row(&buttons, 10.0, 6.0) {
        Some(0) => canvas.fit(),
        Some(1) => canvas.pixels(1.0),
        Some(2) => out.push(Action::Lightbox(p.clone())),
        Some(_) => out.push(Action::Then(Box::new(Action::Extract(vec![p.clone()])))),
        None => (),
    }
}
