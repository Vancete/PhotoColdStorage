//! Mezcla de logísticas evaluada en vectores. Los bloques de una diagonal se
//! tratan por columnas: una operación SIMD atiende a varios bloques a la vez.
//! El lector evalúa los mismos umbrales con las mismas operaciones, en otro
//! orden, y obtiene por tanto idénticas probabilidades acumuladas.
use crate::range::{Range, TOTAL};
use crate::simd::{vexp, V};

pub const K: usize = 4;
/// Umbrales a cada lado de la media con intervalo propio. Fuera se usa un escape.
const NEAR: i32 = 128;
const FAR: i32 = 1024;
/// Hueco reservado por umbral. Supera con holgura el error de redondeo de la
/// suma, de modo que la función acumulada siempre crece.
const GAP: i32 = 16;
/// Límite de la media, en niveles. Deja sitio a los umbrales en 16 bits.
const LIMIT: f32 = 24000.;

#[inline(always)]
pub fn span(k: usize) -> i32 {
    if k < 6 {
        FAR
    } else {
        NEAR
    }
}

/// Parámetros de una frecuencia para todos los bloques de la diagonal, por columnas.
#[derive(Default)]
pub struct Batch {
    n: usize,
    cols: Vec<f32>,
    /// exp(peso), escala inversa, centro de cada componente
    pub e: Vec<f32>,
    pub inv: Vec<f32>,
    pub mu: Vec<f32>,
    /// 1 / suma de pesos
    pub norm: Vec<f32>,
    /// umbral central de cada bloque
    pub mid: Vec<i32>,
    pub mean: Vec<f32>,
    pub var: Vec<f32>,
    lo: Vec<i32>,
    hi: Vec<i32>,
    edge: [Vec<f32>; 2],
}

impl Batch {
    pub fn reserve(&mut self, n: usize) {
        let n = n.next_multiple_of(16);
        self.n = n;
        self.cols.resize(16 * n, 0.);
        for v in [&mut self.e, &mut self.inv, &mut self.mu] {
            v.resize(K * n, 0.)
        }
        let [low, high] = &mut self.edge;
        for v in [&mut self.norm, &mut self.mean, &mut self.var, low, high] {
            v.resize(n, 0.)
        }
        for v in [&mut self.mid, &mut self.lo, &mut self.hi] {
            v.resize(n, 0)
        }
    }

    /// `out` contiene 16 valores por bloque: pesos, medias, escalas y ganancias de huella.
    /// `shift` ya suma referencia y correcciones. Se le añade aquí la huella.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn prepare<T: V>(
        &mut self,
        n: usize,
        out: &[f32],
        sig: f32,
        iq: f32,
        shift: &[f32],
        prints: &[f32],
        nf: usize,
        stats: bool,
    ) {
        let m = n.next_multiple_of(16);
        assert!(m <= self.n && out.len() >= m * 16 && shift.len() >= m && prints.len() >= nf * self.n);
        for b in (0..m).step_by(16) {
            T::columns(out.as_ptr().add(b * 16), 16, self.cols.as_mut_ptr().add(b), self.n);
        }
        let s = self.n;
        let col = self.cols.as_ptr();
        let (sg, isg) = (T::splat(sig), T::splat(1. / sig));
        for b in (0..m).step_by(T::N) {
            let c = |i: usize| T::load(col.add(i * s + b));
            let mx = c(0).max(c(1)).max(c(2).max(c(3)));
            let mut sum = T::splat(0.);
            let mut base = T::splat(0.);
            let mut second = T::splat(0.);
            let mut sh = T::load(shift.as_ptr().add(b));
            let raw = sh;
            for j in 0..nf {
                sh = c(3 * K + j).fma(T::load(prints.as_ptr().add(j * s + b)), sh);
            }
            for j in 0..K {
                let e = vexp(c(j).sub(mx));
                let ls = c(2 * K + j).max(T::splat(-9.)).min(T::splat(6.));
                let inv = vexp(T::splat(0.).sub(ls)).mul(isg);
                let mu = c(K + j).mul(sg);
                sum = sum.add(e);
                base = e.fma(mu, base);
                if stats {
                    let w = T::splat(1.814).div(inv);
                    second = e.fma(mu.fma(mu, w.mul(w)), second);
                }
                e.store(self.e.as_mut_ptr().add(j * s + b));
                inv.store(self.inv.as_mut_ptr().add(j * s + b));
                mu.add(sh).store(self.mu.as_mut_ptr().add(j * s + b));
            }
            let norm = T::splat(1.).div(sum);
            norm.store(self.norm.as_mut_ptr().add(b));
            let base = base.mul(norm);
            if stats {
                base.add(raw).store(self.mean.as_mut_ptr().add(b));
                second.mul(norm).sub(base.mul(base)).max(T::splat(0.)).store(self.var.as_mut_ptr().add(b));
            }
            let limit = T::splat(LIMIT);
            let y = base.add(sh).mul(T::splat(iq)).min(limit).max(T::splat(0.).sub(limit));
            y.round_i32(self.mid.as_mut_ptr().add(b));
        }
    }

    /// Guarda los valores `v`. El nivel x ocupa el intervalo [(x-1/2)·q, (x+1/2)·q).
    #[inline(always)]
    pub unsafe fn encode<T: V, C: Range>(&mut self, co: &mut C, k: usize, n: usize, q: f32, v: &[i16]) {
        let far = span(k);
        let m = n.next_multiple_of(16);
        assert!(v.len() >= n && m <= self.n);
        for (b, (&v, &mid)) in v[..n].iter().zip(&self.mid).enumerate() {
            // Un valor lejano usa el umbral extremo y añade después 16 bits.
            let x = i32::from(v).clamp(mid - far, mid + far);
            // Producto exacto: caben en los 24 bits de la mantisa.
            self.edge[0][b] = (x as f32 - 0.5) * q;
            self.edge[1][b] = (x as f32 + 0.5) * q;
        }
        let s = self.n;
        for (edge, dst) in self.edge.iter().zip([&mut self.lo, &mut self.hi]) {
            for b in (0..m).step_by(T::N) {
                let t = T::load(edge.as_ptr().add(b));
                let p = |x: &[f32], j: usize| T::load(x.as_ptr().add(j * s + b));
                let mut f = T::splat(0.);
                for j in 0..K {
                    let z = p(&self.mu, j).sub(t).mul(p(&self.inv, j));
                    f = p(&self.e, j).fma(T::splat(1.).div(T::splat(1.).add(vexp(z))), f);
                }
                f.mul(p(&self.norm, 0)).mul(T::splat(scale(far))).round_i32(dst.as_mut_ptr().add(b));
            }
        }
        for (b, &v) in v[..n].iter().enumerate() {
            let j = i32::from(v) - self.mid[b];
            if j > -far && j < far {
                let base = (j + far) * GAP;
                co.put((self.lo[b] + base) as u32, (self.hi[b] + base + GAP) as u32);
            } else {
                if j < 0 {
                    co.put(0, (self.hi[b] + GAP) as u32);
                } else {
                    co.put((self.lo[b] + 2 * far * GAP) as u32, TOTAL);
                }
                co.raw(u32::from(v as u16), 16);
            }
        }
    }

    /// Lee un valor. La búsqueda parte de los 16 umbrales que rodean la media.
    #[inline(always)]
    pub unsafe fn decode<T: V, C: Range>(&self, co: &mut C, k: usize, b: usize, q: f32) -> i16 {
        let far = span(k);
        let s = self.n;
        let mid = self.mid[b];
        let at = co.peek() as i32;
        let gain = T::splat(self.norm[b]);
        let total = T::splat(scale(far));
        let mut c = [0i32; 16];
        let mut first = -7;
        // La función crece, así que la búsqueda termina mucho antes del tope.
        for _ in 0..2 * FAR {
            let base = T::splat((mid + first) as f32 - 0.5);
            for i in (0..16).step_by(T::N) {
                let t = base.add(T::load(RAMP.as_ptr().add(i))).mul(T::splat(q));
                let mut f = T::splat(0.);
                for j in 0..K {
                    let z = T::splat(self.mu[j * s + b]).sub(t).mul(T::splat(self.inv[j * s + b]));
                    f = T::splat(self.e[j * s + b]).fma(T::splat(1.).div(T::splat(1.).add(vexp(z))), f);
                }
                f.mul(gain).mul(total).round_i32(c.as_mut_ptr().add(i));
            }
            // c[i] pasa a ser el principio del intervalo de mid+first+i.
            let mut count = 0;
            for (i, c) in c.iter_mut().enumerate() {
                *c += (first + i as i32 + far) * GAP;
                count += usize::from(*c <= at);
            }
            if count > 0 && count < 16 {
                let j = first + count as i32 - 1;
                if j > -far && j < far {
                    co.put(c[count - 1] as u32, c[count] as u32);
                    return (mid + j) as i16;
                }
            }
            if count == 0 && first <= -far {
                // Todo lo que queda por debajo pertenece al escape inferior.
                co.put(0, c[(1 - far - first) as usize] as u32);
                return co.raw(0, 16) as u16 as i16;
            }
            if count == 16 && first + 15 >= far || count > 0 && first + count as i32 > far {
                co.put(c[(far - first) as usize] as u32, TOTAL);
                return co.raw(0, 16) as u16 as i16;
            }
            if count > 0 && first + (count as i32) <= 1 - far {
                co.put(0, c[(1 - far - first) as usize] as u32);
                return co.raw(0, 16) as u16 as i16;
            }
            first = if count == 0 { (first - 15).max(-far) } else { (first + 15).min(far - 15) };
        }
        mid as i16
    }
}

static RAMP: [f32; 16] = [0., 1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 11., 12., 13., 14., 15.];

/// Parte de la escala que se reparte según la red. El resto son los huecos.
#[inline(always)]
fn scale(far: i32) -> f32 {
    (TOTAL as i32 - (2 * far + 1) * GAP) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::range::{Reader, Writer};
    fn check<T: V>(seed: u32) -> Vec<u8> {
        let mut s = seed;
        let mut rnd = |a: f32, b: f32| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            a + (b - a) * (s >> 8) as f32 / (1 << 24) as f32
        };
        let n = 37;
        let mut w = Writer::new();
        let mut sets = vec![];
        for round in 0..300 {
            let mut out = vec![0f32; 48 * 16];
            for r in out.chunks_mut(16) {
                for j in 0..4 {
                    r[j] = rnd(-9., 9.);
                    r[4 + j] = rnd(-4., 4.);
                    r[8 + j] = rnd(-9., if round % 3 == 0 { 6. } else { 0. });
                    r[12 + j] = rnd(-1., 1.);
                }
            }
            let mut b = Batch::default();
            b.reserve(n);
            let shift: Vec<f32> = (0..48).map(|_| rnd(-900., 900.)).collect();
            let prints: Vec<f32> = (0..48 * 2).map(|_| rnd(-9., 9.)).collect();
            unsafe { b.prepare::<T>(n, &out, 7.25, 1. / 3., &shift, &prints, 2, true) };
            let v: Vec<i16> = (0..n)
                .map(|i| match (round + i) % 11 {
                    0 => 32767,
                    1 => -32768,
                    2 => (b.mid[i] + rnd(-140., 140.) as i32) as i16,
                    3 => (b.mid[i] + 128) as i16,
                    4 => (b.mid[i] - 128) as i16,
                    5 => (b.mid[i] - 127) as i16,
                    6 => (b.mid[i] + 127) as i16,
                    _ => (b.mid[i] + rnd(-9., 9.) as i32) as i16,
                })
                .collect();
            let k = if round % 2 == 0 { 3 } else { 30 };
            unsafe { b.encode::<T, _>(&mut w, k, n, 3., &v) };
            sets.push((b, v, k));
        }
        let data = w.finish();
        let mut r = Reader::new(&data);
        for (b, v, k) in &sets {
            for (i, x) in v.iter().enumerate() {
                assert_eq!(unsafe { b.decode::<T, _>(&mut r, *k, i, 3.) }, *x);
            }
        }
        data
    }
    #[test]
    fn same_bytes_on_every_cpu() {
        let base = check::<f32>(5);
        #[cfg(target_arch = "x86_64")]
        {
            use std::arch::x86_64::*;
            #[target_feature(enable = "avx2,fma,bmi2")]
            unsafe fn a() -> Vec<u8> {
                check::<__m256>(5)
            }
            #[target_feature(enable = "avx512f,avx2,fma,bmi2")]
            unsafe fn b() -> Vec<u8> {
                check::<__m512>(5)
            }
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                assert!(base == unsafe { a() });
            }
            if is_x86_feature_detected!("avx512f") {
                assert!(base == unsafe { b() });
            }
        }
        #[cfg(target_arch = "aarch64")]
        assert!(base == check::<crate::simd::Neon>(5));
    }
}
