//! Avance, avisos y cancelacion de una operacion larga, compartidos entre el motor y quien la lanza.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Texto del error que devuelve una operacion cancelada.
pub const CANCELED: &str = "cancelado";

pub enum Event<'a> {
    /// Una unidad completa de la creación por lotes.
    Batch { part: usize, total: usize, phase: &'static str },
    /// Empieza el analisis de estos ficheros.
    Scan { files: usize },
    /// Empieza el trabajo de verdad: fotos JPEG, grupos de camara y ficheros de otro tipo.
    Work { jpeg: usize, groups: usize, other: usize },
    /// Un fichero terminado, o fallido.
    File { name: &'a str, size: u64, packed: u64, error: Option<&'a str> },
    /// Solo falta cerrar el archivo.
    Closing,
}

type Sink = Box<dyn Fn(Event) + Send + Sync>;

pub struct Job {
    pub password: Option<zeroize::Zeroizing<String>>,
    stop: AtomicBool,
    paused: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
    sink: Sink,
    /// Se llama al empezar cada hilo de trabajo (por ejemplo, para bajar su prioridad).
    pub on_thread: Option<fn()>,
}

impl Job {
    pub fn new(sink: impl Fn(Event) + Send + Sync + 'static) -> Job {
        Job {
            paused: AtomicBool::new(false),
            password: None,
            stop: AtomicBool::new(false),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            sink: Box::new(sink),
            on_thread: None,
        }
    }
    pub fn password(&self) -> Option<&str> {
        self.password.as_ref().map(|p| p.as_str())
    }
    /// Pide parar. Los hilos lo hacen en milisegundos y la operacion devuelve `CANCELED`.
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Release);
    }
    pub fn canceled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
    /// La pausa se aplica en límites seguros (diagonales, ficheros y bloques).
    /// Se permite cancelar incluso sin reanudar primero.
    pub fn pause(&self, paused: bool) {
        self.paused.store(paused, Ordering::Release)
    }
    #[inline]
    pub(crate) fn checkpoint(&self) -> bool {
        while self.paused.load(Ordering::Acquire) && !self.canceled() {
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        self.canceled()
    }
    /// Parte hecha de la fase actual, de 0 a 1.
    pub fn fraction(&self) -> f64 {
        (self.done.load(Ordering::Relaxed) as f64 / self.total.load(Ordering::Relaxed).max(1) as f64).min(1.0)
    }
    pub(crate) fn begin(&self, total: u64, e: Event) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        self.emit(e);
    }
    pub(crate) fn add(&self, n: u64) {
        self.done.fetch_add(n, Ordering::Relaxed);
    }
    pub(crate) fn emit(&self, e: Event) {
        (self.sink)(e)
    }
    pub(crate) fn thread(&self) {
        if let Some(f) = self.on_thread {
            f()
        }
    }
}

/// Lo que una foto consulta mientras avanza: si hay que parar y donde apuntar lo hecho.
#[derive(Clone, Copy)]
pub struct Pulse<'a> {
    pub job: Option<&'a Job>,
    /// La cadena de fotos se ha roto: las que quedan no se pueden decodificar.
    pub broken: Option<&'a AtomicBool>,
    pub count: bool,
}

impl Pulse<'_> {
    pub const NONE: Pulse<'static> = Pulse { job: None, broken: None, count: false };
    #[inline]
    pub fn halted(&self) -> bool {
        self.job.is_some_and(|j| j.checkpoint()) || self.broken.is_some_and(|b| b.load(Ordering::Relaxed))
    }
    #[inline]
    pub fn add(&self, n: usize) {
        if let (true, Some(j)) = (self.count, self.job) {
            j.add(n as u64)
        }
    }
}
