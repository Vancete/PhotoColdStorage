//! Creación en dos fases. El primer pase identifica cada fichero. El segundo
//! procesa sólo contenido único y escribe cada bloque en cuanto está listo.
use super::*;
use crate::requant::convert_thrifty;
use container::{Index, Output};

struct Scan {
    size: u64,
    mtime: i64,
    hash: [u8; 32],
    source: Option<(u64, [u8; 32])>,
}

#[derive(Default)]
struct Analysis {
    pcm: bool,
    exif: Option<crate::exif::Exif>,
}

type Key = (u64, [u8; 32]);
#[derive(Default)]
struct Analyses {
    photos: Mutex<HashMap<Key, Option<Analysis>>>,
    copies: Mutex<HashMap<Key, Box<[u8]>>>,
    space: AtomicUsize,
    reduced: Mutex<HashMap<Key, Arc<std::sync::OnceLock<Option<Key>>>>>,
}

fn inspect(p: &Path, job: &Job, q95: bool, analyses: &Analyses) -> Res<Scan> {
    let f = File::open(p).map_err(|e| format!("{} · {e}", p.display()))?;
    let md = f.metadata().map_err(|e| e.to_string())?;
    let size = md.len();
    let mtime = paths::modified(&md)?;
    if size > HUGE {
        let hash = super::pipe(f, std::io::sink(), size, job, true)?;
        return Ok(Scan { size, mtime, hash, source: None });
    }
    let mut b = bounded_read(f, size)?;
    let original = (size, hash(&b));
    let mut reduced = None;
    if q95 && is_jpg(p) {
        // Compartir el resultado entre todos los ficheros originales idénticos.
        // Las copias en memoria se limitan a un presupuesto fijo de este trabajo.
        let cell = analyses.reduced.lock().unwrap().entry(original).or_default().clone();
        let mut fresh = false;
        reduced = *cell.get_or_init(|| {
            fresh = true;
            let new = convert_thrifty(&b).filter(|x| x.len() < b.len())?;
            b = new;
            Some((b.len() as u64, hash(&b)))
        });
        if !fresh {
            job.add(size);
            let (size, hash) = reduced.unwrap_or(original);
            return Ok(Scan { size, mtime, hash, source: reduced.map(|_| original) });
        }
    }
    let source = reduced.map(|_| original);
    let (new_size, digest) = reduced.unwrap_or(original);
    let scan = Scan { size: new_size, hash: digest, mtime, source };
    job.add(size);
    // Reservar el análisis antes de descodificar. Otras copias siguen su
    // camino sin esperar. La primera ruta de la lista será la referencia
    // canónica, incluso si otro hilo terminó de leer su copia antes.
    let key = (scan.size, scan.hash);
    match analyses.photos.lock().unwrap().entry(key) {
        std::collections::hash_map::Entry::Occupied(_) => return Ok(scan),
        std::collections::hash_map::Entry::Vacant(slot) => {
            slot.insert(None);
        }
    }
    let exif = b.starts_with(&[255, 216, 255]).then(|| crate::exif::read(&b[..b.len().min(1024 * 1024)]));
    let pcm = pcm::tracks(&b).is_some();
    if source.is_some()
        && analyses.space.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(b.len())).is_ok()
    {
        let copy = b.into_boxed_slice();
        analyses.copies.lock().unwrap().insert(key, copy);
    }
    analyses.photos.lock().unwrap().insert(key, Some(Analysis { pcm, exif }));
    Ok(scan)
}

fn bounded_read(f: File, size: u64) -> Res<Vec<u8>> {
    let mut b = Vec::with_capacity(size as usize);
    f.take(size + 1).read_to_end(&mut b).map_err(|e| e.to_string())?;
    if b.len() as u64 != size {
        return Err("El tamaño del original ha cambiado".into());
    }
    Ok(b)
}

struct Written {
    block: Blob,
    kind: Option<Kind>,
    thumb: Option<Vec<u8>>,
}

type Encoded = (Vec<u8>, Option<Vec<u8>>, Kind);

fn independent_block(b: Vec<u8>, mini: usize, pcm: bool) -> Encoded {
    let light = if pcm { None } else { crate::rapid::compress(&b, mini) };
    // Lo normal es quedarse muy por debajo. Si no, puede ganar alguno de los métodos sin red, como en las
    // capturas de pantalla. El primero apenas tarda y se prueba antes.
    let below = |n: usize, d: usize| light.as_ref().is_some_and(|l| l.0.len() < b.len() / d * n);
    let dct = if below(7, 9) { None } else { crate::fast::candidate(&b, mini) };
    match (dct, light) {
        (None, Some((d, thumb))) if d.len() < b.len() / 5 * 4 => (d, thumb, Kind::Light),
        (Some((d, _)), Some((l, thumb))) if l.len() < d.len() => (l, thumb, Kind::Light),
        (Some((d, thumb)), _) => (d, thumb, Kind::Dct),
        (None, light) => {
            let thumb = if mini > 0 { mini::from_bytes(&b, mini) } else { None };
            let (kind, d) = fallback::encode(b, pcm);
            match light.filter(|l| l.0.len() < d.len()) {
                Some((d, thumb)) => (d, thumb, Kind::Light),
                None => (d, thumb, kind),
            }
        }
    }
}

pub fn create(arc: &Path, files: Vec<(PathBuf, String)>, o: &Opts, job: &Job) -> Res<Summary> {
    if !arc.extension().is_some_and(|s| s.eq_ignore_ascii_case("pcs")) {
        return Err("Usa la extensión .pcs para el archivo de Photo Cold Storage".into());
    }
    pack(Some(arc), files, o, job, None)
}

/// Mide el tamaño de un archivo sin crearlo, incluida la galería.
pub fn measure(files: Vec<(PathBuf, String)>, o: &Opts, job: &Job) -> Res<Summary> {
    pack(None, files, o, job, None)
}

pub(super) fn pack(
    arc: Option<&Path>,
    files: Vec<(PathBuf, String)>,
    o: &Opts,
    job: &Job,
    batch: Option<Batch>,
) -> Res<Summary> {
    if o.mini > 4096 {
        return Err("Opciones no válidas".into());
    }
    if let Some(arc) = arc.filter(|p| p.exists() && !o.force) {
        return Err(format!("{} ya existe", arc.display()));
    }
    if files.is_empty() {
        return Err("Faltan archivos de origen".into());
    }
    let mut names = HashSet::new();
    let mut total = 0u64;
    let canon = arc.and_then(|p| p.canonicalize().ok());
    for (p, name) in &files {
        if !valid_name(name) || !names.insert(name.to_lowercase()) {
            return Err(format!("Nombre no válido o repetido · {name}"));
        }
        if canon.is_some() && p.canonicalize().ok() == canon {
            return Err("El destino forma parte de los originales".into());
        }
        let size = p.metadata().map_err(|e| format!("{} · {e}", p.display()))?.len();
        total = total.checked_add(size).ok_or("Conjunto demasiado grande")?;
    }
    paths::tree(&names)?;
    job.begin(total, Event::Scan { files: files.len() });
    let info: Vec<_> = files.iter().map(|_| Mutex::new(None)).collect();
    let analyses = Analyses {
        space: AtomicUsize::new(if o.q95 { schedule::copy_cache(o.threads) } else { 0 }),
        ..Analyses::default()
    };
    let all: Vec<_> = (0..files.len()).collect();
    parallel(schedule::initial(o.threads), job, &all, |&i| {
        let v = guard(|| inspect(&files[i].0, job, o.q95, &analyses));
        *info[i].lock().unwrap() = Some(v);
    });
    let scans = info.into_iter().map(|s| s.into_inner().unwrap().ok_or(CANCELED)?).collect::<Res<Vec<_>>>()?;
    drop(analyses.reduced);
    let copies = analyses.copies;
    let mut analyses = analyses.photos.into_inner().unwrap();
    let mut unique = HashMap::<Key, usize>::new();
    let mut entries: Vec<Entry> = Vec::with_capacity(scans.len());
    let mut order = vec![];
    for (i, Scan { size, mtime, hash, source }) in scans.into_iter().enumerate() {
        let exif;
        let kind = if let Some(&j) = unique.get(&(size, hash)) {
            exif = entries[j].exif.clone();
            Kind::Duplicate(j)
        } else {
            unique.insert((size, hash), i);
            let a = if size > HUGE {
                Analysis::default()
            } else {
                analyses.remove(&(size, hash)).flatten().ok_or("Análisis incompleto")?
            };
            exif = a.exif;
            order.push((i, 0));
            if a.pcm {
                Kind::Pcm
            } else {
                Kind::Stored
            }
        };
        entries.push(Entry {
            path: files[i].1.clone(),
            size,
            mtime,
            hash,
            kind,
            off: 0,
            len: 0,
            digest: None,
            source,
            exif,
        });
    }
    drop(analyses);
    drop(unique);
    if job.canceled() {
        return Err(CANCELED.into());
    }
    let effort = order.iter().map(|&(i, _)| entries[i].other_work()).sum();
    job.begin(effort, Event::Work { jpeg: 0, groups: 0, other: entries.len() });
    let out = Mutex::new(Output::new(arc, job.password())?);
    let places: Vec<_> = entries.iter().map(|_| Mutex::new(None)).collect();
    let failure = Mutex::new(None);
    schedule::photos(o.threads, job, &order, &entries, &[], &[], |&(i, _)| {
        let e = &entries[i];
        let r = guard(|| {
            let f = File::open(&files[i].0).map_err(|x| x.to_string())?;
            let changed = || format!("Se modificó el archivo durante la lectura · {}", e.path);
            let written = if e.size > HUGE {
                let mut sink = out.lock().unwrap();
                let off = sink.pos;
                if f.metadata().map_err(|e| e.to_string())?.len() != e.size
                    || pipe(f, &mut *sink, e.size, job, false)? != e.hash
                {
                    return Err(changed());
                }
                Written { block: Blob { off, len: e.size, digest: e.hash }, kind: None, thumb: None }
            } else {
                let b = if let Some((size, h)) = e.source {
                    let source = bounded_read(f, size)?;
                    if hash(&source) != h {
                        return Err(changed());
                    }
                    // Siempre se verifica también el original, incluso cuando
                    // se reutiliza el JPEG recuantizado en el primer pase.
                    let cached = copies.lock().unwrap().remove(&(e.size, e.hash));
                    match cached {
                        Some(c) => c.into_vec(),
                        None => convert_thrifty(&source).ok_or_else(changed)?,
                    }
                } else {
                    bounded_read(f, e.size)?
                };
                if hash(&b) != e.hash {
                    return Err(changed());
                }
                let (d, thumb, kind) = independent_block(b, o.mini, matches!(e.kind, Kind::Pcm));
                if d.len() as u64 > e.size {
                    return Err("El bloque comprimido supera el tamaño de su original".into());
                }
                Written { block: out.lock().unwrap().put(&d)?, kind: Some(kind), thumb }
            };
            let packed = written.block.len;
            *places[i].lock().unwrap() = Some(written);
            job.add(e.other_work());
            job.emit(Event::File { name: &e.path, size: e.size, packed, error: None });
            Ok(())
        });
        if let Err(x) = r {
            failure.lock().unwrap().get_or_insert(x);
            job.cancel();
        }
    });
    if job.canceled() {
        return Err(failure.into_inner().unwrap().unwrap_or(CANCELED.into()));
    }
    let mut previews = vec![];
    for (e, p) in entries.iter_mut().zip(places) {
        if let Kind::Duplicate(_) = e.kind {
            previews.push(None);
            job.emit(Event::File { name: &e.path, size: e.size, packed: 0, error: None });
            continue;
        }
        let w = p.into_inner().unwrap().ok_or("Falta un bloque")?;
        e.off = w.block.off;
        e.len = w.block.len;
        e.digest = Some(w.block.digest);
        if let Some(kind) = w.kind {
            e.kind = kind
        }
        previews.push(w.thumb);
    }
    job.emit(Event::Closing);
    let mut out = out.into_inner().unwrap();
    let meta = out.put(&zstd::bulk::compress(&[], 15).map_err(|e| e.to_string())?)?;
    let thumbs = if previews.iter().any(|v| v.is_some()) {
        let data = mini::pack(&previews);
        if data.len() > 1 << 30 {
            return Err("Las miniaturas superan 1 GiB. Desactívalas o divide la colección.".into());
        }
        Some(out.put(&data)?)
    } else {
        None
    };
    let converted = entries.iter().filter(|e| e.source.is_some()).count();
    let restored = Some(entries.iter().map(|e| e.size).sum());
    let ix = Index {
        batch,
        profile: Profile::Rapid,
        files: entries,
        groups: vec![],
        models: vec![],
        metadata: meta,
        lengths: vec![],
        previews: thumbs,
    };
    let (packed, index) = out.finish(arc, ix, o.force, job)?;
    Ok(Summary {
        files: files.len(),
        converted,
        restored,
        existing: 0,
        size: total,
        packed,
        errors: vec![],
        parts: [meta.len, thumbs.map_or(0, |t| t.len), 0, index],
    })
}

pub(super) fn is_jpg(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|s| matches!(s.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "jpe" | "jfif"))
}

struct CopyPhoto {
    path: PathBuf,
    name: String,
    dst: PathBuf,
    size: u64,
    mtime: i64,
}

/// Crea JPEG independientes, sin contenedor. Los JPEG que no se pueden reducir
/// de forma segura se copian tal cual. No reemplaza ficheros preexistentes.
pub fn export95(root: &Path, files: Vec<(PathBuf, String)>, o: &Opts, job: &Job) -> Res<Summary> {
    let mut pending = vec![];
    let mut found = vec![];
    let mut seen = HashSet::new();
    let mut total = 0u64;
    let mut checking = 0u64;
    if o.force && o.resume {
        return Err("No se puede reanudar y sobrescribir a la vez".into());
    }
    for (p, name) in files {
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        if !is_jpg(&p) {
            continue;
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("Nombre repetido · {name}"));
        }
        let dst = paths::target(root, &name, o.resume)?;
        let md = p.metadata().map_err(|e| e.to_string())?;
        let size = md.len();
        let mtime = paths::modified(&md)?;
        total = total.checked_add(size).ok_or("Conjunto demasiado grande")?;
        let photo = CopyPhoto { path: p, name, dst, size, mtime };
        if o.resume && photo.dst.try_exists().map_err(|e| e.to_string())? {
            if photo.path.canonicalize().map_err(|e| e.to_string())?
                == photo.dst.canonicalize().map_err(|e| e.to_string())?
            {
                return Err("Elige otra carpeta para las copias recodificadas".into());
            }
            checking += size;
            found.push(photo);
        } else {
            pending.push(photo);
        }
    }
    if seen.is_empty() {
        return Err("No se han seleccionado JPEG".into());
    }
    paths::tree(&seen)?;
    let summary = Mutex::new(Summary { size: total, files: seen.len(), existing: found.len(), ..Default::default() });
    // Validar todos los conflictos antes de crear ficheros. Al reanudar sólo se
    // comparan copias que coinciden con la recuantización exacta de esta versión.
    for (work, compare) in [(&found, true), (&pending, false)] {
        if work.is_empty() {
            continue;
        }
        if compare {
            job.begin(checking, Event::Scan { files: work.len() });
        } else {
            job.begin(total - checking, Event::Work { jpeg: work.len(), groups: 0, other: 0 });
        }
        parallel(schedule::initial(o.threads), job, work, |item| {
            let CopyPhoto { path, name, dst, size, mtime } = item;
            let r = guard(|| {
                let mut file = File::open(path).map_err(|e| e.to_string())?;
                let (packed, converted) = if *size > HUGE {
                    // Una foto excepcionalmente grande se conserva íntegra sin
                    // cargarla en memoria ni abortar el resto de la colección.
                    if compare {
                        let h = super::pipe(&mut file, std::io::sink(), *size, job, false)?;
                        paths::ensure_identical(dst, *size, h, job)?;
                    } else {
                        let mut tmp = paths::temp(dst)?;
                        super::pipe(&mut file, &mut tmp, *size, job, true)?;
                        if file.metadata().map_err(|e| e.to_string())?.len() != *size {
                            return Err("El tamaño del original ha cambiado".into());
                        }
                        if job.canceled() {
                            return Err(CANCELED.into());
                        }
                        paths::commit(tmp, dst, Some(*mtime), false)?;
                    }
                    (*size, false)
                } else {
                    let b = bounded_read(file, *size)?;
                    let result = convert_thrifty(&b).filter(|x| x.len() < b.len());
                    let data = result.as_deref().unwrap_or(&b);
                    let packed = data.len() as u64;
                    if job.canceled() {
                        return Err(CANCELED.into());
                    }
                    if compare {
                        paths::ensure_identical(dst, packed, hash(data), job)?;
                        job.add(*size - packed);
                    } else {
                        paths::save(dst, data, Some(*mtime), false)?;
                        job.add(*size);
                    }
                    (packed, result.is_some())
                };
                {
                    let mut s = summary.lock().unwrap();
                    s.packed += packed;
                    s.converted += usize::from(converted);
                }
                if !compare {
                    job.emit(Event::File { name, size: *size, packed, error: None });
                }
                Ok(())
            });
            if let Err(x) = r {
                summary.lock().unwrap().errors.push((name.clone(), x))
            }
        });
        if job.canceled() {
            return Err(CANCELED.into());
        }
        if !summary.lock().unwrap().errors.is_empty() {
            break;
        }
    }
    Ok(summary.into_inner().unwrap())
}
