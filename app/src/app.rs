//! La ventana: estado, cabecera, pie, teclado, ficheros arrastrados y reparto de acciones.
use crate::art::{Art, Icon};
use crate::collection::{Collection, Difference, Filter, Mode};
use crate::dialogs::{self, Modal, Notice};
use crate::format;
use crate::i18n::{self, *};
use crate::jobs::{Job, Op, Spec};
use crate::photo::{is_archive, Photo};
use crate::platform::{System, Volume};
use crate::prefs::Prefs;
use crate::theme::{self, *};
use crate::thumbs::Thumbs;
use crate::ui::*;
use crate::update;
use crate::viewer::Tiles;
use egui::{pos2, vec2, Align, Color32, Context, Key as K, Modifiers, Rect, Stroke, Ui, ViewportCommand};
use rfd::FileDialog;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;

pub type Key = zeroize::Zeroizing<String>;

/// Lo que piden los controles. Se atiende al terminar de dibujar.
#[derive(Clone)]
pub enum Action {
    Home,
    Discard,
    Resume,
    Settings,
    PickArchive {
        check: bool,
    },
    PickSource {
        folder: bool,
        fresh: bool,
        copies: bool,
    },
    Copies,
    Open(PathBuf, Option<Key>),
    Forget,
    Folders,
    Batches(Option<usize>),
    BatchFolder(usize),
    Create,
    Extract(Vec<Arc<Photo>>),
    Verify(PathBuf),
    ExportHtml,
    CompareFolder,
    Compare(Arc<Photo>),
    Lightbox(Arc<Photo>),
    Step(isize),
    Full(Arc<Photo>),
    Run(Spec),
    /// Sin volver a comprobar el espacio.
    Start(Spec),
    Reveal(PathBuf),
    /// La página de descarga de la versión nueva.
    Release,
    Review(HashMap<usize, Difference>),
    Filter(String),
    Language(Option<Lang>),
    /// Lado mayor de las miniaturas, o 0 para no guardarlas.
    Thumbnails(u32),
    SaveSettings(Box<Prefs>),
    Dismiss,
    /// Cerrar el diálogo y hacer otra cosa.
    Then(Box<Action>),
    Pause,
    Cancel,
}
pub enum Status {
    Page,
    Note(String),
}
pub struct Launch {
    pub prefs: Prefs,
    pub paths: Vec<PathBuf>,
    /// Texto para la barra de estado al empezar.
    pub note: Option<String>,
    /// Sin cambios en el sistema ni diálogos nativos.
    pub testing: bool,
}

pub struct App {
    pub prefs: Prefs,
    pub collection: Option<Collection>,
    /// Se ve la colección. Si no, la pantalla de inicio.
    pub working: bool,
    pub modal: Option<Modal>,
    pub(crate) modal_serial: u64,
    dialog_height: (u64, f32),
    pub job: Option<Job>,
    pub status: Status,
    pub(crate) default_name: Option<String>,
    pub(crate) closing: bool,
    pub thumbs: Thumbs,
    pub(crate) tiles: Tiles,
    pub(crate) art: Art,
    /// Consulta de la última versión en marcha y cuándo empezó.
    update: Option<Receiver<String>>,
    asked: i64,
    system: Option<System>,
    pub(crate) testing: bool,
    /// Respuestas a los diálogos de ficheros durante las pruebas.
    pub answers: VecDeque<Vec<PathBuf>>,
    pub fake_volume: Option<Volume>,
    pending: Vec<PathBuf>,
    title: String,
    actions: Vec<Action>,
}

pub fn shortcut(key: &str) -> String {
    if cfg!(target_os = "macos") {
        return format!("⌘{key}");
    }
    let ctrl = if lang() == Lang::De { "Strg" } else { "Ctrl" };
    format!("{ctrl}+{key}")
}
pub fn shortcut_shift(key: &str) -> String {
    if cfg!(target_os = "macos") {
        return format!("⇧⌘{key}");
    }
    let shift = match lang() {
        Lang::En => "Shift",
        Lang::De => "Umschalt",
        Lang::Fr | Lang::It => "Maj",
        Lang::Es => "Mayús",
    };
    let shift = if lang() == Lang::It { "Maiusc" } else { shift };
    shortcut(&format!("{shift}+{key}"))
}
pub fn delete_key() -> &'static str {
    if cfg!(target_os = "macos") {
        return "⌫";
    }
    match lang() {
        Lang::En => "Del",
        Lang::De => "Entf",
        Lang::Fr => "Suppr",
        Lang::It => "Canc",
        Lang::Es => "Supr",
    }
}
const NAME: &str = "Photo Cold Storage";

impl App {
    pub fn new(cc: &eframe::CreationContext, launch: Launch) -> App {
        let ctx = &cc.egui_ctx;
        egui_extras::install_image_loaders(ctx);
        theme::install(ctx);
        i18n::set(launch.prefs.lang());
        #[cfg(target_os = "macos")]
        crate::finder::wake(ctx);
        App {
            prefs: launch.prefs,
            collection: None,
            working: false,
            modal: None,
            modal_serial: 0,
            dialog_height: (0, 0.0),
            job: None,
            status: launch.note.map_or(Status::Page, Status::Note),
            default_name: None,
            closing: false,
            thumbs: Thumbs::new(ctx),
            tiles: Tiles::default(),
            art: Art::default(),
            update: None,
            asked: 0,
            system: (!launch.testing).then(|| System::new(window_handle(cc))),
            testing: launch.testing,
            answers: VecDeque::new(),
            fake_volume: None,
            pending: launch.paths,
            title: String::new(),
            actions: vec![],
        }
    }
    pub(crate) fn system(&mut self, f: impl FnOnce(&mut System)) {
        if let Some(s) = &mut self.system {
            f(s);
        }
    }
    pub(crate) fn save_prefs(&self) {
        if !self.testing {
            self.prefs.save();
        }
    }
    pub(crate) fn remember(&mut self, path: &Path, size: u64, files: u64) {
        self.prefs.remember(path, size, files);
    }
    pub fn act(&mut self, a: Action) {
        self.actions.push(a);
    }

    // ------------------------------------------------------------ pantallas y diálogos
    pub(crate) fn show(&mut self, ctx: &Context, m: Modal) {
        self.dismiss(ctx);
        self.modal = Some(m);
        ctx.memory_mut(|m| m.stop_text_input());
    }
    pub(crate) fn dismiss(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        if let Some(Modal::Password(p)) = &mut self.modal {
            p.clear(ctx);
        }
        self.modal = None;
        self.modal_serial += 1;
        ctx.memory_mut(|m| m.stop_text_input());
    }
    pub(crate) fn error(&mut self, ctx: &Context, text: &str) {
        let n = Notice::new(FAILED.s(), text).button(BACK.s(), Action::Dismiss, true);
        self.show(ctx, Modal::Notice(n));
    }
    pub(crate) fn ask_password(&mut self, ctx: &Context, path: &Path, creating: bool, retry: bool, next: Action) {
        self.show(ctx, Modal::Password(dialogs::Password::new(path, creating, retry, next)));
    }
    pub(crate) fn show_collection(&mut self, ctx: &Context, c: Collection) {
        theme::ensure_glyphs(ctx, c.items.iter().map(|p| p.name.as_str()));
        self.thumbs.clear();
        self.collection = Some(c);
        self.working = true;
        self.status = Status::Page;
    }
    fn go_home(&mut self, discard: bool) {
        if self.busy() {
            return;
        }
        // Un archivo protegido no se queda abierto detrás de la pantalla de inicio.
        if discard || self.collection.as_ref().is_some_and(|c| c.password.is_some()) {
            self.collection = None;
            self.thumbs.clear();
        }
        self.working = false;
        self.status = Status::Page;
    }
    fn receive(&mut self, ctx: &Context, paths: Vec<PathBuf>) {
        match paths.as_slice() {
            [p] if is_archive(p) => self.open(ctx, p.clone(), None),
            _ => self.add(ctx, paths, false, false),
        }
    }

    // ------------------------------------------------------------ diálogos de ficheros
    fn dialog(&self, frame: Option<&eframe::Frame>, title: &str) -> FileDialog {
        let d = FileDialog::new().set_title(title);
        match frame {
            Some(f) => d.set_parent(f),
            None => d,
        }
    }
    /// Vacío si se cancela.
    fn pick(
        &mut self,
        frame: Option<&eframe::Frame>,
        title: &str,
        choose: impl FnOnce(FileDialog) -> Option<Vec<PathBuf>>,
    ) -> Vec<PathBuf> {
        if self.testing {
            return self.answers.pop_front().unwrap_or_default();
        }
        choose(self.dialog(frame, title)).unwrap_or_default()
    }
    fn pick_folder(&mut self, frame: Option<&eframe::Frame>, title: Text) -> Option<PathBuf> {
        self.pick(frame, title.s(), |d| d.pick_folder().map(|p| vec![p])).pop()
    }

    fn apply(&mut self, ctx: &Context, frame: Option<&eframe::Frame>, a: Action) {
        let free = !self.busy() && self.modal.is_none();
        match a {
            Action::Then(a) => {
                self.dismiss(ctx);
                self.apply(ctx, frame, *a);
            }
            Action::Dismiss => self.dismiss(ctx),
            Action::Home => {
                self.dismiss(ctx);
                self.go_home(false);
            }
            Action::Discard => self.go_home(true),
            Action::Resume if free && self.collection.is_some() => {
                self.working = true;
                self.status = Status::Page;
            }
            Action::Settings if free => {
                self.show(ctx, Modal::Settings(Box::new(dialogs::Settings::new(&self.prefs, self.testing))))
            }
            Action::PickArchive { check } if free => {
                let title = if check { PICK_CHECK } else { PICK_ARCHIVE };
                let mut p =
                    self.pick(frame, title.s(), |d| d.add_filter(KIND_PCS.s(), &["pcs"]).pick_file().map(|p| vec![p]));
                match p.pop() {
                    Some(p) if check => self.apply(ctx, frame, Action::Verify(p)),
                    Some(p) => self.open(ctx, p, None),
                    None => (),
                }
            }
            Action::Copies if free => self.show(ctx, Modal::Notice(dialogs::copies())),
            Action::PickSource { folder, fresh, copies } if free => {
                let copies = copies || !fresh && self.collection.as_ref().is_some_and(|c| c.mode == Mode::Copies);
                let paths = if folder {
                    self.pick(frame, PICK_FOLDERS.s(), |d| d.pick_folders())
                } else {
                    self.pick(frame, PICK_FILES.s(), |d| {
                        const JPEG: [&str; 4] = ["jpg", "jpeg", "jpe", "jfif"];
                        const MORE: [&str; 11] =
                            ["mov", "mp4", "heic", "png", "raf", "dng", "cr2", "cr3", "nef", "arw", "rw2"];
                        if copies {
                            d.add_filter(KIND_JPEG.s(), &JPEG)
                        } else {
                            d.add_filter(KIND_MEDIA.s(), &[&JPEG[..], &MORE[..]].concat())
                                .add_filter(KIND_ALL.s(), &["*"])
                        }
                        .pick_files()
                    })
                };
                self.add(ctx, paths, fresh, copies);
            }
            Action::Open(path, key) => {
                self.dismiss(ctx);
                self.open(ctx, path, key);
            }
            Action::Forget => {
                self.prefs.recent.clear();
                self.save_prefs();
            }
            Action::Folders if free => {
                if let Some(c) = self.collection.as_ref().filter(|c| !c.folders.is_empty()) {
                    let m = Modal::Folders(dialogs::Folders::new(c));
                    self.show(ctx, m);
                }
            }
            Action::Filter(path) => {
                self.dismiss(ctx);
                if let Some(c) = &mut self.collection {
                    c.filter_folder(&path);
                }
            }
            Action::Batches(size) if free => {
                if let Some(c) = self.collection.as_ref().filter(|c| c.mode == Mode::Create && c.items.len() > 1) {
                    let m = Modal::Batches(Box::new(dialogs::Batches::new(c, size)));
                    self.show(ctx, m);
                }
            }
            Action::BatchFolder(size) => {
                if let Some(p) = self.pick_folder(frame, PICK_BATCHES) {
                    self.dismiss(ctx);
                    self.run(ctx, Spec { batch: size, ..Spec::new(Op::Batches, p) });
                }
            }
            Action::Create if free => match self.collection.as_ref().map(|c| c.mode) {
                Some(Mode::Copies) => {
                    if let Some(p) = self.pick_folder(frame, PICK_COPIES) {
                        self.run(ctx, Spec::new(Op::Copies, "").to(p));
                    }
                }
                Some(Mode::Create) => {
                    let name = format!("{}.pcs", self.default_name.as_deref().unwrap_or(COLLECTION.s()));
                    let save = |d: FileDialog| d.add_filter(KIND_PCS.s(), &["pcs"]).set_file_name(name).save_file();
                    let Some(p) = self.pick(frame, SAVE_ARCHIVE.s(), |d| save(d).map(|p| vec![p])).pop() else {
                        return;
                    };
                    if is_archive(&p) {
                        self.run(ctx, Spec::new(Op::Create, p));
                    } else {
                        self.error(ctx, EXT_NEEDED.s());
                    }
                }
                _ => (),
            },
            Action::Extract(selected) if free => {
                let Some(path) = self.collection.as_ref().and_then(|c| c.archive.as_ref()).map(|a| a.path.clone())
                else {
                    return;
                };
                if let Some(p) = self.pick_folder(frame, PICK_EXTRACT) {
                    self.run(ctx, Spec { selected, ..Spec::new(Op::Extract, path).to(p) });
                }
            }
            Action::Verify(path) if free => self.show(ctx, Modal::Notice(dialogs::check(&path))),
            Action::ExportHtml if free => {
                let Some(c) = &self.collection else { return };
                let Some(path) = c.archive.as_ref().map(|a| a.path.clone()) else { return };
                let title = if c.password.is_some() { SAVE_HTML_PLAIN } else { SAVE_HTML };
                let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let name = format!("{}.html", HTML_NAME.f(&[&stem]));
                let save = |d: FileDialog| d.add_filter(KIND_HTML.s(), &["html"]).set_file_name(name).save_file();
                if let Some(p) = self.pick(frame, title.s(), |d| save(d).map(|p| vec![p])).pop() {
                    self.run(ctx, Spec::new(Op::Gallery, path).to(p));
                }
            }
            Action::CompareFolder if free => {
                if let Some(p) = self.pick_folder(frame, PICK_COMPARE) {
                    self.compare_folder(ctx, p);
                }
            }
            Action::Compare(p) => {
                self.dismiss(ctx);
                self.compare(ctx, p);
            }
            Action::Lightbox(p) if !self.busy() && self.collection.is_some() => {
                let m = Modal::Lightbox(Box::new(dialogs::Lightbox::new(ctx, p)));
                self.show(ctx, m);
            }
            Action::Step(by) => {
                if let (Some(Modal::Lightbox(l)), Some(c)) = (&self.modal, &self.collection) {
                    if let Some(p) = c.neighbour(l.photo.uid, by) {
                        self.apply(ctx, frame, Action::Lightbox(p));
                    }
                }
            }
            Action::Full(p) => self.full_photo(ctx, p),
            Action::Run(s) => {
                self.dismiss(ctx);
                self.run(ctx, s);
            }
            Action::Start(s) => {
                self.dismiss(ctx);
                self.start(ctx, s);
            }
            Action::Reveal(p) => {
                if !self.testing {
                    if let Err(e) = crate::platform::reveal(&p) {
                        self.error(ctx, &e.to_string());
                    }
                }
            }
            Action::Release => {
                if !self.testing {
                    if let Err(e) = crate::platform::browse(update::LATEST) {
                        self.error(ctx, &e.to_string());
                    }
                }
            }
            Action::Review(notes) => {
                self.dismiss(ctx);
                if let Some(c) = &mut self.collection {
                    c.set_differences(notes, true);
                }
            }
            Action::Language(l) => {
                self.prefs.language =
                    l.and_then(|l| LANGS.iter().find(|x| x.0 == l)).map_or(String::new(), |x| x.1.into());
                i18n::set(self.prefs.lang());
                self.status = Status::Page;
                self.save_prefs();
                if !self.testing {
                    // Los textos del menú del Explorador siguen el idioma elegido.
                    let _ = crate::shell::upgrade();
                }
                ctx.request_repaint();
            }
            Action::Thumbnails(side) => {
                self.prefs.thumbnails = side;
                self.save_prefs();
            }
            Action::SaveSettings(p) => {
                self.prefs = Prefs {
                    recent: std::mem::take(&mut self.prefs.recent),
                    language: self.prefs.language.clone(),
                    update_checked: self.prefs.update_checked,
                    latest: std::mem::take(&mut self.prefs.latest),
                    ..*p
                };
                if !self.prefs.remember {
                    self.prefs.recent.clear();
                }
                self.save_prefs();
                self.dismiss(ctx);
            }
            Action::Pause => {
                if let Some(j) = &mut self.job {
                    j.pause();
                }
            }
            Action::Cancel => {
                if let Some(j) = &mut self.job {
                    j.cancel();
                }
            }
            _ => (),
        }
    }

    /// Consulta la última versión cuando toca y recoge la respuesta. Sin conexión no se dice nada.
    fn look_for_update(&mut self, ctx: &Context) {
        use std::sync::mpsc::TryRecvError;
        if let Some(rx) = &self.update {
            match rx.try_recv() {
                Ok(v) => {
                    (self.prefs.latest, self.prefs.update_checked) = (v, self.asked);
                    self.save_prefs();
                    self.update = None;
                }
                Err(TryRecvError::Disconnected) => self.update = None,
                Err(TryRecvError::Empty) => (),
            }
            return;
        }
        let now = chrono::Utc::now().timestamp();
        if !self.testing && self.prefs.check_updates && update::due(self.prefs.update_checked.max(self.asked), now) {
            self.asked = now;
            self.update = Some(update::check(ctx));
        }
    }

    // ------------------------------------------------------------ teclado y ventana
    fn keys(&mut self, ctx: &Context) {
        if self.busy() {
            return;
        }
        let out = &mut self.actions;
        let typing = ctx.text_edit_focused();
        let pressed = |k| ctx.input(|i| i.key_pressed(k));
        let command = |k| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if pressed(K::Escape) {
            if self.modal.is_some() {
                out.push(Action::Dismiss);
            } else if let Some(c) = self.collection.as_mut().filter(|_| self.working) {
                if !c.search.is_empty() {
                    c.set_search("");
                } else if c.filtered() {
                    c.clear_filter();
                } else if !c.selected.is_empty() {
                    c.selected.clear();
                } else {
                    out.push(Action::Home);
                }
            }
            return;
        }
        if self.modal.is_some() {
            if matches!(self.modal, Some(Modal::Lightbox(_))) {
                if pressed(K::ArrowLeft) {
                    out.push(Action::Step(-1));
                } else if pressed(K::ArrowRight) {
                    out.push(Action::Step(1));
                }
            }
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, K::O)) {
            out.push(Action::PickSource { folder: true, fresh: true, copies: false });
        }
        if command(K::N) {
            out.push(Action::PickSource { folder: false, fresh: true, copies: false });
        }
        if command(K::O) {
            out.push(Action::PickArchive { check: false });
        }
        if command(K::Comma) {
            out.push(Action::Settings);
        }
        let Some(c) = self.collection.as_mut().filter(|_| self.working) else { return };
        if command(K::L) {
            out.push(Action::Folders);
        }
        if command(K::F) {
            c.focus_search = true;
        }
        if typing {
            return;
        }
        if command(K::Z) {
            c.undo();
        }
        if command(K::A) {
            c.selected.clear();
            c.select_all();
        }
        if pressed(K::Delete) || cfg!(target_os = "macos") && pressed(K::Backspace) {
            c.remove_selected(false);
        }
        if ctx.memory(|m| m.focused().is_none()) && (pressed(K::Space) || pressed(K::Enter)) {
            out.extend(c.current().map(Action::Lightbox));
        }
    }
    fn close_request(&mut self, ctx: &Context, frame: Option<&eframe::Frame>) {
        if !ctx.input(|i| i.viewport().close_requested()) || !self.busy() {
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        if self.closing {
            return;
        }
        let yes = self.testing || confirm(frame, CLOSE_TITLE.s(), CLOSE_ASK.s());
        if yes {
            self.closing = true;
            if let Some(j) = &mut self.job {
                j.cancel();
            }
        }
    }

    // ------------------------------------------------------------ dibujo
    pub fn frame(&mut self, ui: &mut Ui, frame: Option<&eframe::Frame>) {
        let ctx = ui.ctx().clone();
        // Con poco sitio se reduce todo a la vez, para que las acciones sigan a la vista.
        let zoom = ctx.zoom_factor();
        let full = ctx.viewport_rect().size() * zoom;
        let fit = (full.x / 930.0).min(full.y / 620.0).clamp(0.3, 1.0);
        if (fit - zoom).abs() > 1e-3 {
            ctx.set_zoom_factor(fit);
        }
        self.tiles.next_frame();
        self.poll(&ctx);
        self.look_for_update(&ctx);
        self.thumbs.update(&ctx);
        self.close_request(&ctx, frame);
        self.keys(&ctx);
        let paths = std::mem::take(&mut self.pending);
        if !paths.is_empty() {
            self.receive(&ctx, paths);
        }
        #[allow(unused_mut)]
        let mut dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect());
        #[cfg(target_os = "macos")]
        if !self.testing && !self.busy() && self.modal.is_none() {
            dropped.extend(crate::finder::take());
        }
        if !dropped.is_empty() && !self.busy() && self.modal.is_none() {
            self.receive(&ctx, dropped);
        }

        let r = ui.max_rect();
        ui.painter().rect_filled(r, 0.0, BG);
        let header = Rect::from_min_size(r.min, vec2(r.width(), 64.0));
        let footer = Rect::from_min_max(pos2(r.left(), r.bottom() - 36.0), r.max);
        let screen = Rect::from_min_max(header.left_bottom(), footer.right_top());
        let mut out = std::mem::take(&mut self.actions);
        self.header(ui, header, &mut out);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(screen).id_salt(("screen", self.working)));
        child.set_clip_rect(screen);
        match &mut self.collection {
            Some(c) if self.working => {
                if self.modal.is_none()
                    && !self.job.is_some()
                    && !ctx.text_edit_focused()
                    && ctx.memory(|m| m.focused().is_none())
                {
                    c.keys(&child);
                }
                c.ui(&mut child, self.prefs.thumbnails, &mut self.thumbs, &mut self.art, &mut out);
            }
            _ => self.home(&mut child, &mut out),
        }
        self.footer(ui, footer);
        let over = Rect::from_min_max(screen.min, r.max);
        if self.busy() || self.modal.is_some() {
            self.dialog_ui(&ctx, over, &mut out);
        } else {
            self.drop_cover(ui, screen.shrink(25.0));
        }
        for a in out {
            self.apply(&ctx, frame, a);
        }
        let title = match &self.collection {
            Some(c) if self.working => format!("{}  ·  {NAME} {}", c.caption(), env!("CARGO_PKG_VERSION")),
            _ => format!("{NAME} {}", env!("CARGO_PKG_VERSION")),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
    fn header(&mut self, ui: &mut Ui, r: Rect, out: &mut Vec<Action>) {
        ui.painter().rect_filled(
            Rect::from_min_max(r.left_bottom() - vec2(0.0, 1.0), r.max),
            0.0,
            Color32::from_rgb(0x2a, 0x30, 0x33),
        );
        let y = r.center().y - 0.5;
        let name = galley(ui, NAME, semibold(20.0), Color32::from_rgb(0xfa, 0xfa, 0xf9), f32::INFINITY, 1);
        let brand = Rect::from_min_size(pos2(r.left() + 10.0, y - 21.0), vec2(name.size().x + 57.0, 42.0));
        let b = Button { label: HOME.s(), ..Button::ghost("") }.tip(HOME_TIP.s());
        if b.show(ui, brand).clicked() {
            out.push(Action::Home);
        }
        self.art.icon(ui.painter(), Icon::App, pos2(brand.left() + 23.0, y), 34.0);
        ui.painter().galley(pos2(brand.left() + 51.0, (y - name.size().y / 2.0).round() + 1.0), name, TEXT);
        let mut x = brand.right() + 18.0;
        ui.painter().rect_filled(Rect::from_min_size(pos2(x, y - 10.0), vec2(1.0, 20.0)), 0.0, LINE);
        x += 19.0;
        let at = |x: f32, w: f32| Rect::from_min_size(pos2(x, y - 19.0), vec2(w, 38.0));
        let home = Button::ghost(HOME.s()).with("house", 16.0).tip(HOME_TIP.s());
        let w = home.measure(ui).x;
        if home.show(ui, at(x, w)).clicked() {
            out.push(Action::Home);
        }
        x += w;

        let mut right = r.right() - 16.0;
        let b = Button::icon("settings", 17.0, SETTINGS.s()).tip(format!("{}   ·   {}", SETTINGS.s(), shortcut(",")));
        if b.show(ui, Rect::from_min_size(pos2(right - 36.0, y - 17.0), vec2(36.0, 34.0))).clicked() {
            out.push(Action::Settings);
        }
        right -= 36.0;
        let b = Button::ghost(OPEN_ARCHIVE.s()).with("open-file", 16.0).tip(OPEN_TIP.f(&[&shortcut("O")]));
        let w = b.measure(ui).x;
        right -= w;
        if b.show(ui, at(right, w)).clicked() {
            out.push(Action::PickArchive { check: false });
        }
        if let Some(v) = self.prefs.update() {
            let s = UPDATE.f(&[v]);
            let b = Button { radius: 13, ..Button::new(&s) }.primary().size(12.0).pad(13.0, 5.0);
            let b = b.tip(UPDATE_TIP.f(&[update::CURRENT]));
            let w = b.measure(ui).x;
            right -= w + 10.0;
            if b.show(ui, Rect::from_min_size(pos2(right, y - 13.0), vec2(w, 26.0))).clicked() {
                out.push(Action::Release);
            }
        }

        if let Some(c) = &self.collection {
            crate::icons::paint(
                ui,
                ui.painter(),
                "chevron-right",
                pos2(x + 9.0, y),
                14.0,
                Color32::from_rgb(0x77, 0x81, 0x87),
            );
            x += 18.0;
            let caption = c.caption();
            let b = Button::ghost(&caption).color(TEXT).tip(caption.clone());
            let w = b.measure(ui).x.min(330.0).min(right - x - 8.0);
            if w > 40.0 && b.show(ui, at(x, w)).clicked() {
                out.push(Action::Resume);
            }
        }
    }
    fn footer(&mut self, ui: &mut Ui, r: Rect) {
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(r.width(), 1.0)),
            0.0,
            Color32::from_rgb(0x29, 0x2f, 0x33),
        );
        let y = r.center().y + 0.5;
        let cpu = format!("CPU  ·  {}", format::count(self.prefs.threads as u64, THREADS));
        let t = text_mid(ui, pos2(r.right() - 30.0, y), &cpu, regular(12.0), FAINT, 300.0, Align::Max);
        crate::icons::paint(ui, ui.painter(), "cpu", pos2(t.left() - 13.5, y), 13.0, FAINT);
        ui.painter().circle_filled(pos2(r.left() + 33.0, y), 3.0, MINT);
        let s = match (&self.status, &self.collection) {
            (Status::Note(s), _) => s.as_str(),
            (_, Some(c)) if self.working => if c.read_only() { STATUS_READ } else { STATUS_SAFE }.s(),
            _ => STATUS_LOCAL.s(),
        };
        text_mid(ui, pos2(r.left() + 45.0, y), s, regular(12.0), SUB, t.left() - 40.0 - r.left() - 45.0, Align::Min);
    }
    fn drop_cover(&mut self, ui: &mut Ui, r: Rect) {
        let files = ui.input(|i| i.raw.hovered_files.clone());
        if files.is_empty() {
            return;
        }
        let one = files.len() == 1 && files[0].path.as_deref().is_some_and(is_archive);
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
        p.rect(r, 16.0, alpha(0x14, 0x19, 0x1d, 0xed), Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
        crate::icons::paint(ui, &p, "upload", r.center() - vec2(0.0, 27.0), 48.0, ACCENT);
        let s = if one { DROP_OPEN } else { DROP_ADD }.s();
        let g = galley(ui, s, semibold(26.0), TEXT, r.width() - 40.0, 1);
        p.galley(r.center() + vec2(-g.size().x / 2.0, 19.0), g, TEXT);
    }
    fn dialog_ui(&mut self, ctx: &Context, over: Rect, out: &mut Vec<Action>) {
        let serial = self.modal_serial;
        let window = ctx.content_rect().size();
        let shade =
            egui::Area::new(egui::Id::new("shade")).order(egui::Order::Middle).fixed_pos(over.min).movable(false);
        shade.show(ctx, |ui| {
            ui.allocate_rect(over, egui::Sense::CLICK);
            ui.painter().rect_filled(over, 0.0, alpha(0x09, 0x0b, 0x0d, 0xbc));
        });
        // El logotipo y «Inicio» siguen disponibles sobre un diálogo que se puede cerrar.
        let mut modal = self.modal.take();
        let wanted = match (&modal, &self.job) {
            (_, Some(_)) => 545.0,
            (Some(m), _) => m.width(window.x),
            _ => 515.0,
        };
        let width = wanted.min((window.x - 80.0).max(380.0));
        let limit = (window.y - 112.0).max(390.0);
        let known = (self.dialog_height.0 == serial).then_some(self.dialog_height.1);
        // Hacia arriba: si faltase una fracción de punto aparecería la barra de desplazamiento.
        let height = (known.unwrap_or(limit) + 54.0).ceil().min(limit);
        let r = Rect::from_center_size(over.center(), vec2(width, height));
        let r = Rect::from_min_size(pos2(r.left().round(), r.top().round()), r.size());
        let area =
            egui::Area::new(egui::Id::new("dialog")).order(egui::Order::Foreground).fixed_pos(r.min).movable(false);
        let layer = area.layer();
        ctx.memory_mut(|m| m.set_modal_layer(layer));
        area.show(ctx, |ui| {
            ui.set_min_size(r.size());
            ui.painter().rect(r, 17.0, PANEL, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
            let inner = r.shrink2(vec2(31.0, 27.0));
            let scrolls = known.is_some_and(|h| h > inner.height() + 0.5);
            let mut body = ui.new_child(egui::UiBuilder::new().max_rect(inner).id_salt(("body", serial)));
            // Los botones con foco sobresalen un punto.
            body.set_clip_rect(inner.expand(3.0));
            let mut used = 0.0;
            egui::ScrollArea::vertical().id_salt(serial).auto_shrink(false).show(&mut body, |ui| {
                if scrolls {
                    ui.set_max_width(ui.available_width() - 6.0);
                }
                let mut f = Flow::new(ui);
                match (&mut modal, &self.job) {
                    (_, Some(j)) => dialogs::progress(&mut f, j, out),
                    (Some(m), _) => m.ui(&mut f, window, self.collection.as_ref(), &self.prefs, &mut self.tiles, out),
                    _ => (),
                }
                used = f.end();
            });
            if known.is_none_or(|h| (h - used).abs() > 0.5) {
                self.dialog_height = (serial, used);
                ctx.request_discard("alto del diálogo");
            }
        });
        self.modal = modal;
    }
}
/// Pregunta de sí o no con el diálogo del sistema.
pub fn confirm(frame: Option<&eframe::Frame>, title: &str, text: &str) -> bool {
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult as R, MessageLevel};
    // En Windows los botones ya salen en el idioma del sistema.
    let buttons =
        if cfg!(windows) { MessageButtons::YesNo } else { MessageButtons::OkCancelCustom(YES.into(), NO.into()) };
    let d = MessageDialog::new()
        .set_title(title)
        .set_description(text)
        .set_level(MessageLevel::Warning)
        .set_buttons(buttons);
    let d = match frame {
        Some(f) => d.set_parent(f),
        None => d,
    };
    match d.show() {
        R::Yes | R::Ok => true,
        R::Custom(s) => s == YES.s(),
        _ => false,
    }
}

/// Identificador nativo de la ventana, para el progreso en la barra de tareas.
fn window_handle(cc: &eframe::CreationContext) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let testing = self.testing;
        self.frame(ui, (!testing).then_some(&*frame));
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}

/// Para las pruebas.
impl App {
    pub fn set_filter(&mut self, f: Filter) {
        if let Some(c) = &mut self.collection {
            c.set_filter(f);
        }
    }
    pub fn start_batches(&mut self, folder: &Path, size: usize) {
        self.act(Action::Run(Spec { batch: size, ..Spec::new(Op::Batches, folder) }));
    }
    /// Sin operaciones ni miniaturas pendientes.
    pub fn idle(&self) -> bool {
        let loading = matches!(&self.modal, Some(Modal::Lightbox(l)) if l.loading());
        !self.busy() && self.actions.is_empty() && self.thumbs.idle() && !loading
    }
}
