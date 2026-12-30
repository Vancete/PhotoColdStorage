#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Un solo ejecutable: sin argumentos abre la ventana y con `--bridge` es el motor de compresión.
use pcs_app::app::{App, Launch};
use pcs_app::{art, i18n, prefs::Prefs, shell};
use std::path::PathBuf;

fn main() -> eframe::Result {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let text: Vec<_> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    // En el paquete de Mac, `pcs-cli` es un enlace a este mismo programa.
    let console = cfg!(unix) && std::env::args_os().next().is_some_and(|a| PathBuf::from(a).ends_with("pcs-cli"));
    if console || text.first().map(String::as_str) == Some("--bridge") {
        astra::cli::main();
        return Ok(());
    }
    let prefs = Prefs::load();
    i18n::set(prefs.lang());
    if text == ["--refresh-explorer"] {
        let ok = shell::upgrade().is_ok() && shell::installed();
        std::process::exit(!ok as i32);
    }
    // Lo que se marca en el instalador.
    if text == ["--add-menu"] {
        std::process::exit(shell::set_menu(true).is_err() as i32);
    }
    if text == ["--add-icon"] {
        std::process::exit(shell::set_icon(true).is_err() as i32);
    }
    // Quitar el menú y el icono al desinstalar.
    if text == ["--remove-explorer"] {
        let ok = (!shell::installed() || shell::set_menu(false).is_ok()) && shell::set_icon(false).is_ok();
        std::process::exit(!ok as i32);
    }
    let mut note = shell::upgrade().err().map(|e| i18n::MENU_UPGRADE_FAILED.f(&[&e]));
    let paths = match text.as_slice() {
        [flag, key, len] if flag == "--pcs-selection" => shell::selection(key, len).unwrap_or_else(|e| {
            note = Some(e);
            vec![]
        }),
        _ => args.into_iter().map(PathBuf::from).filter(|p| p.exists()).collect(),
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("Photo Cold Storage")
        .with_app_id("PhotoColdStorage")
        // En Mac vale el del paquete, que lleva los márgenes del sistema.
        .with_icon(if cfg!(target_os = "macos") { Default::default() } else { art::window_icon() })
        .with_inner_size([1205.0, 771.0])
        .with_min_inner_size([755.0, 445.0])
        .with_clamp_size_to_monitor_size(true);
    let options = eframe::NativeOptions { viewport, centered: true, persist_window: false, ..Default::default() };
    let create: eframe::AppCreator =
        Box::new(|cc| Ok(Box::new(App::new(cc, Launch { prefs, paths, note, testing: false }))));
    #[cfg(target_os = "macos")]
    {
        use winit::event_loop::{ControlFlow, EventLoop};
        let events = EventLoop::<eframe::UserEvent>::with_user_event().build()?;
        events.set_control_flow(ControlFlow::Poll);
        pcs_app::finder::listen();
        let mut app = eframe::create_native("PhotoColdStorage", options, create, &events);
        Ok(events.run_app(&mut app)?)
    }
    #[cfg(not(target_os = "macos"))]
    eframe::run_native("PhotoColdStorage", options, create)
}
