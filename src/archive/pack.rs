//! Creación en dos fases. El primer pase mide y verifica el JPEG. El segundo
//! procesa sólo contenido único y escribe cada bloque en cuanto está listo.
use super::*;
use crate::requant::{tables, Tables};
use container::{Index, Output};

struct Scan {
    size: u64,
    mtime: i64,
    hash: [u8; 32],
    source: Option<(u64, [u8; 32])>,
}

#[derive(Default)]
struct Analysis {
    photo: Option<(Prepared, usize)>,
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

/// Las copias de Rápida reparten el mismo error de forma que ocupen menos con su red.
fn recode(b: &[u8], lineup: &Lineup) -> Option<Vec<u8>> {
    if lineup.nets.is_empty() {
        crate::requant::convert_thrifty(b)
    } else {
        crate::requant::convert(b)
    }
}

fn inspect(p: &Path, job: &Job, lineup: &Lineup, isa: Isa, q95: bool, analyses: &Analyses) -> Res<Scan> {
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
            let new = recode(&b, lineup).filter(|x| x.len() < b.len())?;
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
    let photo = if lineup.nets.is_empty() || b.len() < 4096 {
        None
    } else {
        prepare(&b, true).and_then(|(pr, mut j, _)| {
            let f = &j.frame;
            // La cuantización identifica también las copias importadas otro
            // día. Una foto editada puede conservar la etiqueta de cámara.
            let steps = tables(f);
            let class = match steps {
                Tables::Even | Tables::Thrifty => 2,
                Tables::Standard95 => 1,
                Tables::Other => usize::from(source.is_some()),
            };
            let original_steps = f.comps.iter().all(|c| f.qt[c.tq].iter().all(|&x| x <= 5));
            let xe5 = f.width == 7728
                && f.height == 5152
                && f.comps.iter().map(|c| (c.h, c.v)).eq([(2, 1), (1, 1), (1, 1)])
                && (original_steps || steps == Tables::Standard95)
                // Las copias de Rápida no tienen red propia.
                && steps != Tables::Thrifty
                // No basta con encontrar una palabra en un comentario. Los JPEG
                // de muy baja actividad también necesitan la prueba de coste.
                && matches!(exif.as_ref().and_then(|e| e.camera.as_deref()), Some("FUJIFILM X-E5" | "X-E5"))
                && j.scan_end - j.header_len >= f.width * f.height * 3 / if steps == Tables::Other { 8 } else { 16 };
            let id = if xe5 { class } else { choose(isa, lineup, class, &mut j)? };
            Some((pr, id))
        })
    };
    let pcm = photo.is_none() && pcm::tracks(&b).is_some();
    if source.is_some()
        && analyses.space.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| left.checked_sub(b.len())).is_ok()
    {
        let copy = b.into_boxed_slice();
        analyses.copies.lock().unwrap().insert(key, copy);
    }
    analyses.photos.lock().unwrap().insert(key, Some(Analysis { photo, pcm, exif }));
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

type Encoded = (Vec<u8>, Option<Vec<u8>>, Option<Kind>);

fn independent_block(b: Vec<u8>, mini: usize, pcm: bool) -> Encoded {
    let light = if pcm { None } else { crate::rapid::compress(&b, mini) };
    // Lo normal es quedarse muy por debajo. Si no, puede ganar alguno de los métodos sin red, como en las
    // capturas de pantalla. El primero apenas tarda y se prueba antes.
    let below = |n: usize, d: usize| light.as_ref().is_some_and(|l| l.0.len() < b.len() / d * n);
    let dct = if below(7, 9) { None } else { crate::fast::candidate(&b, mini) };
    let (d, thumb, kind) = match (dct, light) {
        (None, Some((d, thumb))) if d.len() < b.len() / 5 * 4 => return (d, thumb, Some(Kind::Light)),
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
    };
    (d, thumb, Some(kind))
}

/// Datos y miniatura. Si la foto no ahorra espacio, bloques ya procesados.
type PhotoBlock = (Vec<u8>, Option<Vec<u8>>);

#[allow(clippy::too_many_arguments)]
fn neural_block(
    b: Vec<u8>,
    c: &Chain,
    model: &Model,
    position: usize,
    meta: &Meta,
    mini: usize,
    isa: Isa,
    job: &Job,
    mut co: Sink,
) -> Res<Result<PhotoBlock, u64>> {
    let (_, mut j, mut embedded) = prepare(&b, false).ok_or("Lectura inconsistente de JPEG")?;
    let mut pl = planes(&mut j.frame, true);
    let other_preview = if mini > 0 && !mini::viewable(&meta.buf, &pl) { mini::from_bytes(&b, mini) } else { None };
    drop(b);
    let st: Vec<_> = pl.iter().map(stats).collect();
    let mut tp: Vec<_> = embedded.iter_mut().map(|t| planes(&mut t.frame, true)).collect();
    let ts: Vec<_> = embedded.iter().map(|t| (t.frame.width, t.frame.height)).collect();
    if !c.photo(
        isa,
        model,
        position,
        &mut pl,
        &st,
        (j.frame.width, j.frame.height),
        &mut tp,
        &ts,
        &mut co,
        Pulse { job: Some(job), broken: None, count: true },
    ) {
        return Ok(Err(co.blocks()));
    }
    let thumb = if mini > 0 {
        other_preview.or_else(|| {
            mini::from_planes(&meta.buf, &pl, j.frame.width, j.frame.height, mini::orientation(&meta.buf), mini)
        })
    } else {
        None
    };
    let mut d: Vec<_> = st.iter().flatten().map(|&x| x as u8).collect();
    d.extend(co.finish());
    Ok(Ok((d, thumb)))
}

pub fn create(arc: &Path, files: Vec<(PathBuf, String)>, o: &Opts, job: &Job) -> Res<Summary> {
    if !arc.extension().is_some_and(|s| s.eq_ignore_ascii_case("pcs")) {
        return Err("Usa la extensión .pcs para el archivo de Photo Cold Storage".into());
    }
    pack(Some(arc), files, o, job, None)
}

/// Mide el tamaño de un archivo sin crearlo, incluida la galería y las redes.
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
    let isa = simd::detect();
    let lineup = Lineup::new(o.profile);
    let info: Vec<_> = files.iter().map(|_| Mutex::new(None)).collect();
    let analyses = Analyses {
        space: AtomicUsize::new(if o.q95 { schedule::copy_cache(o.threads) } else { 0 }),
        ..Analyses::default()
    };
    let all: Vec<_> = (0..files.len()).collect();
    parallel(schedule::initial(o.threads), job, &all, |&i| {
        let v = guard(|| inspect(&files[i].0, job, &lineup, isa, o.q95, &analyses));
        *info[i].lock().unwrap() = Some(v);
    });
    let scans = info.into_iter().map(|s| s.into_inner().unwrap().ok_or(CANCELED)?).collect::<Res<Vec<_>>>()?;
    drop(analyses.reduced);
    let copies = analyses.copies;
    let mut analyses = analyses.photos.into_inner().unwrap();
    let mut unique = HashMap::<Key, usize>::new();
    let mut entries: Vec<Entry> = Vec::with_capacity(scans.len());
    let mut independent = vec![];
    let mut groups: Vec<(Geometry, usize, Vec<usize>)> = vec![];
    let mut lookup = HashMap::new();
    let mut effort = 0;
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
            let (photo, pcm) = (a.photo, a.pcm);
            if let Some((pr, m)) = photo {
                let key = (pr.geo.clone(), m);
                let mut g = *lookup.entry(key.clone()).or_insert_with(|| {
                    groups.push((pr.geo.clone(), m, vec![]));
                    groups.len() - 1
                });
                // Limitar las dependencias de extracción y el alcance de un fallo.
                let cap = if lineup.nets[m].nets.prints(0) == 0 {
                    1
                } else if o.profile == Profile::Dense {
                    256
                } else {
                    32
                };
                if groups[g].2.len() >= cap {
                    g = groups.len();
                    groups.push((pr.geo, m, vec![]));
                    lookup.insert(key, g);
                }
                groups[g].2.push(i);
                Kind::Jpeg { chain: g, meta: pr.meta }
            } else {
                independent.push((i, 0));
                if pcm {
                    Kind::Pcm
                } else {
                    Kind::Stored
                }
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
    let chains: Vec<_> = groups.iter().map(|(g, m, ids)| Chain::new(g.clone(), *m, ids.len())).collect();
    let mut order = vec![];
    for (g, c) in groups.iter().zip(&chains) {
        order.extend(g.2.iter().enumerate().map(|(seq, &i)| (i, seq)));
        effort += c.blocks() * c.n as u64;
    }
    let jpeg = order.len();
    effort += independent.iter().map(|&(i, _)| entries[i].other_work()).sum::<u64>();
    order.extend(independent);
    job.begin(effort, Event::Work { jpeg, groups: groups.len(), other: entries.len() - jpeg });
    let out = Mutex::new(Output::new(arc, job.password())?);
    let places: Vec<_> = entries.iter().map(|_| Mutex::new(None)).collect();
    let failure = Mutex::new(None);
    schedule::photos(o.threads, job, &order, &entries, &chains, &lineup.nets, |&(i, k)| {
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
                let read = |f| -> Res<Vec<u8>> {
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
                            None => recode(&source, &lineup).ok_or_else(changed)?,
                        }
                    } else {
                        bounded_read(f, e.size)?
                    };
                    if hash(&b) != e.hash {
                        return Err(changed());
                    }
                    Ok(b)
                };
                let b = read(f)?;
                let (d, thumb, kind) = if let Kind::Jpeg { chain, meta } = &e.kind {
                    let c = &chains[*chain];
                    if c.broken.load(Ordering::Acquire) {
                        job.add(c.blocks());
                        independent_block(b, o.mini, false)
                    } else {
                        let m: &Model = &lineup.nets[c.model];
                        let co = Sink::smaller_than(&m.nets, b.len().saturating_sub(c.geo.len() * 64));
                        match neural_block(b, c, m, k, meta, o.mini, isa, job, co)? {
                            Ok((data, thumb)) => (data, thumb, None),
                            Err(blocks) => {
                                if job.canceled() || !c.broken.load(Ordering::Acquire) {
                                    return Err(CANCELED.into());
                                }
                                job.add(c.blocks().saturating_sub(blocks));
                                // Solo una compresión descartada obliga a releer la foto.
                                // La misma comprobación protege frente a cambios entre pases.
                                let again = File::open(&files[i].0).map_err(|x| x.to_string())?;
                                independent_block(read(again)?, o.mini, false)
                            }
                        }
                    }
                } else {
                    independent_block(b, o.mini, matches!(e.kind, Kind::Pcm))
                };
                if d.len() as u64 > e.size {
                    return Err("El bloque comprimido supera el tamaño de su original".into());
                }
                Written { block: out.lock().unwrap().put(&d)?, kind, thumb }
            };
            let packed = written.block.len;
            *places[i].lock().unwrap() = Some(written);
            if !matches!(e.kind, Kind::Jpeg { .. }) {
                job.add(e.other_work())
            }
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
    let mut metadata = vec![];
    let mut lengths = vec![];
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
        if let Kind::Jpeg { meta, .. } = &mut e.kind {
            lengths.push(meta.buf.len());
            metadata.append(&mut meta.buf);
        }
    }
    job.emit(Event::Closing);
    if metadata.len() > container::META_LIMIT {
        return Err("Demasiados metadatos. Divide la colección".into());
    }
    let mut out = out.into_inner().unwrap();
    let meta = out.put(&zstd::bulk::compress(&metadata, 15).map_err(|e| e.to_string())?)?;
    let thumbs = if previews.iter().any(|v| v.is_some()) {
        let data = mini::pack(&previews);
        if data.len() > 1 << 30 {
            return Err("Las miniaturas superan 1 GiB. Desactívalas o divide la colección.".into());
        }
        Some(out.put(&data)?)
    } else {
        None
    };
    let mut nets = vec![];
    let mut ids = HashMap::new();
    let mut desc = vec![];
    let mut remap = vec![None; groups.len()];
    for (old, (geo, m, photos)) in groups.into_iter().enumerate() {
        // Si falló la primera predicción, ninguna entrada del grupo usa esta
        // red. No insertar grupos vacíos ni modelos innecesarios en el índice.
        if !matches!(entries[photos[0]].kind, Kind::Jpeg { .. }) {
            continue;
        }
        remap[old] = Some(desc.len());
        if let std::collections::hash_map::Entry::Vacant(slot) = ids.entry(m) {
            let data = lineup.nets[m].packed;
            // El lector usa siempre la red del programa que indica la huella.
            // La copia dentro del archivo es opcional.
            let block =
                if o.embed == Some(true) { out.put(data)? } else { Blob { digest: hash(data), off: 0, len: 0 } };
            slot.insert(nets.len());
            nets.push(block);
        }
        desc.push((geo, ids[&m]));
    }
    for e in &mut entries {
        if let Kind::Jpeg { chain, .. } = &mut e.kind {
            *chain = remap[*chain].ok_or("Grupo de predicción incompleto")?;
        }
    }
    let netbytes = nets.iter().map(|n| n.len).sum();
    let converted = entries.iter().filter(|e| e.source.is_some()).count();
    let restored = Some(entries.iter().map(|e| e.size).sum());
    let ix = Index {
        batch,
        profile: o.profile,
        files: entries,
        groups: desc,
        models: nets,
        metadata: meta,
        lengths,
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
        parts: [meta.len, thumbs.map_or(0, |t| t.len), netbytes, index],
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
                    let result = crate::requant::convert(&b).filter(|x| x.len() < b.len());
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

#[cfg(test)]
mod tests {
    use super::*;

    /// El límite puede alcanzarse mientras varias fotos ya usan las primeras
    /// diagonales de sus predecesoras. El resultado aceptado ha de ser un
    /// prefijo, incluso cuando la última tarea arranca antes que la primera.
    #[test]
    fn bounded_prediction_preserves_order_and_prefix() {
        for name in ["fine", "swift", "deep"] {
            bounded_prediction(&Network::named(name));
        }
    }

    fn bounded_prediction(model: &Model) {
        let pixels = image::RgbImage::from_fn(160, 96, |u, v| {
            let g = ((u * 31 + v * 97) % 17) as u8;
            image::Rgb([u as u8 + g, v as u8 + g, 165 - g])
        });
        let mut b = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 96).encode_image(&pixels).unwrap();
        let (p, j, _) = prepare(&b, true).unwrap();
        let threads = 5;
        let job = Job::new(|_| {});
        let isa = simd::detect();
        for stop in [0, 1, 3, 5] {
            let chain = Chain::new(p.geo.clone(), 0, threads);
            let accepted = std::thread::scope(|s| {
                let mut handles = Vec::new();
                for pos in (0..threads).rev() {
                    let bytes = b.clone();
                    let meta = &p.meta;
                    let group = &chain;
                    let net = model;
                    let job = &job;
                    handles.push(s.spawn(move || {
                        let co = Sink::smaller_than(&net.nets, if pos == stop { 35 } else { 1 << 20 });
                        neural_block(bytes, group, net, pos, meta, 0, isa, job, co).unwrap()
                    }));
                }
                handles.into_iter().rev().map(|h| h.join().unwrap()).collect::<Vec<_>>()
            });
            assert_eq!(chain.broken.load(Ordering::Acquire), stop < threads);
            assert!(chain.fp.lock().unwrap().is_none());
            assert!(accepted[stop..].iter().all(Result::is_err));
            // Si solo queda una foto, el lector omite el espacio de la huella.
            // Se comprueban también los bytes en esta geometría degenerada.
            let prefix = Chain::new(p.geo.clone(), 0, stop);
            for (position, result) in accepted.iter().take(stop).enumerate() {
                let (d, _) = result.as_ref().unwrap();
                let mut frame = jpeg::parse_header(&b).unwrap().0;
                let mut pl = planes(&mut frame, false);
                let stats = d
                    .as_chunks::<64>()
                    .0
                    .iter()
                    .take(p.geo.len())
                    .map(|x| std::array::from_fn(|k| x[k] as i8))
                    .collect::<Vec<_>>();
                assert!(prefix.photo(
                    isa,
                    model,
                    position,
                    &mut pl,
                    &stats,
                    (frame.width, frame.height),
                    &mut [],
                    &[],
                    &mut Source::new(&model.nets, &d[p.geo.len() * 64..]),
                    Pulse::NONE
                ));
                unplanes(&mut frame, pl);
                assert_eq!(jpeg::write_scan(&frame, j.pad).unwrap(), b[j.header_len..j.scan_end]);
            }
        }
    }

    #[test]
    fn arithmetic_budget_includes_the_terminator() {
        use crate::ac::{Coder, Encoder};
        let mut code = Encoder::smaller_than(5);
        assert!(!code.full());
        for i in 0..8 {
            code.code(i & 1, 32768);
        }
        assert!(code.full());
        assert_eq!(code.finish().len(), 5);
        assert!(Encoder::smaller_than(4).full());
    }
}
