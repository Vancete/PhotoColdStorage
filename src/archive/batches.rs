//! Archivos independientes que se pueden volver a abrir y verificar por separado.
//! La reanudación no se basa en los nombres o tamaños de los ficheros ya creados.
use super::*;
use std::fs;

#[derive(Clone, Copy, Serialize, Deserialize, Eq, PartialEq, Debug)]
pub struct Batch {
    pub part: usize,
    pub total: usize,
    pub capacity: usize,
    pub mini: usize,
    pub recode95: bool,
    pub embed: Option<bool>,
    series: [u8; 32],
}

impl Batch {
    fn notify(&self, job: &Job, phase: &'static str) {
        job.emit(Event::Batch { part: self.part, total: self.total, phase })
    }
    fn check(&self, file: &Path, o: &Opts, verify: bool, job: &Job) -> Res<()> {
        if verify {
            self.notify(job, "verify");
            let report = extract(file, None, None, o, job)?;
            if let Some((name, error)) = report.errors.first() {
                return Err(format!("{} · {name} · {error}", file.display()));
            }
        } else {
            self.notify(job, "blocks");
            check(file, job)?;
        }
        Ok(())
    }
}

fn add(dst: &mut Summary, src: &Summary) -> Res<()> {
    let plus = |n: &mut u64, x: u64| -> Res<()> {
        *n = n.checked_add(x).ok_or("Tamaño del conjunto fuera de rango")?;
        Ok(())
    };
    dst.files += src.files;
    dst.existing += src.existing;
    dst.converted += src.converted;
    plus(&mut dst.size, src.size)?;
    plus(&mut dst.packed, src.packed)?;
    plus(dst.restored.get_or_insert(0), src.restored.unwrap_or(src.size))?;
    for (n, x) in dst.parts.iter_mut().zip(src.parts) {
        plus(n, x)?;
    }
    Ok(())
}

fn existing(file: &Path, batch: Batch, files: &[(PathBuf, String)], job: &Job) -> Res<Summary> {
    batch.notify(job, "sources");
    let a = open_with_password(file, false, job.password())?;
    if a.batch != Some(batch)
        || a.profile != Profile::Rapid
        || a.ent.len() != files.len()
        || a.ent.iter().zip(files).any(|(entry, (_, name))| entry.path != *name)
    {
        let Some(old) = a.batch else {
            return Err(format!("{} no forma parte de una serie de lotes. Elige otra carpeta.", file.display()));
        };
        let profile = match a.profile {
            Profile::Rapid => "Rápida",
            Profile::Balanced => "Equilibrada",
            Profile::Dense => "Máxima",
        };
        let quality = if old.recode95 { "JPG recodificados" } else { "sin pérdida" };
        let previews =
            if old.mini > 0 { format!("miniaturas de {} px", old.mini) } else { "sin miniaturas".to_owned() };
        let nets = match old.embed {
            Some(true) => "redes incluidas",
            Some(false) => "redes externas",
            None => "redes en modo automático",
        };
        return Err(format!("{} no corresponde a la colección o a estos ajustes. Se creó con {} archivos por lote, perfil {profile}, {quality}, {previews} y {nets}. Recupera la misma selección y ajustes o elige otra carpeta.",file.display(),old.capacity));
    }
    let size = a.ent.iter().map(|e| e.source.map_or(e.size, |p| p.0)).sum();
    job.begin(size, Event::Scan { files: files.len() });
    // El origen puede ser una selección de varias carpetas con nombres lógicos
    // diferentes de los nombres en disco. Comparar contra las rutas de entrada.
    for (entry, (path, _)) in a.ent.iter().zip(files) {
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        let mut read = 0;
        let status = audit::compare_one(path, entry, job, &mut read)?;
        if status != Status::Original {
            return Err(format!(
                "No se puede reanudar el lote {}. {} · {}. Elige otra carpeta para conservar los lotes anteriores.",
                batch.part,
                entry.path,
                status.label()
            ));
        }
    }
    Ok(Summary {
        files: files.len(),
        existing: files.len(),
        converted: a.ent.iter().filter(|e| e.source.is_some()).count(),
        size,
        restored: Some(a.ent.iter().map(|e| e.size).sum()),
        packed: a.total,
        parts: a.parts,
        ..Default::default()
    })
}

/// Nombre de los lotes en cada idioma de la aplicación. El último es el inicial.
pub const BATCH_NAMES: [&str; 5] = ["Batch", "Teil", "Lot", "Lotto", "Lote"];

fn filename(label: &str, number: usize) -> String {
    format!("{label} {number:04}.pcs")
}
/// Nombre y número de un fichero que parece un lote, en cualquiera de los idiomas.
fn numbered(name: &str) -> Option<(&'static str, usize)> {
    let name = name.to_lowercase();
    let (label, n) = name.strip_suffix(".pcs")?.rsplit_once(' ')?;
    let label = BATCH_NAMES.into_iter().find(|l| l.to_lowercase() == label)?;
    Some((label, n.parse().ok()?))
}
/// El primer lote de una carpeta.
pub fn first_batch(root: &Path) -> Option<PathBuf> {
    BATCH_NAMES.iter().map(|l| root.join(filename(l, 1))).find(|p| p.is_file())
}

/// Un lote crea un archivo válido por sí solo con su propio índice y grupos.
/// Antes de escribir se comprueban todas las partes existentes. La opción de
/// verificación completa se aplica también a las partes que se reutilizan.
/// Una serie ya empezada conserva su nombre aunque ahora se pida otro.
pub fn batch_create(
    root: &Path,
    mut files: Vec<(PathBuf, String)>,
    o: &Opts,
    cap: usize,
    label: &str,
    verify: bool,
    job: &Job,
) -> Res<Summary> {
    if cap == 0 || files.is_empty() || o.force || o.mini > 4096 {
        return Err("Indica los originales y un tamaño de lote positivo. No se admite sobrescribir lotes.".into());
    }
    // Orden ordinal de Windows. Coincide con la estimación de la interfaz,
    // incluso al mezclar emojis y caracteres del área de uso privado.
    files.sort_unstable_by(|a, b| a.1.encode_utf16().cmp(b.1.encode_utf16()));
    let total = files.len().div_ceil(cap);
    let mut names = HashSet::new();
    let mut digest = blake3::Hasher::new();
    // Los mismos datos que en la 0.7.0, que guardaba el perfil y si se incluían las redes: así se puede
    // terminar una serie de Rápida empezada con ella.
    let options = (cap, Profile::Rapid, o.q95, o.mini, None::<bool>);
    digest.update(&serde_json::to_vec(&options).map_err(|e| e.to_string())?);
    let err = |e: std::io::Error| e.to_string();
    for (path, name) in &files {
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        if !valid_name(name) || !names.insert(name.to_lowercase()) {
            return Err(format!("Nombre no válido o repetido · {name}"));
        }
        let md = fs::symlink_metadata(path).map_err(|e| format!("{} · {e}", path.display()))?;
        if !md.is_file() || paths::linked(&md) {
            return Err(format!("Selecciona el fichero original · {}", path.display()));
        }
        digest.update(&[0]);
        digest.update(name.as_bytes());
    }
    paths::tree(&names)?;
    drop(names);
    let series = *digest.finalize().as_bytes();
    let mut label = BATCH_NAMES.into_iter().find(|l| *l == label).ok_or("Nombre de lote no válido")?;
    let mut started = None;
    if root.try_exists().map_err(err)? {
        if !root.is_dir() || paths::linked(&fs::symlink_metadata(root).map_err(err)?) {
            return Err("Selecciona una carpeta de destino sin enlaces".into());
        }
        for f in fs::read_dir(root).map_err(err)? {
            let name = f.map_err(err)?.file_name().to_string_lossy().into_owned();
            if let Some((found, n)) = numbered(&name) {
                let other = started.is_some_and(|l| l != found);
                if other || n == 0 || n > total || name.to_lowercase() != filename(found, n).to_lowercase() {
                    return Err(format!("La carpeta contiene otros lotes · {name}. Elige otra carpeta de destino."));
                }
                started = Some(found);
                label = found;
            }
        }
    }
    let mut pending = Vec::new();
    let mut found = Vec::new();
    let mut summary = Summary::default();
    for (k, chunk) in files.chunks(cap).enumerate() {
        let batch = Batch { part: k + 1, total, series, capacity: cap, mini: o.mini, recode95: o.q95, embed: None };
        let path = paths::target(root, &filename(label, k + 1), o.resume)?;
        if path.try_exists().map_err(err)? {
            add(&mut summary, &existing(&path, batch, chunk, job)?)?;
            found.push((batch, path));
        } else {
            pending.push((batch, path, chunk));
        }
    }
    for (batch, path) in found {
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        batch.check(&path, o, verify, job)?;
    }
    for (batch, path, chunk) in pending {
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        batch.notify(job, "create");
        let done = pack::pack(Some(&path), chunk.to_vec(), o, job, Some(batch))?;
        add(&mut summary, &done)?;
        batch.check(&path, o, verify, job)?;
    }
    Ok(summary)
}
