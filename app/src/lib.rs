//! Photo Cold Storage: la ventana. El motor de compresión es la biblioteca `astra`.
pub mod app;
pub mod art;
pub mod collection;
pub mod dialogs;
pub mod engine;
#[cfg(target_os = "macos")]
pub mod finder;
pub mod format;
mod home;
pub mod i18n;
pub mod icons;
pub mod jobs;
pub mod photo;
pub mod pixels;
pub mod platform;
pub mod prefs;
pub mod shell;
pub mod theme;
pub mod thumbs;
pub mod ui;
pub mod update;
pub mod viewer;

/// Las pruebas que cambian el idioma se turnan.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}
