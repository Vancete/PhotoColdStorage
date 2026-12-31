//! La colección por crear o el archivo abierto: lista, filtros, selección y panel lateral.
use crate::app::Action;
use crate::art::{Art, Icon};
use crate::format;
use crate::i18n::{self, *};
use crate::photo::{base, Photo};
use crate::prefs::THUMBNAIL_SIDES;
use crate::theme::*;
use crate::thumbs::Thumbs;
use crate::ui::*;
use egui::{pos2, vec2, Align, Color32, CursorIcon, Key, Modifiers, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Create,
    Read,
    Copies,
}
#[derive(Clone, Debug)]
pub struct Archive {
    pub path: PathBuf,
    pub profile: String,
    pub size: u64,
    pub raw: u64,
    pub converted: u64,
    pub part: u64,
    pub total: u64,
}
#[derive(Clone, Debug)]
pub struct Difference {
    pub name: String,
    /// `date`, `copy95`, `changed`, `missing` o `unreadable`.
    pub status: String,
    pub detail: String,
}
impl Difference {
    pub fn label(&self) -> &'static str {
        match self.status.as_str() {
            "date" => L_DATE,
            "copy95" => L_COPY,
            "changed" => L_CHANGED,
            "missing" => L_MISSING,
            _ => L_UNREADABLE,
        }
        .s()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Jpeg,
    Video,
    Other,
    Recoded,
    Duplicate,
    Review,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    /// Vacía para toda la colección.
    pub path: String,
    pub files: u64,
    pub bytes: u64,
}
impl Folder {
    pub fn label(&self) -> &str {
        if self.path.is_empty() {
            ALL_FOLDERS.s()
        } else {
            &self.path
        }
    }
}

/// Los archivos de la 0.7.0 podían usar otros dos perfiles, más lentos de leer.
fn old_profile(name: &str) -> Option<&'static str> {
    match name {
        "balanced" => Some(BALANCED.s()),
        "dense" => Some(DENSE.s()),
        _ => None,
    }
}

pub struct Collection {
    pub mode: Mode,
    pub archive: Option<Archive>,
    pub items: Vec<Arc<Photo>>,
    /// Posiciones en `items` de lo que muestra la vista, ya ordenadas.
    pub visible: Vec<usize>,
    pub selected: HashSet<u64>,
    /// Última fila pulsada y desde dónde se extiende la selección con Mayús.
    cursor: Option<u64>,
    anchor: Option<u64>,
    pub search: String,
    pub sort: u8,
    pub grid: bool,
    pub filter: Filter,
    chips: Vec<(Filter, usize)>,
    pub folders: Vec<Folder>,
    pub prefix: String,
    pub notes: HashMap<usize, Difference>,
    previous: Option<Vec<Arc<Photo>>>,
    pub password: Option<zeroize::Zeroizing<String>>,
    pub recode: bool,
    pub protect: bool,
    /// Carpeta común de los originales, para el título.
    source: String,
    pub focus_search: bool,
    pub search_focused: bool,
    show: Option<usize>,
    columns: usize,
}

impl Collection {
    pub fn new(items: Vec<Arc<Photo>>, mode: Mode, archive: Option<Archive>) -> Self {
        let mut c = Collection {
            mode,
            archive,
            items,
            visible: vec![],
            selected: HashSet::new(),
            cursor: None,
            anchor: None,
            search: String::new(),
            sort: 0,
            grid: true,
            filter: Filter::All,
            chips: vec![],
            folders: vec![],
            prefix: String::new(),
            notes: HashMap::new(),
            previous: None,
            password: None,
            recode: false,
            protect: false,
            source: String::new(),
            focus_search: false,
            search_focused: false,
            show: None,
            columns: 1,
        };
        let parent = |p: &Photo| p.path.as_ref().and_then(|p| p.parent()).map(|p| p.to_owned());
        if let Some(first) = c.items.first().and_then(|p| parent(p)) {
            if c.items.iter().all(|p| parent(p).as_ref() == Some(&first)) {
                c.source = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            }
        }
        c.refresh();
        c
    }
    pub fn read_only(&self) -> bool {
        self.mode == Mode::Read
    }
    /// Texto de la cabecera de la ventana.
    pub fn caption(&self) -> String {
        match (&self.archive, self.mode) {
            (Some(a), _) => a.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            (_, Mode::Copies) => LOSSY.into(),
            _ => CREATE_ARCHIVE.into(),
        }
    }
    fn heading(&self) -> String {
        match self.mode {
            Mode::Read | Mode::Copies => self.caption(),
            Mode::Create if self.source.is_empty() => NEW_COLLECTION.into(),
            Mode::Create => self.source.clone(),
        }
    }
    pub fn raw(&self) -> u64 {
        self.items.iter().map(|p| p.size).sum()
    }
    fn subheading(&self) -> String {
        let n = |f: fn(&Photo) -> bool| self.items.iter().filter(|p| f(p)).count() as u64;
        let mut s = format!(
            "{}   ·   {}   ·   {} JPG",
            format::count(self.items.len() as u64, i18n::FILES),
            format::bytes(self.raw()),
            format::int(n(Photo::jpeg))
        );
        let same = n(Photo::duplicate);
        if self.read_only() && same > 0 {
            s += &format!("   ·   {}", format::count(same, DUPLICATES));
        }
        s
    }

    // ------------------------------------------------------------ contenido y filtros
    /// Tras cambiar `items`: carpetas, contadores y vista.
    fn refresh(&mut self) {
        self.index_folders();
        if !self.items.iter().any(|p| p.jpeg()) {
            self.recode = false;
        }
        self.apply();
    }
    fn index_folders(&mut self) {
        self.prefix.clear();
        let mut map: HashMap<String, Folder> = HashMap::new();
        for p in &self.items {
            for (i, _) in p.name.match_indices('/') {
                let path = &p.name[..i];
                let f = map.entry(path.to_lowercase()).or_insert_with(|| Folder {
                    path: path.to_owned(),
                    files: 0,
                    bytes: 0,
                });
                f.files += 1;
                f.bytes += p.size;
            }
        }
        // Si todo está en una única carpeta, el filtro no cambia la vista.
        let total = self.items.len() as u64;
        self.folders = if map.is_empty() || map.len() == 1 && map.values().all(|f| f.files == total) {
            vec![]
        } else {
            let mut v: Vec<_> = map.into_iter().collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            std::iter::once(Folder { path: String::new(), files: total, bytes: self.raw() })
                .chain(v.into_iter().map(|x| x.1))
                .collect()
        };
    }
    fn in_folder(&self, p: &Photo) -> bool {
        self.prefix.is_empty()
            || p.name.get(..self.prefix.len()).is_some_and(|s| s.to_lowercase() == self.prefix.to_lowercase())
    }
    fn accepts(&self, p: &Photo, f: Filter) -> bool {
        match f {
            Filter::All => true,
            Filter::Jpeg => p.jpeg(),
            Filter::Video => p.video(),
            Filter::Other => !p.jpeg() && !p.video(),
            Filter::Recoded => p.before > 0,
            Filter::Duplicate => p.duplicate(),
            Filter::Review => self.notes.contains_key(&p.id),
        }
    }
    /// Recalcula los filtros disponibles y lo que se ve.
    pub fn apply(&mut self) {
        let scope: Vec<_> = self.items.iter().filter(|p| self.in_folder(p)).cloned().collect();
        let count = |f| scope.iter().filter(|p| self.accepts(p, f)).count();
        let mut chips: Vec<_> = [Filter::Jpeg, Filter::Video, Filter::Other, Filter::Recoded, Filter::Duplicate]
            .map(|f| (f, count(f)))
            .into_iter()
            .filter(|x| x.1 > 0 && x.1 < scope.len())
            .collect();
        let review = count(Filter::Review);
        if review > 0 {
            chips.push((Filter::Review, review));
        }
        if !chips.iter().any(|c| c.0 == self.filter) {
            self.filter = Filter::All;
        }
        if !chips.is_empty() {
            chips.insert(0, (Filter::All, scope.len()));
        }
        self.chips = chips;

        let query = self.search.trim().to_lowercase();
        let terms: Vec<&str> = query
            .split('"')
            .enumerate()
            .flat_map(|(i, part)| if i % 2 == 1 { vec![part] } else { part.split_whitespace().collect() })
            .filter(|t| !t.is_empty())
            .collect();
        let mut v: Vec<usize> = (0..self.items.len())
            .filter(|&i| {
                let p = &self.items[i];
                self.in_folder(p) && self.accepts(p, self.filter) && terms.iter().all(|t| p.matches(t))
            })
            .collect();
        match self.sort {
            1 => v.sort_by_key(|&i| std::cmp::Reverse(self.items[i].size)),
            2 => v.sort_by_key(|&i| std::cmp::Reverse(self.items[i].modified)),
            _ => v.sort_by(|&a, &b| self.items[a].key.cmp(&self.items[b].key)),
        }
        self.visible = v;
        let shown: HashSet<u64> = self.visible.iter().map(|&i| self.items[i].uid).collect();
        self.selected.retain(|u| shown.contains(u));
        self.show = self.first_selected();
    }
    fn first_selected(&self) -> Option<usize> {
        if self.selected.is_empty() {
            return None;
        }
        self.visible.iter().position(|&i| self.selected.contains(&self.items[i].uid))
    }
    pub fn filtered(&self) -> bool {
        !self.prefix.is_empty() || self.filter != Filter::All
    }
    pub fn clear_filter(&mut self) {
        self.prefix.clear();
        self.filter = Filter::All;
        self.apply();
    }
    pub fn set_filter(&mut self, f: Filter) {
        self.filter = f;
        self.apply();
    }
    pub fn set_search(&mut self, s: &str) {
        self.search = s.to_owned();
        self.apply();
    }
    pub fn filter_folder(&mut self, path: &str) {
        self.prefix = if path.is_empty() { String::new() } else { format!("{path}/") };
        self.filter = Filter::All;
        self.apply();
    }
    pub fn set_differences(&mut self, notes: HashMap<usize, Difference>, review: bool) {
        self.notes = notes;
        if review {
            self.prefix.clear();
            self.search.clear();
            self.selected.clear();
            self.filter = Filter::Review;
        } else if self.filter == Filter::Review {
            self.filter = Filter::All;
        }
        self.apply();
    }
    fn replace(&mut self, items: Vec<Arc<Photo>>) {
        self.items = items;
        self.filter = Filter::All;
        self.search.clear();
        self.refresh();
    }
    pub fn add(&mut self, items: Vec<Arc<Photo>>) {
        if items.len() != self.items.len() {
            self.previous = Some(self.items.clone());
        }
        self.replace(items);
    }
    pub fn remove_selected(&mut self, keep: bool) {
        if self.read_only() || self.selected.is_empty() {
            return;
        }
        self.previous = Some(self.items.clone());
        self.replace(self.items.iter().filter(|p| self.selected.contains(&p.uid) == keep).cloned().collect());
    }
    pub fn keep_visible(&mut self) {
        if self.read_only() || self.visible.is_empty() || self.visible.len() == self.items.len() {
            return;
        }
        let mut order = self.visible.clone();
        order.sort_unstable();
        self.previous = Some(self.items.clone());
        self.replace(order.into_iter().map(|i| self.items[i].clone()).collect());
    }
    pub fn undo(&mut self) {
        if let (false, Some(p)) = (self.read_only(), self.previous.take()) {
            self.replace(p);
        }
    }

    // ------------------------------------------------------------ selección
    pub fn chosen(&self) -> Vec<Arc<Photo>> {
        self.visible.iter().map(|&i| &self.items[i]).filter(|p| self.selected.contains(&p.uid)).cloned().collect()
    }
    /// Lo que extrae el botón principal. Vacío significa todo.
    pub fn targets(&self) -> Vec<Arc<Photo>> {
        if !self.selected.is_empty() {
            self.chosen()
        } else if self.visible.len() < self.items.len() {
            self.visible.iter().map(|&i| self.items[i].clone()).collect()
        } else {
            vec![]
        }
    }
    pub fn select_all(&mut self) {
        if self.selected.len() == self.visible.len() {
            self.selected.clear();
        } else {
            self.selected = self.visible.iter().map(|&i| self.items[i].uid).collect();
        }
    }
    fn position(&self, uid: Option<u64>) -> Option<usize> {
        self.visible.iter().position(|&i| Some(self.items[i].uid) == uid)
    }
    /// Pulsar una foto. Si ya es la única seleccionada, deja de estarlo.
    pub fn click(&mut self, at: usize, m: Modifiers) {
        let uid = self.items[self.visible[at]].uid;
        let again = self.selected.len() == 1 && self.selected.contains(&uid);
        self.select(at, m);
        if again && !m.shift && !m.command {
            self.selected.clear();
        }
    }
    /// Seleccionar una foto, con Ctrl (o Cmd) para sumar y Mayús para extender.
    fn select(&mut self, at: usize, m: Modifiers) {
        let uid = self.items[self.visible[at]].uid;
        if m.shift {
            let from = self.position(self.anchor).unwrap_or(at);
            if !m.command {
                self.selected.clear();
            }
            for i in from.min(at)..=from.max(at) {
                self.selected.insert(self.items[self.visible[i]].uid);
            }
        } else {
            if !m.command {
                self.selected.clear();
                self.selected.insert(uid);
            } else if !self.selected.remove(&uid) {
                self.selected.insert(uid);
            }
            self.anchor = Some(uid);
        }
        self.cursor = Some(uid);
    }
    fn step(&mut self, by: isize, m: Modifiers) {
        if self.visible.is_empty() {
            return;
        }
        let at = match self.position(self.cursor) {
            Some(p) => p.saturating_add_signed(by).min(self.visible.len() - 1),
            None if by == isize::MAX => self.visible.len() - 1,
            None => 0,
        };
        self.select(at, Modifiers { command: false, ..m });
        self.show = Some(at);
    }
    /// La foto que abre la barra espaciadora.
    pub fn current(&self) -> Option<Arc<Photo>> {
        let at = self.position(self.cursor).filter(|_| !self.selected.is_empty())?;
        Some(self.items[self.visible[at]].clone())
    }
    /// La siguiente (o anterior) de la vista, dando la vuelta.
    pub fn neighbour(&self, uid: u64, by: isize) -> Option<Arc<Photo>> {
        let n = self.visible.len() as isize;
        let at = self.position(Some(uid)).map_or(0, |p| p as isize + by);
        (n > 0).then(|| self.items[self.visible[at.rem_euclid(n) as usize]].clone())
    }
    /// Teclas de la lista cuando no se escribe en la búsqueda.
    pub fn keys(&mut self, ui: &Ui) {
        let (pressed, m) = ui.input(|i| {
            let find = |k| i.key_pressed(k);
            let k = [
                Key::ArrowLeft,
                Key::ArrowRight,
                Key::ArrowUp,
                Key::ArrowDown,
                Key::Home,
                Key::End,
                Key::PageUp,
                Key::PageDown,
            ];
            (k.into_iter().find(|&k| find(k)), i.modifiers)
        });
        let row = if self.grid { self.columns as isize } else { 1 };
        let page = if self.grid { row * 3 } else { 8 };
        match pressed {
            Some(Key::ArrowLeft) if self.grid => self.step(-1, m),
            Some(Key::ArrowRight) if self.grid => self.step(1, m),
            Some(Key::ArrowUp) => self.step(-row, m),
            Some(Key::ArrowDown) => self.step(row, m),
            Some(Key::PageUp) => self.step(-page, m),
            Some(Key::PageDown) => self.step(page, m),
            Some(Key::Home) => self.step(isize::MIN, m),
            Some(Key::End) => self.step(isize::MAX, m),
            _ => (),
        }
    }

    // ------------------------------------------------------------ dibujo
    /// `side` es el lado mayor de las miniaturas que se guardarán.
    pub fn ui(&mut self, ui: &mut Ui, side: u32, thumbs: &mut Thumbs, art: &mut Art, out: &mut Vec<Action>) {
        let r = ui.max_rect();
        let panel = Rect::from_min_max(pos2(r.right() - 315.0, r.top()), r.max);
        let main = Rect::from_min_max(r.min + vec2(27.0, 22.0), pos2(panel.left() - 14.0, r.bottom() - 12.0));
        self.header(ui, Rect::from_min_size(main.min, vec2(main.width() - 10.0, 49.0)), out);
        self.tools(ui, Rect::from_min_size(main.min + vec2(0.0, 68.0), vec2(main.width() - 9.0, 36.0)));
        let mut top = main.top() + 120.0;
        if !self.chips.is_empty() || !self.folders.is_empty() {
            top = self.filters(ui, pos2(main.left(), top - 4.0), main.right() - 10.0, out) + 8.0;
        }
        let bottom = Rect::from_min_max(pos2(main.left(), main.bottom() - 40.0), main.max);
        self.list(ui, Rect::from_min_max(pos2(main.left(), top), pos2(main.right(), bottom.top())), thumbs, art, out);
        self.footer(ui, bottom);
        self.side(ui, panel, side, out);
    }

    fn header(&mut self, ui: &mut Ui, r: Rect, out: &mut Vec<Action>) {
        let mut right = r.right();
        if !self.read_only() {
            let b = Button { gap: 8.0, ..Button::new(ADD.s()) }.with("plus", 15.0);
            let w = b.measure(ui).x;
            if b.show(ui, Rect::from_min_max(pos2(right - w, r.center().y - 18.0), pos2(right, r.center().y + 18.0)))
                .clicked()
            {
                out.push(Action::PickSource { folder: false, fresh: false, copies: false });
            }
            right -= w + 6.0;
            let b = Button::icon("folder-plus", 19.0, ADD_FOLDER.s());
            let at = Rect::from_min_max(pos2(right - 39.0, r.center().y - 17.0), pos2(right, r.center().y + 17.0));
            if b.show(ui, at).clicked() {
                out.push(Action::PickSource { folder: true, fresh: false, copies: false });
            }
            right -= 39.0;
        }
        let w = right - 14.0 - r.left();
        let title = text(ui, r.min, &self.heading(), semibold(23.0), TEXT, w);
        text(ui, pos2(r.left(), r.top() + 33.0), &self.subheading(), regular(13.0), SUB, w);
        if let Some(a) = &self.archive {
            ui.interact(title, ui.id().with("heading"), Sense::hover())
                .on_hover_text(egui::RichText::new(a.path.display().to_string()).size(12.0));
        }
    }

    fn tools(&mut self, ui: &mut Ui, r: Rect) {
        let mut right = r.right();
        for (grid, icon, tip) in [(false, "rows", LIST), (true, "tiles", GRID)] {
            let on = self.grid == grid;
            let b = Button::icon(icon, 18.0, tip.s())
                .fill(if on { RAISED } else { Color32::TRANSPARENT })
                .color(if on { ACCENT } else { SUB });
            let at = Rect::from_min_size(pos2(right - 36.0, r.center().y - 17.0), vec2(36.0, 34.0));
            if b.show(ui, at).clicked() {
                self.grid = grid;
                self.show = self.first_selected();
            }
            right -= 38.0;
        }
        right -= 8.0;
        ui.painter().rect_filled(
            Rect::from_min_size(pos2(right - 1.0, r.center().y - 9.5), vec2(1.0, 19.0)),
            0.0,
            LINE,
        );
        right -= 9.0;
        let name = [SORT_NAME, SORT_SIZE, SORT_DATE][self.sort as usize].s();
        let b = Button { gap: 7.0, ..Button::ghost(name) }.with("sort", 15.0).tip(SORT_TIP.s());
        // El ancho no cambia al pasar de un orden a otro.
        let w = [SORT_NAME, SORT_SIZE, SORT_DATE]
            .map(|t| text_width(ui, t.s(), semibold(13.0)))
            .into_iter()
            .fold(0.0, f32::max)
            + 42.0;
        if b.show(ui, Rect::from_min_size(pos2(right - w, r.center().y - 16.0), vec2(w, 32.0))).clicked() {
            self.sort = (self.sort + 1) % 3;
            self.apply();
        }
        right -= w + 14.0;
        let at = Rect::from_min_max(r.min, pos2(right, r.bottom()));
        let clear = !self.search.is_empty();
        let field = Field {
            id: "search",
            hint: if self.read_only() { SEARCH_ARCHIVE } else { SEARCH }.s(),
            icon: true,
            fill: Color32::from_rgb(0x1b, 0x1f, 0x22),
            radius: 8.0,
            size: 13.0,
            password: false,
            limit: 400,
            accent_on_focus: false,
            right: if clear { 30.0 } else { 0.0 },
        };
        let resp = field.show(ui, at, &mut self.search);
        if std::mem::take(&mut self.focus_search) {
            resp.request_focus();
            let id = Field::id(ui, "search");
            let mut s = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(self.search.chars().count());
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::default(), end)));
            egui::TextEdit::store_state(ui.ctx(), id, s);
        }
        self.search_focused = resp.has_focus();
        let changed = resp.changed();
        let tip = if self.read_only() { SEARCH_ARCHIVE_TIP } else { SEARCH_TIP }.f(&[&crate::app::shortcut("F")]);
        resp.on_hover_text(egui::RichText::new(tip).size(12.0));
        if clear {
            let b = Button::icon("x", 13.0, CLEAR_SEARCH.s());
            if b.show(ui, Rect::from_min_size(pos2(at.right() - 36.0, at.top() + 1.0), vec2(35.0, 34.0))).clicked() {
                self.search.clear();
                self.apply();
            }
        }
        if changed {
            self.apply();
        }
    }

    /// Carpetas y tipos. Devuelve el borde inferior.
    fn filters(&mut self, ui: &mut Ui, at: egui::Pos2, right: f32, out: &mut Vec<Action>) -> f32 {
        let (mut x, mut y) = (at.x, at.y);
        let mut place = |w: f32| {
            if x > at.x && x + w > right {
                x = at.x;
                y += 29.0;
            }
            let r = Rect::from_min_size(pos2(x, y), vec2(w, 25.0));
            x += w + 4.0;
            r
        };
        if !self.folders.is_empty() {
            let on = !self.prefix.is_empty();
            let name = if on {
                base(&self.prefix[..self.prefix.len() - 1]).to_owned()
            } else {
                FOLDERS_N.f(&[&format::int(self.folders.len() as u64 - 1)])
            };
            let tip = if on { self.prefix.as_str() } else { FOLDERS_TIP.s() };
            let mut b = Button { gap: 7.0, ..Button::ghost(&name) }
                .with("folder", 13.0)
                .size(12.0)
                .pad(10.0, 5.0)
                .fill(if on { RAISED } else { Color32::TRANSPARENT })
                .color(if on { ACCENT } else { SUB })
                .tip(format!("{tip}   ·   {}", crate::app::shortcut("L")));
            b.tail = Some(("chevron-down", 11.0));
            let r = place(b.measure(ui).x.min(230.0));
            if b.show(ui, r).clicked() {
                out.push(Action::Folders);
            }
        }
        let mut pick = None;
        for &(f, n) in &self.chips {
            let on = f == self.filter;
            let name = match f {
                Filter::All => ALL.s(),
                Filter::Jpeg => "JPG",
                Filter::Video => VIDEOS.s(),
                Filter::Other => OTHERS.s(),
                Filter::Recoded => RECODED_JPG.s(),
                Filter::Duplicate => DUPLICATED.s(),
                Filter::Review => REVIEW.s(),
            };
            let tip = match (self.read_only(), f) {
                (true, Filter::Review) => REVIEW_TIP,
                (true, _) => FILTER_READ_TIP,
                _ => FILTER_TIP,
            };
            let s = format!("{name}  {}", format::int(n as u64));
            let b = Button::ghost(&s)
                .size(12.0)
                .pad(10.0, 5.0)
                .fill(if on { RAISED } else { Color32::TRANSPARENT })
                .color(if on { ACCENT } else { SUB })
                .tip(tip.s());
            let r = place(b.measure(ui).x);
            if b.show(ui, r).clicked() {
                pick = Some(f);
            }
        }
        if let Some(f) = pick {
            self.set_filter(f);
        }
        y + 29.0
    }

    fn list(&mut self, ui: &mut Ui, r: Rect, thumbs: &mut Thumbs, art: &mut Art, out: &mut Vec<Action>) {
        if self.visible.is_empty() {
            let s = if self.items.is_empty() { LIST_EMPTY } else { NO_MATCHES }.s();
            text_mid(ui, r.center(), s, regular(13.0), SUB, r.width(), Align::Center);
            return;
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(r).id_salt(("list", self.grid)));
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        let (grid, n) = (self.grid, self.visible.len());
        let row_height = if grid { 176.0 } else { 64.0 };
        let show = self.show.take();
        let mut area = ScrollArea::vertical().auto_shrink(false).id_salt((self.prefix.as_str(), self.filter as u8));
        if let Some(at) = show {
            // Desplazarse lo justo para que la fila quede a la vista.
            let id = ui.make_persistent_id(egui::Id::new((self.prefix.as_str(), self.filter as u8)));
            let offset = egui::scroll_area::State::load(ui.ctx(), id).map_or(0.0, |s| s.offset.y);
            let y = (at / if grid { self.columns.max(1) } else { 1 }) as f32 * row_height;
            if y < offset {
                area = area.vertical_scroll_offset(y);
            } else if y + row_height > offset + r.height() {
                area = area.vertical_scroll_offset(y + row_height - r.height());
            }
        }
        area.show_viewport(&mut ui, |ui, view| {
            let w = ui.available_width();
            let columns = if grid { ((w / 178.0) as usize).max(1) } else { 1 };
            self.columns = columns;
            let cell = w / columns as f32;
            let origin = ui.max_rect().min;
            ui.set_height(n.div_ceil(columns) as f32 * row_height);
            let first = (view.top() / row_height).floor().max(0.0) as usize * columns;
            let last = ((view.bottom() / row_height).ceil().max(0.0) as usize * columns).min(n);
            for at in first..last {
                let min = origin + vec2((at % columns) as f32 * cell, (at / columns) as f32 * row_height);
                let tile = Rect::from_min_size(min, vec2(cell - 8.0, row_height - 8.0));
                self.cell(ui, at, tile, thumbs, art, out);
            }
        });
    }

    fn cell(&mut self, ui: &mut Ui, at: usize, r: Rect, thumbs: &mut Thumbs, art: &mut Art, out: &mut Vec<Action>) {
        let p = self.items[self.visible[at]].clone();
        let on = self.selected.contains(&p.uid);
        let resp = ui.interact(r, ui.id().with(p.uid), Sense::CLICK);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, on, p.file_name()));
        if resp.double_clicked() {
            // El primer clic ha podido quitarla de la selección.
            if !self.selected.contains(&p.uid) {
                self.select(at, ui.input(|i| i.modifiers));
            }
            out.push(Action::Lightbox(p.clone()));
        } else if resp.clicked() {
            ui.memory_mut(|m| m.stop_text_input());
            self.click(at, ui.input(|i| i.modifiers));
        }
        let (fill, border) = match (on, resp.hovered()) {
            (true, _) => (ACCENT_SURFACE, ACCENT),
            (_, true) => (PANEL, Color32::from_rgb(0x67, 0x71, 0x77)),
            _ => (PANEL, Color32::TRANSPARENT),
        };
        ui.painter().rect(r, 9.0, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let k = ui.pixels_per_point();
        let mut image = |ui: &Ui, frame: Rect, radius: f32| -> bool {
            let Some(t) = thumbs.get(&p, frame.width() * k, frame.height() * k) else { return false };
            picture(ui.painter(), frame, radius, t.id(), cover_uv(t.size_vec2(), frame.size()), Color32::WHITE);
            true
        };
        let mut symbol = |ui: &Ui, c: egui::Pos2, size: f32, room: f32, tint: Color32| {
            if p.extension() == "PCS" {
                art.icon(ui.painter(), Icon::Archive, c, room);
            } else {
                crate::icons::paint(ui, ui.painter(), p.icon(), c, size, tint);
            }
        };
        if self.grid {
            let frame = Rect::from_min_max(r.min + vec2(7.0, 7.0), pos2(r.right() - 7.0, r.bottom() - 46.0));
            ui.painter().rect_filled(frame, 5.0, Color32::from_rgb(0x10, 0x13, 0x15));
            if !image(ui, frame, 5.0) {
                symbol(ui, frame.center() - vec2(0.0, 9.5), 27.0, 42.0, Color32::from_rgb(0x7c, 0x89, 0x90));
                text_mid(
                    ui,
                    frame.center() + vec2(0.0, 24.0),
                    &p.extension(),
                    semibold(11.0),
                    FAINT,
                    frame.width(),
                    Align::Center,
                );
            }
            if on {
                let c = Rect::from_min_size(pos2(frame.right() - 28.0, frame.top() + 6.0), vec2(22.0, 20.0));
                ui.painter().rect_filled(c, 4.0, ACCENT);
                crate::icons::paint(ui, ui.painter(), "check", c.center(), 13.0, INK);
            }
            let (x, y, w) = (r.left() + 10.0, frame.bottom() + 5.0, r.width() - 20.0);
            text(ui, pos2(x, y), p.file_name(), semibold(12.0), TEXT, w);
            text(ui, pos2(x, y + 17.0), &p.weight(), regular(11.0), SUB, w);
        } else {
            let y = r.center().y;
            let frame = Rect::from_min_size(pos2(r.left() + 9.0, y - 19.5), vec2(54.0, 39.0));
            if !image(ui, frame, 4.0) {
                symbol(ui, frame.center(), 17.0, 32.0, FAINT);
            }
            let right = r.right() - 9.0;
            let name = r.left() + 74.0;
            let w = right - 269.0 - 12.0 - name;
            text(ui, pos2(name, y - 16.0), &p.name, regular(13.0), TEXT, w);
            text(ui, pos2(name, y + 2.0), &p.date(), regular(11.0), SUB, w);
            for (x, s, c) in [(269.0, p.weight(), TEXT), (177.0, p.packed_text(), SUB), (75.0, p.price(), MINT)] {
                text_mid(ui, pos2(right - x, y), &s, regular(12.0), c, 90.0, Align::Min);
            }
        }
        resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(egui::RichText::new(&p.name).size(12.0));
    }

    fn footer(&mut self, ui: &mut Ui, r: Rect) {
        let (n, shown, total) = (self.selected.len(), self.visible.len(), self.items.len());
        let mut right = r.right();
        let mut button = |ui: &mut Ui, s: &str, color: Color32, tip: String, enabled: bool| {
            let b = Button::ghost(s).color(color).tip(tip).enabled(enabled);
            let size = b.measure(ui);
            right -= size.x;
            b.show(ui, Rect::from_min_size(pos2(right, r.center().y - size.y / 2.0), size)).clicked()
        };
        let all = n > 0 && n == shown;
        if button(ui, if all { SELECT_NONE } else { SELECT_ALL }.s(), SUB, String::new(), shown > 0) {
            self.select_all();
        }
        if !self.read_only() {
            if n > 0 && button(ui, REMOVE.s(), ACCENT, REMOVE_TIP.f(&[crate::app::delete_key()]), true) {
                self.remove_selected(false);
            }
            if n > 0 && n < total && button(ui, KEEP.s(), SUB, KEEP_TIP.into(), true) {
                self.remove_selected(true);
            }
            if n == 0 && shown > 0 && shown < total && button(ui, KEEP_VISIBLE.s(), MINT, KEEP_VISIBLE_TIP.into(), true)
            {
                self.keep_visible();
            }
            if n == 0
                && self.previous.is_some()
                && button(ui, UNDO.s(), SUB, UNDO_TIP.f(&[&crate::app::shortcut("Z")]), true)
            {
                self.undo();
            }
        }
        let info = if n > 0 {
            let size =
                format::bytes(self.items.iter().filter(|p| self.selected.contains(&p.uid)).map(|p| p.size).sum());
            if n == 1 {
                SELECTED_1.f(&[&size])
            } else {
                SELECTED_N.f(&[&format::int(n as u64), &size])
            }
        } else if shown == total {
            HINT_PREVIEW.into()
        } else {
            N_OF.f(&[&format::int(shown as u64), &format::count(total as u64, i18n::FILES)])
        };
        text_mid(ui, r.left_center(), &info, regular(13.0), SUB, right - r.left() - 8.0, Align::Min);
    }

    fn side(&mut self, ui: &mut Ui, r: Rect, thumbnails: u32, out: &mut Vec<Action>) {
        ui.painter().rect_filled(r, 0.0, SIDE);
        ui.painter().vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0, Color32::from_rgb(0x2c, 0x32, 0x35)));
        let r = Rect::from_min_max(r.min + vec2(22.0, 23.0), r.max - vec2(17.0, 17.0));
        let (n, shown, total) = (self.selected.len(), self.visible.len(), self.items.len());
        let subset = shown > 0 && shown < total;
        let num = |n: usize| format::int(n as u64);
        let first = match self.mode {
            Mode::Read if shown == 0 => CLEAR_FILTERS.into(),
            Mode::Read if n > 0 => EXTRACT_SELECTION.f(&[&num(n)]),
            Mode::Read if subset => EXTRACT_VISIBLE.f(&[&num(shown)]),
            Mode::Read => EXTRACT_ALL.into(),
            Mode::Copies => SAVE_COPIES_N.f(&[&num(total)]),
            Mode::Create => CREATE_N.f(&[&num(total)]),
        };
        let second = match self.mode {
            Mode::Read if n > 0 || subset => EXTRACT_ALL,
            Mode::Read => VERIFY_DOTS,
            _ => DISCARD,
        };
        let w = r.width() - 4.0;
        let bottom = Rect::from_min_size(pos2(r.left(), r.bottom() - 32.0), vec2(w, 32.0));
        let main = Rect::from_min_size(pos2(r.left(), bottom.top() - 49.0), vec2(w, 44.0));
        let tip = if !self.read_only() && shown < total {
            CREATE_ALL_TIP.f(&[&format::count(total as u64, i18n::FILES)])
        } else {
            String::new()
        };
        if Button::new(&first).primary().tip(tip).enabled(total > 0).show(ui, main).clicked() {
            match self.mode {
                Mode::Read if shown == 0 => {
                    self.search.clear();
                    self.clear_filter();
                }
                Mode::Read => out.push(Action::Extract(self.targets())),
                _ => out.push(Action::Create),
            }
        }
        if Button::ghost(second.s()).show(ui, bottom).clicked() {
            out.push(match self.mode {
                Mode::Read if n > 0 || subset => Action::Extract(vec![]),
                Mode::Read => Action::Verify(self.archive.as_ref().map(|a| a.path.clone()).unwrap_or_default()),
                _ => Action::Discard,
            });
        }
        let body = Rect::from_min_max(r.min, pos2(r.right(), main.top() - 13.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).id_salt("panel"));
        child.set_clip_rect(body.intersect(ui.clip_rect()));
        ScrollArea::vertical().auto_shrink(false).show(&mut child, |ui| {
            ui.set_max_width(ui.available_width() - 4.0);
            let mut f = Flow::new(ui);
            match self.mode {
                Mode::Create => self.options(&mut f, thumbnails, out),
                Mode::Copies => self.copies(&mut f, out),
                Mode::Read => self.summary(&mut f, out),
            }
            f.end();
        });
    }

    fn options(&mut self, f: &mut Flow, thumbnails: u32, out: &mut Vec<Action>) {
        let title = f.take(22.0);
        text(f.ui, title.min, COMPRESSION.s(), semibold(18.0), TEXT, f.w);
        f.gap(19.0);
        let r = f.take(20.0);
        text_mid(f.ui, r.left_center(), THUMBS.s(), semibold(13.0), TEXT, r.width(), Align::Min);
        f.gap(6.0);
        let r = f.take(32.0);
        let names = [THUMBS_NONE, THUMBS_SMALL, THUMBS_MEDIUM, THUMBS_LARGE].map(|t| t.s());
        let sizes: Vec<_> = THUMBNAIL_SIDES.into_iter().zip(names).collect();
        out.extend(dropdown(f.ui, r, &sizes, thumbnails).map(Action::Thumbnails));
        f.gap(7.0);
        f.text(THUMBS_TIP.s(), 12.0, SUB, 18.0);
        f.rule(17.0);
        let any = self.items.iter().any(|p| p.jpeg());
        let r = f.take(20.0);
        toggle(f.ui, r, RECODE.s(), semibold(13.0), &mut self.recode, any);
        if any {
            f.gap(7.0);
            f.text(RECODE_TIP.s(), 12.0, if self.recode { ACCENT } else { SUB }, 18.0);
        }
        if self.recode {
            let b = Button::ghost(COMPARE_ONE.s()).pad(1.0, 8.0);
            let size = b.measure(f.ui);
            let r = f.take(size.y);
            if b.show(f.ui, Rect::from_min_size(r.min, size)).clicked() {
                out.extend(self.example().map(Action::Compare));
            }
        }
        f.rule(17.0);
        let r = f.take(20.0);
        toggle(f.ui, r, PROTECT.s(), semibold(13.0), &mut self.protect, true);
        f.gap(16.0);
        let more = Button::ghost(MORE_SETTINGS.s()).pad(2.0, 6.0);
        let parts = Button::ghost(BY_BATCHES.s()).pad(2.0, 6.0).tip(BY_BATCHES_TIP.s());
        let (a, b) = (more.measure(f.ui), parts.measure(f.ui));
        let several = self.items.len() > 1;
        let r = f.take(a.y);
        if more.show(f.ui, Rect::from_min_size(r.min, a)).clicked() {
            out.push(Action::Settings);
        }
        if several {
            // En los idiomas largos no caben los dos en una línea.
            let at = if a.x + b.x + 6.0 <= r.width() { r } else { f.take(b.y) };
            let x = if at == r { r.right() - b.x } else { r.left() };
            if parts.show(f.ui, Rect::from_min_size(pos2(x, at.top()), b)).clicked() {
                out.push(Action::Batches(None));
            }
        }
    }

    /// La foto que se compara: la seleccionada o la primera.
    pub fn example(&self) -> Option<Arc<Photo>> {
        self.chosen().into_iter().find(|p| p.jpeg()).or_else(|| self.items.iter().find(|p| p.jpeg()).cloned())
    }

    fn copies(&mut self, f: &mut Flow, out: &mut Vec<Action>) {
        let r = f.take(26.0);
        crate::icons::paint(f.ui, f.ui.painter(), "copy", r.left_center() + vec2(13.0, 0.0), 26.0, ACCENT);
        f.gap(17.0);
        f.text(LOSSY.s(), 18.0, TEXT, 22.0);
        f.gap(10.0);
        f.text(COPIES_1.s(), 13.0, SUB, 20.0);
        f.gap(16.0);
        f.text(COPIES_2.s(), 13.0, ACCENT, 20.0);
        f.gap(15.0);
        f.text(COPIES_3.s(), 13.0, SUB, 20.0);
        f.gap(22.0);
        let r = f.take(36.0);
        if Button::new(COMPARE_ONE.s()).enabled(self.items.iter().any(|p| p.jpeg())).show(f.ui, r).clicked() {
            out.extend(self.example().map(Action::Compare));
        }
    }

    fn summary(&mut self, f: &mut Flow, out: &mut Vec<Action>) {
        let Some(a) = &self.archive else { return };
        let r = f.take(22.0);
        text(f.ui, r.min, SUMMARY.s(), semibold(18.0), TEXT, f.w);
        f.gap(17.0);
        let s = format::ratio(a.raw.abs_diff(a.size), a.raw);
        let s = if a.size <= a.raw { LESS } else { MORE }.f(&[&s]);
        // Una cifra larga reduce la letra en lugar de cortarse.
        let size = (32.0 * f.w / text_width(f.ui, &s, semibold(32.0))).min(32.0);
        let r = f.take(39.0);
        text_mid(f.ui, r.left_center(), &s, semibold(size), MINT, f.w, Align::Min);
        f.gap(4.0);
        f.text(&FROM_TO.f(&[&format::bytes(a.raw), &format::bytes(a.size)]), 13.0, SUB, 16.0);
        f.gap(16.0);
        let bar = f.take(8.0);
        let part = (a.size as f64 / a.raw.max(1) as f64).min(1.0) as f32;
        f.ui.painter().rect_filled(bar, 4.0, Color32::from_rgb(0x35, 0x3e, 0x42));
        f.ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * part, 8.0)), 4.0, MINT);
        f.gap(10.0);
        let mut mode = match a.converted {
            0 => LOSSLESS.into(),
            1 => N_RECODED_1.f(&["1"]),
            n => N_RECODED_N.f(&[&format::int(n)]),
        };
        if let Some(p) = old_profile(&a.profile) {
            mode = format!("{p}  ·  {mode}");
        }
        if a.part > 0 && a.total >= a.part {
            mode += &format!("\n{}", PART_OF.f(&[&format::int(a.part), &format::int(a.total)]));
        }
        if self.password.is_some() {
            mode += &format!("\n{}", PROTECTED.s());
        }
        f.text(&mode, 12.0, if a.converted > 0 { ACCENT } else { SUB }, 18.0);
        f.rule(17.0);
        if self.selected.len() == 1 {
            let p = self.chosen().remove(0);
            f.text(p.file_name(), 14.0, TEXT, 17.0);
            f.gap(7.0);
            if let Some(d) = self.notes.get(&p.id) {
                let r = f.text(d.label(), 12.0, ACCENT, 15.0);
                if !d.detail.is_empty() {
                    f.ui.interact(r, f.ui.id().with("note"), Sense::hover())
                        .on_hover_text(egui::RichText::new(&d.detail).size(12.0));
                }
                f.gap(7.0);
            }
            let packed = format!("{}  ·  {}", p.description(), p.packed_text());
            for line in [p.date(), p.dimensions(), p.camera.clone(), p.lens.clone(), p.shot(), packed] {
                if !line.is_empty() {
                    f.gap(2.0);
                    f.text(&line, 12.0, SUB, 15.0);
                    f.gap(2.0);
                }
            }
        } else if self.selected.is_empty() {
            let r = f.take(36.0);
            if Button::new(COMPARE_FOLDER.s()).tip(COMPARE_FOLDER_TIP.s()).show(f.ui, r).clicked() {
                out.push(Action::CompareFolder);
            }
            f.gap(10.0);
            let r = f.take(36.0);
            let any = self.items.iter().any(|p| p.preview.is_some());
            if Button::new(EXPORT_HTML.s()).enabled(any).show(f.ui, r).clicked() {
                out.push(Action::ExportHtml);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(name: &str, size: u64, modified: i64) -> Arc<Photo> {
        Arc::new(Photo {
            uid: crate::photo::uid(),
            name: name.into(),
            key: name.to_uppercase(),
            size,
            modified,
            path: Some(PathBuf::from("x")),
            ..Default::default()
        })
    }
    fn names(c: &Collection) -> Vec<&str> {
        c.visible.iter().map(|&i| c.items[i].name.as_str()).collect()
    }
    fn sample() -> Collection {
        let v = vec![
            photo("b/Dos.jpg", 5, 3),
            photo("a/uno.JPG", 9, 1),
            photo("a/c/tres.mov", 7, 2),
            photo("notas.txt", 1, 9),
        ];
        Collection::new(v, Mode::Create, None)
    }

    #[test]
    fn filtros_orden_y_busqueda() {
        let mut c = sample();
        assert_eq!(names(&c), ["a/c/tres.mov", "a/uno.JPG", "b/Dos.jpg", "notas.txt"]);
        assert_eq!(c.chips, [(Filter::All, 4), (Filter::Jpeg, 2), (Filter::Video, 1), (Filter::Other, 1)]);
        c.sort = 1;
        c.apply();
        assert_eq!(names(&c)[0], "a/uno.JPG");
        c.sort = 2;
        c.set_search("jpg");
        assert_eq!(names(&c), ["b/Dos.jpg", "a/uno.JPG"]);
        c.set_search("a uno");
        assert_eq!(names(&c), ["a/uno.JPG"]);
        c.set_search("\"a uno\"");
        assert!(c.visible.is_empty());
        c.set_search("");
        assert_eq!(
            c.folders.iter().map(|f| (f.path.as_str(), f.files, f.bytes)).collect::<Vec<_>>(),
            [("", 4, 22), ("a", 2, 16), ("a/c", 1, 7), ("b", 1, 5)]
        );
        c.filter_folder("A");
        assert_eq!((c.visible.len(), c.filtered()), (2, true));
        c.set_filter(Filter::Video);
        assert_eq!(names(&c), ["a/c/tres.mov"]);
        c.clear_filter();
        assert_eq!(c.visible.len(), 4);
    }

    #[test]
    fn seleccion_y_deshacer() {
        let mut c = sample();
        let (none, ctrl, shift) = (Modifiers::NONE, Modifiers::COMMAND, Modifiers::SHIFT);
        c.click(0, none);
        c.click(2, ctrl);
        assert_eq!(c.selected.len(), 2);
        c.click(3, shift);
        assert_eq!(c.chosen().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["b/Dos.jpg", "notas.txt"]);
        c.click(1, none);
        assert_eq!(c.neighbour(c.chosen()[0].uid, -2).unwrap().name, "notas.txt");
        // Otro clic la deselecciona, y las flechas siguen desde ella.
        c.click(1, none);
        assert!(c.selected.is_empty() && c.current().is_none());
        c.step(0, none);
        c.step(0, none);
        assert_eq!(c.chosen()[0].uid, c.items[c.visible[1]].uid);
        // Con varias seleccionadas se queda solo la pulsada.
        c.click(2, ctrl);
        c.click(1, none);
        assert_eq!(c.selected.len(), 1);
        c.remove_selected(false);
        assert_eq!((c.items.len(), c.selected.len()), (3, 0));
        c.undo();
        assert_eq!(c.items.len(), 4);
        c.set_search("mov");
        assert_eq!(c.targets().len(), 1);
        c.keep_visible();
        assert_eq!((c.items.len(), c.targets().len(), c.search.as_str()), (1, 0, ""));
        c.undo();
        c.select_all();
        c.set_filter(Filter::Jpeg);
        assert_eq!(c.selected.len(), 2, "la selección se limita a lo visible");
    }

    #[test]
    fn revisar_diferencias() {
        let mut c = sample();
        let d = Difference { name: "a/uno.JPG".into(), status: "missing".into(), detail: String::new() };
        c.set_search("nada");
        c.set_differences(HashMap::from([(0, d)]), true);
        // Los cuatro comparten índice en esta muestra, así que la revisión los incluye.
        assert_eq!((c.filter, c.visible.len()), (Filter::Review, 4));
        c.set_differences(HashMap::new(), false);
        assert_eq!(c.filter, Filter::All);
    }
}
