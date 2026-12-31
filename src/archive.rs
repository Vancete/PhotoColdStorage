//! Motor fotográfico de PhotoColdStorage.
mod audit;
mod batches;
mod container;
mod pack;
mod paths;
mod protected;
mod restore;
pub use protected::{INVALID as PASSWORD_INVALID, REQUIRED as PASSWORD_REQUIRED};
mod schedule;
use crate::calibration::Adapt;
use crate::fallback;
pub use audit::{compare, Audit, Difference, Status};
pub use batches::{batch_create, first_batch, Batch, BATCH_NAMES};
use container::Blob;
pub use container::{open, open_with_password};
pub use pack::{create, export95, measure};
pub use paths::{inputs, valid_name};
pub use restore::{check, extract, view};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Profile {
    #[default]
    Balanced,
    Dense,
    Rapid,
}

const HUGE: u64 = 192 << 20;
type Geometry = Vec<(usize, usize, usize, usize)>;
use crate::coef::{predict_thumbs, stats, Fingerprint, Link, Plane, ThumbModel, Tune};
use crate::direct::Net8;
use crate::job::{Event, Job, Pulse, CANCELED};
use crate::lang::{self, Text};
use crate::nn::{Net, Tensors};
use crate::simd::{self, Isa};
use crate::stream::{Gauge, Nets, Sink, Source, Stream};
use crate::{jpeg, mini, pcm};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, UNIX_EPOCH};

pub type Res<T> = Result<T, String>;
pub(crate) const TUNE: Tune = Tune { mix: Adapt::Tone, lr: 0.3, lrw: 0.0005, mask: !0, h0: 20.0, hm: 3000.0 };

// ------------------------------------------------------------------ serializacion
#[derive(Default)]
pub struct W(pub Vec<u8>);
impl W {
    pub fn u(&mut self, mut v: u64) {
        while v >= 128 {
            self.0.push(v as u8 | 128);
            v >>= 7;
        }
        self.0.push(v as u8);
    }
}
pub struct R<'a>(pub &'a [u8]);
impl<'a> R<'a> {
    pub fn u(&mut self) -> Res<u64> {
        let mut v = 0u64;
        for s in 0..10 {
            let (&x, r) = self.0.split_first().ok_or("indice truncado")?;
            self.0 = r;
            v |= ((x & 127) as u64) << (7 * s);
            if x < 128 {
                return Ok(v);
            }
        }
        Err("entero invalido".into())
    }
    pub fn n(&mut self) -> Res<usize> {
        Ok(self.u()? as usize)
    }
}

// ------------------------------------------------------------------ modelos
pub struct Model {
    pub nets: Nets,
}

impl Model {
    pub(crate) fn load_for_archive(packed: &[u8]) -> Res<Model> {
        let mut model = Self::load(packed)?;
        if let Nets::Wide(nets) = &mut model.nets {
            for n in nets.iter_mut() {
                n.quantize();
                n.quantize_head(true, true);
            }
        }
        Ok(model)
    }
    pub fn load(packed: &[u8]) -> Res<Model> {
        let t = Tensors::parse(packed).ok_or("modelo corrupto")?;
        let missing = "modelo incompleto";
        // Solo las redes de 8 bits declaran su forma.
        let nets = if t.0.contains_key("y.shape") {
            let n = |which, p: &str| Net8::from_tensors(&t, p, which).ok_or(missing);
            Nets::Narrow(Box::new([n(0, "y.")?, n(1, "cb.")?, n(2, "cr.")?]))
        } else {
            let n = |p: &str| Net::from_tensors(&t, p).ok_or(missing);
            Nets::Wide(Box::new([n("y.")?, n("cb.")?, n("cr.")?]))
        };
        Ok(Model { nets })
    }
}

/// Modelos incluidos en el programa.
pub const BUILTIN: &[(&str, &[u8])] = &[
    ("xtrans422", include_bytes!("../models/xtrans422.pcsm")),
    ("generico", include_bytes!("../models/generico.pcsm")),
    ("astra", include_bytes!("../models/astra.pcsm")),
    ("astra95", include_bytes!("../models/q95.pcsm")),
    ("medium", include_bytes!("../models/medium.pcsm")),
    ("fine", include_bytes!("../models/fine.pcsm")),
    ("fine95", include_bytes!("../models/fine95.pcsm")),
    ("dense", include_bytes!("../models/dense.pcsm")),
    ("dense95", include_bytes!("../models/dense95.pcsm")),
    ("swift", include_bytes!("../models/swift.pcsm")),
    ("swift95", include_bytes!("../models/swift95.pcsm")),
    ("swift5", include_bytes!("../models/swift5.pcsm")),
    ("deep", include_bytes!("../models/deep.pcsm")),
    ("deep5", include_bytes!("../models/deep5.pcsm")),
];

/// Una red incluida en el programa. Se prepara la primera vez que se usa.
struct Network {
    packed: &'static [u8],
    model: std::sync::OnceLock<Model>,
}

impl Network {
    fn new(packed: &'static [u8]) -> Network {
        Network { packed, model: std::sync::OnceLock::new() }
    }
    fn named(name: &str) -> Network {
        Self::new(BUILTIN.iter().find(|m| m.0 == name).expect("modelo desconocido").1)
    }
}

impl std::ops::Deref for Network {
    type Target = Model;
    fn deref(&self) -> &Model {
        self.model.get_or_init(|| Model::load_for_archive(self.packed).expect("modelo incluido"))
    }
}

/// Redes que puede usar un perfil. Las candidatas se separan en originales,
/// copias con la tabla al 95 % y copias con el mismo paso en todas las
/// frecuencias. La primera de cada lista es la de la cámara conocida.
#[derive(Default)]
struct Lineup {
    nets: Vec<Network>,
    rivals: [Vec<usize>; 3],
    /// Desempatar en más zonas de la foto.
    deep: bool,
}

impl Lineup {
    fn new(profile: Profile) -> Lineup {
        let (names, rivals): (&[&str], _) = match profile {
            Profile::Rapid => return Lineup::default(),
            // Otras cámaras pueden ajustarse mejor a la red genérica o a las
            // anteriores. El índice solo referencia las redes utilizadas.
            Profile::Balanced => (
                &["swift", "swift95", "swift5", "generico", "fine", "fine95"],
                [vec![0, 3, 4], vec![1, 3, 5], vec![2, 3, 4, 5]],
            ),
            Profile::Dense => (
                &["deep", "dense95", "deep5", "generico", "dense", "fine", "fine95"],
                [vec![0, 3, 4, 5], vec![1, 3, 6], vec![2, 3, 4, 1, 5, 6]],
            ),
        };
        let nets = names.iter().map(|n| Network::named(n)).collect();
        Lineup { nets, rivals, deep: profile == Profile::Dense }
    }
}

// ------------------------------------------------------------------ JPEG
#[derive(Clone, Serialize, Deserialize)]
pub struct Meta {
    /// cabecera + cola, sin los datos entropicos de las miniaturas
    #[serde(skip)]
    buf: Vec<u8>,
    header_len: usize,
    pad: u8,
    /// (posicion del SOI en `buf`, pad, bytes entropicos quitados) por miniatura
    embeds: Vec<(usize, u8, usize)>,
}

struct Prepared {
    meta: Meta,
    geo: Vec<(usize, usize, usize, usize)>,
}

/// Comprueba que un JPEG se regenera exactamente y separa sus metadatos.
fn prepare(b: &[u8], verify: bool) -> Option<(Prepared, jpeg::Jpeg, Vec<jpeg::Jpeg>)> {
    let j = jpeg::parse(b)?;
    if verify && jpeg::write_scan(&j.frame, j.pad)? != b[j.header_len..j.scan_end] {
        return None;
    }
    if j.header_len + b.len() - j.scan_end > 8 << 20 {
        return None;
    }
    let mut full = b[..j.header_len].to_vec();
    full.extend(&b[j.scan_end..]);
    let mut buf = vec![];
    let (mut embeds, mut thumbs) = (vec![], vec![]);
    let (mut i, mut from) = (2, 0);
    while i + 4 < full.len() && embeds.len() < 8 {
        if full[i..i + 3] == [0xff, 0xd8, 0xff] {
            if let Some(t) = jpeg::parse(&full[i..]) {
                let (a, e) = (i + t.header_len, i + t.scan_end);
                // la cabecera de la miniatura no puede cruzar el limite cabecera/cola
                if t.frame.comps.len() <= 3
                    && (e <= j.header_len || i >= j.header_len)
                    && jpeg::write_scan(&t.frame, t.pad).as_deref() == Some(&full[a..e])
                {
                    embeds.push((buf.len() + i - from, t.pad, e - a));
                    buf.extend(&full[from..a]);
                    thumbs.push(t);
                    from = e;
                    i = e;
                    continue;
                }
            }
        }
        i += 1;
    }
    buf.extend(&full[from..]);
    let geo = j.frame.comps.iter().map(|c| (c.bw, c.bh, c.h, c.v)).collect();
    Some((Prepared { meta: Meta { buf, header_len: j.header_len, pad: j.pad, embeds }, geo }, j, thumbs))
}

pub fn planes(j: &mut jpeg::Frame, data: bool) -> Vec<Plane> {
    let qt = j.qt;
    let r = |f: fn(&jpeg::Component) -> usize| {
        (j.comps.iter().map(f).max().unwrap_or(1) / j.comps.iter().map(f).min().unwrap_or(1)).clamp(1, 3) - 1
    };
    let samp = r(|c| c.h) * 3 + r(|c| c.v);
    j.comps
        .iter_mut()
        .map(|c| {
            let mut p = Plane::take_component(c, &qt[c.tq], data);
            p.samp = samp;
            p
        })
        .collect()
}

pub fn unplanes(f: &mut jpeg::Frame, pl: Vec<Plane>) {
    for (c, p) in f.comps.iter_mut().zip(pl) {
        c.coefs = p.c;
        jpeg::reorder(&mut c.coefs, true);
    }
}

/// Que red y que planos previos usa cada componente.
fn net_of(ci: usize, n: usize) -> usize {
    if n == 3 {
        ci
    } else {
        0
    }
}

/// Fotos de igual geometria: comparten huella del sensor y modelo de miniaturas.
struct Chain {
    geo: Vec<(usize, usize, usize, usize)>,
    model: usize,
    n: usize,
    fp: Mutex<Option<Arc<Vec<Fingerprint>>>>,
    prog: Vec<[AtomicUsize; 4]>,
    done: AtomicUsize,
    thumbs: (Mutex<(usize, Option<ThumbModel>)>, Condvar),
    /// una foto ha fallado a medias y las siguientes, que dependen de ella, no tienen arreglo
    broken: AtomicBool,
}

impl Chain {
    fn new(geo: Vec<(usize, usize, usize, usize)>, model: usize, n: usize) -> Chain {
        Chain {
            geo,
            model,
            n,
            fp: Mutex::new(None),
            prog: (0..n).map(|_| Default::default()).collect(),
            done: AtomicUsize::new(0),
            thumbs: (Mutex::new((0, None)), Condvar::new()),
            broken: AtomicBool::new(false),
        }
    }
    fn fingerprints(&self, m: &Model) -> Option<Arc<Vec<Fingerprint>>> {
        let mut slot = self.fp.lock().unwrap();
        if self.broken.load(Ordering::Acquire) {
            return None;
        }
        Some(
            slot.get_or_insert_with(|| {
                Arc::new(
                    self.geo
                        .iter()
                        .enumerate()
                        .map(|(i, g)| {
                            Fingerprint::new(
                                if self.n == 1 { 0 } else { g.0 * g.1 },
                                m.nets.prints(net_of(i, self.geo.len())),
                            )
                        })
                        .collect(),
                )
            })
            .clone(),
        )
    }
    /// Codifica o decodifica la foto `i` de la cadena. Devuelve false si se ha abandonado a medias.
    #[allow(clippy::too_many_arguments)]
    fn photo<C: Stream>(
        &self,
        isa: Isa,
        m: &Model,
        i: usize,
        pl: &mut [Plane],
        st: &[[i8; 64]],
        size: (usize, usize),
        th: &mut [Vec<Plane>],
        ths: &[(usize, usize)],
        co: &mut C,
        pulse: Pulse,
    ) -> bool {
        let Some(fp) = self.fingerprints(m) else { return false };
        let pulse = Pulse { broken: Some(&self.broken), ..pulse };
        for ci in 0..pl.len() {
            let (a, b) = pl.split_at_mut(ci);
            let prev: Vec<&Plane> = if net_of(ci, self.geo.len()) == 0 { vec![] } else { a.iter().collect() };
            let link = Link {
                fp: &fp[ci],
                prev: if i > 0 { Some(&self.prog[i - 1][ci]) } else { None },
                me: &self.prog[i][ci],
                pulse,
            };
            if !co.plane(isa, &m.nets, net_of(ci, self.geo.len()), &st[ci], &mut b[0], &prev, &link, &TUNE) {
                if co.full() && !pulse.halted() {
                    break;
                }
                return false;
            }
            self.prog[i][ci].store(usize::MAX, Ordering::Release);
        }
        let pred: Vec<_> = if co.full() { vec![] } else { predict_thumbs(isa, pl, size.0, size.1, th, ths) };
        let mut g = self.thumbs.0.lock().unwrap();
        while g.0 != i {
            if pulse.halted() {
                return false;
            }
            g = self.thumbs.1.wait_timeout(g, Duration::from_millis(50)).unwrap().0;
        }
        for (k, (t, p)) in th.iter_mut().zip(&pred).enumerate() {
            g.1.get_or_insert_with(ThumbModel::new).code(co, k, t, p);
        }
        // El turno de miniaturas también ordena la decisión final de coste.
        // Si esta foto no ahorra espacio, el prefijo ya terminado sigue siendo
        // una cadena válida. No se puede publicar una foto posterior que se
        // predijo con la huella de esta. Todas ellas pasan al método independiente.
        if co.full() {
            self.broken.store(true, Ordering::Release);
            g.1 = None;
            self.thumbs.1.notify_all();
            drop(g);
            *self.fp.lock().unwrap() = None;
            return false;
        }
        g.0 += 1;
        if g.0 == self.n {
            g.1 = None;
        }
        self.thumbs.1.notify_all();
        drop(g);
        drop(fp);
        if self.done.fetch_add(1, Ordering::AcqRel) + 1 == self.n {
            *self.fp.lock().unwrap() = None;
        }
        true
    }
    /// Bloques de una foto: su parte del trabajo.
    fn blocks(&self) -> u64 {
        self.geo.iter().map(|g| (g.0 * g.1) as u64).sum()
    }
}

// ------------------------------------------------------------------ indice
#[derive(Clone, Serialize, Deserialize)]
pub enum Kind {
    Stored,
    Zstd,
    Lepton,
    Dct,
    /// Foto independiente con la red ligera.
    Light,
    Duplicate(usize),
    Pcm,
    Jpeg {
        chain: usize,
        meta: Meta,
    },
}

#[derive(Serialize, Deserialize)]
pub struct Entry {
    pub digest: Option<[u8; 32]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<(u64, [u8; 32])>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exif: Option<crate::exif::Exif>,
    /// ruta dentro del archivo, con `/`
    pub path: String,
    pub size: u64,
    /// fecha de modificacion, en ns desde 1970
    pub mtime: i64,
    pub hash: [u8; 32],
    pub kind: Kind,
    off: u64,
    /// bytes que ocupa comprimido
    pub len: u64,
}

impl Entry {
    /// Cabecera del JPEG original, con EXIF; solo si el archivo se ha abierto con sus metadatos.
    pub fn header(&self) -> Option<Vec<u8>> {
        let Kind::Jpeg { meta, .. } = &self.kind else { return None };
        let mut h = expand(meta, None)?;
        h.truncate(meta.header_len);
        Some(h)
    }
    /// Ruta elegida en la compresión.
    pub fn codec(&self) -> &'static str {
        match self.kind {
            Kind::Jpeg { .. } | Kind::Light => "Neuronal",
            Kind::Pcm => "Audio PCM",
            Kind::Lepton => "Lepton",
            Kind::Dct => "DCT · rANS",
            Kind::Zstd => "Zstandard",
            Kind::Stored => "Original",
            Kind::Duplicate(_) => "Duplicado",
        }
    }
    fn other_work(&self) -> u64 {
        other_work(
            matches!(self.kind, Kind::Pcm),
            self.size,
            if self.len < self.size / 200 * 199 { self.size } else { 0 },
        )
    }
}

fn hash(b: &[u8]) -> [u8; 32] {
    *blake3::hash(b).as_bytes()
}

pub struct Opts {
    pub threads: usize,
    pub force: bool,
    /// Conservar destinos existentes sólo tras comprobar todos sus bytes.
    pub resume: bool,
    /// Guardar también las redes en el archivo. Por defecto basta su huella.
    pub embed: Option<bool>,
    pub profile: Profile,
    pub q95: bool,
    /// lado mayor de las miniaturas de previsualizacion; 0 = no incluirlas
    pub mini: usize,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts {
            threads: std::thread::available_parallelism().map_or(8, |n| n.get().min(16)),
            force: false,
            resume: false,
            embed: None,
            profile: Profile::Balanced,
            q95: false,
            mini: mini::SIDE,
        }
    }
}

/// Balance de una operacion terminada.
#[derive(Default, Clone, Debug)]
pub struct Summary {
    pub files: usize,
    pub converted: usize,
    /// Archivos de destino que ya coincidían. Se incluyen en files.
    pub existing: usize,
    /// Tamaño de los archivos que se recuperarán tras crear el contenedor.
    pub restored: Option<u64>,
    pub size: u64,
    pub packed: u64,
    /// ficheros que no se han podido recuperar y por que
    pub errors: Vec<(String, String)>,
    /// bytes de metadatos, miniaturas, redes e indice (solo al crear)
    pub parts: [u64; 4],
}

/// Trabajo de un fichero que no es una foto, en bloques de JPEG equivalentes (medido). `slow` = bytes que
/// pasan por el modelo generico.
fn other_work(pcm: bool, size: u64, slow: u64) -> u64 {
    1 + if pcm { size / 700 } else { size / 40_000 + slow / 40 }
}

/// Ejecuta `f` para cada elemento de `order`, repartido entre `n` hilos.
fn parallel<T: Sync>(n: usize, job: &Job, order: &[T], f: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..n.clamp(1, order.len().max(1)) {
            s.spawn(|| {
                job.thread();
                while let (false, Some(x)) = (job.checkpoint(), order.get(next.fetch_add(1, Ordering::Relaxed))) {
                    f(x);
                }
            });
        }
    });
}

/// Un fallo inesperado en un fichero no debe tumbar el programa ni dejar esperando a los demas hilos.
fn guard<T>(f: impl FnOnce() -> Res<T>) -> Res<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| Err("datos corruptos".into()))
}

/// Estima la longitud codificada en una franja. Si las dos mejores
/// alternativas neuronales de Máxima son cercanas, prueba dos zonas más.
fn choose(isa: Isa, lineup: &Lineup, class: usize, j: &mut jpeg::Jpeg) -> Option<usize> {
    let mcus = j.frame.mcuy;
    let rows = (60_000 / (j.frame.comps[0].bw * 8)).clamp(4, 64).min(mcus);
    let center = (mcus - rows) / 2;
    let scan = jpeg::write_rows(&j.frame, j.pad, center..center + rows)?.len() as f64 * 8.0;
    let pl = planes(&mut j.frame, true);
    let st: Vec<_> = pl.iter().map(stats).collect();
    let cost = |mi: usize, r0: usize| {
        let m: &Model = &lineup.nets[mi];
        let mut c = Gauge::new(&m.nets);
        let mut cr: Vec<Plane> = pl.iter().map(|p| crate::bench::crop(p, r0 * p.vs, rows * p.vs)).collect();
        let geo = cr.iter().map(|p| (p.bw, p.bh, p.hs, p.vs)).collect();
        Chain::new(geo, mi, 1).photo(isa, m, 0, &mut cr, &st, (8, 8), &mut [], &[], &mut c, Pulse::NONE);
        c.bits()
    };

    let threshold = scan * 0.785 - 512.0 * pl.len() as f64 * rows as f64 / mcus as f64;
    let mut best = (threshold, None);
    let mut runner = best;
    for &mi in &lineup.rivals[class] {
        let bits = cost(mi, center);
        if bits < best.0 {
            runner = best;
            best = (bits, Some(mi));
        } else if bits < runner.0 {
            runner = (bits, Some(mi));
        }
    }
    let winner = best.1?;
    if lineup.deep && mcus >= 4 * rows && runner.0 - best.0 < scan * 0.015 {
        if let Some(other) = runner.1 {
            let outer = |mi| cost(mi, center / 2) + cost(mi, (3 * center) / 2);
            if runner.0 + outer(other) < best.0 + outer(winner) {
                return Some(other);
            }
        }
    }
    Some(winner)
}

/// Un archivo abierto.
pub struct Opened {
    pub batch: Option<Batch>,
    parts: [u64; 4],
    source: protected::Source,
    pub ent: Vec<Entry>,
    pub profile: Profile,
    blocks: Vec<Blob>,
    chains: Vec<Chain>,
    models: Vec<([u8; 32], u64, u64)>,
    /// posicion, longitud y huella del bloque de miniaturas
    minis: Option<Blob>,
    /// bytes del archivo entero
    pub total: u64,
}

fn read_at(f: &mut protected::Reader<'_>, off: u64, len: u64) -> Res<Vec<u8>> {
    let end = f.len();
    if len > (1 << 30) || off.checked_add(len).is_none_or(|e| e > end) {
        return Err("archivo truncado o corrupto".into());
    }
    f.at(off)?;
    let mut v = vec![0; len as usize];
    f.read_exact(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Lee el indice. Los metadatos de las fotos, mucho mas lentos, solo si se van a reconstruir (`metas`).
impl Opened {
    pub fn has_minis(&self) -> bool {
        self.minis.is_some()
    }
    /// La red necesaria viaja dentro del archivo (si no, es una de las del programa).
    pub fn self_contained(&self) -> bool {
        self.models.iter().all(|m| m.2 > 0)
    }
    /// Miniatura WebP de cada entrada, si la tiene.
    pub fn minis(&self) -> Res<Vec<Option<Arc<[u8]>>>> {
        let block = self.minis.ok_or("Este archivo no lleva miniaturas")?;
        let b = block.read(&mut self.source.reader()?)?;
        let mut images = mini::unpack(&b, self.ent.len()).ok_or("Miniaturas dañadas")?;
        for (i, e) in self.ent.iter().enumerate() {
            if let Kind::Duplicate(j) = e.kind {
                images[i] = images[j].clone();
            }
        }
        Ok(images)
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const GALLERY: [Text; 11] = [
    Text(["{0} files · {1} originally · {2} on disk", "{0} Dateien · {1} ursprünglich · {2} auf dem Datenträger", "{0} fichiers · {1} à l’origine · {2} sur le disque", "{0} file · {1} in origine · {2} su disco", "{0} archivos · {1} de origen · {2} en disco"]),
    Text(["Local gallery", "Lokale Galerie", "Galerie locale", "Galleria locale", "Galería local"]),
    Text(["Search by name or folder", "Nach Name oder Ordner suchen", "Rechercher par nom ou dossier", "Cerca per nome o cartella", "Buscar por nombre o carpeta"]),
    Text(["No results for this search.", "Keine Treffer für diese Suche.", "Aucun résultat pour cette recherche.", "Nessun risultato per questa ricerca.", "No hay resultados para esta búsqueda."]),
    Text(["This gallery contains thumbnails. To recover the photos, open the archive in Photo Cold Storage.", "Diese Galerie enthält Miniaturbilder. Um die Fotos wiederherzustellen, öffne das Archiv in Photo Cold Storage.", "Cette galerie contient des miniatures. Pour récupérer les photos, ouvrez l’archive dans Photo Cold Storage.", "Questa galleria contiene miniature. Per recuperare le foto, apri l’archivio in Photo Cold Storage.", "Esta galería contiene miniaturas. Para recuperar las fotos, abre el archivo en Photo Cold Storage."]),
    Text(["Close", "Schließen", "Fermer", "Chiudi", "Cerrar"]),
    Text(["Previous", "Zurück", "Précédente", "Precedente", "Anterior"]),
    Text(["Next", "Weiter", "Suivante", "Successiva", "Siguiente"]),
    Text(["of", "von", "sur", "di", "de"]),
    Text(["View thumbnail of", "Miniaturbild ansehen:", "Voir la miniature de", "Mostra la miniatura di", "Ver miniatura de"]),
    Text(["Thumbnail", "Miniaturbild", "Miniature", "Miniatura", "Miniatura"]),
];

/// Escribe una pagina HTML autonoma con las miniaturas, sin descomprimir ninguna foto. Devuelve cuantas hay.
pub fn preview(arc: &Path, dest: &Path, o: &Opts) -> Res<usize> {
    preview_with_password(arc, dest, o, None)
}
pub fn preview_with_password(arc: &Path, dest: &Path, o: &Opts, password: Option<&str>) -> Res<usize> {
    if dest.exists() && dest.canonicalize().ok() == arc.canonicalize().ok() {
        return Err("Elige otro destino para la galería".into());
    }
    let a = open_with_password(arc, false, password)?;
    let v = a.minis()?;
    if dest.exists() && !o.force {
        return Err(format!("{} ya existe", dest.display()));
    }
    let mut order: Vec<usize> = (0..a.ent.len()).collect();
    let folder = |i: usize| a.ent[i].path.rsplit_once('/').map_or("", |p| p.0);
    order.sort_by(|&x, &y| folder(x).cmp(folder(y)).then_with(|| a.ent[x].path.cmp(&a.ent[y].path)));
    let (mut body, mut dir) = (String::new(), None);
    for i in order {
        let e = &a.ent[i];
        let (d, n) = e.path.rsplit_once('/').unwrap_or(("", &e.path));
        if dir != Some(d) {
            body += &format!("{}<h2>{}</h2><section>", if dir.is_some() { "</section>" } else { "" }, esc(d));
            dir = Some(d);
        }
        let pic = match &v[i] {
            Some(j) => format!(
                "<img alt=\"\" loading=\"lazy\" decoding=\"async\" src=\"data:image/webp;base64,{}\">",
                mini::base64(j)
            ),
            None => format!("<i>{}</i>", esc(n.rsplit_once('.').map_or("?", |x| x.1))),
        };
        body += &format!(
            "<figure>{pic}<figcaption><b>{}</b><span data-t=\"{}\">{:.1} MB</span></figcaption></figure>\n",
            esc(n),
            e.mtime / 1_000_000,
            e.size as f64 / 1e6
        );
    }
    let name = arc.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
    let orig: u64 = a.ent.iter().map(|e| e.source.map_or(e.size, |s| s.0)).sum();
    let mega = |b: u64| lang::decimal(format!("{:.1} MB", b as f64 / 1e6));
    let summary = GALLERY[0].f(&[&a.ent.len().to_string(), &mega(orig), &mega(a.total)]);
    let mut html = include_str!("galeria.html")
        .replace("{{icono}}", &mini::base64(include_bytes!("../app/assets/images/app.png")))
        .replace("{{idioma}}", lang::code())
        // En una cadena de JavaScript: sin comillas ni etiquetas que la cierren.
        .replace(
            "{{textos}}",
            &serde_json::json!({ "of": GALLERY[8].s(), "view": GALLERY[9].s(), "thumb": GALLERY[10].s() }).to_string(),
        );
    for (i, t) in GALLERY.iter().enumerate() {
        html = html.replace(&format!("{{{{t{i}}}}}"), t.s());
    }
    let html = html
        .replace("{{nombre}}", &esc(&name))
        .replace("{{resumen}}", &summary)
        .replace("{{fotos}}", &(body + "</section>"));
    paths::save(dest, html.as_bytes(), None, o.force)?;
    Ok(v.iter().flatten().count())
}

/// Metadatos completos con las miniaturas dadas (o con ceros en su lugar si `scans` es None).
fn expand(meta: &Meta, scans: Option<&[Vec<u8>]>) -> Option<Vec<u8>> {
    let mut full: Vec<u8> = vec![];
    let mut at = 0;
    for (i, &(p, _, l)) in meta.embeds.iter().enumerate() {
        let hl = jpeg::parse_header(meta.buf.get(p..)?)?.1;
        full.extend(meta.buf.get(at..p + hl)?);
        at = p + hl;
        match scans {
            Some(s) => full.extend(&s[i]),
            None if l < 1 << 28 => full.resize(full.len() + l, 0),
            None => return None,
        }
    }
    full.extend(meta.buf.get(at..)?);
    Some(full)
}

/// Reconstruye el JPEG completo a partir de sus partes.
fn rebuild(meta: &Meta, f: &jpeg::Frame, scans: &[Vec<u8>]) -> Res<Vec<u8>> {
    let full = expand(meta, Some(scans)).ok_or("metadatos corruptos")?;
    let scan = jpeg::write_scan(f, meta.pad).ok_or("coeficientes no codificables")?;
    if meta.header_len > full.len() {
        return Err("metadatos corruptos".into());
    }
    let mut o = Vec::with_capacity(full.len() + scan.len());
    o.extend(&full[..meta.header_len]);
    o.extend(scan);
    o.extend(&full[meta.header_len..]);
    Ok(o)
}

/// Un fichero de destino ya existe.
pub fn conflict(e: &str) -> bool {
    e.ends_with(" ya existe")
}

/// Copia un intervalo con memoria constante. Tanto el análisis de vídeo grande
/// como el chequeo físico y la extracción usan la misma ruta cancelable.
fn pipe(mut reader: impl Read, mut writer: impl Write, size: u64, job: &Job, count: bool) -> Res<[u8; 32]> {
    let mut left = size;
    let mut buf = vec![0; size.min(2 << 20) as usize];
    let mut h = blake3::Hasher::new();
    while left > 0 {
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        let n = left.min(buf.len() as u64) as usize;
        reader.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        writer.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        h.update(&buf[..n]);
        left -= n as u64;
        if count {
            job.add(n as u64)
        }
    }
    Ok(*h.finalize().as_bytes())
}
