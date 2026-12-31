//! Restauración selectiva y comprobaciones, sin escribir nunca datos no validados.
use super::*;

#[allow(clippy::too_many_arguments)]
fn photo(
    a: &Opened,
    e: &Entry,
    d: &[u8],
    k: usize,
    models: &[Network],
    job: &Job,
    isa: Isa,
    needed: bool,
) -> Res<Option<Vec<u8>>> {
    let Kind::Jpeg { chain, meta } = &e.kind else { unreachable!() };
    let c = &a.chains[*chain];
    let hd = expand(meta, None).and_then(|h| jpeg::parse_header(&h));
    let hd = hd.filter(|(f, _)| f.comps.iter().map(|c| (c.bw, c.bh, c.h, c.v)).eq(c.geo.iter().copied()));
    let mut fr = hd.filter(|_| d.len() >= c.geo.len() * 64).ok_or("datos corruptos")?.0;
    let st: Vec<[i8; 64]> =
        d.as_chunks::<64>().0.iter().take(c.geo.len()).map(|x| std::array::from_fn(|k| x[k] as i8)).collect();
    let mut pl = planes(&mut fr, false);
    let mut th: Vec<jpeg::Frame> =
        meta.embeds.iter().map_while(|&(p, ..)| meta.buf.get(p..).and_then(jpeg::parse_header)).map(|x| x.0).collect();
    let mut tp: Vec<Vec<Plane>> = th.iter_mut().map(|t| planes(t, false)).collect();
    let ts: Vec<_> = th.iter().map(|t| (t.width, t.height)).collect();
    if !c.photo(
        isa,
        &models[c.model],
        k,
        &mut pl,
        &st,
        (fr.width, fr.height),
        &mut tp,
        &ts,
        &mut Source::new(&models[c.model].nets, &d[c.geo.len() * 64..]),
        Pulse { job: Some(job), broken: None, count: true },
    ) {
        return Err(if job.canceled() { CANCELED } else { "depende de otra foto dañada" }.into());
    }

    if !needed {
        return Ok(None);
    }
    unplanes(&mut fr, pl);
    let mut em = vec![];
    for ((t, p), &(_, pad, _)) in th.iter_mut().zip(tp).zip(&meta.embeds) {
        unplanes(t, p);
        em.push(jpeg::write_scan(t, pad).ok_or("miniatura no codificable")?);
    }

    Ok(Some(rebuild(meta, &fr, &em)?))
}

/// Recorre los bytes comprimidos sin descomprimir las fotos.
pub fn check(arc: &Path, job: &Job) -> Res<Summary> {
    let a = open_with_password(arc, false, job.password())?;
    let mut blobs: Vec<_> = a.blocks.iter().map(|b| (*b, "datos auxiliares")).collect();
    for e in &a.ent {
        if let Some(digest) = e.digest {
            blobs.push((Blob { digest, off: e.off, len: e.len }, &e.path))
        }
    }
    blobs.sort_by_key(|(b, _)| b.off);
    job.begin(blobs.iter().map(|t| t.0.len).sum(), Event::Work { jpeg: 0, groups: 0, other: a.ent.len() });
    let mut f = a.source.reader()?;
    for (b, name) in blobs {
        f.at(b.off)?;
        if pipe(&mut f, std::io::sink(), b.len, job, true)? != b.digest {
            return Err(format!("Contenido dañado · {name} (byte {})", b.off));
        }
    }
    Ok(Summary { files: a.ent.len(), size: a.ent.iter().map(|e| e.size).sum(), packed: a.total, ..Default::default() })
}

fn load_models(a: &Opened) -> Res<Vec<Network>> {
    let mut f = a.source.reader()?;
    let mut nets = vec![];
    for &(digest, off, len) in &a.models {
        // La topología y los pesos admitidos están identificados por su huella.
        // No se interpretan tensores arbitrarios suministrados con un archivo.
        let data = BUILTIN
            .iter()
            .find(|m| hash(m.1) == digest)
            .ok_or("El archivo requiere un modelo que no incluye esta versión de Photo Cold Storage")?
            .1;
        if len > 0 && (len != data.len() as u64 || hash(&read_at(&mut f, off, len)?) != digest) {
            return Err("Modelo neuronal dañado".into());
        }
        nets.push(Network::new(data));
    }
    Ok(nets)
}

pub fn extract(arc: &Path, dest: Option<&Path>, only: Option<&HashSet<usize>>, o: &Opts, job: &Job) -> Res<Summary> {
    restore(arc, dest, only, o, job, None)
}

type PhotoSink<'a> = &'a (dyn Fn(&[u8]) + Sync);

/// Entrega una sola foto a la interfaz, una vez comprobada la huella.
/// No hay nombres de fichero temporales ni una segunda copia en disco.
pub fn view(arc: &Path, index: usize, o: &Opts, job: &Job, send: PhotoSink<'_>) -> Res<Summary> {
    let only = HashSet::from([index]);
    restore(arc, None, Some(&only), o, job, Some(send))
}

fn restore(
    arc: &Path,
    dest: Option<&Path>,
    only: Option<&HashSet<usize>>,
    o: &Opts,
    job: &Job,
    send: Option<PhotoSink<'_>>,
) -> Res<Summary> {
    let mut a = open_with_password(arc, true, job.password())?;
    if o.resume && o.force {
        return Err("No se puede reanudar y sobrescribir a la vez".into());
    }
    let isa = simd::detect();
    if only.is_some_and(|s| s.is_empty() || s.iter().any(|&i| i >= a.ent.len())) {
        return Err("Selección no válida".into());
    }
    let mut targets = HashMap::new();
    let mut wanted = vec![vec![]; a.ent.len()];
    let mut stats = Summary { packed: a.total, ..Default::default() };
    let mut found = vec![];
    let canonical = arc.canonicalize().map_err(|e| e.to_string())?;
    for (i, e) in a.ent.iter().enumerate() {
        if only.is_some_and(|s| !s.contains(&i)) {
            continue;
        }
        if send.is_some() && e.size > HUGE {
            return Err("Foto demasiado grande para el visor. Puedes extraerla.".into());
        }
        stats.files += 1;
        stats.size = stats.size.checked_add(e.size).ok_or("Tamaños no válidos")?;
        if let Some(d) = dest {
            if job.checkpoint() {
                return Err(CANCELED.into());
            }
            let p = paths::target(d, &e.path, o.force || o.resume)?;
            if p.canonicalize().is_ok_and(|f| f == canonical) {
                return Err("El destino coincide con el propio archivo".into());
            }
            if o.resume && p.try_exists().map_err(|e| e.to_string())? {
                found.push((i, p));
                continue;
            }
            targets.insert(i, p);
        }
        let source = if let Kind::Duplicate(j) = e.kind { j } else { i };
        wanted[source].push(i);
    }
    if !found.is_empty() {
        stats.existing = found.len();
        job.begin(found.iter().map(|(i, _)| a.ent[*i].size).sum(), Event::Scan { files: found.len() });
        for (i, p) in found {
            if job.checkpoint() {
                return Err(CANCELED.into());
            }
            let e = &a.ent[i];
            paths::ensure_identical(&p, e.size, e.hash, job)?;
        }
        if stats.files == stats.existing {
            return Ok(stats);
        }
    }
    let mut by_group = vec![vec![]; a.chains.len()];
    let mut other = vec![];
    let mut effort = 0;
    for (i, e) in a.ent.iter().enumerate() {
        if let Kind::Jpeg { chain, .. } = e.kind {
            by_group[chain].push(i)
        } else if !wanted[i].is_empty() {
            other.push((i, 0));
            effort += e.other_work()
        }
    }
    let mut order = vec![];
    for (ids, c) in by_group.into_iter().zip(&mut a.chains) {
        c.n = ids.iter().rposition(|&i| !wanted[i].is_empty()).map_or(0, |p| p + 1);
        effort += c.blocks() * c.n as u64;
        order.extend(ids.into_iter().take(c.n).enumerate().map(|(k, i)| (i, k)));
    }
    let models = if order.is_empty() { vec![] } else { load_models(&a)? };
    job.begin(
        effort,
        Event::Work { jpeg: order.len(), groups: a.chains.iter().filter(|c| c.n > 0).count(), other: other.len() },
    );
    order.extend(other);
    let errors = Mutex::new(vec![]);
    let report = |name: &str, x: String| {
        job.emit(Event::File { name, size: 0, packed: 0, error: Some(&x) });
        errors.lock().unwrap().push((name.to_owned(), x));
    };
    if dest.is_none() && send.is_none() && a.has_minis() {
        if let Err(e) = a.minis() {
            report("Miniaturas", e)
        }
    }
    // Con pocas fotos, cada una puede usar varios hilos.
    let share = o.threads.div_ceil(order.len().max(1));
    schedule::photos(o.threads, job, &order, &a.ent, &a.chains, &models, |&(i, k)| {
        let e = &a.ent[i];
        let r = guard(|| {
            let mut f = a.source.reader()?;
            let stream = e.size > HUGE && matches!(e.kind, Kind::Stored);
            let data = if stream {
                vec![]
            } else {
                let d = read_at(&mut f, e.off, e.len)?;
                if e.digest.is_some_and(|v| hash(&d) != v) {
                    return Err(format!("Bloque dañado · {}", e.path));
                }
                let b = if matches!(e.kind, Kind::Jpeg { .. }) {
                    let Some(b) = photo(&a, e, &d, k, &models, job, isa, !wanted[i].is_empty())? else { return Ok(()) };
                    b
                } else {
                    fallback::decode(&e.kind, d, e.size as usize, share)?
                };
                if b.len() as u64 != e.size || hash(&b) != e.hash {
                    return Err("La suma BLAKE3 del original no coincide".into());
                }
                b
            };
            for &j in &wanted[i] {
                if job.canceled() {
                    return Err(CANCELED.into());
                }
                let entry = &a.ent[j];
                if stream {
                    f.at(e.off)?;
                    if let Some(p) = targets.get(&j) {
                        let mut tmp = paths::temp(p)?;
                        if pipe(&mut f, &mut tmp, e.size, job, false)? != e.hash {
                            return Err("La suma BLAKE3 no coincide".into());
                        }
                        paths::commit(tmp, p, Some(entry.mtime), o.force)?;
                    } else if pipe(&mut f, std::io::sink(), e.size, job, false)? != e.hash {
                        return Err("La suma BLAKE3 no coincide".into());
                    }
                } else if let Some(p) = targets.get(&j) {
                    paths::save(p, &data, Some(entry.mtime), o.force)?;
                }
                if let Some(notify) = send {
                    for chunk in data.chunks(48 * 1024) {
                        if job.checkpoint() {
                            return Err(CANCELED.into());
                        }
                        notify(chunk);
                    }
                }
                job.emit(Event::File { name: &entry.path, size: entry.size, packed: entry.len, error: None });
            }
            if !matches!(e.kind, Kind::Jpeg { .. }) {
                job.add(e.other_work())
            }
            Ok(())
        });
        if let Err(x) = r {
            if let Kind::Jpeg { chain, .. } = e.kind {
                a.chains[chain].broken.store(true, Ordering::Release)
            }
            if !job.canceled() {
                report(&e.path, x)
            }
        }
    });
    if job.canceled() {
        return Err(CANCELED.into());
    }
    stats.errors = errors.into_inner().unwrap();
    Ok(stats)
}
