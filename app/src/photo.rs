//! Una fila de la colección y la lectura de lo que se añade a ella.
use crate::format;
use crate::i18n::{self, *};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Debug, Default)]
pub struct Photo {
    /// Distinto para cada fila durante toda la sesión.
    pub uid: u64,
    /// Posición en el índice del archivo abierto.
    pub id: usize,
    pub name: String,
    /// Solo en las colecciones por crear.
    pub path: Option<PathBuf>,
    pub size: u64,
    /// Nanosegundos desde 1970.
    pub modified: i64,
    pub packed: u64,
    pub before: u64,
    pub codec: String,
    pub camera: String,
    pub lens: String,
    pub shot: String,
    /// Fecha EXIF. Si no la hay se muestra la del fichero.
    pub taken: String,
    pub width: u64,
    pub height: u64,
    pub preview: Option<Arc<[u8]>>,
    /// Nombre en mayúsculas para ordenar.
    pub key: String,
}

pub fn uid() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
/// Nombre sin las carpetas.
pub fn base(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}
fn extension(name: &str) -> &str {
    base(name).rsplit_once('.').map_or("", |x| x.1)
}
fn is_jpeg(ext: &str) -> bool {
    ["jpg", "jpeg", "jpe", "jfif"].iter().any(|x| ext.eq_ignore_ascii_case(x))
}
pub fn is_archive(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pcs"))
}

impl Photo {
    pub fn file_name(&self) -> &str {
        base(&self.name)
    }
    pub fn extension(&self) -> String {
        extension(&self.name).to_uppercase()
    }
    pub fn jpeg(&self) -> bool {
        is_jpeg(extension(&self.name))
    }
    pub fn video(&self) -> bool {
        matches!(self.extension().as_str(), "MOV" | "MP4" | "AVI" | "MKV")
    }
    pub fn image(&self) -> bool {
        self.jpeg() || matches!(self.extension().as_str(), "PNG" | "BMP" | "TIF" | "TIFF" | "WEBP" | "GIF")
    }
    pub fn icon(&self) -> &'static str {
        if self.video() {
            "video"
        } else if self.image() {
            "image"
        } else {
            "file-text"
        }
    }
    pub fn duplicate(&self) -> bool {
        self.codec == "Duplicado"
    }
    pub fn weight(&self) -> String {
        format::bytes(self.size)
    }
    pub fn date(&self) -> String {
        if self.taken.is_empty() {
            format::date_time(self.modified)
        } else {
            self.taken.clone()
        }
    }
    pub fn dimensions(&self) -> String {
        if self.width > 0 {
            format!("{} × {}", self.width, self.height)
        } else {
            String::new()
        }
    }
    /// Exposición con el separador decimal del idioma.
    pub fn shot(&self) -> String {
        if lang() == Lang::En {
            self.shot.replace(',', ".")
        } else {
            self.shot.clone()
        }
    }
    pub fn packed_text(&self) -> String {
        if self.path.is_none() {
            format::bytes(self.packed)
        } else {
            self.extension()
        }
    }
    pub fn price(&self) -> String {
        if self.path.is_none() {
            format::ratio(self.packed, self.size)
        } else {
            String::new()
        }
    }
    pub fn codec_name(&self) -> &str {
        match self.codec.as_str() {
            "Neuronal" => CODEC_NEURAL.s(),
            "Original" => CODEC_ORIGINAL.s(),
            "Duplicado" => CODEC_DUPLICATE.s(),
            other => other,
        }
    }
    pub fn description(&self) -> String {
        if self.path.is_some() {
            self.extension()
        } else if self.before > 0 {
            RECODED_ONE.into()
        } else {
            self.codec_name().to_owned()
        }
    }
    /// `term` ya en minúsculas.
    pub fn matches(&self, term: &str) -> bool {
        let has = |s: &str| s.to_lowercase().contains(term);
        has(&self.name)
            || has(&self.camera)
            || has(&self.lens)
            || has(&self.shot())
            || has(self.codec_name())
            || has(&self.date())
            || self.before > 0 && has(RECODED_ONE.s())
    }
    pub fn from_item(e: &Value, previous: &[Arc<Photo>]) -> Photo {
        let text = |v: &Value| v.as_str().unwrap_or("").to_owned();
        let n = |v: &Value| v.as_u64().unwrap_or(0);
        let m = &e["meta"];
        let shared = e["thumbOf"].as_u64().and_then(|i| previous.get(i as usize)).and_then(|p| p.preview.clone());
        let preview = shared.or_else(|| {
            use base64::Engine;
            let s = e["thumb"].as_str().filter(|s| !s.is_empty())?;
            base64::engine::general_purpose::STANDARD.decode(s).ok().map(Arc::from)
        });
        let name = text(&e["name"]);
        Photo {
            uid: uid(),
            id: n(&e["id"]) as usize,
            key: name.to_uppercase(),
            name,
            path: None,
            size: n(&e["size"]),
            modified: e["mtime"].as_i64().unwrap_or(0),
            packed: n(&e["packed"]),
            before: n(&e["source"]),
            codec: text(&e["codec"]),
            camera: text(&m["camera"]),
            lens: text(&m["lens"]),
            shot: text(&m["shot"]),
            taken: text(&m["date"]),
            width: n(&m["width"]),
            height: n(&m["height"]),
            preview,
        }
    }
}

pub struct Found {
    pub items: Vec<Arc<Photo>>,
    pub skipped: usize,
    pub renamed: usize,
}
pub struct Rules {
    pub ignore_archives: bool,
    pub only_jpeg: bool,
}

#[cfg(windows)]
fn special(md: &std::fs::Metadata) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    let a = md.file_attributes();
    (a & 0x400 != 0, a & 0x4 != 0)
}
#[cfg(not(windows))]
fn special(md: &std::fs::Metadata) -> (bool, bool) {
    (md.file_type().is_symlink(), false)
}

struct Walk<'a> {
    rules: &'a Rules,
    cancel: &'a AtomicBool,
    known: HashSet<String>,
    names: HashSet<String>,
    folders: HashSet<String>,
    out: Found,
}
/// Windows y Mac no distinguen mayúsculas en los nombres.
fn fold(s: &str) -> String {
    s.to_lowercase()
}
impl Walk<'_> {
    fn register(&mut self, name: &str) {
        for (i, _) in name.match_indices('/') {
            self.folders.insert(fold(&name[..i]));
        }
    }
    /// Un nombre que no choque con otro fichero ni con una carpeta de la colección. En disco no cambia nada.
    fn free_name(&mut self, rel: &str) -> String {
        let (dir, last) = rel.rsplit_once('/').unwrap_or(("", rel));
        let mut prefix = String::new();
        for part in dir.split('/').filter(|p| !p.is_empty()) {
            let mut folder = format!("{prefix}{part}");
            let mut n = 2;
            while self.names.contains(&fold(&folder)) {
                folder = format!("{prefix}{part} ({n})");
                n += 1;
            }
            prefix = folder + "/";
        }
        let (stem, ext) = match last.rfind('.') {
            Some(i) if i > 0 => last.split_at(i),
            _ => (last, ""),
        };
        let mut result = format!("{prefix}{last}");
        let mut n = 2;
        while self.folders.contains(&fold(&result)) || !self.names.insert(fold(&result)) {
            result = format!("{prefix}{stem} ({n}){ext}");
            n += 1;
        }
        self.register(&result);
        self.out.renamed += (result != rel) as usize;
        result
    }
    fn add(&mut self, p: &Path, root: &Path, inside: bool) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        let err = |e: std::io::Error| format!("{} · {e}", p.display());
        let md = std::fs::symlink_metadata(p).map_err(err)?;
        let (link, system) = special(&md);
        if link {
            self.out.skipped += 1;
            return Ok(());
        }
        if md.is_dir() {
            let mut v = std::fs::read_dir(p)
                .and_then(|d| d.map(|e| e.map(|e| e.path())).collect::<Result<Vec<_>, _>>())
                .map_err(err)?;
            v.sort_by_cached_key(|p| fold(&p.to_string_lossy()));
            return v.iter().try_for_each(|c| self.add(c, root, true));
        }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = extension(&name).to_lowercase();
        let packed = matches!(ext.as_str(), "zip" | "rar" | "7z" | "pcs");
        // En Mac cada carpeta lleva un fichero oculto del Finder que no es del usuario.
        let finder = cfg!(target_os = "macos") && name == ".DS_Store";
        if inside && (self.rules.ignore_archives && packed || system || finder) {
            self.out.skipped += 1;
            return Ok(());
        }
        if !self.known.insert(fold(&p.to_string_lossy())) {
            return Ok(());
        }
        if self.rules.only_jpeg && !is_jpeg(&ext) {
            self.out.skipped += 1;
            return Ok(());
        }
        let rel = p.strip_prefix(root).map_err(|e| e.to_string())?;
        let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
        let name = self.free_name(&rel);
        let modified = md
            .modified()
            .ok()
            .map(|t| {
                t.duration_since(std::time::UNIX_EPOCH)
                    .map_or_else(|e| -(e.duration().as_nanos() as i64), |d| d.as_nanos() as i64)
            })
            .unwrap_or(0);
        self.out.items.push(Arc::new(Photo {
            uid: uid(),
            id: self.out.items.len(),
            key: name.to_uppercase(),
            name,
            path: Some(p.to_owned()),
            size: md.len(),
            modified,
            ..Default::default()
        }));
        Ok(())
    }
}

/// Lee ficheros y carpetas y los añade a los que ya había. Un error vacío indica que se canceló.
pub fn read(paths: &[PathBuf], existing: &[Arc<Photo>], rules: &Rules, cancel: &AtomicBool) -> Result<Found, String> {
    let mut w = Walk {
        rules,
        cancel,
        known: existing.iter().filter_map(|p| p.path.as_ref()).map(|p| fold(&p.to_string_lossy())).collect(),
        names: existing.iter().map(|p| fold(&p.name)).collect(),
        folders: HashSet::new(),
        out: Found { items: existing.to_vec(), skipped: 0, renamed: 0 },
    };
    existing.iter().for_each(|p| w.register(&p.name));
    for p in paths {
        let abs = std::path::absolute(p).map_err(|e| format!("{} · {e}", p.display()))?;
        let single = paths.len() == 1 && existing.is_empty() && abs.is_dir();
        let root = if single { abs.clone() } else { abs.parent().unwrap_or(&abs).to_owned() };
        w.add(&abs, &root, false)?;
    }
    if w.out.items.is_empty() {
        return Err(if rules.only_jpeg { i18n::NO_JPG } else { i18n::NO_FILES }.into());
    }
    Ok(w.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seleccion_con_nombres_repetidos() {
        let d = std::env::temp_dir().join(format!("pcs-sources-{}", std::process::id()));
        let file = |p: &str| {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        };
        ["a/uno.jpg", "a/dos.zip", "a/sub/tres.txt", "b/uno.jpg", "c/a"].into_iter().for_each(file);
        let stop = AtomicBool::new(false);
        let all = Rules { ignore_archives: true, only_jpeg: false };
        let names = |f: &Found| f.items.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        let r = read(&[d.join("a")], &[], &all, &stop).unwrap();
        assert_eq!((names(&r), r.skipped, r.renamed), (vec!["sub/tres.txt".into(), "uno.jpg".into()], 1, 0));
        // Los sueltos de otra carpeta se ajustan solo en la lista, y repetir una ruta no la duplica.
        let r = read(&[d.join("b/uno.jpg"), d.join("a/uno.jpg")], &r.items, &all, &stop).unwrap();
        assert_eq!((names(&r)[2].as_str(), r.items.len(), r.renamed), ("uno (2).jpg", 3, 1));
        // Una carpeta que se llama como un fichero ya añadido.
        let r = read(&[d.join("c/a"), d.join("a")], &[], &all, &stop).unwrap();
        assert_eq!(names(&r), ["a", "a (2)/sub/tres.txt", "a (2)/uno.jpg"]);
        let r = read(std::slice::from_ref(&d), &[], &Rules { ignore_archives: false, only_jpeg: true }, &stop).unwrap();
        assert_eq!((names(&r), r.skipped), (vec!["a/uno.jpg".into(), "b/uno.jpg".into()], 3));
        assert!(read(&[d.join("a/dos.zip")], &[], &all, &stop).is_ok());
        assert!(read(&[d.join("a/sub")], &[], &Rules { ignore_archives: true, only_jpeg: true }, &stop).is_err());
        stop.store(true, Ordering::Relaxed);
        assert_eq!(read(std::slice::from_ref(&d), &[], &all, &stop).err().unwrap(), "");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
