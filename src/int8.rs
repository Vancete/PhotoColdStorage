//! Productos de matrices con entradas de 8 bits sin signo y pesos de 8 bits
//! con signo. Los acumuladores de 32 bits son exactos, por lo que todas las
//! rutas (AVX-512 VNNI, AVX2, NEON y escalar) entregan los mismos enteros.
use crate::simd::{fma, Isa};

/// Salidas por panel en las capas anchas.
const WIDE: usize = 64;
/// Punto cero y valor máximo de una entrada.
pub type Input = (u8, u8);

pub struct Dense8 {
    pub ni: usize,
    pub no: usize,
    /// salidas con relleno: 16 en las proyecciones finales, múltiplo de 64 en el resto
    pub ns: usize,
    quads: usize,
    store: Vec<i8>,
    start: usize,
    /// aportación del punto cero de las entradas
    zero: Vec<i32>,
    /// 128 veces la suma de los pesos: lo que falta al multiplicar por entradas con signo
    #[cfg(target_arch = "aarch64")]
    half: Vec<i32>,
    /// ningún par de entradas puede saturar 16 bits
    narrow: bool,
    pub scale: Vec<f32>,
    pub bias: Vec<f32>,
}

impl Dense8 {
    /// `w` por filas de salida: w[o*ni+i], ya en enteros.
    pub fn new(ni: usize, no: usize, w: &[f32], scale: &[f32], bias: &[f32], from: &[Input]) -> Option<Self> {
        if w.len() != ni * no || scale.len() != no || bias.len() != no || from.len() != ni || no == 0 {
            return None;
        }
        // Margen para que la suma de productos nunca salga de 32 bits.
        if ni > 60_000 || w.iter().any(|x| x.abs() > 127. || x.fract() != 0.) {
            return None;
        }
        let ns = if no <= 16 { 16 } else { no.next_multiple_of(WIDE) };
        let panel = ns.min(WIDE);
        let quads = ni.div_ceil(4);
        let mut store = vec![0i8; quads * 4 * ns + 63];
        let start = store.as_ptr().align_offset(64);
        let mut zero = vec![0i32; ns];
        for o in 0..no {
            for i in 0..ni {
                let v = w[o * ni + i] as i8;
                store[start + (o / panel) * quads * panel * 4 + (i / 4) * panel * 4 + (o % panel) * 4 + i % 4] = v;
                zero[o] += i32::from(v) * i32::from(from[i].0);
            }
        }
        let narrow = (0..no).all(|o| {
            w[o * ni..(o + 1) * ni].chunks(2).zip(from.chunks(2)).all(|(w, x)| {
                let sum = |f: fn(f32) -> f32| w.iter().zip(x).map(|(&w, x)| f(w) * f32::from(x.1)).sum::<f32>();
                sum(|w| w.max(0.)) <= 32767. && sum(|w| w.min(0.)) >= -32768.
            })
        });
        let pad = |v: &[f32]| {
            let mut v = v.to_vec();
            v.resize(ns, 0.);
            v
        };
        Some(Dense8 {
            ni,
            no,
            ns,
            quads,
            #[cfg(target_arch = "aarch64")]
            half: (0..ns)
                .map(|o| if o < no { w[o * ni..(o + 1) * ni].iter().map(|w| *w as i32 * 128).sum() } else { 0 })
                .collect(),
            store,
            start,
            zero,
            narrow,
            scale: pad(scale),
            bias: pad(bias),
        })
    }

    /// y = sesgo + (suma − cero) · escala, con `ns` valores por fila.
    pub fn floats(&self, isa: Isa, n: usize, x: &[u8], xs: usize, y: &mut Vec<f32>) {
        if y.len() < n * self.ns {
            y.resize(n * self.ns, 0.);
        }
        self.run(isa, n, x, xs, Out::Floats(y));
    }

    /// ReLU cuantizada: redondeo y recorte a [0, 255]. Las filas de `y` avanzan `ys` bytes.
    /// `side` suma a[j]·g[j] antes del redondeo, con una fila de `ns` valores por bloque.
    #[allow(clippy::too_many_arguments)]
    pub fn bytes(
        &self,
        isa: Isa,
        n: usize,
        x: &[u8],
        xs: usize,
        bias: &[f32],
        side: Option<(&[f32], &[f32])>,
        y: &mut [u8],
        ys: usize,
    ) {
        assert!(n == 0 || ys >= self.ns && y.len() >= (n - 1) * ys + self.ns);
        assert!(bias.len() == self.ns);
        if let Some((a, g)) = side {
            assert!(a.len() >= n * self.ns && g.len() == self.ns);
        }
        self.run(isa, n, x, xs, Out::Bytes { bias, side, y, ys });
    }

    /// Sumas exactas de una fila de pesos por las entradas, sin el punto cero.
    #[cfg(test)]
    fn exact(&self, x: &[u8]) -> Vec<i32> {
        let mut out = vec![0; self.ns];
        for r in &mut out.chunks_exact_mut(self.ns) {
            let panel = self.ns.min(WIDE);
            for (o, r) in r.iter_mut().enumerate() {
                for (i, &x) in x.iter().enumerate().take(self.ni) {
                    let at = (o / panel) * self.quads * panel * 4 + (i / 4) * panel * 4 + (o % panel) * 4 + i % 4;
                    *r += i32::from(self.store[self.start + at]) * i32::from(x);
                }
                *r -= self.zero[o];
            }
        }
        out
    }

    fn run(&self, isa: Isa, n: usize, x: &[u8], xs: usize, out: Out) {
        // La fila debe llegar hasta el múltiplo de cuatro que leen los núcleos.
        let size = self.quads * 4;
        assert!(n == 0 || xs >= size && x.len() >= (n - 1) * xs + size);
        #[cfg(target_arch = "x86_64")]
        // La detección se guarda en caché. Los límites de los punteros se comprueban arriba.
        unsafe {
            if isa == Isa::Avx512 && std::is_x86_feature_detected!("avx512vnni") {
                return native::run512(self, n, x, xs, out);
            }
            if isa != Isa::Scalar {
                return if short_vnni() {
                    native::run256_vnni(self, n, x, xs, out)
                } else {
                    native::run256(self, n, x, xs, out)
                };
            }
        }
        #[cfg(target_arch = "aarch64")]
        if isa == Isa::Neon {
            return unsafe { arm::run(self, n, x, xs, out) };
        }
        let _ = isa;
        self.portable(n, x, xs, out)
    }

    fn portable(&self, n: usize, x: &[u8], xs: usize, mut out: Out) {
        let panel = self.ns.min(WIDE);
        let w = &self.store[self.start..];
        for r in 0..n {
            for p in 0..self.ns / panel {
                let mut acc = [0i32; WIDE];
                for q in 0..self.quads {
                    let a = &x[r * xs + q * 4..][..4];
                    let m = &w[(p * self.quads + q) * panel * 4..][..panel * 4];
                    let a: [i32; 4] = std::array::from_fn(|i| i32::from(a[i]));
                    for (d, m) in acc.iter_mut().zip(m.as_chunks::<4>().0) {
                        *d += (a[0] * i32::from(m[0]) + a[1] * i32::from(m[1]))
                            + (a[2] * i32::from(m[2]) + a[3] * i32::from(m[3]));
                    }
                }
                finish::<false>(self, &acc[..panel], r, p * panel, &mut out);
            }
        }
    }
}

/// Proyección que crece grupo a grupo. Todas las salidas mantienen su suma
/// entera y cada grupo le aplica después su propia escala y su sesgo.
pub struct Running {
    pub no: usize,
    /// Cuartetos de entradas de cada paso y lugar de sus pesos.
    steps: Vec<(usize, usize)>,
    /// Bytes por bloque de las entradas del paso más ancho.
    pub width: usize,
    /// Pesos por paso, en paneles: [paso][salida / 64][cuarteto][64][4]
    store: Vec<i8>,
    start: usize,
    /// Por paso, con el punto cero de las entradas ya descontado.
    scale: Vec<f32>,
    bias: Vec<f32>,
    /// Unidades enteras por unidad real de la parte que aporta el tronco.
    unit: Vec<f32>,
    /// Por paso, como en `Dense8`.
    #[cfg(target_arch = "aarch64")]
    half: Vec<i32>,
    narrow: bool,
}

impl Running {
    /// `w[p][o][i]` son los pesos del paso p+1. El primero no tiene entradas.
    /// `gain` y `bias` tienen una fila por paso y `unit` es el valor real de una unidad de la suma.
    pub fn new(no: usize, from: &[Input], w: &[f32], unit: &[f32], gain: &[f32], bias: &[f32]) -> Option<Running> {
        Self::varied(no, &vec![from; (gain.len() / no.max(1)).checked_sub(1)?], w, unit, gain, bias)
    }

    /// Igual, con las entradas propias de cada paso a partir del segundo.
    pub fn varied(
        no: usize,
        from: &[&[Input]],
        w: &[f32],
        unit: &[f32],
        gain: &[f32],
        bias: &[f32],
    ) -> Option<Running> {
        let (steps, total) = (gain.len() / no.max(1), from.iter().map(|f| f.len()).sum::<usize>());
        let shaped = no > 0 && no.is_multiple_of(WIDE) && steps > 0 && from.len() == steps - 1 && unit.len() == no;
        if !shaped || from.iter().any(|f| f.is_empty()) || gain.len() != steps * no || bias.len() != gain.len() {
            return None;
        }
        if w.len() != total * no || total > 4096 || w.iter().any(|x| x.abs() > 127. || x.fract() != 0.) {
            return None;
        }
        if !unit.iter().all(|u| *u > 0. && u.is_normal() && (1. / u).is_normal()) {
            return None;
        }
        let mut place = vec![(0, 0)];
        let mut size = 0;
        for f in from {
            place.push((f.len().div_ceil(4), size));
            size += f.len().div_ceil(4) * 4 * no;
        }
        let mut store = vec![0i8; size + 63];
        let start = store.as_ptr().align_offset(64);
        let mut zero = vec![0i32; no];
        let (mut scales, mut shifts) = (vec![], vec![]);
        let mut narrow = true;
        let mut rest = w;
        #[cfg(target_arch = "aarch64")]
        let mut half = vec![0; no];
        for p in 0..steps {
            for o in 0..no {
                if p > 0 {
                    let (from, (quads, offset)) = (from[p - 1], place[p]);
                    let (w, after) = rest.split_at(from.len());
                    rest = after;
                    for (i, &v) in w.iter().enumerate() {
                        let at = offset + (o / WIDE * WIDE * quads + i / 4 * WIDE + o % WIDE) * 4 + i % 4;
                        store[start + at] = v as i8;
                        zero[o] += v as i32 * i32::from(from[i].0);
                    }
                    #[cfg(target_arch = "aarch64")]
                    half.push(w.iter().map(|w| *w as i32 * 128).sum());
                    narrow &= w.chunks(2).zip(from.chunks(2)).all(|(w, x)| {
                        let sum = |f: fn(f32) -> f32| w.iter().zip(x).map(|(&w, x)| f(w) * f32::from(x.1)).sum::<f32>();
                        sum(|w| w.max(0.)) <= 32767. && sum(|w| w.min(0.)) >= -32768.
                    });
                }
                let scale = unit[o] * gain[p * no + o];
                scales.push(scale);
                shifts.push(fma(-(zero[o] as f32), scale, bias[p * no + o]));
            }
        }
        let unit = unit.iter().map(|u| 1. / u).collect();
        Some(Running {
            #[cfg(target_arch = "aarch64")]
            half,
            no,
            width: place.iter().map(|p| p.0 * 4).max().unwrap_or(0),
            steps: place,
            store,
            start,
            scale: scales,
            bias: shifts,
            unit,
            narrow,
        })
    }

    /// Empieza las sumas de `n` bloques con la parte real `a`, redondeada a unidades enteras.
    #[allow(clippy::manual_clamp)] // el mismo orden que las rutas vectoriales
    pub fn begin(&self, isa: Isa, n: usize, a: &[f32], acc: &mut [i32]) {
        assert!(a.len() >= n * self.no && acc.len() >= n * self.no && self.unit.len() == self.no);
        #[cfg(target_arch = "x86_64")]
        if isa != Isa::Scalar {
            // AVX-512 implica AVX2 y los tamaños ya están comprobados.
            return unsafe { native::begin(self, n, a, acc) };
        }
        let _ = isa;
        for (acc, a) in acc.chunks_exact_mut(self.no).zip(a.chunks_exact(self.no)).take(n) {
            for ((s, a), u) in acc.iter_mut().zip(a).zip(&self.unit) {
                *s = (a * u).max(-LIMIT).min(LIMIT).round_ties_even() as i32;
            }
        }
    }

    /// Añade las entradas del paso `p` y convierte las sumas en activaciones de un byte.
    #[allow(clippy::manual_clamp)]
    pub fn step(&self, isa: Isa, p: usize, n: usize, x: &[u8], acc: &mut [i32], y: &mut [u8]) {
        let no = self.no;
        let (quads, offset) = self.steps[p];
        assert!((p + 1) * no <= self.scale.len() && x.len() >= n * quads * 4);
        assert!(acc.len() >= n * no && y.len() >= n * no);
        #[cfg(target_arch = "x86_64")]
        unsafe {
            if isa == Isa::Avx512
                && std::is_x86_feature_detected!("avx512vnni")
                && std::is_x86_feature_detected!("avx512bw")
            {
                return match quads {
                    1 => native::step512::<1>(self, p, n, x, acc, y),
                    2 => native::step512::<2>(self, p, n, x, acc, y),
                    4 => native::step512::<4>(self, p, n, x, acc, y),
                    _ => native::step512::<0>(self, p, n, x, acc, y),
                };
            }
            if isa != Isa::Scalar {
                return native::step256(self, p, n, x, acc, y);
            }
        }
        #[cfg(target_arch = "aarch64")]
        if isa == Isa::Neon {
            return unsafe { arm::step(self, p, n, x, acc, y) };
        }
        let _ = isa;
        let width = quads * 4;
        let w = &self.store[self.start + offset..][..no * width];
        let (scale, bias) = (&self.scale[p * no..][..no], &self.bias[p * no..][..no]);
        for r in 0..n {
            let x = &x[r * width..][..width];
            let (acc, y) = (&mut acc[r * no..][..no], &mut y[r * no..][..no]);
            for (o, (s, y)) in acc.iter_mut().zip(y).enumerate() {
                if p > 0 {
                    for (q, x) in x.as_chunks::<4>().0.iter().enumerate() {
                        let m = &w[(o / WIDE * WIDE * quads + q * WIDE + o % WIDE) * 4..][..4];
                        *s += (0..4).map(|i| i32::from(x[i]) * i32::from(m[i])).sum::<i32>();
                    }
                }
                let v = fma(*s as f32, scale[o], bias[o]);
                *y = v.min(255.).max(0.).round_ties_even() as u8;
            }
        }
    }
}
/// Deja margen en 32 bits para sumar después todas las entradas.
const LIMIT: f32 = 1_073_741_824.;

/// AVX-VNNI de 256 bits, presente en equipos sin AVX-512. PCS_ISA=avx2 lo descarta.
#[cfg(target_arch = "x86_64")]
fn short_vnni() -> bool {
    static YES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *YES.get_or_init(|| {
        std::is_x86_feature_detected!("avxvnni") && std::env::var("PCS_ISA").unwrap_or_default() != "avx2"
    })
}

/// Destino de una capa.
enum Out<'a> {
    Floats(&'a mut [f32]),
    Bytes { bias: &'a [f32], side: Option<(&'a [f32], &'a [f32])>, y: &'a mut [u8], ys: usize },
}

/// Convierte las sumas de las salidas `from..from+acc.len()` del bloque `r`.
/// `HARD`: quien la llama se compila con la instrucción FMA.
#[inline(always)]
fn finish<const HARD: bool>(d: &Dense8, acc: &[i32], r: usize, from: usize, out: &mut Out) {
    let k = acc.len();
    let (zero, scale) = (&d.zero[from..from + k], &d.scale[from..from + k]);
    let fma = |a: f32, b: f32, c: f32| if HARD { a.mul_add(b, c) } else { fma(a, b, c) };
    match out {
        Out::Floats(y) => {
            let y = &mut y[r * d.ns + from..][..k];
            let bias = &d.bias[from..from + k];
            for j in 0..k {
                y[j] = fma((acc[j] - zero[j]) as f32, scale[j], bias[j]);
            }
        }
        Out::Bytes { bias, side, y, ys } => {
            let y = &mut y[r * *ys + from..][..k];
            let bias = &bias[from..from + k];
            let mut v = [0f32; WIDE];
            let v = &mut v[..k];
            for j in 0..k {
                v[j] = fma((acc[j] - zero[j]) as f32, scale[j], bias[j]);
            }
            if let Some((a, g)) = side {
                let (a, g) = (&a[r * d.ns + from..][..k], &g[from..from + k]);
                for j in 0..k {
                    v[j] = fma(a[j], g[j], v[j]);
                }
            }
            for j in 0..k {
                // El recorte garantiza que el valor cabe en un byte.
                y[j] = v[j].clamp(0., 255.).round_ties_even() as u8;
            }
        }
    }
}

/// SDOT solo multiplica bytes con signo. A las entradas se les resta 128 y `half` lo compensa.
#[cfg(target_arch = "aarch64")]
mod arm {
    use super::{finish, Dense8, Out, Running, WIDE};
    use std::arch::aarch64::*;

    /// Cuatro bytes de entrada, con signo y repetidos.
    #[inline(always)]
    unsafe fn four(x: *const u8) -> int8x16_t {
        let v = vdupq_n_u32(x.cast::<u32>().read_unaligned());
        vreinterpretq_s8_u8(veorq_u8(vreinterpretq_u8_u32(v), vdupq_n_u8(128)))
    }

    #[inline]
    #[target_feature(enable = "neon,dotprod")]
    #[allow(clippy::needless_range_loop)]
    unsafe fn dot<const R: usize>(
        quads: usize,
        x: *const u8,
        xs: usize,
        w: *const i8,
        ws: usize,
        half: *const i32,
        y: *mut i32,
    ) {
        let start: [int32x4_t; 4] = std::array::from_fn(|c| unsafe { vld1q_s32(half.add(c * 4)) });
        let mut a = [start; R];
        for q in 0..quads {
            let m: [int8x16_t; 4] = std::array::from_fn(|c| unsafe { vld1q_s8(w.add(q * ws + c * 16)) });
            for r in 0..R {
                let v = four(x.add(r * xs + q * 4));
                for c in 0..4 {
                    a[r][c] = vdotq_s32(a[r][c], v, m[c]);
                }
            }
        }
        for r in 0..R {
            for c in 0..4 {
                vst1q_s32(y.add((r * 4 + c) * 4), a[r][c]);
            }
        }
    }

    #[target_feature(enable = "neon,dotprod")]
    pub unsafe fn run(d: &Dense8, n: usize, x: &[u8], xs: usize, mut out: Out) {
        let panel = d.ns.min(WIDE);
        let mut acc = [0i32; 4 * 16];
        for part in 0..d.ns / 16 {
            let w = part * 16 / panel * d.quads * panel * 4 + part * 16 % panel * 4;
            let (w, half) = (d.store.as_ptr().add(d.start + w), d.half.as_ptr().add(part * 16));
            let mut r = 0;
            while r < n {
                let xp = x.as_ptr().add(r * xs);
                let rows = if n - r >= 4 {
                    dot::<4>(d.quads, xp, xs, w, panel * 4, half, acc.as_mut_ptr());
                    4
                } else {
                    dot::<1>(d.quads, xp, xs, w, panel * 4, half, acc.as_mut_ptr());
                    1
                };
                for i in 0..rows {
                    finish::<true>(d, &acc[i * 16..i * 16 + 16], r + i, part * 16, &mut out);
                }
                r += rows;
            }
        }
    }

    #[target_feature(enable = "neon,dotprod")]
    pub unsafe fn step(d: &Running, p: usize, n: usize, x: &[u8], acc: &mut [i32], y: &mut [u8]) {
        let ((quads, offset), no) = (d.steps[p], d.no);
        let w = d.store.as_ptr().add(d.start + offset);
        let (scale, bias) = (d.scale.as_ptr().add(p * no), d.bias.as_ptr().add(p * no));
        let (half, high) = (d.half.as_ptr().add(p * no), vdupq_n_f32(255.));
        for r in 0..n {
            let xp = x.as_ptr().add(r * quads * 4);
            let (acc, y) = (acc.as_mut_ptr().add(r * no), y.as_mut_ptr().add(r * no));
            for j in (0..no).step_by(16) {
                let mut v = [vdupq_n_s32(0); 4];
                for (c, v) in v.iter_mut().enumerate() {
                    let j = j + c * 4;
                    let mut s = vld1q_s32(acc.add(j));
                    if p > 0 {
                        s = vaddq_s32(s, vld1q_s32(half.add(j)));
                        for q in 0..quads {
                            let m = w.add((j / WIDE * WIDE * quads + q * WIDE + j % WIDE) * 4);
                            s = vdotq_s32(s, four(xp.add(q * 4)), vld1q_s8(m));
                        }
                        vst1q_s32(acc.add(j), s);
                    }
                    let f = vfmaq_f32(vld1q_f32(bias.add(j)), vcvtq_f32_s32(s), vld1q_f32(scale.add(j)));
                    // Los negativos se recortan al empaquetar.
                    *v = vcvtnq_s32_f32(vminq_f32(f, high));
                }
                let pack = |a, b| vcombine_s16(vqmovn_s32(a), vqmovn_s32(b));
                let (low, up) = (pack(v[0], v[1]), pack(v[2], v[3]));
                vst1q_u8(y.add(j), vcombine_u8(vqmovun_s16(low), vqmovun_s16(up)));
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod native {
    use super::{finish, Dense8, Out, Running, LIMIT, WIDE};
    use std::arch::x86_64::*;

    const ROWS: usize = 12;

    #[target_feature(enable = "avx512f,avx512vnni,avx2,fma,bmi2")]
    pub unsafe fn run512(d: &Dense8, n: usize, x: &[u8], xs: usize, mut out: Out) {
        #[inline(always)]
        #[allow(clippy::needless_range_loop)]
        unsafe fn dot<const R: usize, const C: usize>(
            quads: usize,
            x: *const u8,
            xs: usize,
            w: *const i8,
            y: *mut i32,
        ) {
            let mut a = [[_mm512_setzero_si512(); C]; R];
            for q in 0..quads {
                let m: [__m512i; C] = std::array::from_fn(|c| _mm512_loadu_si512(w.add((q * C + c) * 64).cast()));
                for r in 0..R {
                    let v = _mm512_set1_epi32(x.add(r * xs + q * 4).cast::<i32>().read_unaligned());
                    for c in 0..C {
                        a[r][c] = _mm512_dpbusd_epi32(a[r][c], v, m[c]);
                    }
                }
            }
            for r in 0..R {
                for c in 0..C {
                    _mm512_storeu_si512(y.add((r * C + c) * 16).cast(), a[r][c]);
                }
            }
        }
        #[inline(always)]
        unsafe fn close(d: &Dense8, acc: *const i32, r: usize, from: usize, panel: usize, out: &mut Out) {
            for j in (0..panel).step_by(16) {
                let o = from + j;
                let v = _mm512_sub_epi32(
                    _mm512_loadu_si512(acc.add(j).cast()),
                    _mm512_loadu_si512(d.zero.as_ptr().add(o).cast()),
                );
                let v = _mm512_cvtepi32_ps(v);
                let scale = _mm512_loadu_ps(d.scale.as_ptr().add(o));
                match out {
                    Out::Floats(y) => {
                        let v = _mm512_fmadd_ps(v, scale, _mm512_loadu_ps(d.bias.as_ptr().add(o)));
                        _mm512_storeu_ps(y.as_mut_ptr().add(r * d.ns + o), v);
                    }
                    Out::Bytes { bias, side, y, ys } => {
                        let mut v = _mm512_fmadd_ps(v, scale, _mm512_loadu_ps(bias.as_ptr().add(o)));
                        if let Some((a, g)) = side {
                            let a = _mm512_loadu_ps(a.as_ptr().add(r * d.ns + o));
                            v = _mm512_fmadd_ps(a, _mm512_loadu_ps(g.as_ptr().add(o)), v);
                        }
                        let v = _mm512_min_ps(_mm512_max_ps(v, _mm512_setzero_ps()), _mm512_set1_ps(255.));
                        let v = _mm512_cvtepi32_epi8(_mm512_cvtps_epi32(v));
                        _mm_storeu_si128(y.as_mut_ptr().add(r * *ys + o).cast(), v);
                    }
                }
            }
        }
        let panel = d.ns.min(WIDE);
        let mut acc = [0i32; ROWS * WIDE];
        let y = acc.as_mut_ptr();
        for p in 0..d.ns / panel {
            let w = d.store.as_ptr().add(d.start + p * d.quads * panel * 4);
            let mut r = 0;
            while r < n {
                let xp = x.as_ptr().add(r * xs);
                let left = n - r;
                let rows = if panel == 16 {
                    match left {
                        12.. => {
                            dot::<12, 1>(d.quads, xp, xs, w, y);
                            12
                        }
                        4.. => {
                            dot::<4, 1>(d.quads, xp, xs, w, y);
                            4
                        }
                        _ => {
                            dot::<1, 1>(d.quads, xp, xs, w, y);
                            1
                        }
                    }
                } else {
                    match left {
                        6.. => {
                            dot::<6, 4>(d.quads, xp, xs, w, y);
                            6
                        }
                        3.. => {
                            dot::<3, 4>(d.quads, xp, xs, w, y);
                            3
                        }
                        _ => {
                            dot::<1, 4>(d.quads, xp, xs, w, y);
                            1
                        }
                    }
                };
                for i in 0..rows {
                    close(d, y.add(i * panel), r + i, p * panel, panel, &mut out);
                }
                r += rows;
            }
        }
    }

    // Las sumas van por paneles: [salida / 64][bloque][64]. Así cada panel y sus pesos caben en la
    // memoria más cercana mientras se recorren todos los bloques.
    #[target_feature(enable = "avx2,fma")]
    pub unsafe fn begin(d: &Running, n: usize, a: &[f32], acc: &mut [i32]) {
        let (low, high) = (_mm256_set1_ps(-LIMIT), _mm256_set1_ps(LIMIT));
        for r in 0..n {
            for j in (0..d.no).step_by(8) {
                let v = _mm256_loadu_ps(a.as_ptr().add(r * d.no + j));
                let v = _mm256_mul_ps(v, _mm256_loadu_ps(d.unit.as_ptr().add(j)));
                let v = _mm256_cvtps_epi32(_mm256_min_ps(_mm256_max_ps(v, low), high));
                let at = (j / WIDE * n + r) * WIDE + j % WIDE;
                _mm256_storeu_si256(acc.as_mut_ptr().add(at).cast(), v);
            }
        }
    }

    /// `Q` cuartetos por paso, o 0 si solo se conocen al ejecutar.
    #[target_feature(enable = "avx512f,avx512bw,avx512vnni,avx2,fma,bmi2")]
    pub unsafe fn step512<const Q: usize>(d: &Running, p: usize, n: usize, x: &[u8], acc: &mut [i32], y: &mut [u8]) {
        let (quads, no) = (if Q == 0 { d.steps[p].0 } else { Q }, d.no);
        let high = _mm512_set1_ps(255.);
        // Los empaquetados trabajan por carriles de 128 bits.
        let order = _mm512_setr_epi32(0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15);
        let w = d.store.as_ptr().add(d.start + d.steps[p].1);
        let (scale, bias) = (d.scale.as_ptr().add(p * no), d.bias.as_ptr().add(p * no));
        for j in (0..no).step_by(WIDE) {
            let weight = |q: usize, c: usize| _mm512_loadu_si512(w.add((j * quads + q * WIDE + c * 16) * 4).cast());
            // Con el número de cuartetos conocido, los pesos se quedan en registros.
            let held: [[__m512i; 4]; Q] = std::array::from_fn(|q| {
                std::array::from_fn(|c| if p > 0 { weight(q, c) } else { _mm512_setzero_si512() })
            });
            let scale: [__m512; 4] = std::array::from_fn(|c| _mm512_loadu_ps(scale.add(j + c * 16)));
            let bias: [__m512; 4] = std::array::from_fn(|c| _mm512_loadu_ps(bias.add(j + c * 16)));
            for r in 0..n {
                let at = acc.as_mut_ptr().add(j * n + r * WIDE);
                let mut v: [__m512i; 4] = std::array::from_fn(|c| _mm512_loadu_si512(at.add(c * 16).cast()));
                if p > 0 {
                    let x = x.as_ptr().add(r * quads * 4).cast::<i32>();
                    #[allow(clippy::needless_range_loop)] // `held` puede estar vacío
                    for q in 0..quads {
                        let x = _mm512_set1_epi32(x.add(q).read_unaligned());
                        for (c, v) in v.iter_mut().enumerate() {
                            *v = _mm512_dpbusd_epi32(*v, x, if Q == 0 { weight(q, c) } else { held[q][c] });
                        }
                    }
                    for (c, v) in v.iter().enumerate() {
                        _mm512_storeu_si512(at.add(c * 16).cast(), *v);
                    }
                }
                for (c, v) in v.iter_mut().enumerate() {
                    let f = _mm512_fmadd_ps(_mm512_cvtepi32_ps(*v), scale[c], bias[c]);
                    // Los negativos se recortan al empaquetar.
                    *v = _mm512_cvtps_epi32(_mm512_min_ps(f, high));
                }
                let v = _mm512_packus_epi16(_mm512_packs_epi32(v[0], v[1]), _mm512_packs_epi32(v[2], v[3]));
                _mm512_storeu_si512(y.as_mut_ptr().add(r * no + j).cast(), _mm512_permutexvar_epi32(order, v));
            }
        }
    }

    #[target_feature(enable = "avx2,fma,bmi2")]
    pub unsafe fn step256(d: &Running, p: usize, n: usize, x: &[u8], acc: &mut [i32], y: &mut [u8]) {
        let ((quads, offset), no) = (d.steps[p], d.no);
        let (high, ones, even) = (_mm256_set1_ps(255.), _mm256_set1_epi16(1), _mm256_set1_epi16(255));
        let order = _mm256_setr_epi32(0, 4, 1, 5, 2, 6, 3, 7);
        let w = d.store.as_ptr().add(d.start + offset);
        let (scale, bias) = (d.scale.as_ptr().add(p * no), d.bias.as_ptr().add(p * no));
        for j in (0..no).step_by(32) {
            let (panel, inside) = (j / WIDE * WIDE, j % WIDE);
            for r in 0..n {
                let xp = x.as_ptr().add(r * quads * 4).cast::<i32>();
                let at = acc.as_mut_ptr().add(panel * n + r * WIDE + inside);
                let mut v: [__m256i; 4] = std::array::from_fn(|c| _mm256_loadu_si256(at.add(c * 8).cast()));
                if p > 0 {
                    for q in 0..quads {
                        let x = _mm256_set1_epi32(xp.add(q).read_unaligned());
                        let m = w.add((panel * quads + q * WIDE + inside) * 4);
                        for (c, v) in v.iter_mut().enumerate() {
                            let m = _mm256_loadu_si256(m.add(c * 32).cast());
                            let t = if d.narrow {
                                _mm256_madd_epi16(_mm256_maddubs_epi16(x, m), ones)
                            } else {
                                // Un producto por carril, sin riesgo de saturar.
                                let e = _mm256_maddubs_epi16(_mm256_and_si256(x, even), m);
                                let o = _mm256_maddubs_epi16(_mm256_andnot_si256(even, x), m);
                                _mm256_add_epi32(_mm256_madd_epi16(e, ones), _mm256_madd_epi16(o, ones))
                            };
                            *v = _mm256_add_epi32(*v, t);
                        }
                    }
                    for (c, v) in v.iter().enumerate() {
                        _mm256_storeu_si256(at.add(c * 8).cast(), *v);
                    }
                }
                for (c, v) in v.iter_mut().enumerate() {
                    let f = _mm256_fmadd_ps(
                        _mm256_cvtepi32_ps(*v),
                        _mm256_loadu_ps(scale.add(j + c * 8)),
                        _mm256_loadu_ps(bias.add(j + c * 8)),
                    );
                    *v = _mm256_cvtps_epi32(_mm256_min_ps(f, high));
                }
                let v = _mm256_packus_epi16(_mm256_packs_epi32(v[0], v[1]), _mm256_packs_epi32(v[2], v[3]));
                _mm256_storeu_si256(y.as_mut_ptr().add(r * no + j).cast(), _mm256_permutevar8x32_epi32(v, order));
            }
        }
    }

    /// Recorrido común de las rutas de 256 bits.
    macro_rules! run256 {
        ($(#[$doc:meta])* $name:ident, $features:literal, $kernel:expr) => {
            $(#[$doc])*
            #[target_feature(enable = $features)]
            pub unsafe fn $name(d: &Dense8, n: usize, x: &[u8], xs: usize, mut out: Out) {
                let panel = d.ns.min(WIDE);
                let mut acc = [0i32; 4 * 16];
                let kernel = $kernel;
                for part in 0..d.ns / 16 {
                    let w = part * 16 / panel * d.quads * panel * 4 + part * 16 % panel * 4;
                    let w = d.store.as_ptr().add(d.start + w);
                    let mut r = 0;
                    while r < n {
                        let rows = if n - r >= 4 { 4 } else { 1 };
                        kernel(d, rows, x.as_ptr().add(r * xs), xs, w, panel * 4, acc.as_mut_ptr());
                        for i in 0..rows {
                            finish::<true>(d, &acc[i * 16..i * 16 + 16], r + i, part * 16, &mut out);
                        }
                        r += rows;
                    }
                }
            }
        };
    }
    macro_rules! dot256 {
        ($name:ident, $features:literal, |$sum:ident, $x:ident, $w:ident| $step:expr) => {
            #[target_feature(enable = $features)]
            #[inline]
            #[allow(clippy::needless_range_loop)]
            unsafe fn $name<const R: usize>(
                quads: usize,
                x: *const u8,
                xs: usize,
                w: *const i8,
                ws: usize,
                y: *mut i32,
            ) {
                let mut a = [[_mm256_setzero_si256(); 2]; R];
                for q in 0..quads {
                    let m: [__m256i; 2] =
                        std::array::from_fn(|c| unsafe { _mm256_loadu_si256(w.add(q * ws + c * 32).cast()) });
                    for r in 0..R {
                        let $x = _mm256_set1_epi32(x.add(r * xs + q * 4).cast::<i32>().read_unaligned());
                        for c in 0..2 {
                            let ($sum, $w) = (a[r][c], m[c]);
                            a[r][c] = $step;
                        }
                    }
                }
                for r in 0..R {
                    for c in 0..2 {
                        _mm256_storeu_si256(y.add((r * 2 + c) * 8).cast(), a[r][c]);
                    }
                }
            }
        };
    }
    // MADDUBS suma dos productos en 16 bits. Es exacto si la matriz lo permite.
    dot256!(pairs, "avx2,fma,bmi2", |sum, x, w| _mm256_add_epi32(
        sum,
        _mm256_madd_epi16(_mm256_maddubs_epi16(x, w), _mm256_set1_epi16(1))
    ));
    // En otro caso, separar los bytes pares e impares deja un producto por carril.
    dot256!(split, "avx2,fma,bmi2", |sum, x, w| {
        let (ones, even) = (_mm256_set1_epi16(1), _mm256_set1_epi16(255));
        let lo = _mm256_madd_epi16(_mm256_maddubs_epi16(_mm256_and_si256(x, even), w), ones);
        let hi = _mm256_madd_epi16(_mm256_maddubs_epi16(_mm256_andnot_si256(even, x), w), ones);
        _mm256_add_epi32(sum, _mm256_add_epi32(lo, hi))
    });
    dot256!(vnni, "avx2,fma,bmi2,avxvnni", |sum, x, w| _mm256_dpbusd_avx_epi32(sum, x, w));
    run256!(
        /// AVX2 sin instrucciones de redes neuronales.
        run256,
        "avx2,fma,bmi2",
        |d: &Dense8, rows, x, xs, w, ws, y| match (d.narrow, rows) {
            (true, 4) => pairs::<4>(d.quads, x, xs, w, ws, y),
            (true, _) => pairs::<1>(d.quads, x, xs, w, ws, y),
            (false, 4) => split::<4>(d.quads, x, xs, w, ws, y),
            (false, _) => split::<1>(d.quads, x, xs, w, ws, y),
        }
    );
    run256!(
        /// AVX2 con AVX-VNNI.
        run256_vnni,
        "avx2,fma,bmi2,avxvnni",
        |d: &Dense8, rows, x, xs, w, ws, y| if rows == 4 {
            vnni::<4>(d.quads, x, xs, w, ws, y)
        } else {
            vnni::<1>(d.quads, x, xs, w, ws, y)
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_on_every_cpu() {
        let mut s = 3u32;
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s >> 9
        };
        for (ni, no) in [(12, 256), (180, 192), (961, 64), (256, 16), (3, 13), (1700, 70), (0, 128)] {
            // Incluye los extremos que saturarían con MADDUBS.
            let w: Vec<f32> =
                (0..ni * no).map(|i| if i % 3 == 0 { 127. } else { (rnd() % 255) as f32 - 127. }).collect();
            let zp: Vec<Input> = (0..ni).map(|i| if i % 2 == 0 { (128, 255) } else { (0, 255) }).collect();
            let sc: Vec<f32> = (0..no).map(|_| (rnd() % 1000) as f32 * 1e-6).collect();
            let bi: Vec<f32> = (0..no).map(|_| (rnd() % 1000) as f32 * 0.1).collect();
            let d = Dense8::new(ni, no, &w, &sc, &bi, &zp).unwrap();
            let xs = ni.next_multiple_of(4) + 8;
            for n in [1, 2, 5, 13, 29] {
                let x: Vec<u8> = (0..n * xs).map(|_| if rnd() % 3 == 0 { 255 } else { rnd() as u8 }).collect();
                let side: Vec<f32> = (0..n * d.ns).map(|_| (rnd() % 100) as f32 - 50.).collect();
                let gain: Vec<f32> = (0..d.ns).map(|_| (rnd() % 100) as f32 * 0.02).collect();
                let ys = d.ns + 24;
                let run = |isa| {
                    let (mut y, mut b, mut c) = (vec![], vec![0; n * ys], vec![0; n * ys]);
                    d.floats(isa, n, &x, xs, &mut y);
                    d.bytes(isa, n, &x, xs, &d.bias, Some((&side, &gain)), &mut b, ys);
                    d.bytes(isa, n, &x, xs, &d.bias, None, &mut c, ys);
                    (y.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b, c)
                };
                let base = run(Isa::Scalar);
                for r in 0..n {
                    let sums = d.exact(&x[r * xs..]);
                    for o in 0..no {
                        let e: i32 = (0..ni)
                            .map(|i| (i32::from(x[r * xs + i]) - i32::from(zp[i].0)) * w[o * ni + i] as i32)
                            .sum();
                        assert_eq!(sums[o], e);
                        assert_eq!(base.0[r * d.ns + o], (e as f32).mul_add(sc[o], bi[o]).to_bits());
                    }
                }
                assert!(base == run(crate::simd::detect()));
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                    assert!(base == run(Isa::Avx2));
                    // Las dos rutas de 256 bits, se use o no VNNI en este equipo.
                    let mut y = vec![0.; n * d.ns];
                    unsafe { native::run256(&d, n, &x, xs, Out::Floats(&mut y)) };
                    assert!(y.iter().map(|v| v.to_bits()).eq(base.0.iter().copied()));
                    if is_x86_feature_detected!("avxvnni") {
                        y.fill(0.);
                        unsafe { native::run256_vnni(&d, n, &x, xs, Out::Floats(&mut y)) };
                        assert!(y.iter().map(|v| v.to_bits()).eq(base.0.iter().copied()));
                    }
                }
            }
        }
    }

    /// Acumular las entradas paso a paso da la misma suma que hacerlo de una vez.
    #[test]
    fn running_sums_are_exact() {
        let mut s = 9u32;
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s >> 9
        };
        for (ni, limit) in [(4, 127), (4, 63), (8, 127), (2, 127), (12, 63)] {
            let (no, n, steps) = (192, 7, 9);
            let zp: Vec<Input> = (0..ni).map(|i| if i < ni / 2 { (128, 255) } else { (0, 255) }).collect();
            let w: Vec<f32> =
                (0..(steps - 1) * no * ni).map(|_| (rnd() % (2 * limit + 1)) as f32 - limit as f32).collect();
            let mut some = |n: usize, k: f32| -> Vec<f32> { (0..n).map(|_| (1 + rnd() % 1000) as f32 * k).collect() };
            let (unit, gain, bias) = (some(no, 1e-5), some(steps * no, 2e-2), some(steps * no, 0.1));
            let a = some(n * no, 0.05);
            let d = Running::new(no, &zp, &w, &unit, &gain, &bias).unwrap();
            let x: Vec<Vec<u8>> = (0..steps)
                .map(|_| (0..n * d.width).map(|_| if rnd() % 3 == 0 { 255 } else { rnd() as u8 }).collect())
                .collect();
            let mut all = vec![Isa::Scalar, crate::simd::detect()];
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                all.push(Isa::Avx2);
            }
            // La ruta escalar guarda las sumas por filas: sirve de referencia para las demás.
            let (mut base, mut first) = (vec![], vec![0; n * no]);
            d.begin(Isa::Scalar, n, &a, &mut first);
            for isa in all {
                let (mut acc, mut y, mut seen) = (vec![0; n * no], vec![0u8; n * no], vec![]);
                d.begin(isa, n, &a, &mut acc);
                let mut sums = first.clone();
                for p in 0..steps {
                    d.step(isa, p, n, &x[p], &mut acc, &mut y);
                    for (i, s) in sums.iter_mut().enumerate().filter(|_| p > 0) {
                        let w = &w[((p - 1) * no + i % no) * ni..][..ni];
                        *s += (0..ni).map(|j| i32::from(x[p][i / no * d.width + j]) * w[j] as i32).sum::<i32>();
                    }
                    // Las rutas x86 guardan las sumas por paneles de 64 salidas.
                    let panels = isa != Isa::Scalar && cfg!(target_arch = "x86_64");
                    for (i, s) in sums.iter().enumerate() {
                        let (r, j) = (i / no, i % no);
                        assert_eq!(acc[if panels { (j / WIDE * n + r) * WIDE + j % WIDE } else { i }], *s);
                    }
                    seen.push(y.clone());
                }
                if base.is_empty() {
                    base = seen;
                    assert!(base.iter().flatten().any(|v| *v == 255) && base.iter().flatten().any(|v| *v == 0));
                } else {
                    assert!(base == seen);
                }
            }
        }
    }

    /// El entrenamiento limita a 128 la suma de dos pesos vecinos del mismo signo.
    #[test]
    fn balanced_pairs_never_saturate() {
        for (pair, narrow) in [([64., 64.], true), ([-64., -64.], true), ([127., -127.], true), ([65., 64.], false)] {
            let w: Vec<f32> = pair.iter().cycle().take(128).copied().collect();
            let d = Dense8::new(8, 16, &w, &[1.; 16], &[0.; 16], &[(0, 255); 8]).unwrap();
            assert_eq!(d.narrow, narrow);
            for x in [[255; 8], [255, 0, 255, 0, 255, 0, 255, 0]] {
                let exact = w[..8].iter().zip(x).map(|(w, x)| w * f32::from(x)).sum::<f32>();
                let mut y = vec![];
                d.floats(Isa::Scalar, 1, &x, 8, &mut y);
                assert_eq!(y, [exact; 16]);
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                    unsafe { native::run256(&d, 1, &x, 8, Out::Floats(&mut y)) };
                    assert_eq!(y, [exact; 16]);
                }
            }
        }
    }
}
