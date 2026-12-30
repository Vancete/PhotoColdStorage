//! Rutas relativas portables y escritura atómica en el mismo volumen.
use super::*;
use std::fs;

pub(super) fn modified(md: &fs::Metadata) -> Res<i64> {
    let mtime = match md.modified().map_err(|e| e.to_string())?.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_nanos().min(i64::MAX as u128) as i64,
        Err(e) => -(e.duration().as_nanos().min(i64::MAX as u128) as i64),
    };
    Ok(mtime)
}

pub fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32767
        && s.split('/').all(|c| {
            let stem = c.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
            let device = matches!(stem.as_str(), "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$")
                || (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && matches!(
                        &stem[3..],
                        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    );
            !c.is_empty()
                && !c.ends_with(['.', ' '])
                && !device
                && !c.chars().any(|ch| ch.is_control() || r#"<>:"\|?*"#.contains(ch))
        })
}

/// Un nombre de archivo no puede ser al mismo tiempo una carpeta.
/// Las claves se han normalizado ya a minúsculas para Windows.
pub(super) fn tree(names: &HashSet<String>) -> Res<()> {
    for name in names {
        if name.match_indices('/').any(|(i, _)| names.contains(&name[..i])) {
            return Err(format!("Conflicto entre archivo y carpeta · {name}"));
        }
    }
    Ok(())
}

pub(super) fn linked(md: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        md.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        md.is_symlink()
    }
}

fn collect(p: &Path, base: &Path, out: &mut Vec<(PathBuf, String)>) -> Res<()> {
    let err = |e: std::io::Error| format!("{} · {e}", p.display());
    let md = fs::symlink_metadata(p).map_err(err)?;
    if linked(&md) {
        return Err(format!("Enlace o punto de reanálisis. Selecciona la ruta real de {}", p.display()));
    }
    if md.is_dir() {
        let mut v =
            fs::read_dir(p).map_err(err)?.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>().map_err(err)?;
        v.sort();
        for f in v {
            collect(&f, base, out)?;
        }
    } else if md.is_file() {
        let name = p
            .strip_prefix(base)
            .map_err(|e| e.to_string())?
            .to_str()
            .ok_or("Nombre no representable en UTF-8")?
            .replace('\\', "/");
        if !valid_name(&name) {
            return Err(format!("Nombre no válido · {name}"));
        }
        out.push((p.to_owned(), name));
    } else {
        return Err(format!("Archivo especial no admitido · {}", p.display()));
    }
    Ok(())
}

pub fn inputs(paths: &[PathBuf]) -> Res<Vec<(PathBuf, String)>> {
    let mut files = vec![];
    for p in paths {
        let base = if paths.len() == 1 && p.is_dir() { p.as_path() } else { p.parent().unwrap_or(Path::new("")) };
        collect(p, base, &mut files)?;
    }
    Ok(files)
}

pub(super) fn target(root: &Path, name: &str, allow_file: bool) -> Res<PathBuf> {
    if !valid_name(name) {
        return Err(format!("Ruta no segura · {name}"));
    }
    let path = root.join(name);
    let mut cur = root.to_owned();
    for part in std::iter::once("").chain(name.split('/')) {
        if !part.is_empty() {
            cur.push(part);
        }
        match fs::symlink_metadata(&cur) {
            Ok(m) if linked(&m) => return Err(format!("El destino contiene un enlace · {}", cur.display())),
            Ok(m) if cur == path && (!allow_file || !m.is_file()) => {
                return Err(format!("{} ya existe", cur.display()))
            }
            Ok(m) if cur != path && !m.is_dir() => return Err(format!("Se esperaba una carpeta · {}", cur.display())),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{} · {e}", cur.display())),
            _ => {}
        }
    }
    Ok(path)
}

/// Reanudar nunca permite reemplazar archivos. Comparar todo el contenido
/// antes de crear el primer destino pendiente, incluso con tamaños iguales.
pub(super) fn ensure_identical(p: &Path, size: u64, hash: [u8; 32], job: &Job) -> Res<()> {
    let err = |e: std::io::Error| format!("{} · {e}", p.display());
    let mut f = File::open(p).map_err(err)?;
    if f.metadata().map_err(err)?.len() != size
        || pipe(&mut f, std::io::sink(), size, job, true)? != hash
        || f.metadata().map_err(err)?.len() != size
    {
        return Err(format!("Ya hay un archivo con contenido diferente · {}. Elige otra carpeta.", p.display()));
    }
    Ok(())
}

pub(super) fn temp(path: &Path) -> Res<NamedTempFile> {
    let dir = path.parent().filter(|x| !x.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| format!("{} · {e}", dir.display()))?;
    tempfile::Builder::new()
        .prefix(".pcs-")
        .suffix(".tmp")
        .tempfile_in(dir)
        .map_err(|e| format!("{} · {e}", dir.display()))
}
pub(super) fn commit(mut file: NamedTempFile, path: &Path, mtime: Option<i64>, force: bool) -> Res<()> {
    file.flush().map_err(|e| e.to_string())?;
    if let Some(t) = mtime {
        let d = Duration::from_nanos(t.unsigned_abs());
        let date = if t >= 0 { UNIX_EPOCH + d } else { UNIX_EPOCH - d };
        file.as_file().set_modified(date).map_err(|e| format!("Fecha de {} · {e}", path.display()))?;
    }
    // El archivo de conservación y los reemplazos explícitos se vacían
    // al dispositivo antes de su publicación. Para las copias recuperables
    // con nombre nuevo, el sistema agrupa la escritura física de los datos.
    if mtime.is_none() || force {
        file.as_file().sync_all().map_err(|e| e.to_string())?;
    }
    if force { file.persist(path) } else { file.persist_noclobber(path) }
        .map_err(|e| format!("{} · {}", path.display(), e.error))?;
    Ok(())
}
pub(super) fn save(p: &Path, b: &[u8], mtime: Option<i64>, force: bool) -> Res<()> {
    let mut file = temp(p)?;
    file.write_all(b).map_err(|e| format!("{} · {e}", p.display()))?;
    commit(file, p, mtime, force)
}
