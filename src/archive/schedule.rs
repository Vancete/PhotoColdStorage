//! Limita el número de fotos simultáneas cuando queda poca RAM. Se mantiene
//! la geometría y el orden del archivo en cualquier número de hilos.
use super::*;

const MIB: u64 = 1 << 20;
const BASE: u64 = 512 * MIB;

#[cfg(windows)]
fn budget() -> u64 {
    #[repr(C)]
    struct Status {
        size: u32,
        load: u32,
        total: u64,
        free: u64,
        remaining: [u64; 5],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }
    let mut value =
        Status { size: std::mem::size_of::<Status>() as u32, load: 0, total: 0, free: 0, remaining: [0; 5] };
    // La estructura tiene la disposición de MEMORYSTATUSEX y vive hasta el retorno.
    if unsafe { GlobalMemoryStatusEx(&mut value) } != 0 {
        return (value.free / 4 * 3).max(BASE);
    }
    4 * 1024 * MIB
}

#[cfg(not(windows))]
fn budget() -> u64 {
    8 * 1024 * MIB
}

pub(super) fn initial(n: usize) -> usize {
    n.min((budget() / BASE).max(1) as usize)
}

/// Las copias ya recuantizadas pueden evitar una segunda conversión. Dejar
/// margen tanto para cada trabajador como para el resto de aplicaciones.
pub(super) fn copy_cache(threads: usize) -> usize {
    let ram = budget();
    let extra = ram.saturating_sub((threads.clamp(1, 64) as u64 + 2) * BASE);
    extra.min(ram / 8).min(2048 * MIB) as usize
}

/// Una foto independiente tiene en memoria sus coeficientes y sus símbolos. Al crear el archivo aún no
/// se sabe con qué método irá, y decide el nombre.
fn photo(e: &Entry) -> bool {
    matches!(e.kind, Kind::Light)
        || e.size <= HUGE && matches!(e.kind, Kind::Stored) && pack::is_jpg(Path::new(&e.path))
}

/// Una cadena comparte acumuladores por coeficiente entre todas sus fotos.
/// Se envían cadenas completas en cada lote para no conservar la huella de
/// un grupo interrumpido mientras se intenta liberar memoria para el siguiente.
pub(super) fn photos(
    n: usize,
    job: &Job,
    order: &[(usize, usize)],
    entries: &[Entry],
    chains: &[Chain],
    models: &[Network],
    run: impl Fn(&(usize, usize)) + Sync,
) {
    let available = budget();
    let mut start = 0;
    let mut common = 0;
    let mut worker = BASE;
    let launch = |start: usize, end: usize, common: u64, worker: u64| {
        let threads = (available.saturating_sub(common) / worker).max(1) as usize;
        parallel(n.min(threads), job, &order[start..end], &run);
    };
    for (pos, &(i, k)) in order.iter().enumerate() {
        if k != 0 {
            continue;
        }
        let (shared, per) = if let Kind::Jpeg { chain, .. } = &entries[i].kind {
            let c = &chains[*chain];
            let net = &models[c.model];
            let bytes = if c.n == 1 {
                0
            } else {
                c.geo
                    .iter()
                    .enumerate()
                    .map(|(i, g)| {
                        let nf = net.nets.prints(net_of(i, c.geo.len()));
                        (g.0 * g.1 * nf * 128 * 4) as u64
                    })
                    .sum::<u64>()
            };
            (bytes, (c.blocks() * 256 + 128 * MIB).max(BASE))
        } else {
            (0, if photo(&entries[i]) { BASE.max(entries[i].size * 10) } else { BASE })
        };
        if pos > start && shared > 0 && common > 0 && common + shared > available / 2 {
            launch(start, pos, common, worker);
            if job.canceled() {
                return;
            }
            start = pos;
            common = 0;
            worker = BASE;
        }
        common += shared;
        worker = worker.max(per);
    }
    launch(start, order.len(), common, worker);
}
