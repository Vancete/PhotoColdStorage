//! Las operaciones largas: qué se pide al motor, cómo avanza y qué se hace al terminar.
use crate::app::{Action, App, Key, Status};
use crate::collection::{Archive, Collection, Difference, Mode};
use crate::dialogs::{self, Modal, Notice};
use crate::engine::{Engine, Msg};
use crate::format;
use crate::i18n::*;
use crate::photo::{self, Found, Photo, Rules};
use crate::pixels;
use crate::platform::{self, Bar};
use crate::theme::*;
use crate::ui::Tone;
use crate::viewer::Picture;
use egui::Context;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Create,
    Batches,
    Extract,
    Full,
    Quick,
    Gallery,
    Copies,
}
#[derive(Clone)]
pub struct Spec {
    pub op: Op,
    /// El .pcs, o la carpeta de los lotes.
    pub path: PathBuf,
    pub destination: PathBuf,
    /// Vacío significa todo.
    pub selected: Vec<Arc<Photo>>,
    pub batch: usize,
    pub password: Option<Key>,
}
impl Spec {
    pub fn new(op: Op, path: impl Into<PathBuf>) -> Spec {
        Spec { op, path: path.into(), destination: PathBuf::new(), selected: vec![], batch: 0, password: None }
    }
    pub fn to(mut self, destination: impl Into<PathBuf>) -> Spec {
        self.destination = destination.into();
        self
    }
    fn creates(&self) -> bool {
        matches!(self.op, Op::Create | Op::Batches)
    }
    fn title(&self) -> &'static str {
        match self.op {
            Op::Create => CREATING,
            Op::Batches => CREATING_BATCHES,
            Op::Extract => EXTRACTING,
            Op::Full => VERIFY_FULL,
            Op::Quick => QUICK_CHECK,
            Op::Gallery => EXPORTING,
            Op::Copies => SAVING_COPIES,
        }
        .s()
    }
}
enum Kind {
    Read { fresh: bool, copies: bool, paths: Vec<PathBuf> },
    Open { path: PathBuf, key: Option<Key> },
    Work(Spec),
    Audit(PathBuf),
    Sample(Arc<Photo>),
    Full(Arc<Photo>),
}
enum Reply {
    Found(Result<Found, String>),
    One(Option<Picture>),
    Pair(Result<(Picture, Picture), String>),
}

#[derive(Default)]
struct Clock {
    since: Option<Instant>,
    total: Duration,
}
impl Clock {
    fn elapsed(&self) -> Duration {
        self.total + self.since.map_or(Duration::ZERO, |s| s.elapsed())
    }
    fn run(&mut self, on: bool) {
        self.total = self.elapsed();
        self.since = on.then(Instant::now);
    }
}

pub struct Job {
    kind: Kind,
    engine: Option<Engine>,
    reply: Option<Receiver<Reply>>,
    stop: Arc<AtomicBool>,
    pub title: String,
    pub step: String,
    pub detail: String,
    pub ratio: String,
    pub can_pause: bool,
    pub pausable: bool,
    pub paused: bool,
    pub canceled: bool,
    pub fraction: f64,
    clock: Clock,
    stage: Duration,
    count: u64,
    completed: u64,
    source: u64,
    packed: u64,
    checking: bool,
    checks: Duration,
    phase_start: Duration,
    phase: String,
    recode: bool,
    profile: String,
    done: Option<Value>,
    error: Option<(String, String)>,
    archive: Option<Archive>,
    photos: Vec<Arc<Photo>>,
    warning: Option<String>,
    notes: HashMap<usize, Difference>,
    buffer: Vec<u8>,
}
fn num(e: &Value, k: &str) -> u64 {
    e[k].as_u64().unwrap_or(0)
}
fn text<'a>(e: &'a Value, k: &str) -> &'a str {
    e[k].as_str().unwrap_or("")
}
fn n_of(a: u64, b: u64) -> String {
    N_OF.f(&[&format::int(a), &format::int(b)])
}
fn batch_step(phase: &str) -> &'static str {
    match phase {
        "sources" => STEP_SOURCES,
        "blocks" => STEP_BATCH_BLOCKS,
        "verify" => STEP_BATCH_VERIFY,
        _ => STEP_ANALYSE,
    }
    .s()
}
/// El mayor de los grupos de `cap` tamaños seguidos.
pub fn largest_batch(sizes: &[u64], cap: usize) -> u64 {
    sizes.chunks(cap.max(1)).map(|c| c.iter().sum()).max().unwrap_or(0)
}
/// Tamaños en el orden en que se reparten los lotes.
pub fn batch_sizes(items: &[Arc<Photo>]) -> Vec<u64> {
    let mut v: Vec<_> = items.iter().collect();
    v.sort_by(|a, b| a.name.encode_utf16().cmp(b.name.encode_utf16()));
    v.into_iter().map(|p| p.size).collect()
}

impl Job {
    fn new(kind: Kind, title: &str, step: &str, can_pause: bool) -> Job {
        let mut clock = Clock::default();
        clock.run(true);
        Job {
            kind,
            engine: None,
            reply: None,
            stop: Arc::default(),
            title: title.into(),
            step: step.into(),
            detail: String::new(),
            ratio: String::new(),
            can_pause,
            pausable: can_pause,
            paused: false,
            canceled: false,
            fraction: 0.0,
            clock,
            stage: Duration::ZERO,
            count: 0,
            completed: 0,
            source: 0,
            packed: 0,
            checking: false,
            checks: Duration::ZERO,
            phase_start: Duration::ZERO,
            phase: String::new(),
            recode: false,
            profile: String::new(),
            done: None,
            error: None,
            archive: None,
            photos: vec![],
            warning: None,
            notes: HashMap::new(),
            buffer: vec![],
        }
    }
    pub fn percent(&self) -> String {
        if self.fraction > 0.0 {
            // Sin redondear hacia arriba: 100 % significa terminado.
            format::percent((self.fraction * 1000.0).floor() / 1000.0, 1)
        } else {
            "…".into()
        }
    }
    pub fn time(&self) -> String {
        if self.paused {
            return PAUSED.into();
        }
        let total = self.clock.elapsed();
        let mut s = ELAPSED.f(&[&format::clock(total)]);
        let stage = total.saturating_sub(self.stage).as_secs_f64();
        if self.fraction > 0.015 && self.fraction < 0.999 && stage > 5.0 {
            let left = Duration::from_secs_f64(stage * (1.0 - self.fraction) / self.fraction);
            s += &REMAINING.f(&[&format::clock(left)]);
        }
        s
    }
    pub fn bar(&self) -> Bar {
        match (self.paused, self.fraction > 0.0) {
            (true, _) => Bar::Paused(self.fraction),
            (_, true) => Bar::Normal(self.fraction),
            _ => Bar::Busy,
        }
    }
    pub fn pause(&mut self) {
        self.paused = !self.paused;
        self.clock.run(!self.paused);
        if let Some(e) = &self.engine {
            e.pause(self.paused);
        }
    }
    pub fn cancel(&mut self) {
        self.canceled = true;
        self.pausable = false;
        self.stop.store(true, Ordering::Relaxed);
        if let Some(e) = &self.engine {
            e.cancel();
        }
        self.step = CANCEL_WAIT.into();
    }
    /// El reloj se detiene al pausar. En lotes se alternan etapas de compresión y de comprobación.
    fn check(&mut self, on: bool) {
        let now = self.clock.elapsed();
        if self.checking {
            self.checks += now.saturating_sub(self.phase_start);
        }
        (self.checking, self.phase_start) = (on, now);
    }
    fn restart(&mut self, step: &str) {
        self.stage = self.clock.elapsed();
        self.fraction = 0.0;
        self.detail.clear();
        self.ratio.clear();
        self.step = step.into();
    }

    fn event(&mut self, e: Value) -> Result<(), String> {
        match (&self.kind, text(&e, "event")) {
            (_, "done") => self.done = Some(e),
            (Kind::Open { path, .. }, "index") => {
                self.count = num(&e, "files");
                self.archive = Some(Archive {
                    path: path.clone(),
                    profile: text(&e, "profile").into(),
                    size: num(&e, "packed"),
                    raw: num(&e, "raw"),
                    converted: num(&e, "converted"),
                    part: num(&e, "part"),
                    total: num(&e, "batches"),
                });
            }
            (Kind::Open { .. }, "item") => {
                self.photos.push(Arc::new(Photo::from_item(&e, &self.photos)));
                self.fraction = self.photos.len() as f64 / self.count.max(1) as f64;
            }
            (Kind::Open { .. }, "warning") => self.warning = Some(text(&e, "message").into()),
            (Kind::Audit(_), "difference") => {
                let id = num(&e, "id") as usize;
                if self.photos.get(id).is_none_or(|p| p.name != text(&e, "name")) {
                    return Err(INDEX_CHANGED.into());
                }
                let d = Difference {
                    name: text(&e, "name").into(),
                    status: text(&e, "status").into(),
                    detail: text(&e, "detail").into(),
                };
                self.notes.insert(id, d);
            }
            (Kind::Sample(_) | Kind::Full(_), "slice") => {
                use base64::Engine;
                let b =
                    base64::engine::general_purpose::STANDARD.decode(text(&e, "jpeg")).map_err(|e| e.to_string())?;
                self.buffer.extend(b);
                if matches!(&self.kind, Kind::Full(p) if self.buffer.len() as u64 > p.size) {
                    return Err(FULL_PART.into());
                }
            }
            (Kind::Full(p), "work") => {
                self.step = if num(&e, "files") > 1 { FULL_GROUP } else { FULL_ONE }.into();
                self.detail = p.file_name().into();
            }
            (_, "progress") => self.fraction = e["fraction"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0),
            (Kind::Work(s), kind) => {
                let (op, some) = (s.op, !s.selected.is_empty());
                self.work(op, some, kind, &e);
            }
            _ => (),
        }
        Ok(())
    }
    fn work(&mut self, op: Op, some: bool, kind: &str, e: &Value) {
        match kind {
            "batch" => {
                self.phase = text(e, "phase").into();
                self.check(self.phase != "create");
                self.title = BATCH_OF.f(&[&format::int(num(e, "part")), &format::int(num(e, "total"))]);
                self.pausable = !self.canceled;
                self.restart(batch_step(&self.phase.clone()));
            }
            "blocks" => {
                self.check(true);
                self.pausable = !self.canceled;
                self.title = ARCHIVE_CREATED.into();
                self.restart(STEP_BLOCKS.s());
            }
            "scan" => {
                self.step = if self.phase == "sources" {
                    batch_step("sources").into()
                } else if matches!(op, Op::Extract | Op::Copies) {
                    STEP_DESTINATION.f(&[&format::count(num(e, "files"), FILES)])
                } else {
                    STEP_ANALYSE.into()
                };
            }
            "work" => {
                self.count = num(e, "files");
                (self.completed, self.source, self.packed) = (0, 0, 0);
                let step = match op {
                    _ if self.checking && !self.phase.is_empty() => batch_step(&self.phase).into(),
                    _ if self.checking => STEP_HASHES.into(),
                    Op::Quick => STEP_HASHES.into(),
                    Op::Full => STEP_REBUILD.into(),
                    Op::Extract if some => STEP_RESTORE_SOME.into(),
                    Op::Extract => STEP_RESTORE.into(),
                    Op::Copies => STEP_RECODE.into(),
                    _ => {
                        let mode = if self.recode { JPEG_RECODED } else { LOSSLESS }.s();
                        format!("{}   ·   {mode}", crate::collection::profile_name(&self.profile))
                    }
                };
                self.restart(&step);
            }
            "file" => {
                self.completed += 1;
                let n = if self.count > 0 && self.completed <= self.count {
                    n_of(self.completed, self.count)
                } else {
                    format::int(self.completed)
                };
                self.detail = format!("{n}   ·   {}", text(e, "name"));
                self.source += num(e, "size");
                self.packed += num(e, "packed");
                if matches!(op, Op::Create | Op::Batches | Op::Copies) && !self.checking {
                    self.ratio = OF_DATA.f(&[&format::bytes(self.source), &format::bytes(self.packed)]);
                }
            }
            "closing" => {
                self.pausable = false;
                self.step = STEP_CLOSING.into();
            }
            _ => (),
        }
        if self.canceled {
            self.step = CANCEL_WAIT.into();
        }
    }
}

impl App {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }
    fn begin(&mut self, ctx: &Context, mut job: Job, request: Option<Value>) {
        self.dismiss(ctx);
        if let Some(r) = request {
            let ctx = ctx.clone();
            job.engine = Some(Engine::run(r, move || ctx.request_repaint()));
        }
        self.job = Some(job);
        self.modal_serial += 1;
        self.system(|s| {
            s.awake(true);
            s.bar(Bar::Busy);
        });
        ctx.request_repaint();
    }
    fn background(&mut self, ctx: &Context, work: impl FnOnce(Arc<AtomicBool>) -> Reply + Send + 'static) {
        let Some(job) = &mut self.job else { return };
        let (tx, rx) = channel();
        let (stop, ctx) = (job.stop.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(work(stop));
            ctx.request_repaint();
        });
        job.reply = Some(rx);
    }

    // ------------------------------------------------------------ inicio de cada operación
    pub fn add(&mut self, ctx: &Context, paths: Vec<PathBuf>, fresh: bool, copies: bool) {
        if self.busy() || paths.is_empty() {
            return;
        }
        let current = self.collection.as_ref().filter(|_| self.working);
        let copies = copies || !fresh && current.is_some_and(|c| c.mode == Mode::Copies);
        let fresh = fresh || current.is_none_or(|c| c.read_only());
        let existing = if fresh { vec![] } else { current.map(|c| c.items.clone()).unwrap_or_default() };
        let rules = Rules { ignore_archives: self.prefs.ignore_archives, only_jpeg: copies };
        let list = paths.clone();
        self.begin(
            ctx,
            Job::new(Kind::Read { fresh, copies, paths }, READING_TITLE.s(), READING_TEXT.s(), false),
            None,
        );
        self.background(ctx, move |stop| Reply::Found(photo::read(&list, &existing, &rules, &stop)));
    }
    pub fn open(&mut self, ctx: &Context, path: PathBuf, key: Option<Key>) {
        if self.busy() {
            return;
        }
        let r = json!({ "op": "l", "archive": path, "previews": true, "password": key.as_ref().map(|k| k.as_str()) });
        self.begin(ctx, Job::new(Kind::Open { path, key }, OPENING_TITLE.s(), OPENING_TEXT.s(), false), Some(r));
    }
    /// Comprueba antes el espacio del destino.
    pub fn run(&mut self, ctx: &Context, spec: Spec) {
        if self.busy() {
            return;
        }
        if let (Some(c), Op::Create | Op::Copies | Op::Extract | Op::Batches) = (&self.collection, spec.op) {
            let total = if spec.selected.is_empty() { c.raw() } else { spec.selected.iter().map(|p| p.size).sum() };
            let target = if spec.creates() { &spec.path } else { &spec.destination };
            // Una colección puede caber tras comprimir o al reanudar, aunque la suma de sus tamaños
            // supere el espacio disponible.
            let volume = self.fake_volume.take().or_else(|| platform::volume(target));
            if let Some(v) = volume {
                const LIMIT: u64 = 1 << 32;
                let big = match spec.op {
                    Op::Create => total,
                    Op::Batches => largest_batch(&batch_sizes(&c.items), spec.batch),
                    _ => 0,
                };
                let fat = v.fat && big >= LIMIT;
                if total > v.free || fat {
                    let n = dialogs::space(target, spec.clone(), total, v.free, fat);
                    self.show(ctx, Modal::Notice(n));
                    return;
                }
            }
        }
        self.start(ctx, spec);
    }
    pub fn start(&mut self, ctx: &Context, mut spec: Spec) {
        if self.busy() {
            return;
        }
        let c = self.collection.as_ref();
        if spec.creates() && spec.password.is_none() && c.is_some_and(|c| c.protect) {
            self.ask_password(ctx, &spec.path.clone(), true, false, Action::Start(spec));
            return;
        }
        if !spec.creates() && spec.op != Op::Copies && spec.password.is_none() {
            let open = c.filter(|c| c.archive.as_ref().is_some_and(|a| a.path == spec.path));
            spec.password = open.and_then(|c| c.password.clone());
        }
        let profile = c.map_or("balanced".into(), |c| c.profile.clone());
        let recode = spec.creates() && c.is_some_and(|c| c.recode);
        let files: Vec<_> = match c {
            Some(c) if spec.creates() || spec.op == Op::Copies => {
                c.items.iter().filter_map(|p| p.path.as_ref().map(|d| json!([d, p.name]))).collect()
            }
            _ => vec![],
        };
        if spec.creates() {
            self.prefs.mode = profile.clone();
            self.save_prefs();
        }
        let only: Vec<_> = spec.selected.iter().map(|p| p.id).collect();
        let exists = |p: &Path| p.is_file();
        let request = json!({
            "op": match spec.op {
                Op::Create => "a",
                Op::Batches => "batches",
                Op::Extract => "x",
                Op::Full => "t",
                Op::Quick => "c",
                Op::Gallery => "p",
                Op::Copies => "q95",
            },
            "archive": spec.path,
            "password": spec.password.as_ref().map(|k| k.as_str()),
            "destination": spec.destination,
            "files": files,
            "only": if only.is_empty() { Value::Null } else { json!(only) },
            "profile": profile,
            "q95": recode,
            "batch": if spec.op == Op::Batches { json!(spec.batch) } else { Value::Null },
            "resume": matches!(spec.op, Op::Extract | Op::Copies | Op::Batches),
            "force": spec.op == Op::Create && exists(&spec.path) || spec.op == Op::Gallery && exists(&spec.destination),
            "threads": self.prefs.threads,
            "mini": if self.prefs.preview { 480 } else { 0 },
            "embed": if self.prefs.include_model { json!(true) } else { Value::Null },
            "lang": LANGS[index()].1,
            "label": BATCH_PREFIX.s(),
        });
        let mut job = Job::new(Kind::Work(spec.clone()), spec.title(), PREPARING.s(), spec.op != Op::Gallery);
        (job.recode, job.profile) = (recode, profile);
        self.begin(ctx, job, Some(request));
    }
    pub fn compare_folder(&mut self, ctx: &Context, folder: PathBuf) {
        let Some(c) = self.collection.as_ref().filter(|_| !self.busy()) else { return };
        let Some(a) = &c.archive else { return };
        let r = json!({
            "op": "compare", "archive": a.path, "destination": folder, "threads": self.prefs.threads,
            "password": c.password.as_ref().map(|k| k.as_str()),
        });
        let mut job = Job::new(Kind::Audit(folder), AUDIT_RUN.s(), AUDIT_STEP.s(), true);
        job.photos = c.items.clone();
        self.begin(ctx, job, Some(r));
    }
    pub fn compare(&mut self, ctx: &Context, photo: Arc<Photo>) {
        let Some(path) = photo.path.clone().filter(|_| !self.busy()) else { return };
        // La copia de muestra es la que daría el perfil elegido.
        let profile = self.collection.as_ref().map_or("balanced", |c| c.profile.as_str());
        let r = json!({ "op": "sample", "archive": path, "profile": profile });
        self.begin(ctx, Job::new(Kind::Sample(photo), CMP_TITLE.s(), CMP_STEP.s(), false), Some(r));
    }
    pub fn full_photo(&mut self, ctx: &Context, photo: Arc<Photo>) {
        let Some(c) = self.collection.as_ref().filter(|_| !self.busy()) else { return };
        let Some(a) = &c.archive else { return };
        if photo.size > 192 << 20 {
            self.error(ctx, TOO_BIG.s());
            return;
        }
        let r = json!({
            "op": "photo", "archive": a.path, "only": [photo.id], "threads": self.prefs.threads,
            "password": c.password.as_ref().map(|k| k.as_str()),
        });
        self.begin(ctx, Job::new(Kind::Full(photo), FULL_TITLE.s(), FULL_STEP.s(), true), Some(r));
    }

    // ------------------------------------------------------------ avance y final
    /// Recoge lo que haya llegado sin detener la ventana más de unos milisegundos.
    pub fn poll(&mut self, ctx: &Context) {
        let Some(mut job) = self.job.take() else { return };
        if let Some(rx) = &job.reply {
            match rx.try_recv() {
                Ok(r) => return self.replied(ctx, job, r),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return self.failed(ctx, job, CMP_BAD.s()),
                _ => (),
            }
        }
        let start = Instant::now();
        let mut finished = false;
        while let Some(m) = job.engine.as_ref().and_then(|e| e.rx.try_recv().ok()) {
            match m {
                Msg::Event(e) => {
                    if job.error.is_none() {
                        if let Err(m) = job.event(e) {
                            job.error = Some((String::new(), m));
                            job.engine.iter().for_each(Engine::cancel);
                        }
                    }
                }
                Msg::Error { code, message } => {
                    job.error.get_or_insert((code, message));
                }
                Msg::Finished => {
                    finished = true;
                    break;
                }
            }
            if start.elapsed() > Duration::from_millis(12) {
                ctx.request_repaint();
                break;
            }
        }
        if finished {
            job.engine = None;
            return self.finished(ctx, job);
        }
        let bar = job.bar();
        self.system(|s| s.bar(bar));
        ctx.request_repaint_after(Duration::from_millis(if job.paused { 1000 } else { 250 }));
        self.job = Some(job);
    }
    fn end(&mut self, ctx: &Context) {
        self.system(|s| {
            s.awake(false);
            s.bar(Bar::None);
        });
        self.modal = None;
        self.modal_serial += 1;
        if self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    fn failed(&mut self, ctx: &Context, job: Job, message: &str) {
        self.end(ctx);
        if !job.canceled {
            return self.error(ctx, message);
        }
        self.status = Status::Note(match &job.kind {
            Kind::Work(s) if s.op == Op::Batches => BATCHES_KEPT.into(),
            Kind::Work(_) if job.checking => CREATED_UNCHECKED.into(),
            _ => CANCELED.into(),
        });
    }
    fn finished(&mut self, ctx: &Context, mut job: Job) {
        if job.canceled {
            return self.failed(ctx, job, "");
        }
        if let Some((code, message)) = job.error.take() {
            let retry = code == "password_invalid";
            if retry || code == "password_required" {
                let (path, next) = match &job.kind {
                    Kind::Open { path, .. } => (path.clone(), Action::Open(path.clone(), None)),
                    Kind::Work(s) if matches!(s.op, Op::Quick | Op::Full) => (s.path.clone(), Action::Start(s.clone())),
                    _ => return self.failed(ctx, job, &message),
                };
                self.end(ctx);
                return self.ask_password(ctx, &path, false, retry, next);
            }
            return self.failed(ctx, job, &message);
        }
        match &job.kind {
            Kind::Read { .. } => self.failed(ctx, job, NO_FILES.s()),
            Kind::Open { path, key } => {
                let Some(archive) =
                    job.archive.take().filter(|_| !job.photos.is_empty() && job.photos.len() as u64 == job.count)
                else {
                    return self.failed(ctx, job, BAD_INDEX.s());
                };
                let size = archive.size;
                let mut c = Collection::new(std::mem::take(&mut job.photos), Mode::Read, Some(archive), &self.prefs);
                c.password = key.clone();
                self.end(ctx);
                self.show_collection(ctx, c);
                self.remember(path, size, job.count);
                if let Some(w) = job.warning {
                    self.status = Status::Note(THUMBS_WARNING.f(&[&w]));
                }
            }
            Kind::Work(spec) => {
                let Some(done) = job.done.take() else { return self.failed(ctx, job, ENGINE_NO_RESULT.s()) };
                if spec.op == Op::Create && !job.checking {
                    return self.failed(ctx, job, ENGINE_NO_CHECK.s());
                }
                let spec = spec.clone();
                job.check(false);
                self.end(ctx);
                if spec.op == Op::Create {
                    self.remember(&spec.path, num(&done, "packed"), num(&done, "files"));
                }
                let protected = spec.creates() && self.collection.as_ref().is_some_and(|c| c.protect);
                let n = result(&spec, &done, job.recode, protected, job.clock.elapsed(), job.checks);
                self.status = Status::Note(n.title.clone());
                self.show(ctx, Modal::Notice(n));
            }
            Kind::Audit(folder) => {
                let total = job.photos.len() as u64;
                let same = job.done.as_ref().map(|d| (num(d, "files"), num(d, "identical")));
                if same.is_none_or(|(n, same)| n != total || same + job.notes.len() as u64 != total) {
                    return self.failed(ctx, job, AUDIT_PART.s());
                }
                let done = job.done.take().unwrap_or_default();
                let n = dialogs::audit(
                    folder,
                    total,
                    &job.notes,
                    num(&done, "identical") + num(&done, "dates"),
                    num(&done, "copies"),
                );
                self.end(ctx);
                self.status = Status::Note(if job.notes.is_empty() {
                    AUDIT_STATUS_SAME.into()
                } else {
                    AUDIT_STATUS.f(&[&format::count(job.notes.len() as u64, DIFFERENCES)])
                });
                if let Some(c) = &mut self.collection {
                    c.set_differences(job.notes, false);
                }
                self.show(ctx, Modal::Notice(n));
            }
            Kind::Sample(photo) => {
                let photo = photo.clone();
                if job.buffer.is_empty() {
                    self.end(ctx);
                    let n = Notice::new(CMP_KEEP.s(), CMP_KEEP_TEXT.f(&[photo.file_name()])).button(
                        BACK.s(),
                        Action::Dismiss,
                        true,
                    );
                    return self.show(ctx, Modal::Notice(n));
                }
                job.step = CMP_OPEN.into();
                let copy = job.buffer.clone();
                self.job = Some(job);
                self.background(ctx, move |_| {
                    let path = photo.path.clone().unwrap_or_default();
                    let load = |b: Option<image::RgbImage>| b.map(Picture::new).ok_or(CMP_BAD.s().to_owned());
                    let both = std::thread::scope(|s| {
                        let a = s.spawn(|| load(pixels::full_file(&path)));
                        let b = load(pixels::full(&copy));
                        (a.join().unwrap_or(Err(CMP_BAD.into())), b)
                    });
                    Reply::Pair(match both {
                        (Ok(a), Ok(b)) if a.size() == b.size() => Ok((a, b)),
                        (Ok(_), Ok(_)) => Err(CMP_SIZES.into()),
                        (Err(e), _) | (_, Err(e)) => Err(e),
                    })
                });
            }
            Kind::Full(photo) => {
                if job.done.is_none() || job.buffer.len() as u64 != photo.size {
                    return self.failed(ctx, job, FULL_PART.s());
                }
                job.step = FULL_OPEN.into();
                let data = std::mem::take(&mut job.buffer);
                self.job = Some(job);
                self.background(ctx, move |_| Reply::One(pixels::full(&data).map(Picture::new)));
            }
        }
    }
    fn replied(&mut self, ctx: &Context, job: Job, reply: Reply) {
        if job.canceled {
            return self.failed(ctx, job, "");
        }
        match (reply, &job.kind) {
            (Reply::Found(Err(e)), _) | (Reply::Pair(Err(e)), _) => self.failed(ctx, job, &e),
            (Reply::One(None), _) => self.failed(ctx, job, FULL_BAD.s()),
            (Reply::Found(Ok(f)), Kind::Read { fresh, copies, paths }) => {
                if *fresh {
                    let first = std::path::absolute(&paths[0]).unwrap_or_else(|_| paths[0].clone());
                    let folder = if first.is_dir() { Some(first.as_path()) } else { first.parent() };
                    self.default_name = folder.and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned());
                    let mode = if *copies { Mode::Copies } else { Mode::Create };
                    let c = Collection::new(f.items, mode, None, &self.prefs);
                    self.end(ctx);
                    self.show_collection(ctx, c);
                } else {
                    self.end(ctx);
                    if let Some(c) = &mut self.collection {
                        c.add(f.items);
                    }
                }
                let note = |n: usize, one: Text, many: Text| match n {
                    0 => None,
                    1 => Some(one.into()),
                    n => Some(many.f(&[&format::int(n as u64)])),
                };
                let notes: Vec<String> = [note(f.skipped, SKIPPED_1, SKIPPED_N), note(f.renamed, RENAMED_1, RENAMED_N)]
                    .into_iter()
                    .flatten()
                    .collect();
                if !notes.is_empty() {
                    self.status = Status::Note(notes.join("   ·   "));
                }
            }
            (Reply::Pair(Ok((a, b))), Kind::Sample(photo)) => {
                let m = Modal::Compare(Box::new(dialogs::Compare::new(photo.clone(), job.buffer.len() as u64, a, b)));
                self.end(ctx);
                self.show(ctx, m);
            }
            (Reply::One(Some(p)), Kind::Full(photo)) => {
                let m = Modal::Full(photo.clone(), Box::new(crate::viewer::Canvas::new(Arc::new(p), None)));
                self.end(ctx);
                self.show(ctx, m);
            }
            _ => self.end(ctx),
        }
    }
}

/// El resumen que se enseña al terminar.
fn result(spec: &Spec, done: &Value, recode: bool, protected: bool, total: Duration, checks: Duration) -> Notice {
    let (n, size, packed, changed) =
        (num(done, "files"), num(done, "size"), num(done, "packed"), num(done, "converted"));
    let op = spec.op;
    let target =
        if matches!(op, Op::Create | Op::Batches | Op::Quick | Op::Full) { &spec.path } else { &spec.destination };
    let title = match op {
        Op::Create => R_CREATED,
        Op::Batches => R_BATCHES,
        Op::Extract => R_EXTRACTED,
        Op::Gallery => R_GALLERY,
        Op::Full => R_FULL,
        Op::Quick => R_BLOCKS,
        Op::Copies => R_COPIES,
    };
    let mut b = Notice::new(title.s(), "");
    if protected {
        b = b.line(PROTECTED.s(), Tone(13.0, MINT, true), 0.0);
    }
    if op == Op::Batches {
        let parts = format::count(n.div_ceil(spec.batch.max(1) as u64), BATCHES);
        b = b.line(&format!("{parts}   ·   {}", BLOCKS_CHECKED.s()), Tone(14.0, MINT, false), 4.0);
    }
    let existing = num(done, "existing");
    if existing > 0 {
        let s = NEW_EXISTING.f(&[&format::int(n.saturating_sub(existing)), &format::int(existing)]);
        b = b.line(&s, Tone(13.0, MINT, false), 10.0);
    }
    if matches!(op, Op::Create | Op::Copies | Op::Batches) {
        let (less, gap) = (packed <= size, size.abs_diff(packed));
        let s = if less { LESS } else { MORE }.f(&[&format::ratio(gap, size)]);
        b = b.line(&s, Tone(32.0, if less { MINT } else { ACCENT }, true), 0.0);
        let gap = if less { SAVED } else { EXTRA }.f(&[&format::bytes(gap)]);
        let s = format!("{}  →  {}    ·    {gap}", format::bytes(size), format::bytes(packed));
        b = b.line(&s, Tone(14.0, TEXT, false), 5.0);
        let lossy = recode || op == Op::Copies;
        let mut note: String = match (lossy, changed) {
            (false, _) => NOTE_LOSSLESS.into(),
            (_, 0) => NOTE_NONE.into(),
            (_, 1) => NOTE_ONE.into(),
            (_, k) => NOTE_MANY.f(&[&format::int(k)]),
        };
        if lossy && changed > 0 && changed < n {
            note += NOTE_REST.s();
        }
        b = b.line(&note, Tone(13.0, if lossy && changed > 0 { ACCENT } else { SUB }, false), 12.0);
    }
    if op == Op::Full {
        b = b.line(FULL_OK.s(), Tone(14.0, MINT, false), 0.0);
    }
    if op == Op::Quick {
        b = b.line(BLOCKS_OK.s(), Tone(14.0, MINT, false), 0.0);
    }
    let noun = if op == Op::Gallery { THUMBNAILS } else { FILES };
    let s = format!("{}   ·   {}", format::count(n, noun), IN_TOTAL.f(&[&format::elapsed(total)]));
    b = b.line(&s, Tone(13.0, SUB, false), 11.0);
    if !checks.is_zero() {
        let (x, y) = if op == Op::Create { (T_CREATE, QUICK_CHECK) } else { (T_PREPARE, T_CHECKS) };
        let work = format::elapsed(total.saturating_sub(checks));
        let s = format!("{}  {work}   ·   {}  {}", x.s(), y.s(), format::elapsed(checks));
        b = b.line(&s, Tone(13.0, SUB, false), 3.0);
    }
    b = b.line(&target.display().to_string(), Tone(12.0, SUB, false), 9.0);
    let reveal = if cfg!(windows) {
        REVEAL_WIN
    } else if cfg!(target_os = "macos") {
        REVEAL_MAC
    } else {
        REVEAL_OTHER
    };
    match op {
        Op::Create => b = b.button(OPEN_ARCHIVE.s(), Action::Open(target.clone(), None), true),
        Op::Batches => {
            let first = astra::archive::first_batch(target).unwrap_or_else(|| target.clone());
            b = b.button(OPEN_FIRST.s(), Action::Open(first, None), false);
        }
        Op::Quick => b = b.button(VERIFY_FULL.s(), Action::Run(Spec::new(Op::Full, target.clone())), true),
        _ => (),
    }
    if !matches!(op, Op::Quick | Op::Full) {
        b = b.button(reveal.s(), Action::Reveal(target.clone()), op != Op::Create);
    }
    b.button(DONE.s(), Action::Dismiss, op == Op::Full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reparto_en_lotes() {
        assert_eq!(largest_batch(&[5, 1, 2, 9, 1], 2), 11);
        assert_eq!(largest_batch(&[5, 1, 2], 10), 8);
        assert_eq!(largest_batch(&[], 3), 0);
    }

    #[test]
    fn el_reloj_no_cuenta_la_pausa() {
        let mut c = Clock::default();
        c.run(true);
        std::thread::sleep(Duration::from_millis(15));
        c.run(false);
        let t = c.elapsed();
        std::thread::sleep(Duration::from_millis(15));
        assert_eq!(c.elapsed(), t);
        assert!(t >= Duration::from_millis(15));
    }
}
