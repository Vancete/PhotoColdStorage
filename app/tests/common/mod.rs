//! Fotos generadas y una ventana que se maneja como lo haría una persona.
#![allow(dead_code)]
use egui::{Event, Key, Modifiers};
use egui_kittest::{kittest::Queryable, Harness};
use image::{codecs::jpeg::JpegEncoder, ExtendedColorType, ImageEncoder};
use pcs_app::app::{Action, App, Launch};
use pcs_app::i18n::{self, Lang};
use pcs_app::prefs::Prefs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Fabricante, modelo y orientación.
fn exif(turn: u16) -> Vec<u8> {
    let (make, model) = (b"Astra\0".as_slice(), "Cámara de ensayo\0".as_bytes());
    let mut b = b"II*\0\x08\0\0\0\x03\0".to_vec();
    let data = 8 + 2 + 36 + 4;
    let mut entry = |tag: u16, kind: u16, n: u32, value: [u8; 4]| {
        b.extend(tag.to_le_bytes());
        b.extend(kind.to_le_bytes());
        b.extend(n.to_le_bytes());
        b.extend(value);
    };
    entry(271, 2, make.len() as u32, (data as u32).to_le_bytes());
    entry(272, 2, model.len() as u32, (data as u32 + make.len() as u32).to_le_bytes());
    entry(274, 3, 1, (turn as u32).to_le_bytes());
    b.extend([0; 4]);
    b.extend(make);
    b.extend(model);
    b
}
/// Ondas de color con algo de ruido, siempre iguales.
pub fn photo(path: &Path, w: u32, h: u32, quality: u8, turn: u16) {
    let mut seed = 0x2545_f491_4f6c_dd1du64 ^ w as u64;
    let mut noise = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % 1000) as f32 / 1000.0 + ((seed >> 20) % 1000) as f32 / 1000.0 - 1.0
    };
    let mut px = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                let v = 127.0 + 86.0 * (x as f32 / 17.0 + c as f32).sin() * (y as f32 / 23.0 - c as f32).cos();
                px.push((v + 14.0 * noise()).clamp(0.0, 255.0) as u8);
            }
        }
    }
    let mut out = vec![];
    let mut e = JpegEncoder::new_with_quality(&mut out, quality);
    if turn > 0 {
        e.set_exif_metadata(exif(turn)).unwrap();
    }
    e.write_image(&px, w, h, ExtendedColorType::Rgb8).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, out).unwrap();
}

pub struct Folder(pub PathBuf);
impl Folder {
    pub fn new(name: &str) -> Folder {
        let p = std::env::temp_dir().join(format!("PCS ensayo {name} {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Folder(p)
    }
    pub fn at(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Tour {
    pub h: Harness<'static, App>,
    shots: Option<PathBuf>,
    /// El idioma es común a todo el proceso.
    _one: MutexGuard<'static, ()>,
}
static ONE: Mutex<()> = Mutex::new(());
/// Tamaño de las capturas de referencia.
pub const SIZE: [f32; 2] = [1205.0, 763.0];

impl Tour {
    pub fn new(lang: Lang, size: [f32; 2]) -> Tour {
        let one = ONE.lock().unwrap_or_else(|p| p.into_inner());
        pcs_app::engine::set_program(env!("CARGO_BIN_EXE_PhotoColdStorage").into());
        let code = i18n::LANGS.iter().find(|l| l.0 == lang).unwrap().1;
        let prefs = Prefs { language: code.into(), threads: 4, ..Prefs::default() };
        let shots = std::env::var_os("PCS_SHOTS").map(PathBuf::from);
        let ppp = std::env::var("PCS_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1.0);
        let h = Harness::builder()
            .with_size(size)
            .with_pixels_per_point(ppp)
            .with_max_steps(400)
            .build_eframe(|cc| App::new(cc, Launch { prefs, paths: vec![], note: None, testing: true }));
        let mut t = Tour { h, shots, _one: one };
        t.settle();
        t
    }
    pub fn app(&mut self) -> &mut App {
        self.h.state_mut()
    }
    /// Espera a que terminen el motor, las miniaturas y las animaciones.
    pub fn settle(&mut self) {
        let start = Instant::now();
        let mut calm = 0;
        while calm < 14 {
            self.h.step();
            calm = if self.h.state().idle() { calm + 1 } else { 0 };
            if calm == 0 {
                std::thread::sleep(Duration::from_millis(3));
            }
            assert!(start.elapsed() < Duration::from_secs(120), "la ventana no termina");
        }
    }
    pub fn shot(&mut self, name: &str) {
        self.h.remove_cursor();
        self.settle();
        if let Some(d) = &self.shots {
            std::fs::create_dir_all(d).unwrap();
            self.h.render().unwrap().save(d.join(format!("{name}.png"))).unwrap();
        }
    }
    /// Captura sin esperar a que termine la operación en curso.
    pub fn shot_busy(&mut self, name: &str) {
        self.h.remove_cursor();
        (0..4).for_each(|_| self.h.step());
        if let Some(d) = &self.shots {
            self.h.render().unwrap().save(d.join(format!("{name}.png"))).unwrap();
        }
    }
    pub fn act(&mut self, a: Action) {
        self.app().act(a);
        self.h.step();
        self.settle();
    }
    /// Elige una ruta en el siguiente diálogo de ficheros.
    pub fn answer(&mut self, path: &Path) {
        self.app().answers.push_back(vec![path.to_owned()]);
    }
    pub fn has(&self, label: &str) -> bool {
        self.h.query_all_by_label(label).next().is_some()
    }
    pub fn click(&mut self, label: &str) {
        {
            let n = self.h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no se ve «{label}»"));
            n.click();
        }
        self.h.step();
        self.settle();
    }
    /// Uno o dos clics seguidos en una miniatura. Su nombre también puede estar en el resumen.
    pub fn click_photo(&mut self, name: &str, times: u8) {
        let pos = self.h.get_by_role_and_label(egui::accesskit::Role::Button, name).rect().center();
        self.h.event(Event::PointerMoved(pos));
        self.h.step();
        // Cada clic en un solo fotograma, que dura un cuarto de segundo: con más ya no serían un doble clic.
        for _ in 0..times {
            for pressed in [true, false] {
                let (button, modifiers) = (egui::PointerButton::Primary, Modifiers::NONE);
                self.h.input_mut().events.push(Event::PointerButton { pos, button, pressed, modifiers });
            }
            self.h.step();
        }
        self.settle();
    }
    pub fn write(&mut self, s: &str) {
        self.h.event(Event::Text(s.into()));
        self.settle();
    }
    pub fn key(&mut self, m: Modifiers, k: Key) {
        self.h.key_press_modifiers(m, k);
        self.settle();
    }
    /// Medidas de la ventana sin contar la reducción que haga la propia aplicación.
    pub fn resize(&mut self, w: f32, h: f32) {
        for _ in 0..6 {
            let zoom = self.h.ctx.zoom_factor();
            self.h.set_size(egui::vec2(w, h) / zoom);
            self.h.step();
        }
        self.settle();
    }
    pub fn notice(&self) -> &pcs_app::dialogs::Notice {
        match &self.h.state().modal {
            Some(pcs_app::dialogs::Modal::Notice(n)) => n,
            _ => panic!("no hay ningún aviso"),
        }
    }
    /// Todo lo escrito en el aviso.
    pub fn notice_text(&self) -> String {
        let n = self.notice();
        let mut s = format!("{}\n{}\n", n.title, n.message);
        for i in &n.items {
            match i {
                pcs_app::dialogs::Item::Line(l, ..) => s += &format!("{l}\n"),
                pcs_app::dialogs::Item::Button(l, ..) => s += &format!("[{l}]\n"),
                pcs_app::dialogs::Item::Badges(b) => s += &format!("{}\n", b.join(" ")),
                pcs_app::dialogs::Item::Differences(d) => {
                    d.iter().for_each(|d| s += &format!("{} · {}\n", d.name, d.label()));
                }
            }
        }
        s
    }
}
