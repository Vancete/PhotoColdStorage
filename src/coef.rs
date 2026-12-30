//! Codificacion de un plano de coeficientes DCT: red neuronal + correccion adaptativa en linea.
//!
//! Los bloques se recorren en diagonales (columna + 2*fila = t): todos los de una diagonal tienen
//! ya disponibles sus vecinos izquierdo, superior y superior-derecho, asi que la red los evalua en
//! lote. Dentro de una diagonal se codifica primero k=0 de todos los bloques, luego k=1, etc.

use crate::ac::Coder;
use crate::job::Pulse;
use crate::jpeg::ZIGZAG;
use crate::nn::{Net, Work, K};
use crate::simd::{self, asinh64, ln64, vexp, vsigmoid, Isa, V};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Plane {
    pub bw: usize,
    pub bh: usize,
    /// Pasos de cuantizacion en zigzag.
    pub q: [f32; 64],
    /// Coeficientes por bloque en orden zigzag.
    pub c: Vec<i16>,
    pub hs: usize,
    pub vs: usize,
    /// Clase de submuestreo de color de la foto: (h-1)*3 + (v-1).
    pub samp: usize,
}

impl Plane {
    pub fn take_component(c: &mut crate::jpeg::Component, qt: &[u16; 64], with_data: bool) -> Plane {
        let mut q = [0.0; 64];
        for k in 0..64 {
            q[k] = qt[ZIGZAG[k]] as f32;
        }
        let v = if with_data {
            let mut v = std::mem::take(&mut c.coefs);
            assert_eq!(v.len(), c.bw * c.bh * 64);
            crate::jpeg::reorder(&mut v, false);
            v
        } else {
            c.coefs = vec![];
            vec![0i16; c.bw * c.bh * 64]
        };
        Plane { bw: c.bw, bh: c.bh, q, c: v, hs: c.h, vs: c.v, samp: 0 }
    }
    #[inline(always)]
    pub fn blk(&self, r: usize, c: usize) -> &[i16] {
        let i = (r * self.bw + c) * 64;
        &self.c[i..i + 64]
    }
}

/// Estadistica por frecuencia que viaja en el flujo: 16*ln(media|c|*q+0.05) cuantizado.
pub fn stats(p: &Plane) -> [i8; 64] {
    let mut s = [0u64; 64];
    for b in p.c.as_chunks::<64>().0 {
        for k in 0..64 {
            s[k] += b[k].unsigned_abs() as u64;
        }
    }
    let n = (p.bw * p.bh) as f64;
    std::array::from_fn(|k| (ln64(s[k] as f64 / n * p.q[k] as f64 + 0.05) * 16.0).round().clamp(-127.0, 127.0) as i8)
}

#[inline(always)]
fn fln(x: f32) -> f32 {
    // ln determinista (cephes logf con FMA), x normal positivo
    let b = x.to_bits();
    let mut e = (b >> 23) as i32 - 126;
    let mut m = f32::from_bits((b & 0x007f_ffff) | 0x3f00_0000);
    if m < std::f32::consts::FRAC_1_SQRT_2 {
        e -= 1;
        m += m;
    }
    let m = m - 1.0;
    let z = m * m;
    let mut y = 7.037_683_6e-2f32;
    for c in [
        -1.151_461e-1,
        1.167_699_9e-1,
        -1.242_014_1e-1,
        1.424_932_3e-1,
        -1.666_805_7e-1,
        2.000_071_5e-1,
        -2.499_999_4e-1,
        3.333_333e-1,
    ] {
        y = y.mul_add(m, c);
    }
    let y = y * m * z;
    let e = e as f32;
    let y = e.mul_add(-2.121_944_4e-4, y);
    let y = z.mul_add(-0.5, y);
    e.mul_add(0.693_359_4, m + y)
}

#[inline(always)]
fn stretch(p: f32) -> f32 {
    let p = p.clamp(1e-6, 1.0 - 1e-6);
    fln(p) - fln(1.0 - p)
}

#[inline(always)]
fn sigmoid1(x: f32) -> f32 {
    unsafe { vsigmoid::<f32>(x) }
}

/// Mezcla de logisticas ya lista para evaluar, en unidades de coeficiente cuantizado.
#[derive(Clone, Copy, Default)]
pub struct Dist {
    pub pi: [f32; K],
    pub mu: [f32; K],
    pub inv: [f32; K],
}

/// Numero maximo de decisiones unarias de magnitud.
const UN: usize = 18;
const NODES: usize = 2 + UN;

#[inline(always)]
unsafe fn tails<T: V>(d: &Dist, base: f32, sgn: f32) -> [f32; 4] {
    // T(j) = P(sgn*(x) > sgn*(base + sgn*j)) para j=0..3
    let mut z = [0.0f32; 16];
    for j in 0..4 {
        for m in 0..K {
            z[j * 4 + m] = (d.mu[m] - (base + sgn * j as f32)) * d.inv[m] * sgn;
        }
    }
    weighted_sigmoids::<T>(&mut z, d)
}

/// En la primera evaluación bastan los dos umbrales de cada signo.
/// Si la magnitud es cero o uno, el resto de la cola no se consulta.
#[inline(always)]
unsafe fn inner_tails<T: V>(d: &Dist, off: f32) -> [f32; 4] {
    let high = off + 0.5;
    let low = off - 0.5;
    let mut z = [0f32; 16];
    for m in 0..K {
        z[m] = (d.mu[m] - high) * d.inv[m];
        z[4 + m] = (d.mu[m] - (high + 1.)) * d.inv[m];
        z[8 + m] = -((d.mu[m] - low) * d.inv[m]);
        z[12 + m] = -((d.mu[m] - (low - 1.)) * d.inv[m]);
    }
    weighted_sigmoids::<T>(&mut z, d)
}

#[inline(always)]
unsafe fn weighted_sigmoids<T: V>(z: &mut [f32; 16], d: &Dist) -> [f32; 4] {
    let mut i = 0;
    while i < 16 {
        let p = z.as_mut_ptr().add(i);
        vsigmoid(T::load(p)).store(p);
        i += T::N;
    }
    std::array::from_fn(|j| {
        (d.pi[0] * z[j * 4] + d.pi[1] * z[j * 4 + 1]) + (d.pi[2] * z[j * 4 + 2] + d.pi[3] * z[j * 4 + 3])
    })
}

use crate::calibration::Adapt;
pub const NC: usize = 8;
/// Correccion adaptativa: regresion logistica en linea sobre el logit de la red.
pub struct Refiner {
    /// deltas[ctx][slot*NODES + node]
    /// Cada casilla guarda (correccion, informacion de Fisher acumulada): paso newtoniano en linea.
    d: [Vec<[f32; 2]>; NC],
    wa: Vec<[f32; 2]>,
    lr: f32,
    lrw: f32,
    hm: f32,
    quick: Option<crate::calibration::Calibration>,
}

#[derive(Copy, Clone)]
pub struct Tune {
    pub mix: Adapt,
    pub lr: f32,
    pub lrw: f32,
    pub mask: u32,
    /// informacion a priori y maxima por casilla
    pub h0: f32,
    pub hm: f32,
}

impl Refiner {
    pub fn new(t: &Tune) -> Refiner {
        Refiner {
            quick: (t.mix != Adapt::Legacy).then(|| crate::calibration::Calibration::new(t.mix)),
            d: std::array::from_fn(|_| vec![[0.0, t.h0]; if t.mix != Adapt::Legacy { 0 } else { 4096 * NODES }]),
            wa: vec![[1.0, 0.0]; if t.mix == Adapt::Legacy { 64 * NODES * 4 } else { 0 }],
            lr: t.lr,
            lrw: t.lrw,
            hm: t.hm,
        }
    }
    #[inline(always)]
    fn code<C: Coder>(&mut self, co: &mut C, node: usize, wsel: usize, slots: &[usize; NC], p: f32, bit: u32) -> u32 {
        if let Some(cal) = self.quick.as_mut() {
            return cal.encode(co, node, wsel, slots, p, bit);
        }
        let st = stretch(p);
        let w = &mut self.wa[wsel * NODES + node];
        let mut l = st * w[0] + w[1];
        for (table, &slot) in self.d.iter().zip(slots) {
            l += table[slot * NODES + node][0];
        }
        let pf = sigmoid1(l);
        let p16 = ((pf * 65536.0) as u32).clamp(1, 65535);
        let bit = co.code(bit, p16);
        let e = bit as f32 - pf;
        let g = pf * (1.0 - pf);
        w[0] += e * st * self.lrw;
        w[1] += e * self.lrw;
        for (table, &slot) in self.d.iter_mut().zip(slots) {
            let s = &mut table[slot * NODES + node];
            s[0] += e * self.lr / s[1];
            s[1] = (s[1] + g).min(self.hm);
        }
        bit
    }
    /// Codifica `val` (entero relativo a `off`) segun la mezcla `d`: cero, signo, magnitud unaria, escape.
    #[inline(always)]
    pub unsafe fn value<T: V, C: Coder>(
        &mut self,
        co: &mut C,
        d: &Dist,
        off: f32,
        val: i32,
        wsel: usize,
        slots: &[usize; NC],
    ) -> i32 {
        let first = inner_tails::<T>(d, off);
        let nz = first[0] + first[2];
        let z = self.code(co, 0, wsel, slots, 1.0 - nz, (val == 0) as u32);
        let mut res = 0i32;
        if z == 0 {
            let pos_ = self.code(co, 1, wsel, slots, first[0] / nz, (val > 0) as u32) != 0;
            let sgn = if pos_ { 1.0 } else { -1.0 };
            let mut tl = if pos_ { first } else { [first[2], first[3], 0., 0.] };
            let a = val.unsigned_abs() as i32;
            let mut m = 1i32;
            loop {
                if (m as usize) <= UN {
                    if m == 2 {
                        tl = tails::<T>(d, off + sgn * 0.5, sgn);
                    }
                    let j = (m as usize - 1) & 3;
                    let t0 = tl[j];
                    let t1 = if j == 3 {
                        tl = tails::<T>(d, off + sgn * (m as f32 + 0.5), sgn);
                        tl[0]
                    } else {
                        tl[j + 1]
                    };
                    let p = 1.0 - t1 / t0.max(1e-20);
                    if self.code(co, 1 + m as usize, wsel, slots, p, (a == m) as u32) != 0 {
                        break;
                    }
                    m += 1;
                } else {
                    // escape: Exp-Golomb guiado por la distribucion
                    let tail = |x: i32| tails::<T>(d, off + sgn * (x as f32 - 0.5), sgn)[0].max(1e-20);
                    let mut w = 4i32;
                    let mut base = m;
                    let pr_ = |p: f32| ((p * 65536.0) as u32).clamp(64, 65536 - 64);
                    while co.code((a >= base + w) as u32, pr_(tail(base + w) / tail(base))) != 0 {
                        base += w;
                        w *= 2;
                        if w > 1 << 16 {
                            break;
                        }
                    }
                    while w > 1 {
                        w /= 2;
                        let (ta, tb, tc) = (tail(base), tail(base + w), tail(base + 2 * w));
                        if co.code((a >= base + w) as u32, pr_((tb - tc) / (ta - tc).max(1e-20))) != 0 {
                            base += w;
                        }
                    }
                    m = base;
                    break;
                }
            }
            res = if pos_ { m } else { -m };
        }
        res
    }
}

#[inline(always)]
pub fn qlog(x: f32) -> usize {
    // cuantiza |x| en pasos de media octava aprox. (0..15)
    let b = (x + 0.25).to_bits() >> 22;
    (b as i32 - (0.25f32.to_bits() >> 22) as i32).clamp(0, 15) as usize
}

/// Huella del sensor de un plano: para cada coeficiente, `nf` acumuladores (num, den) compartidos por
/// todas las fotos de la cadena. Cada foto lee un bloque despues de que la anterior lo haya actualizado.
pub struct Fingerprint {
    pub(crate) nf: usize,
    d: Box<[std::cell::UnsafeCell<f32>]>,
}
// Seguridad: el acceso se ordena con `Link` (adquisicion/liberacion por diagonal).
unsafe impl Sync for Fingerprint {}
impl Fingerprint {
    pub fn new(blocks: usize, nf: usize) -> Fingerprint {
        // La memoria a cero se pide al sistema, que la reparte según se usa.
        let d = Box::into_raw(vec![0f32; blocks * nf * 128].into_boxed_slice());
        // UnsafeCell<f32> tiene la misma representación que f32.
        Fingerprint { nf, d: unsafe { Box::from_raw(d as *mut [std::cell::UnsafeCell<f32>]) } }
    }
    /// Una foto sin compañeras no guarda huella.
    pub(crate) fn is_empty(&self) -> bool {
        self.d.is_empty()
    }
    #[allow(clippy::mut_from_ref)]
    #[inline(always)]
    pub(crate) unsafe fn blk(&self, i: usize) -> &mut [f32] {
        let n = self.nf * 128;
        if self.d.is_empty() {
            return &mut [];
        }
        let cells = &self.d[i * n..][..n];
        // Cada grupo de celdas solo se presta a un trabajador. Link publica la
        // diagonal cuando ya no queda ninguna referencia al bloque.
        std::slice::from_raw_parts_mut(cells.as_ptr().cast::<f32>().cast_mut(), n)
    }
}
pub(crate) const LAM: f32 = 2.0;

/// Eslabon de la cadena: huella compartida + avance de la foto anterior y de la propia.
pub struct Link<'a> {
    pub fp: &'a Fingerprint,
    pub prev: Option<&'a AtomicUsize>,
    pub me: &'a AtomicUsize,
    pub pulse: Pulse<'a>,
}
impl Link<'_> {
    /// Espera a que la foto anterior haya pasado de la diagonal `t`; false si hay que abandonar.
    pub(crate) fn wait(&self, t: usize) -> bool {
        if let Some(p) = self.prev {
            let mut n = 0;
            while p.load(Ordering::Acquire) <= t {
                if self.pulse.halted() {
                    return false;
                }
                n += 1;
                if n < 200 {
                    std::hint::spin_loop()
                } else if n < 400 {
                    std::thread::yield_now()
                } else {
                    std::thread::sleep(std::time::Duration::from_micros(200))
                }
            }
        }
        !self.pulse.halted()
    }
}

pub struct Asinh(Vec<f32>);
impl Asinh {
    pub fn new() -> Asinh {
        // indice = 2*v + 16384
        Asinh((0..32768).map(|i| (asinh64((i as f64 - 16384.0) * 0.5) * 0.4) as f32).collect())
    }
    #[inline(always)]
    fn get(&self, v: f32) -> f32 {
        self.0[((v * 2.0) as i32 + 16384).clamp(0, 32767) as usize]
    }
}

/// Codifica o decodifica `pl` (al decodificar, `pl.c` se rellena). `prev` = planos ya conocidos.
/// Devuelve false si se ha abandonado a medias.
#[allow(clippy::too_many_arguments)]
pub fn code_plane<C: Coder>(
    isa: Isa,
    net: &Net,
    st: &[i8; 64],
    pl: &mut Plane,
    prev: &[&Plane],
    link: &Link,
    co: &mut C,
    tune: &Tune,
) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        #[target_feature(enable = "avx512f,avx2,fma,bmi2")]
        unsafe fn a512<C: Coder>(
            isa: Isa,
            net: &Net,
            st: &[i8; 64],
            pl: &mut Plane,
            prev: &[&Plane],
            link: &Link,
            co: &mut C,
            tune: &Tune,
        ) -> bool {
            plane_g::<__m512, C>(isa, net, st, pl, prev, link, co, tune)
        }
        #[target_feature(enable = "avx2,fma,bmi2")]
        unsafe fn a256<C: Coder>(
            isa: Isa,
            net: &Net,
            st: &[i8; 64],
            pl: &mut Plane,
            prev: &[&Plane],
            link: &Link,
            co: &mut C,
            tune: &Tune,
        ) -> bool {
            plane_g::<__m256, C>(isa, net, st, pl, prev, link, co, tune)
        }
        match isa {
            Isa::Avx512 => return unsafe { a512(isa, net, st, pl, prev, link, co, tune) },
            Isa::Avx2 => return unsafe { a256(isa, net, st, pl, prev, link, co, tune) },
            _ => {}
        }
    }
    #[cfg(target_arch = "aarch64")]
    if isa == Isa::Neon {
        return unsafe { plane_g::<crate::simd::Neon, C>(isa, net, st, pl, prev, link, co, tune) };
    }
    unsafe { plane_g::<f32, C>(isa, net, st, pl, prev, link, co, tune) }
}

#[inline(always)]
// max y min deben mantener el tratamiento de NaN de la primera versión.
#[allow(clippy::too_many_arguments, clippy::manual_clamp)]
unsafe fn plane_g<T: V, C: Coder>(
    isa: Isa,
    net: &Net,
    st: &[i8; 64],
    pl: &mut Plane,
    prev: &[&Plane],
    link: &Link,
    co: &mut C,
    tune: &Tune,
) -> bool {
    let (bw, bh) = (pl.bw, pl.bh);
    static TABLE: std::sync::OnceLock<Asinh> = std::sync::OnceLock::new();
    let ash = TABLE.get_or_init(Asinh::new);
    let zero = [0i16; 64];
    let isig: [f32; 64] = std::array::from_fn(|k| 1.0 / net.sig[k]);
    let maxb = bh.min(bw.div_ceil(2) + 1);
    let mut x = vec![0.0f32; maxb * net.nin];
    let fixed = net.integer_features();
    let mut feat = vec![0.0f32; if fixed { 0 } else { maxb * 192 }];
    let mut short = vec![0i16; if fixed { maxb * 192 } else { 0 }];
    let mut refs = vec![0.0f32; maxb];
    let mut pos: Vec<(usize, usize)> = vec![];
    let mut cur = vec![0i16; maxb * 64];
    let tone = tune.mix == Adapt::Tone;
    let mut mags = vec![[0.0f32; 64]; if tone { 0 } else { maxb }];
    let mut dists = vec![Dist::default(); maxb];
    let mut ex: Vec<f32> = vec![];
    let mut wk = Work::default();
    let mut rf = Refiner::new(tune);
    let iq: [f32; 64] = std::array::from_fn(|k| 1.0 / pl.q[k]);
    let lq: [f32; 64] = std::array::from_fn(|k| ln64(pl.q[k] as f64) as f32);
    let nf = net.nf;
    assert!(link.fp.nf == nf);
    let ifs: [f32; 64] = std::array::from_fn(|k| 1.0 / net.fsig[k]);
    let mut fpv = vec![0.0f32; maxb * nf * 64];
    // media base (sin huella) y varianza de cada coeficiente, en unidades cuantizadas
    let mut base = vec![[0.0f32; 64]; maxb];
    let mut vars = vec![[0.0f32; 64]; maxb];
    let mut un = [0usize; 64];
    for (k, &z) in ZIGZAG.iter().enumerate() {
        un[z] = k;
    }

    for t in 0..bw + 2 * (bh - 1) {
        pos.clear();
        let r0 = (t + 1).saturating_sub(bw).div_ceil(2);
        for r in r0..bh.min(t / 2 + 1) {
            pos.push((r, t - 2 * r));
        }
        let n = pos.len();
        if n == 0 {
            continue;
        }
        if co.full() || !link.wait(t) {
            return false;
        }
        // --- entradas del tronco
        for (b, &(r, c)) in pos.iter().enumerate() {
            let row = &mut x[b * net.nin..(b + 1) * net.nin];
            let own = |dy: i32, dx: i32| -> &[i16] {
                let (rr, cc) = (r as i32 + dy, (c as i32 + dx).clamp(0, bw as i32 - 1));
                if rr >= 0 && (rr as usize) < r || (dy == 0 && c as i32 + dx >= 0) {
                    pl.blk(rr as usize, cc as usize)
                } else if r > 0 {
                    pl.blk(r - 1, c)
                } else if c > 0 {
                    pl.blk(r, c - 1)
                } else {
                    &zero
                }
            };
            let rf_ = (own(0, -1)[0] as f32 * pl.q[0] + own(-1, 0)[0] as f32 * pl.q[0]) * 0.5;
            refs[b] = rf_;
            let mut o = 0;
            for &(p, dy, dx) in &net.ctx {
                let (blk, q, rr) = if p == 0 {
                    (own(dy, dx), &pl.q, rf_)
                } else {
                    let s = prev[p - 1];
                    let at = |dy: i32, dx: i32| {
                        let rr = ((r * s.vs / pl.vs) as i32 + dy).clamp(0, s.bh as i32 - 1);
                        let cc = ((c * s.hs / pl.hs) as i32 + dx).clamp(0, s.bw as i32 - 1);
                        s.blk(rr as usize, cc as usize)
                    };
                    (at(dy, dx), &s.q, at(0, 0)[0] as f32 * s.q[0])
                };
                for k in 0..64 {
                    let v = blk[k] as f32 * q[k] - if k == 0 { rr } else { 0.0 };
                    row[o + k] = (v * isig[k]).max(-6.0).min(6.0);
                    row[o + 64 + k] = ash.get(v);
                }
                o += 128;
            }
            row[o..o + 64].copy_from_slice(&lq);
            o += 64;
            let e = rf_ * (1.0 / 1024.0);
            row[o] = e;
            row[o + 1] = e * e;
            row[o + 2] = e * e * e;
            row[o + 3] = e * e * e * e;
            o += 4;
            if net.phase {
                row[o..o + 9].fill(0.0);
                row[o + pl.samp] = 1.0;
                o += 9;
            }
            if net.stat {
                for k in 0..64 {
                    row[o + k] = st[k] as f32 * (0.5 / 16.0);
                }
                o += 64;
            }
            let acc = link.fp.blk(r * bw + c);
            for j in 0..nf {
                for k in 0..64 {
                    let f = if acc.is_empty() { 0.0 } else { acc[j * 128 + k] / (acc[j * 128 + 64 + k] + LAM) };
                    fpv[b * nf * 64 + j * 64 + k] = f;
                    row[o + k] = (f * ifs[k]).max(-6.0).min(6.0);
                }
                o += 64;
            }
            if tone {
                continue;
            }
            // magnitud media ponderada de los vecinos (en unidades cuantizadas)
            let (l, a, tl, tr) = (own(0, -1), own(-1, 0), own(-1, -1), own(-1, 1));
            for k in 0..64 {
                mags[b][k] =
                    (l[k].unsigned_abs() * 3 + a[k].unsigned_abs() * 3 + tl[k].unsigned_abs() + tr[k].unsigned_abs())
                        as f32
                        * 0.125;
            }
        }
        net.trunk(isa, n, &x, &mut wk);
        // --- cabezal autorregresivo
        for k in 0..64 {
            net.step(isa, n, k, &feat, &short, &mut wk);
            let os = net.out_stride();
            // parametros de la mezcla
            // Cuatro pesos y cuatro escalas por bloque. Una vuelta de AVX-512
            // transforma dos distribuciones completas. Recortar siempre al
            // múltiplo del vector para no leer más allá del último bloque.
            ex.resize((n * 8).next_multiple_of(T::N), 0.0);
            for b in 0..n {
                let o = &wk.out[b * os..b * os + 3 * K];
                let mx = o[0].max(o[1]).max(o[2]).max(o[3]);
                for m in 0..K {
                    ex[b * 8 + m] = o[m] - mx;
                    ex[b * 8 + 4 + m] = -(o[2 * K + m].max(-9.0).min(6.0));
                }
            }
            let mut i = 0;
            while i < ex.len() {
                let p = ex.as_mut_ptr().add(i);
                vexp(T::load(p)).store(p);
                i += T::N;
            }
            let (sg, q) = (net.sig[k], pl.q[k]);
            let (sq, qs) = (sg * iq[k], q * isig[k]);
            for b in 0..n {
                let e = &ex[b * 8..b * 8 + 8];
                let s = 1.0 / ((e[0] + e[1]) + (e[2] + e[3]));
                let rq = if k == 0 { refs[b] * iq[0] } else { 0.0 };
                let d = &mut dists[b];
                let (mut m1, mut m2) = (0.0f32, 0.0f32);
                for m in 0..K {
                    d.pi[m] = e[m] * s;
                    let mu = wk.out[b * os + K + m] * sq;
                    d.mu[m] = mu + rq;
                    d.inv[m] = e[4 + m] * qs;
                    let sc = 1.814 / d.inv[m];
                    m1 += d.pi[m] * mu;
                    m2 += d.pi[m] * (mu * mu + sc * sc);
                }
                base[b][k] = m1 + rq;
                vars[b][k] = (m2 - m1 * m1).max(0.0) + 1.0 / 12.0;
                let mut sh = 0.0f32;
                for j in 0..nf {
                    sh += wk.out[b * os + 3 * K + j] * fpv[b * nf * 64 + j * 64 + k];
                }
                for m in 0..K {
                    d.mu[m] += sh * iq[k];
                }
            }
            let (u, v) = (ZIGZAG[k] % 8, ZIGZAG[k] / 8);
            for b in 0..n {
                let d = dists[b];
                let mean = (d.pi[0] * d.mu[0] + d.pi[1] * d.mu[1]) + (d.pi[2] * d.mu[2] + d.pi[3] * d.mu[3]);
                let off = mean.round_ties_even();
                let oi = off as i32;
                // contextos
                let sc = (d.pi[0] / d.inv[0] + d.pi[1] / d.inv[1]) + (d.pi[2] / d.inv[2] + d.pi[3] / d.inv[3]);
                let qs_ = qlog(sc * 2.0);
                let (pr, pc) = pos[b];
                let fr = (((mean - off) + 0.5) * 7.99) as usize & 7;
                let lum = ((refs[b] * (1.0 / 128.0)) as i32 + 8).clamp(0, 15) as usize;
                // ASTR 2 usa la luminancia, la escala y la parte fraccionaria de la media.
                // Omitir los contextos históricos evita leer los otros tres bloques vecinos.
                let slots: [usize; NC] = if tone {
                    [k * 16 + qs_, 0, 0, k * 16 + lum, 0, 0, k * 8 + fr, 0]
                } else {
                    let cb = &cur[b * 64..b * 64 + 64];
                    let g = |uu: usize, vv: usize| cb[un[vv * 8 + uu]].unsigned_abs() as f32;
                    let inb = match (u, v) {
                        (0, 0) => 0.0,
                        (0, _) => g(0, v - 1) * 2.0,
                        (_, 0) => g(u - 1, 0) * 2.0,
                        _ => g(u - 1, v) + g(u, v - 1),
                    } * 0.5;
                    let m1 = if k > 0 { cb[k - 1].unsigned_abs().min(3) as usize } else { 0 };
                    let m2 = if k > 1 { cb[k - 2].unsigned_abs().min(3) as usize } else { 0 };
                    [
                        k * 16 + qs_,
                        1024 + k * 16 + qlog(mags[b][k]),
                        (k * 16 + qlog(inb)) * 4 + m1,
                        k * 16 + lum,
                        k * 8 + (qlog(sc * 8.0) & 1) * 4 + (pr & 1) * 2 + (pc & 1),
                        k * 16 + m1 * 4 + m2,
                        k * 8 + fr,
                        qlog(mags[b][k]) * 256 + qs_ * 16 + qlog(inb),
                    ]
                };
                let slots = std::array::from_fn(|i| if tune.mask >> i & 1 != 0 { slots[i] } else { 0 });
                let wsel = k;
                let val = cur_get(pl, pr, pc, k) - oi;
                let res = rf.value::<T, C>(co, &d, off, val, wsel, &slots);
                let cv = (res + oi).clamp(-32768, 32767);
                cur[b * 64 + k] = cv as i16;
                let f = cv as f32 * q - if k == 0 { refs[b] } else { 0.0 };
                let as_ = ash.get(f);
                let i = b * 192 + k * 3;
                let v = (f * isig[k]).max(-6.0).min(6.0);
                if fixed {
                    // Escala constante, sin dependencia de los coeficientes posteriores.
                    let h = (as_ * 4096.).round_ties_even() as i16;
                    short[i] = (v * 4096.).round_ties_even() as i16;
                    short[i + 1] = h;
                    short[i + 2] = h.abs();
                } else {
                    feat[i] = v;
                    feat[i + 1] = as_;
                    feat[i + 2] = as_.abs();
                }
            }
        }
        for (b, &(r, c)) in pos.iter().enumerate() {
            let acc = link.fp.blk(r * bw + c);
            if acc.is_empty() {
                continue;
            }
            for (j, &d) in net.dec.iter().enumerate() {
                for k in 0..64 {
                    // r = clamp(x-media, +-4s); w = 1/s^2 (en unidades decuantizadas)
                    let v = vars[b][k];
                    let lim = 4.0 * v.sqrt();
                    let r = (cur[b * 64 + k] as f32 - base[b][k]).max(-lim).min(lim);
                    let iv = 1.0 / v;
                    acc[j * 128 + k] = acc[j * 128 + k] * d + r * iv * iq[k];
                    acc[j * 128 + 64 + k] = acc[j * 128 + 64 + k] * d + iv * iq[k] * iq[k];
                }
            }
        }
        link.me.store(t + 1, Ordering::Release);
        co.advance(n);
        link.pulse.add(n);
        if C::DECODING {
            for (b, &(r, c)) in pos.iter().enumerate() {
                let i = (r * bw + c) * 64;
                pl.c[i..i + 64].copy_from_slice(&cur[b * 64..b * 64 + 64]);
            }
        }
    }
    let _ = simd::PANEL;
    true
}

#[inline(always)]
fn cur_get(pl: &Plane, r: usize, c: usize, k: usize) -> i32 {
    pl.c[(r * pl.bw + c) * 64 + k] as i32
}

// ---------------------------------------------------------------------------------------------
// Miniaturas incrustadas: se predicen reduciendo la foto principal y solo se codifica la diferencia.

/// Reconstruye los pixeles (f32, centrados en 0) de un plano.
fn pixels(p: &Plane) -> (usize, usize, Vec<f32>) {
    let (w, h) = (p.bw * 8, p.bh * 8);
    let mut o = vec![0.0f32; w * h];
    let m = dct_matrix();
    for r in 0..p.bh {
        for c in 0..p.bw {
            let b = p.blk(r, c);
            let mut x = [[0.0f32; 8]; 8];
            for k in 0..64 {
                if b[k] != 0 {
                    x[ZIGZAG[k] / 8][ZIGZAG[k] % 8] = b[k] as f32 * p.q[k];
                }
            }
            let mut t = [[0.0f32; 8]; 8];
            for v in 0..8 {
                for u in 0..8 {
                    if x[v][u] != 0.0 {
                        for i in 0..8 {
                            t[v][i] += x[v][u] * m[u][i];
                        }
                    }
                }
            }
            for v in 0..8 {
                for y in 0..8 {
                    let row = &mut o[(r * 8 + y) * w + c * 8..(r * 8 + y) * w + c * 8 + 8];
                    for i in 0..8 {
                        row[i] += t[v][i] * m[v][y];
                    }
                }
            }
        }
    }
    (w, h, o)
}

/// Matriz DCT ortonormal; cosenos exactos a partir de raices (sin funciones de libm).
fn dct_matrix() -> [[f32; 8]; 8] {
    let r2 = 2f64.sqrt();
    let c4 = r2 / 2.0;
    let c2 = (2.0 + r2).sqrt() / 2.0;
    let c6 = (2.0 - r2).sqrt() / 2.0;
    let c1 = ((1.0 + c2) / 2.0).sqrt();
    let c7 = ((1.0 - c2) / 2.0).sqrt();
    let c3 = ((1.0 + c6) / 2.0).sqrt();
    let c5 = ((1.0 - c6) / 2.0).sqrt();
    let q = [1.0, c1, c2, c3, c4, c5, c6, c7, 0.0];
    let cosk = |n: usize| {
        // cos(n*pi/16)
        let n = n % 32;
        let n = if n > 16 { 32 - n } else { n };
        if n > 8 {
            -q[16 - n]
        } else {
            q[n]
        }
    };
    std::array::from_fn(|u| {
        std::array::from_fn(|x| (if u == 0 { 8f64.recip().sqrt() } else { 0.5 * cosk((2 * x + 1) * u) }) as f32)
    })
}

/// Reduce por areas una dimension: para cada salida, lista de (indice, peso).
fn taps(n_in: usize, n_out: usize) -> Vec<(usize, Vec<f32>)> {
    let s = n_in as f64 / n_out as f64;
    (0..n_out)
        .map(|i| {
            let (a, b) = (i as f64 * s, (i + 1) as f64 * s);
            let i0 = a.floor() as usize;
            let i1 = (b.ceil() as usize).min(n_in);
            (i0, (i0..i1).map(|j| (((b.min((j + 1) as f64) - a.max(j as f64)) / s).max(0.0)) as f32).collect())
        })
        .collect()
}

/// DCT directa de los píxeles `img` con ancho `w`, en unidades cuantizadas de `t`.
fn transform(img: &[f32], w: usize, t: &Plane, m: &[[f32; 8]; 8], out: &mut [f32]) {
    for r in 0..t.bh {
        for c in 0..t.bw {
            let mut a = [[0.0f32; 8]; 8];
            for y in 0..8 {
                let s = &img[(r * 8 + y) * w + c * 8..(r * 8 + y) * w + c * 8 + 8];
                for u in 0..8 {
                    for x in 0..8 {
                        a[y][u] += s[x] * m[u][x];
                    }
                }
            }
            for k in 0..64 {
                let (v, u) = (ZIGZAG[k] / 8, ZIGZAG[k] % 8);
                let mut s = 0.0f32;
                for y in 0..8 {
                    s += a[y][u] * m[v][y];
                }
                out[(r * t.bw + c) * 64 + k] = s / t.q[k];
            }
        }
    }
}

/// Reduce `sw`x`sh` píxeles de `px`, con filas de `pw`, a `dw`x`dh`. Cada uno es la media de su zona.
fn resample(px: &[f32], pw: usize, (sw, sh): (usize, usize), (dw, dh): (usize, usize)) -> Vec<f32> {
    let (tx, ty) = (taps(sw, dw), taps(sh, dh));
    let mut out = vec![0.0f32; dw * dh];
    for ((y0, wy), row) in ty.iter().zip(out.chunks_exact_mut(dw)) {
        for (j, &wv) in wy.iter().enumerate() {
            let src = &px[(y0 + j) * pw..(y0 + j) * pw + sw];
            for ((x0, wx), out) in tx.iter().zip(row.iter_mut()) {
                let mut a = 0.0f32;
                for (i, &wh) in wx.iter().enumerate() {
                    a += src[x0 + i] * wh;
                }
                *out += a * wv;
            }
        }
    }
    out
}

/// Plano de la foto reducido de `size` a `to` píxeles, centrados en cero, para la previsualización. Si la
/// reducción es de 8 o más, parte de la media de cada bloque en vez de todos los píxeles.
pub fn reduce(p: &Plane, size: (usize, usize), to: (usize, usize)) -> Vec<f32> {
    if size.0 >= to.0 * 8 && size.1 >= to.1 * 8 {
        let px: Vec<_> = p.c.as_chunks::<64>().0.iter().map(|b| b[0] as f32 * p.q[0] / 8.0).collect();
        resample(&px, p.bw, (size.0.div_ceil(8), size.1.div_ceil(8)), to)
    } else {
        let (w, _, px) = pixels(p);
        resample(&px, w, size, to)
    }
}

/// Coeficientes (reales, ya divididos por q, en zigzag) que tendria la miniatura si se obtuviera de la foto.
/// `mw`,`mh` = tamano real de la foto; `tw`,`th` = de la miniatura. Referencia para `predict_thumbs`.
#[cfg(test)]
fn predict_thumb(main: &[Plane], mw: usize, mh: usize, thumb: &[Plane], tw: usize, th: usize) -> Vec<Vec<f32>> {
    let m = dct_matrix();
    let hm = main.iter().map(|p| p.hs).max().unwrap_or(1);
    let vm = main.iter().map(|p| p.vs).max().unwrap_or(1);
    let (thm, tvm) = (thumb.iter().map(|p| p.hs).max().unwrap_or(1), thumb.iter().map(|p| p.vs).max().unwrap_or(1));
    // franja util: misma proporcion que la foto, centrada, con altura par
    let ch = ((tw * mh / mw) / 2 * 2).min(th).max(2);
    let oy = (th - ch) / 2;
    thumb
        .iter()
        .enumerate()
        .map(|(ci, t)| {
            let (w, h) = (t.bw * 8, t.bh * 8);
            let mut out = vec![0.0f32; t.bw * t.bh * 64];
            let Some(p) = main.get(ci) else { return out };
            let (sw, sh) = ((mw * p.hs).div_ceil(hm), (mh * p.vs).div_ceil(vm));
            let (dw, dh, dy) = ((tw * t.hs).div_ceil(thm), (ch * t.vs).div_ceil(tvm), (oy * t.vs) / tvm);
            let (pw, _, px) = pixels(p);
            let mut img = vec![if ci == 0 { -128.0 } else { 0.0 }; w * h];
            let small = resample(&px, pw, (sw, sh), (dw, dh));
            for (row, src) in img.chunks_exact_mut(w).skip(dy).zip(small.chunks_exact(dw)) {
                row[..dw].copy_from_slice(src);
            }
            transform(&img, w, t, &m, &mut out);
            out
        })
        .collect()
}

/// Reducción de un plano a una miniatura. Acumula filas de la foto a medida que se reconstruyen.
struct Shrink {
    dw: usize,
    cols: Vec<(usize, Vec<f32>)>,
    /// filas de salida a las que contribuye cada fila de la foto
    rows: Vec<Vec<(usize, f32)>>,
    sums: Vec<f32>,
}

/// Lo mismo que `predict_thumb`, para varias miniaturas a la vez. La foto se
/// reconstruye una sola vez, por filas de bloques. Las sumas conservan el orden de la
/// primera versión y los resultados son idénticos bit a bit.
pub fn predict_thumbs(
    isa: Isa,
    main: &[Plane],
    mw: usize,
    mh: usize,
    thumbs: &[Vec<Plane>],
    sizes: &[(usize, usize)],
) -> Vec<Vec<Vec<f32>>> {
    let m = dct_matrix();
    let top = |p: &[Plane], f: fn(&Plane) -> usize| p.iter().map(f).max().unwrap_or(1);
    let (hm, vm) = (top(main, |p| p.hs), top(main, |p| p.vs));
    let mut out: Vec<Vec<Vec<f32>>> =
        thumbs.iter().map(|t| t.iter().map(|t| vec![0.0; t.bw * t.bh * 64]).collect()).collect();
    for (ci, p) in main.iter().enumerate() {
        let (sw, sh) = ((mw * p.hs).div_ceil(hm), (mh * p.vs).div_ceil(vm));
        let mut jobs = vec![];
        for (i, (t, &(tw, th))) in thumbs.iter().zip(sizes).enumerate() {
            let Some(c) = t.get(ci) else { continue };
            let (thm, tvm) = (top(t, |p| p.hs), top(t, |p| p.vs));
            let ch = ((tw * mh / mw) / 2 * 2).min(th).max(2);
            let (dw, dh) = ((tw * c.hs).div_ceil(thm), (ch * c.vs).div_ceil(tvm));
            let mut rows = vec![vec![]; sh];
            for (y, (y0, w)) in taps(sh, dh).into_iter().enumerate() {
                w.into_iter().enumerate().for_each(|(j, w)| rows[y0 + j].push((y, w)));
            }
            let dy = ((th - ch) / 2 * c.vs) / tvm;
            jobs.push((i, dy, dh, Shrink { dw, cols: taps(sw, dw), rows, sums: vec![0.0; dw * dh] }));
        }
        if jobs.is_empty() {
            continue;
        }
        let mut list: Vec<&mut Shrink> = jobs.iter_mut().map(|j| &mut j.3).collect();
        shrink(isa, p, &m, &mut list);
        for (i, dy, dh, s) in jobs {
            let t = &thumbs[i][ci];
            let (w, h) = (t.bw * 8, t.bh * 8);
            let mut img = vec![if ci == 0 { -128.0 } else { 0.0 }; w * h];
            for y in 0..dh.min(h.saturating_sub(dy)) {
                img[(y + dy) * w..(y + dy) * w + s.dw].copy_from_slice(&s.sums[y * s.dw..(y + 1) * s.dw]);
            }
            transform(&img, w, t, &m, &mut out[i][ci]);
        }
    }
    out
}

fn shrink(isa: Isa, p: &Plane, m: &[[f32; 8]; 8], jobs: &mut [&mut Shrink]) {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2")]
        unsafe fn wide(p: &Plane, m: &[[f32; 8]; 8], jobs: &mut [&mut Shrink]) {
            shrink_g::<std::arch::x86_64::__m256>(p, m, jobs)
        }
        if isa != Isa::Scalar {
            return unsafe { wide(p, m, jobs) };
        }
    }
    #[cfg(target_arch = "aarch64")]
    if isa == Isa::Neon {
        return unsafe { shrink_g::<crate::simd::Neon>(p, m, jobs) };
    }
    let _ = isa;
    unsafe { shrink_g::<f32>(p, m, jobs) }
}

#[inline(always)]
unsafe fn shrink_g<T: V>(p: &Plane, m: &[[f32; 8]; 8], jobs: &mut [&mut Shrink]) {
    // Cada columna de píxeles de la fila de bloques ocupa ocho valores seguidos.
    let mut px = vec![[0f32; 8]; p.bw * 8];
    let step = |sum: T, a: T, b: T| sum.add(a.mul(b));
    for r in 0..p.bh {
        for c in 0..p.bw {
            let b = p.blk(r, c);
            let mut x = [[0f32; 8]; 8];
            for k in 0..64 {
                x[ZIGZAG[k] % 8][ZIGZAG[k] / 8] = f32::from(b[k]) * p.q[k];
            }
            for i in 0..8 {
                let mut t = [0f32; 8];
                for l in (0..8).step_by(T::N) {
                    let mut s = T::splat(0.);
                    for u in 0..8 {
                        s = step(s, T::load(x[u].as_ptr().add(l)), T::splat(m[u][i]));
                    }
                    s.store(t.as_mut_ptr().add(l));
                }
                let o = px[c * 8 + i].as_mut_ptr();
                for l in (0..8).step_by(T::N) {
                    let mut s = T::splat(0.);
                    for v in 0..8 {
                        s = step(s, T::splat(t[v]), T::load(m[v].as_ptr().add(l)));
                    }
                    s.store(o.add(l));
                }
            }
        }
        for j in jobs.iter_mut() {
            for (x, (from, w)) in j.cols.iter().enumerate() {
                let mut a = [0f32; 8];
                let src = &px[*from..from + w.len()];
                for l in (0..8).step_by(T::N) {
                    let mut s = T::splat(0.);
                    for (p, &w) in src.iter().zip(w) {
                        s = step(s, T::load(p.as_ptr().add(l)), T::splat(w));
                    }
                    s.store(a.as_mut_ptr().add(l));
                }
                for (y, a) in a.iter().enumerate() {
                    let Some(rows) = j.rows.get(r * 8 + y) else { break };
                    for &(o, w) in rows {
                        j.sums[o * j.dw + x] += a * w;
                    }
                }
            }
        }
    }
}

/// Modelo adaptativo de miniaturas; se conserva de una foto a la siguiente.
pub struct ThumbModel {
    rf: Refiner,
    /// [clase][comp][k] error absoluto medio, en unidades sin cuantizar
    err: Vec<f32>,
}
impl ThumbModel {
    pub fn new() -> ThumbModel {
        ThumbModel {
            rf: Refiner::new(&Tune { mix: Adapt::Legacy, lr: 0.3, lrw: 0.002, mask: !0, h0: 10.0, hm: 300.0 }),
            err: vec![4.0; 4 * 4 * 64 * 8],
        }
    }
    pub fn code<C: Coder>(&mut self, co: &mut C, class: usize, planes: &mut [Plane], pred: &[Vec<f32>]) {
        for ci in 0..planes.len() {
            let p = &mut planes[ci];
            let mut ae = vec![0.0f32; p.bw * p.bh];
            for r in 0..p.bh {
                for c in 0..p.bw {
                    let i = r * p.bw + c;
                    let l = if c > 0 { ae[i - 1] } else { 1.0 };
                    let t = if r > 0 { ae[i - p.bw] } else { 1.0 };
                    let nb = (l + t) * 0.5;
                    let nq = (qlog(nb) / 2).min(7);
                    let (mut run, mut s) = (0.0f32, 0.0f32);
                    for k in 0..64 {
                        let pr = pred[ci][i * 64 + k];
                        let e = &mut self.err[((class.min(3) * 4 + ci.min(3)) * 64 + k) * 8 + nq];
                        let sc = (*e * 0.6 / p.q[k]).max(0.02);
                        let d = Dist {
                            pi: [0.3, 0.4, 0.2, 0.1],
                            mu: [pr; 4],
                            inv: [2.0 / sc, 1.0 / sc, 0.5 / sc, 0.2 / sc],
                        };
                        let off = pr.round_ties_even();
                        let fr = (((pr - off) + 0.5) * 15.99) as usize & 15;
                        let kc = ci.min(1) * 64 + k;
                        let slots = [
                            kc * 16 + fr,
                            kc * 16 + qlog(sc),
                            kc * 16 + qlog(run),
                            2048 + qlog(pr.abs()) * 16 + fr,
                            qlog(sc) * 256 + qlog(run) * 16 + fr,
                            kc * 16 + qlog(pr.abs()),
                            kc * 8 + nq,
                            0,
                        ];
                        let val = p.c[i * 64 + k] as i32 - off as i32;
                        let v = unsafe { self.rf.value::<f32, C>(co, &d, off, val, kc, &slots) } + off as i32;
                        p.c[i * 64 + k] = v.clamp(-32768, 32767) as i16;
                        let er = (v as f32 - pr).abs();
                        *e += (er * p.q[k] - *e) * 0.01;
                        run = run * 0.7 + er * 0.6;
                        s += (er * p.q[k]).min(100.0);
                    }
                    ae[i] = s * (1.0 / 64.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// La versión por filas debe dar los mismos bits que la primera, también con
    /// franjas negras, submuestreo y tamaños que no son múltiplos de ocho.
    #[test]
    fn shared_thumbnails_match_the_first_version() {
        let mut seed = 5u32;
        let mut rand = |n: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 10) % n
        };
        let mut photo = |w: usize, h: usize, s: (usize, usize)| -> Vec<Plane> {
            [s, (1, 1), (1, 1)]
                .iter()
                .map(|&(hs, vs)| {
                    let (bw, bh) = (w.div_ceil(8 * s.0) * hs, h.div_ceil(8 * s.1) * vs);
                    let c =
                        (0..bw * bh * 64).map(|i| if rand(3) == 0 { rand(600 >> (i % 64 / 8)) as i16 - 9 } else { 0 });
                    Plane { bw, bh, q: std::array::from_fn(|k| 1. + (k % 5) as f32), c: c.collect(), hs, vs, samp: 0 }
                })
                .collect()
        };
        for (w, h, s) in [(773, 515, (2, 1)), (515, 773, (2, 2)), (401, 97, (1, 1))] {
            let main = photo(w, h, s);
            let sizes = [(160, 120), (91, 61), (16, 16)];
            let thumbs: Vec<_> = sizes.iter().map(|&(w, h)| photo(w, h, (2, 1))).collect();
            let bits = |v: &[Vec<f32>]| v.iter().flatten().map(|x| x.to_bits()).collect::<Vec<_>>();
            for isa in [simd::detect(), Isa::Scalar] {
                let new = predict_thumbs(isa, &main, w, h, &thumbs, &sizes);
                for ((t, &(tw, th)), n) in thumbs.iter().zip(&sizes).zip(&new) {
                    assert!(bits(n) == bits(&predict_thumb(&main, w, h, t, tw, th)));
                }
            }
        }
    }
    #[test]
    fn both_central_tails_are_exact() {
        let mut seed = 17u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            ((seed >> 8) as f32 / (1 << 23) as f32) - 1.
        };
        for _ in 0..5000 {
            let d = Dist {
                pi: std::array::from_fn(|_| rand().abs()),
                mu: std::array::from_fn(|_| rand() * 7.),
                inv: std::array::from_fn(|_| rand().abs() * 40.),
            };
            let off = (rand() * 8.).round_ties_even();
            unsafe {
                let a = tails::<f32>(&d, off + 0.5, 1.);
                let b = tails::<f32>(&d, off - 0.5, -1.);
                assert_eq!(inner_tails::<f32>(&d, off), [a[0], a[1], b[0], b[1]]);
            }
        }
    }
}
