//! Preferencias en un fichero propio del usuario. Nunca incluyen contraseñas.
use crate::i18n::{self, Lang};
use crate::update;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "PascalCase")]
pub struct Recent {
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    /// Segundos desde 1970. Las versiones de prueba guardaban un texto, que se ignora.
    #[serde(default, deserialize_with = "seconds")]
    pub seen: i64,
}
fn seconds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Number(n) => n.as_i64().unwrap_or(0),
        serde_json::Value::String(s) => chrono::DateTime::parse_from_rfc3339(&s).map_or(0, |d| d.timestamp()),
        _ => 0,
    })
}

/// Lados mayores de las miniaturas que se pueden guardar, en píxeles. Con 0 no se guardan.
pub const THUMBNAIL_SIDES: [u32; 4] = [0, 360, 480, 720];

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Prefs {
    pub recent: Vec<Recent>,
    pub thumbnails: u32,
    /// En la 0.7.0 solo se podían quitar.
    #[serde(skip_serializing)]
    pub preview: Option<bool>,
    pub remember: bool,
    pub ignore_archives: bool,
    pub threads: usize,
    /// Código del idioma elegido. Vacío para usar el del sistema.
    pub language: String,
    /// Preguntar a GitHub si hay una versión nueva, cuándo se hizo y cuál era la última.
    pub check_updates: bool,
    pub update_checked: i64,
    pub latest: String,
    #[serde(skip)]
    pub file: Option<PathBuf>,
}
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 64)
}
impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            recent: vec![],
            thumbnails: 480,
            preview: None,
            remember: true,
            ignore_archives: true,
            threads: cores().min(16),
            language: String::new(),
            check_updates: true,
            update_checked: 0,
            latest: String::new(),
            file: None,
        }
    }
}

/// Carpeta de datos de la aplicación para este usuario.
pub fn data_dir() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        var("LOCALAPPDATA").map(|p| p.join("PhotoColdStorage"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|p| p.join("Library/Application Support/PhotoColdStorage"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|p| p.join(".config"))).map(|p| p.join("photocoldstorage"))
    }
}

impl Prefs {
    /// Las del usuario. Un fichero ausente o ilegible equivale a las preferencias iniciales.
    pub fn load() -> Prefs {
        data_dir().map_or_else(Prefs::default, |d| Prefs::read(&d.join("preferences.json")))
    }
    pub fn read(file: &Path) -> Prefs {
        let mut p: Prefs = std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        p.threads = p.threads.clamp(1, cores());
        if p.preview.take() == Some(false) {
            p.thumbnails = 0;
        } else if !THUMBNAIL_SIDES.contains(&p.thumbnails) {
            p.thumbnails = Prefs::default().thumbnails;
        }
        p.recent.truncate(12);
        p.file = Some(file.to_owned());
        p
    }
    pub fn save(&self) {
        let Some(file) = &self.file else { return };
        let write = || -> std::io::Result<()> {
            if let Some(d) = file.parent() {
                std::fs::create_dir_all(d)?;
            }
            let temp = file.with_extension(format!("{}.tmp", std::process::id()));
            std::fs::write(&temp, serde_json::to_vec(self)?)?;
            std::fs::rename(&temp, file)
        };
        let _ = write();
    }
    pub fn lang(&self) -> Lang {
        i18n::parse(&self.language).unwrap_or_else(i18n::system)
    }
    /// La versión publicada, si es más nueva que esta.
    pub fn update(&self) -> Option<&str> {
        (self.check_updates && update::newer(&self.latest, update::CURRENT)).then_some(self.latest.as_str())
    }
    pub fn remember(&mut self, path: &Path, size: u64, files: u64) {
        if !self.remember {
            return;
        }
        let same = |p: &Path| {
            if cfg!(target_os = "linux") {
                p == path
            } else {
                p.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase()
            }
        };
        self.recent.retain(|r| !same(&r.path));
        self.recent.insert(0, Recent { path: path.to_owned(), size, files, seen: chrono::Utc::now().timestamp() });
        self.recent.truncate(12);
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lee_las_de_la_version_anterior() {
        let d = std::env::temp_dir().join(format!("pcs-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("preferences.json");
        std::fs::write(&f, r#"{"Recent":[{"Path":"C:\\a\\b.pcs","Size":12,"Files":3,"Seen":"2026-12-30T15:46:10.1234567+01:00"}],"Preview":true,"IncludeModel":false,"Remember":true,"IgnoreArchives":false,"Threads":2,"Mode":"dense"}"#).unwrap();
        let mut p = Prefs::read(&f);
        assert_eq!(
            (p.recent[0].files, p.recent[0].seen, p.ignore_archives, p.check_updates),
            (3, 1_798_641_970, false, true)
        );
        assert_eq!(p.update(), None);
        p.latest = "999.0.0".into();
        assert_eq!(p.update(), Some("999.0.0"));
        p.check_updates = false;
        assert_eq!(p.update(), None);
        p.language = "it".into();
        p.remember(Path::new("C:\\A\\B.pcs"), 20, 4);
        let q = Prefs::read(&f);
        assert_eq!(q, p);
        assert_eq!(q.lang(), Lang::It);
        assert_eq!(q.recent.len(), if cfg!(target_os = "linux") { 2 } else { 1 });
        for (saved, side) in [
            (r#"{"Preview":false}"#, 0),
            (r#"{"Preview":true}"#, 480),
            (r#"{"Thumbnails":720}"#, 720),
            (r#"{"Thumbnails":500}"#, 480),
        ] {
            std::fs::write(&f, saved).unwrap();
            assert_eq!(Prefs::read(&f).thumbnails, side, "{saved}");
        }
        std::fs::write(&f, "{").unwrap();
        assert_eq!(Prefs::read(&f).threads, Prefs::default().threads);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
