//! Contrasta las rutas del índice con una carpeta, sin escribir nada en ella.
//! En las conversiones al 95 % se distinguen la firma de la foto de cámara
//! y la del JPEG que se entregará al extraer.
use super::*;
use std::io::ErrorKind;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Original,
    Date,
    Copy95,
    Changed,
    Missing,
    Unreadable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Contenido y fecha originales",
            Self::Date => "Mismo contenido, fecha distinta",
            Self::Copy95 => "Copia recodificada",
            Self::Changed => "Contenido distinto",
            Self::Missing => "No se encuentra",
            Self::Unreadable => "No se pudo leer",
        }
    }
}

pub struct Difference {
    pub id: usize,
    pub name: String,
    pub status: Status,
    pub detail: String,
}
#[derive(Default)]
pub struct Audit {
    pub files: usize,
    pub identical: usize,
    pub dates: usize,
    pub copies: usize,
    pub changed: usize,
    pub missing: usize,
    pub unreadable: usize,
    pub differences: Vec<Difference>,
}

pub(super) fn compare_one(path: &Path, entry: &Entry, job: &Job, consumed: &mut u64) -> Res<Status> {
    let (size, digest) = entry.source.unwrap_or((entry.size, entry.hash));
    let err = |e: std::io::Error| e.to_string();
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Status::Missing),
        Err(e) => return Err(err(e)),
    };
    let before = file.metadata().map_err(err)?;
    let len = before.len();
    if len != size && len != entry.size {
        return Ok(Status::Changed);
    }
    // La longitud del JPEG recodificado nunca excede la del original.
    *consumed = len;
    let actual = super::pipe(&mut file, std::io::sink(), len, job, true)?;
    let after = file.metadata().map_err(err)?;
    if after.len() != len || after.modified().map_err(err)? != before.modified().map_err(err)? {
        return Err("El fichero cambió durante la lectura".into());
    }
    if len == size && actual == digest {
        Ok(if paths::modified(&after)? == entry.mtime { Status::Original } else { Status::Date })
    } else if entry.source.is_some() && len == entry.size && actual == entry.hash {
        Ok(Status::Copy95)
    } else {
        Ok(Status::Changed)
    }
}

/// Solo se consultan los archivos del índice o de la selección. Los demás
/// elementos que pueda haber en la carpeta quedan fuera de la comparación.
pub fn compare(
    archive: &Path,
    folder: &Path,
    selection: Option<&HashSet<usize>>,
    threads: usize,
    job: &Job,
) -> Res<Audit> {
    if !folder.is_dir() {
        return Err(format!("La carpeta no existe o no es accesible · {}", folder.display()));
    }
    let a = open_with_password(archive, false, job.password())?;
    if selection.is_some_and(|ids| ids.is_empty() || ids.iter().any(|&i| i >= a.ent.len())) {
        return Err("Selección no válida".into());
    }
    let ids: Vec<_> = (0..a.ent.len()).filter(|i| selection.is_none_or(|s| s.contains(i))).collect();
    let total = ids.iter().map(|&i| a.ent[i].source.map_or(a.ent[i].size, |x| x.0)).sum();
    let report = Mutex::new(Audit { files: ids.len(), ..Audit::default() });
    job.begin(total, Event::Work { jpeg: 0, groups: 0, other: ids.len() });
    // Evitar demasiadas lecturas aleatorias a la vez en álbumes grandes.
    parallel(threads.clamp(1, 4), job, &ids, |&i| {
        let entry = &a.ent[i];
        let mut read = 0;
        let result =
            paths::target(folder, &entry.path, true).and_then(|path| compare_one(&path, entry, job, &mut read));
        let size = entry.source.map_or(entry.size, |p| p.0);
        job.add(size.saturating_sub(read));
        let (status, detail) = match result {
            Ok(status) => (status, String::new()),
            Err(e) => (Status::Unreadable, e),
        };
        let mut report = report.lock().unwrap();
        match status {
            Status::Original => report.identical += 1,
            Status::Copy95 => report.copies += 1,
            Status::Date => report.dates += 1,
            Status::Changed => report.changed += 1,
            Status::Missing => report.missing += 1,
            Status::Unreadable => report.unreadable += 1,
        }
        if status != Status::Original {
            report.differences.push(Difference { id: i, name: entry.path.clone(), status, detail });
        }
    });
    if job.canceled() {
        return Err(CANCELED.into());
    }
    let mut report = report.into_inner().unwrap();
    report.differences.sort_unstable_by_key(|e| e.id);
    Ok(report)
}
