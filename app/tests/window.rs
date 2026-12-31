//! Recorre la ventana con el motor real y fotos generadas. Con PCS_SHOTS guarda una captura de cada
//! pantalla en esa carpeta.
mod common;
use common::*;
use egui::{Key, Modifiers};
use pcs_app::app::Action;
use pcs_app::collection::{Archive, Collection, Filter, Mode};
use pcs_app::dialogs::{self, Modal};
use pcs_app::i18n::{Lang, LANGS};
use pcs_app::jobs::{Op, Spec};
use pcs_app::photo::{uid, Photo};
use pcs_app::platform::Volume;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;

/// 20 000 fotos inventadas en 210 carpetas.
fn library() -> Collection {
    let items: Vec<_> = (0..20_000usize)
        .map(|i| {
            let name = format!("{}/Sesión {:02}/Foto {:03}.JPG", 2016 + i / 2000, i / 100 % 20, i % 100);
            Arc::new(Photo {
                uid: uid(),
                id: i,
                key: name.to_uppercase(),
                name,
                size: 8_000_000 + i as u64,
                packed: 6_000_000,
                codec: "Neuronal".into(),
                ..Default::default()
            })
        })
        .collect();
    let raw = items.iter().map(|p| p.size).sum();
    let a = Archive {
        path: "Viajes.pcs".into(),
        profile: "balanced".into(),
        size: 120_000_000_000,
        raw,
        converted: 0,
        part: 0,
        total: 0,
    };
    Collection::new(items, Mode::Read, Some(a))
}

#[test]
fn inicio_ajustes_y_carpetas() {
    let mut t = Tour::new(Lang::Es, SIZE);
    t.shot("inicio");
    assert!(!t.has("Versión 999.0.0 disponible"));
    t.app().prefs.latest = "999.0.0".into();
    t.settle();
    t.shot("version");
    t.click("Versión 999.0.0 disponible");
    assert!(t.app().modal.is_none());
    t.key(CTRL, Key::Comma);
    t.shot("ajustes");
    t.click("Buscar versiones nuevas");
    t.click("Guardar ajustes");
    assert!(!t.has("Versión 999.0.0 disponible") && t.app().prefs.latest == "999.0.0");
    t.key(CTRL, Key::Comma);
    // Cerrar con la X descarta los cambios sin guardar.
    t.click("Recordar los archivos recientes");
    t.click("Cerrar   ·   Esc");
    assert!(t.app().modal.is_none() && t.app().prefs.remember);
    t.click("Ajustes");
    t.click("Recordar los archivos recientes");
    t.click("Guardar ajustes");
    assert!(t.app().modal.is_none() && !t.app().prefs.remember);
    t.click("Compresión con pérdida");
    assert!(t.notice_text().contains("mismos metadatos"));
    t.key(NONE, Key::Escape);
    assert!(t.app().modal.is_none());
    t.resize(935.0, 603.0);
    t.shot("compacta");
    t.resize(795.0, 465.0);
    assert!(t.h.ctx.content_rect().height() > 615.0);
    t.shot("portatil");
    t.resize(SIZE[0], SIZE[1]);

    t.app().collection = Some(library());
    t.app().working = true;
    t.settle();
    let c = t.app().collection.as_ref().unwrap();
    assert_eq!((c.folders.len(), c.visible.len()), (211, 20_000));
    t.key(NONE, Key::End);
    assert!(t.has("Foto 099.JPG"));
    t.key(NONE, Key::Home);
    t.key(CTRL, Key::L);
    t.write("2019/Sesión 02");
    t.shot("carpetasBusqueda");
    t.key(NONE, Key::Enter);
    assert_eq!(t.app().collection.as_ref().unwrap().visible.len(), 100);
    t.key(NONE, Key::Escape);
    t.key(CTRL, Key::L);
    t.shot("carpetas");
    t.act(Action::Filter("2018".into()));
    assert_eq!(t.app().collection.as_ref().unwrap().targets().len(), 2000);
    t.key(CTRL, Key::F);
    t.write("\"Sesión 04\"");
    let c = t.app().collection.as_ref().unwrap();
    assert!(c.targets().len() == 100 && c.targets().iter().all(|p| p.name.starts_with("2018/Sesión 04/")));
    t.write("nada");
    t.click("Quitar filtros");
    assert_eq!(t.app().collection.as_ref().unwrap().visible.len(), 20_000);
    t.click("Inicio");
    assert!(!t.app().working && t.app().collection.is_some());
    t.shot("inicioLogo");
    t.click("Viajes.pcs");
    assert!(t.app().working);
}

fn samples(root: &Folder) -> PathBuf {
    let src = root.at("Ensayo 95");
    for (i, turn) in [1, 6, 8, 2, 1].into_iter().enumerate() {
        let i = i as u32;
        photo(&src.join(format!("foto {:02}.jpg", i + 1)), 1130 - 110 * i, 720 - 50 * i, 100, turn);
    }
    std::fs::write(src.join("notas.txt"), "Ensayo de escritorio").unwrap();
    src
}
fn same(a: &Path, b: &Path) {
    for f in std::fs::read_dir(b).unwrap() {
        let f = f.unwrap();
        assert!(
            std::fs::read(a.join(f.file_name())).unwrap() == std::fs::read(f.path()).unwrap(),
            "{:?}",
            f.file_name()
        );
    }
}

#[test]
fn coleccion_y_archivo() {
    let root = Folder::new("galería");
    let jpeg = root.at("Galería");
    for i in 0..17 {
        photo(&jpeg.join(format!("Imagen {:02}.jpg", i + 1)), 384 + i * 5, 215 + i * 3, 92, 0);
    }
    std::fs::copy(jpeg.join("Imagen 01.jpg"), jpeg.join("Imagen 18.jpg")).unwrap();
    let mut t = Tour::new(Lang::Es, SIZE);
    t.answer(&jpeg);
    t.click("Elegir carpeta");
    t.click("Imagen 02.jpg");
    t.shot("seleccion");
    t.click("Solo selección");
    assert_eq!(t.app().collection.as_ref().unwrap().items.len(), 1);
    t.key(CTRL, Key::Z);
    assert_eq!(t.app().collection.as_ref().unwrap().items.len(), 18);
    t.click("Recodificar");
    t.click("Lista");
    t.shot("lista");
    t.click("Cuadrícula");
    t.key(CTRL, Key::F);
    t.write("jpg");
    t.shot("busqueda");
    t.key(NONE, Key::Escape);
    let items = t.app().collection.as_ref().unwrap().items.clone();
    t.app().collection = Some(Collection::new(items, Mode::Copies, None));
    t.shot("copias");
    t.act(Action::Discard);
    assert!(t.app().collection.is_none());

    let file = root.at("Álbum.pcs");
    t.answer(&root.at("Galería"));
    t.key(Modifiers::COMMAND | Modifiers::SHIFT, Key::O);
    t.answer(&file);
    t.click("Crear archivo (18)…");
    assert!(t.notice_text().contains("Archivo creado y comprobado"), "{}", t.notice_text());
    t.click("Abrir archivo");
    assert!(t.app().collection.as_ref().unwrap().read_only());
    t.shot("archivo");
    t.click("Imagen 01.jpg");
    t.shot("detalle");
    t.key(NONE, Key::Space);
    t.shot("visor");
    t.key(NONE, Key::ArrowRight);
    assert!(matches!(&t.app().modal, Some(Modal::Lightbox(l)) if l.photo.name == "Imagen 02.jpg"));
    t.click("Ver foto completa");
    t.shot("foto");
    t.click("Volver al visor");
    t.key(NONE, Key::Escape);
    let chosen = |t: &mut Tour| t.app().collection.as_ref().unwrap().chosen().iter().map(|p| p.id).collect::<Vec<_>>();
    let first = chosen(&mut t);
    assert_eq!(first.len(), 1);
    // Otro clic la deselecciona, y con doble clic se abre y queda seleccionada, lo estuviera o no.
    t.click_photo("Imagen 01.jpg", 1);
    assert!(chosen(&mut t).is_empty() && t.has("Extraer todo…"));
    for _ in 0..2 {
        t.click_photo("Imagen 01.jpg", 2);
        assert!(matches!(&t.app().modal, Some(Modal::Lightbox(l)) if l.photo.name == "Imagen 01.jpg"));
        assert_eq!(chosen(&mut t), first);
        t.key(NONE, Key::Escape);
    }
    t.act(Action::Verify(file.clone()));
    t.shot("verificar");
    t.key(NONE, Key::Escape);
    t.key(NONE, Key::Escape);
    t.key(NONE, Key::Escape);
    t.shot("recientes");
    assert_eq!(t.app().prefs.recent.len(), 1);
    // Arrastrar un .pcs lo abre.
    t.h.input_mut().dropped_files.push(Arc::new(Dropped(file)));
    t.h.step();
    t.settle();
    assert!(t.app().working && t.app().collection.as_ref().unwrap().items.len() == 18);
    // La galería HTML.
    let html = root.at("galería.html");
    t.answer(&html);
    t.click("Exportar galería HTML…");
    assert!(t.notice_text().contains("Galería guardada") && std::fs::metadata(html).unwrap().len() > 50_000);
}
#[derive(Debug)]
struct Dropped(PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err(String::new())
    }
}

#[test]
fn filtros_y_comparador() {
    let root = Folder::new("comparador");
    let src = samples(&root);
    let mut t = Tour::new(Lang::Es, SIZE);
    t.h.input_mut().dropped_files.push(Arc::new(Dropped(src.clone())));
    t.h.step();
    t.settle();
    t.click("JPG  5");
    t.shot("filtro");
    t.resize(795.0, 465.0);
    t.shot("filtroCompacto");
    t.resize(SIZE[0], SIZE[1]);
    t.click("Solo visibles");
    assert_eq!(t.app().collection.as_ref().unwrap().items.len(), 5);
    t.click("Deshacer");
    assert_eq!(t.app().collection.as_ref().unwrap().items.len(), 6);
    let first = t.app().collection.as_ref().unwrap().example().unwrap();
    t.act(Action::Compare(first));
    let canvas = |t: &mut Tour, f: &dyn Fn(&mut dialogs::Compare)| {
        let Some(Modal::Compare(c)) = &mut t.app().modal else { panic!("no hay comparador") };
        f(c);
        while matches!(&t.app().modal, Some(Modal::Compare(c)) if c.computing()) {
            t.h.step();
        }
        t.settle();
    };
    t.shot("comparar");
    canvas(&mut t, &|c| {
        c.canvas.pixels(2.0);
        c.canvas.divide(0.27);
    });
    t.shot("comparar200");
    t.click("Cambios ×8");
    canvas(&mut t, &|_| ());
    canvas(&mut t, &|c| assert!(c.canvas.showing_difference));
    t.shot("cambios");
    t.click("Volver al divisor");
    canvas(&mut t, &|c| assert!(!c.canvas.showing_difference && c.canvas.status().contains("200")));
    t.click("Ajustar");
    t.click("Centrar divisor");
    t.shot("compararCompleta");
    t.key(NONE, Key::Escape);
    // Una foto que no se puede recodificar mejor se conserva.
    photo(&root.at("suelta.jpg"), 300, 200, 40, 0);
    t.answer(&root.at("suelta.jpg"));
    t.key(CTRL, Key::N);
    let first = t_first(&mut t);
    t.act(Action::Lightbox(first));
    t.click("Comparar con JPG recodificado");
    assert!(t.notice_text().contains("Se conservará el original"), "{}", t.notice_text());
}
fn t_first(t: &mut Tour) -> Arc<Photo> {
    t.app().collection.as_ref().unwrap().items[0].clone()
}

#[test]
fn crear_extraer_y_comparar() {
    let root = Folder::new("motor");
    let src = samples(&root);
    let mut t = Tour::new(Lang::Es, SIZE);
    t.answer(&src);
    t.click("Elegir carpeta");
    t.app().fake_volume = Some(Volume { free: 1_000_000, fat: false });
    let vault = root.at("ensayo.pcs");
    t.answer(&vault);
    t.click("Crear archivo (6)…");
    t.shot("espacio");
    t.click("Continuar aquí");
    t.shot("resultado");
    let text = t.notice_text();
    assert!(
        text.contains("Creación  ") && text.contains("Comprobación rápida  ") && text.contains("Sin pérdida"),
        "{text}"
    );
    t.click("Listo");
    t.act(Action::Open(vault.clone(), None));
    t.click("Verificar integridad…");
    t.click("Comprobación rápida");
    assert!(t.notice_text().contains("Bloques intactos"));
    t.click("Verificación completa");
    assert!(t.notice_text().contains("Verificación completa superada"));
    t.click("Listo");
    let out = root.at("extraído");
    std::fs::create_dir(&out).unwrap();
    for shot in [None, Some("reanudar")] {
        t.answer(&out);
        t.click("Extraer todo…");
        shot.iter().for_each(|s| t.shot(s));
        assert!(t.notice_text().contains("Extracción completada"), "{}", t.notice_text());
        t.click("Listo");
    }
    same(&out, &src);

    // Cada tamaño de miniatura, elegido en el panel.
    for (from, to, side) in [
        ("Mediano (480p)", "Sin", 0),
        ("Sin", "Pequeño (360p)", 360),
        ("Pequeño (360p)", "Grande (720p)", 720),
        ("Grande (720p)", "Mediano (480p)", 480),
    ] {
        t.answer(&src);
        t.act(Action::PickSource { folder: true, fresh: true, copies: false });
        t.click(from);
        if side == 0 {
            t.shot("miniaturas");
        }
        t.click(to);
        assert!(t.app().prefs.thumbnails == side && t.has(to));
        let file = root.at(&format!("miniaturas {side}.pcs"));
        t.answer(&file);
        t.click("Crear archivo (6)…");
        t.click("Listo");
        t.act(Action::Open(file, None));
        let items = t.app().collection.as_ref().unwrap().items.clone();
        let saved: Vec<_> = items.iter().filter_map(|p| p.preview.as_ref()).collect();
        assert_eq!(saved.len(), if side == 0 { 0 } else { 5 });
        // Las fotos miden de 1130 a 690 píxeles, y no se amplían.
        for (i, b) in saved.into_iter().enumerate() {
            let im = pcs_app::pixels::full(b).unwrap();
            assert_eq!(im.width().max(im.height()), side.min(1130 - 110 * i as u32));
        }
    }

    // Copias sueltas y archivo recodificado. Lo extraído es idéntico a las copias.
    let copies = root.at("copias");
    std::fs::create_dir(&copies).unwrap();
    t.answer(&src);
    t.act(Action::PickSource { folder: true, fresh: true, copies: true });
    assert_eq!(t.app().collection.as_ref().unwrap().items.len(), 5);
    t.answer(&copies);
    t.click("Guardar copias (5)…");
    assert!(t.notice_text().contains("Copias guardadas"));
    t.click("Listo");
    t.answer(&src);
    t.act(Action::PickSource { folder: true, fresh: true, copies: false });
    t.click("Recodificar");
    let reduced = root.at("recodificado.pcs");
    t.answer(&reduced);
    t.click("Crear archivo (6)…");
    t.shot("resultado95");
    assert!(t.notice_text().contains("JPEG recodificados. El resto"), "{}", t.notice_text());
    t.click("Abrir archivo");
    let small = root.at("reducidas");
    std::fs::create_dir(&small).unwrap();
    t.answer(&small);
    t.click("Extraer todo…");
    t.click("Listo");
    same(&small, &copies);
    t.answer(&src);
    t.click("Comparar con una carpeta…");
    t.shot("coinciden");
    assert!(t.notice_text().contains("Todo coincide"));
    t.click("Listo");
    t.answer(&small);
    t.click("Comparar con una carpeta…");
    t.shot("comparacion");
    let text = t.notice_text();
    assert!(
        text.contains("Se reconoce todo el contenido") && text.contains("foto 01.jpg · Copia recodificada"),
        "{text}"
    );
    t.click("Revisar en la colección");
    assert_eq!(t.app().collection.as_ref().unwrap().filter, Filter::Review);
    assert_eq!(t.app().collection.as_ref().unwrap().visible.len(), 5);
}

#[test]
fn lotes_y_contrasena() {
    let root = Folder::new("lotes");
    let src = samples(&root);
    let mut t = Tour::new(Lang::Es, SIZE);
    t.answer(&src);
    t.click("Elegir carpeta");
    t.click("Recodificar");
    t.click("Crear por lotes…");
    t.shot("lotes");
    t.write("0");
    assert!(t.app().modal.is_some());
    t.key(CTRL, Key::A);
    t.write("3");
    let parts = root.at("lotes");
    std::fs::create_dir(&parts).unwrap();
    t.answer(&parts);
    t.click("Elegir carpeta para los lotes recodificados…");
    t.shot("resultadoLotes");
    assert!(t.notice_text().contains("2 lotes"), "{}", t.notice_text());
    // En otro idioma se sigue la misma serie, sin duplicarla.
    t.click("Listo");
    t.act(Action::Language(Some(Lang::En)));
    t.app().start_batches(&parts, 3);
    t.settle();
    assert!(t.notice_text().contains("Already verified at the destination  6"), "{}", t.notice_text());
    t.act(Action::Language(Some(Lang::Es)));
    assert_eq!(std::fs::read_dir(&parts).unwrap().count(), 2);
    t.act(Action::Open(parts.join("Lote 0002.pcs"), None));
    let a = t.app().collection.as_ref().unwrap().archive.clone().unwrap();
    assert_eq!((a.part, a.total, a.profile.as_str()), (2, 2, "rapid"));
    t.shot("archivoLote");

    t.answer(&src);
    t.act(Action::PickSource { folder: true, fresh: true, copies: false });
    t.click("Proteger con contraseña");
    let locked = root.at("privado.pcs");
    t.answer(&locked);
    t.click("Crear archivo (6)…");
    t.shot("proteger");
    t.click("Cifrar y crear");
    t.shot("claveVacia");
    t.write("prueba 🔐");
    t.key(NONE, Key::Tab);
    t.write("prueba");
    t.shot("confirmarClave");
    t.key(NONE, Key::Enter);
    assert!(!locked.exists() && t.has("Las contraseñas no coinciden."));
    t.write("prueba 🔐");
    t.key(NONE, Key::Enter);
    assert!(t.notice_text().contains("Protegido con contraseña"), "{}", t.notice_text());
    t.click("Abrir archivo");
    t.shot("desbloquear");
    t.write("incorrecta");
    t.click("Desbloquear");
    assert!(matches!(t.app().modal, Some(Modal::Password(_))) && !t.app().collection.as_ref().unwrap().read_only());
    t.shot("claveIncorrecta");
    t.write("prueba 🔐");
    t.key(NONE, Key::Enter);
    assert!(t.app().collection.as_ref().unwrap().password.is_some());
    t.act(Action::Run(Spec::new(Op::Full, locked)));
    assert!(t.notice_text().contains("superada"), "{}", t.notice_text());
    t.click("Listo");
    t.key(NONE, Key::Escape);
    assert!(t.app().collection.is_none(), "un archivo protegido se cierra al volver a Inicio");
}

#[test]
fn pausar_cancelar_y_cerrar() {
    let root = Folder::new("pausa");
    let src = root.at("Fotos");
    for i in 0..40 {
        photo(&src.join(format!("foto {i:02}.jpg")), 1400 + i, 900, 96, 0);
    }
    let mut t = Tour::new(Lang::Es, SIZE);
    // Con un hilo da tiempo a pausar.
    t.app().prefs.threads = 1;
    t.answer(&src);
    t.click("Elegir carpeta");
    let file = root.at("cancelado.pcs");
    t.answer(&file);
    t.app().act(Action::Create);
    for _ in 0..6000 {
        t.h.step();
        if t.app().job.as_ref().is_none_or(|j| j.fraction > 0.1) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    t.app().act(Action::Pause);
    for _ in 0..12 {
        t.h.step();
    }
    let job = t.app().job.as_ref().expect("sigue en marcha");
    assert!(job.paused && job.time() == "En pausa");
    t.shot_busy("progreso");
    t.app().act(Action::Pause);
    t.h.step();
    assert!(!t.app().job.as_ref().unwrap().paused);
    t.app().act(Action::Cancel);
    t.settle();
    assert!(matches!(&t.app().status, pcs_app::app::Status::Note(s) if s == "Operación cancelada"));
    assert!(t.app().modal.is_none() && !file.exists());
}

/// Ningún idioma deja textos sin sitio: se revisan mirando las capturas.
#[test]
fn todos_los_idiomas() {
    let root = Folder::new("idiomas");
    let src = samples(&root);
    for (lang, code, _) in LANGS {
        let mut t = Tour::new(lang, [935.0, 700.0]);
        t.shot(&format!("{code}-inicio"));
        t.key(CTRL, Key::Comma);
        t.shot(&format!("{code}-ajustes"));
        t.key(NONE, Key::Escape);
        t.app().prefs.latest = "999.0.0".into();
        t.answer(&src);
        t.act(Action::PickSource { folder: true, fresh: true, copies: false });
        t.app().collection.as_mut().unwrap().recode = true;
        t.app().collection.as_mut().unwrap().click(0, NONE);
        t.shot(&format!("{code}-crear"));
        t.act(Action::Batches(None));
        t.shot(&format!("{code}-lotes"));
        t.key(NONE, Key::Escape);
        let first = t_first(&mut t);
        t.act(Action::Compare(first));
        t.shot(&format!("{code}-comparar"));
        t.key(NONE, Key::Escape);
        let file = root.at(&format!("{code}.pcs"));
        t.answer(&file);
        t.act(Action::Create);
        t.shot(&format!("{code}-resultado"));
        let open = pcs_app::i18n::OPEN_ARCHIVE.s();
        t.click(open);
        t.shot(&format!("{code}-archivo"));
    }
}

/// Hace las imágenes de docs/images: `PCS_PHOTOS` es la carpeta de fotos y `PCS_SHOTS`, el destino.
#[test]
#[ignore = "necesita una carpeta de fotos"]
fn imagenes_del_readme() {
    let photos = PathBuf::from(std::env::var_os("PCS_PHOTOS").expect("falta PCS_PHOTOS"));
    let root = Folder::new("imágenes");
    let mut t = Tour::new(Lang::En, SIZE);
    t.app().prefs.threads = 16;
    t.shot("home");
    t.answer(&photos);
    t.click("Choose folder");
    t.shot("collection");
    let cat = t.app().collection.as_ref().unwrap().items.iter().find(|p| p.name.starts_with("Cat")).unwrap().clone();
    t.act(Action::Compare(cat));
    if let Some(Modal::Compare(c)) = &mut t.app().modal {
        c.canvas.pixels(1.0);
        c.canvas.look(0.66, 0.3);
        c.canvas.divide(0.5);
    }
    t.shot("compare");
    t.key(NONE, Key::Escape);
    let file = root.at("Spring trip.pcs");
    t.answer(&file);
    t.click("Create archive (16)…");
    t.click("Open archive");
    t.click("Quiet river.jpg");
    t.shot("archive");
}
