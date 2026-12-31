//! Pregunta a GitHub si hay una versión más nueva, como mucho cada 12 horas. Es la única conexión del
//! programa y se puede desactivar en Ajustes.
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Lleva a la página de la última versión, `…/releases/tag/vX.Y.Z`. No es la API, que admite 60 consultas
/// por hora y dirección: en una red compartida se agotan.
pub const LATEST: &str = "https://github.com/Vancete/PhotoColdStorage/releases/latest";
const INTERVAL: i64 = 12 * 3600;

/// Ha pasado bastante tiempo desde la última consulta, o el reloj se ha atrasado.
pub fn due(last: i64, now: i64) -> bool {
    !(0..INTERVAL).contains(&(now - last))
}

/// La última versión publicada. No llega nada si no se puede consultar.
pub fn check(ctx: &egui::Context) -> Receiver<String> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let version = latest();
        if let Some(v) = version {
            let _ = tx.send(v);
        }
        drop(tx);
        ctx.request_repaint();
    });
    rx
}
fn latest() -> Option<String> {
    let web = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).user_agent("PhotoColdStorage").build();
    version_of(web.head(LATEST).call().ok()?.get_url())
}
fn version_of(url: &str) -> Option<String> {
    let tag = url.split_once("/releases/tag/")?.1.trim_start_matches('v');
    parts(tag).map(|_| tag.to_owned())
}
fn parts(v: &str) -> Option<Vec<u32>> {
    v.split('.').map(|n| n.parse().ok()).collect()
}
/// `a` es posterior a `b`: 1.10.0 > 1.9.2.
pub fn newer(a: &str, b: &str) -> bool {
    parts(a).zip(parts(b)).is_some_and(|(a, b)| a > b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versiones() {
        let page = |tag: &str| version_of(&format!("https://github.com/Vancete/PhotoColdStorage/releases{tag}"));
        assert_eq!(page("/tag/v0.7.2").as_deref(), Some("0.7.2"));
        // Sin nada publicado se queda en la lista.
        assert_eq!((page(""), page("/tag/"), page("/tag/nightly")), (None, None, None));
        assert!(newer("0.7.10", "0.7.9") && newer("1.0.0", "0.9.9"));
        assert!(!newer("0.7.1", "0.7.1") && !newer("0.7.0", "0.7.1") && !newer("", "0.7.1"));
        assert!(due(0, 1_800_000_000) && !due(100, 101) && due(100, 100 + INTERVAL) && due(200, 100));
    }

    #[test]
    #[ignore = "necesita conexión"]
    fn la_publicada() {
        let v = latest().expect("sin respuesta");
        assert!(!newer("0.7.0", &v), "{v}");
        println!("publicada: {v}");
    }
}
