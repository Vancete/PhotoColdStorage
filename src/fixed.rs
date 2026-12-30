//! Inferencia opcional con productos de enteros de 16 bits. Las capas
//! anchas son las que amortizan el redondeo de las activaciones. Escala por
//! salida, independiente del procesador y de la agrupación de las fotos.
use crate::simd::{Isa, PANEL};

pub struct Dense {
    ni: usize,
    pairs: usize,
    cols: usize,
    storage: Vec<i16>,
    start: usize,
    factors: Vec<f32>,
}
#[derive(Default)]
pub struct Scratch {
    rows: Vec<i16>,
    result: Vec<i32>,
}

impl Dense {
    pub fn new(ni: usize, cols: usize, w: &[f32]) -> Self {
        assert_eq!(cols % PANEL, 0);
        let pairs = ni.div_ceil(2);
        // Cada grupo de 32 pesos ocupa exactamente una línea de caché.
        // Evitar los accesos que cruzan el límite entre dos líneas.
        let mut storage = vec![0i16; pairs * 2 * cols + 31];
        let start = storage.as_ptr().align_offset(64);
        let weights = &mut storage[start..start + pairs * 2 * cols];
        let mut factors = vec![0.; cols];
        for o in 0..cols {
            let col = |i: usize| w[(o / PANEL) * ni * PANEL + i * PANEL + o % PANEL];
            let l1: f32 = (0..ni).map(|i| col(i).abs()).sum();
            let mx = (0..ni).map(|i| col(i).abs()).fold(0., f32::max);
            if mx == 0. {
                continue;
            }
            // Sumando los errores de redondeo, ni/2 es el margen
            // necesario para mantener el producto dentro de un i32.
            let gain = ((65520. - ni as f32 * 0.5) / l1).min(32760. / mx);
            factors[o] = 1. / gain;
            let mut norm = 0i32;
            for i in 0..ni {
                let v = (col(i) * gain).round_ties_even() as i16;
                norm += (v as i32).abs();
                let k = ((o / PANEL) * pairs + (i / 2)) * PANEL + o % PANEL;
                weights[2 * k + i % 2] = v;
            }
            assert!(norm < 65536);
        }
        Dense { ni, pairs, cols, storage, start, factors }
    }

    fn weights(&self) -> &[i16] {
        &self.storage[self.start..self.start + 2 * self.pairs * self.cols]
    }

    #[allow(clippy::too_many_arguments)]
    pub fn run(&self, isa: Isa, n: usize, x: &[f32], xs: usize, base: &[f32], y: &mut [f32], tmp: &mut Scratch) {
        let size = self.pairs * 2;
        assert!(xs >= self.ni && n * xs <= x.len() && y.len() == n * self.cols);
        tmp.rows.resize(n * size, 0);
        let a = &mut tmp.rows;
        // Un exponente común por diagonal evita saturar activaciones grandes.
        // Las operaciones en bits dan el mismo máximo sin depender del ISA.
        let top = peak(isa, &x[..n * xs]);
        let power = (top >> 23).clamp(126, 141);
        let scale = (1u32 << (141 - power)) as f32;
        let inv = 1.0 / scale;
        if xs == size && xs == self.ni {
            convert(isa, &x[..n * xs], a, scale);
        } else {
            for (r, z) in x.chunks_exact(xs).zip(a.chunks_exact_mut(size)) {
                convert(isa, &r[..self.ni], &mut z[..self.ni], scale);
                z[self.ni..].fill(0);
            }
        }
        self.add(isa, n, size / 2, a, inv, base, y, &mut tmp.result);
    }

    /// El cabezal lee prefijos crecientes de las tres características
    /// de cada frecuencia. Estas entradas están acotadas a ±6 y se
    /// convierten una sola vez al terminar de procesar la frecuencia.
    pub fn known(&self, isa: Isa, n: usize, x: &[i16], base: &[f32], y: &mut [f32], tmp: &mut Scratch) {
        assert!(self.ni <= 192 && y.len() == n * self.cols);
        self.add(isa, n, 96, x, 1.0 / 4096.0, base, y, &mut tmp.result);
    }

    #[allow(clippy::too_many_arguments)]
    fn add(
        &self,
        isa: Isa,
        n: usize,
        stride: usize,
        x: &[i16],
        inv: f32,
        base: &[f32],
        y: &mut [f32],
        buffer: &mut Vec<i32>,
    ) {
        assert!(stride >= self.pairs && x.len() >= n * stride * 2 && y.len() == n * self.cols);
        assert!(self.weights().len() == 2 * self.pairs * self.cols && self.factors.len() == self.cols);
        // Sesgo de una fila o proyección de entrada con una fila por bloque.
        // La lectura se hace al escribir el resultado para evitar una copia.
        assert!(base.len() == self.cols || base.len() == y.len());
        let delta = if base.len() == self.cols { 0 } else { self.cols };
        #[cfg(target_arch = "x86_64")]
        if matches!(isa, Isa::Avx512) && std::is_x86_feature_detected!("avx512vnni") {
            // Escalar los acumuladores antes de guardarlos, respetando los dos
            // redondeos del producto y la suma del camino escalar.
            return unsafe {
                native::mul512(n, self.pairs, stride, self.cols, x, self.weights(), &self.factors, inv, base, delta, y)
            };
        }
        #[cfg(target_arch = "x86_64")]
        if !matches!(isa, Isa::Scalar) {
            // El camino AVX2 también puede escalar los acumuladores al
            // escribirlos. Los productos de pares se suman en 32 bits.
            return unsafe {
                native::mul256(n, self.pairs, stride, self.cols, x, self.weights(), &self.factors, inv, base, delta, y)
            };
        }
        #[cfg(target_arch = "aarch64")]
        if isa == Isa::Neon {
            return unsafe {
                arm::mul(n, self.pairs, stride, self.cols, x, self.weights(), &self.factors, inv, base, delta, y)
            };
        }
        buffer.resize(n * self.cols, 0);
        self.mul(x, buffer, n, stride);
        for (r, (row, dst)) in buffer.chunks_exact(self.cols).zip(y.chunks_exact_mut(self.cols)).enumerate() {
            for j in 0..self.cols {
                dst[j] = base[r * delta + j] + row[j] as f32 * self.factors[j] * inv;
            }
        }
    }

    fn mul(&self, x: &[i16], out: &mut [i32], n: usize, stride: usize) {
        let pairs = self.pairs;
        let cols = self.cols;
        let w = self.weights();
        assert_eq!(w.len(), 2 * pairs * cols);
        assert!(stride >= pairs && x.len() >= n * stride * 2 && out.len() >= n * cols);
        for r in 0..n {
            for p in 0..cols / PANEL {
                let result = &mut out[r * cols + p * PANEL..][..PANEL];
                result.fill(0);
                for i in 0..pairs {
                    let a = x[(r * stride + i) * 2] as i32;
                    let b = x[(r * stride + i) * 2 + 1] as i32;
                    let m = &w[(p * pairs + i) * PANEL * 2..][..PANEL * 2];
                    for j in 0..PANEL {
                        result[j] += a * m[j * 2] as i32 + b * m[j * 2 + 1] as i32;
                    }
                }
            }
        }
    }
}

/// Mayor magnitud en bits, sin redondear. Quitar el signo en cada
/// carril antes del máximo evita que el orden altere la cuantización.
fn peak(isa: Isa, values: &[f32]) -> u32 {
    #[cfg(target_arch = "x86_64")]
    if values.len() >= 128 && !matches!(isa, Isa::Scalar) {
        if matches!(isa, Isa::Avx512) {
            return unsafe { native::peak512(values) };
        }
        return unsafe { native::peak256(values) };
    }
    scalar_peak(values)
}

fn scalar_peak(values: &[f32]) -> u32 {
    values.iter().map(|v| v.to_bits() & 0x7fff_ffff).max().unwrap_or(0)
}

fn convert(isa: Isa, x: &[f32], out: &mut [i16], scale: f32) {
    assert_eq!(x.len(), out.len());
    #[cfg(target_arch = "x86_64")]
    if matches!(isa, Isa::Avx512) {
        return unsafe { native::round512(x, out, scale) };
    }
    #[cfg(target_arch = "x86_64")]
    if matches!(isa, Isa::Avx2) {
        return unsafe { native::round256(x, out, scale) };
    }
    for (q, v) in out.iter_mut().zip(x) {
        *q = (*v * scale).round_ties_even() as i16;
    }
}

#[cfg(target_arch = "aarch64")]
mod arm {
    use super::PANEL;
    use std::arch::aarch64::*;

    #[inline]
    #[target_feature(enable = "neon")]
    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    unsafe fn dot<const R: usize>(
        pairs: usize,
        stride: usize,
        cols: usize,
        x: *const i16,
        w: *const i16,
        factors: *const f32,
        inv: f32,
        base: *const f32,
        delta: usize,
        y: *mut f32,
    ) {
        let mut sum = [[vdupq_n_s32(0); 4]; R];
        for i in 0..pairs {
            let wp = w.add(i * 2 * PANEL);
            // Las dos palabras de cada par, por separado.
            let m = [vld2q_s16(wp), vld2q_s16(wp.add(16))];
            for r in 0..R {
                let d = vreinterpret_s16_s32(vdup_n_s32(x.add((r * stride + i) * 2).cast::<i32>().read_unaligned()));
                for (h, m) in m.iter().enumerate() {
                    let s = vmlal_lane_s16::<0>(sum[r][2 * h], vget_low_s16(m.0), d);
                    sum[r][2 * h] = vmlal_lane_s16::<1>(s, vget_low_s16(m.1), d);
                    let s = vmlal_high_lane_s16::<0>(sum[r][2 * h + 1], m.0, d);
                    sum[r][2 * h + 1] = vmlal_high_lane_s16::<1>(s, m.1, d);
                }
            }
        }
        for j in 0..4 {
            let col = vld1q_f32(factors.add(j * 4));
            for r in 0..R {
                let h = vmulq_f32(vcvtq_f32_s32(sum[r][j]), col);
                let v = vaddq_f32(vld1q_f32(base.add(r * delta + j * 4)), vmulq_n_f32(h, inv));
                vst1q_f32(y.add(r * cols + j * 4), v);
            }
        }
    }

    #[target_feature(enable = "neon")]
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn mul(
        n: usize,
        pairs: usize,
        stride: usize,
        cols: usize,
        x: &[i16],
        w: &[i16],
        factors: &[f32],
        inv: f32,
        base: &[f32],
        delta: usize,
        out: &mut [f32],
    ) {
        for c in (0..cols).step_by(16) {
            let wp = w.as_ptr().add(2 * (c / PANEL * pairs * PANEL + c % PANEL));
            let mut r = 0;
            while r < n {
                let xp = x.as_ptr().add(r * stride * 2);
                let yp = out.as_mut_ptr().add(r * cols + c);
                let bp = base.as_ptr().add(r * delta + c);
                let f = factors.as_ptr().add(c);
                if n - r >= 4 {
                    dot::<4>(pairs, stride, cols, xp, wp, f, inv, bp, delta, yp);
                    r += 4
                } else {
                    dot::<1>(pairs, stride, cols, xp, wp, f, inv, bp, delta, yp);
                    r += 1
                }
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod native {
    use super::PANEL;
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx512f")]
    pub unsafe fn peak512(x: &[f32]) -> u32 {
        let mut p = _mm512_setzero_si512();
        let mask = _mm512_set1_epi32(i32::MAX);
        let mut i = 0;
        while i + 16 <= x.len() {
            let v = _mm512_loadu_si512(x.as_ptr().add(i).cast());
            p = _mm512_max_epi32(p, _mm512_and_si512(v, mask));
            i += 16;
        }
        (_mm512_reduce_max_epi32(p) as u32).max(super::scalar_peak(&x[i..]))
    }
    #[target_feature(enable = "avx2")]
    pub unsafe fn peak256(x: &[f32]) -> u32 {
        let mut p = _mm256_setzero_si256();
        let mask = _mm256_set1_epi32(i32::MAX);
        let mut i = 0;
        while i + 8 <= x.len() {
            let v = _mm256_loadu_si256(x.as_ptr().add(i).cast());
            p = _mm256_max_epi32(p, _mm256_and_si256(v, mask));
            i += 8;
        }
        let mut lanes = [0u32; 8];
        _mm256_storeu_si256(lanes.as_mut_ptr().cast(), p);
        lanes.into_iter().max().unwrap().max(super::scalar_peak(&x[i..]))
    }
    #[target_feature(enable = "avx2")]
    pub unsafe fn round256(x: &[f32], out: &mut [i16], scale: f32) {
        #[inline(always)]
        unsafe fn part(src: *const f32, gain: __m256) -> __m256i {
            let v = _mm256_mul_ps(_mm256_loadu_ps(src), gain);
            let safe = _mm256_max_ps(_mm256_set1_ps(-32768.), _mm256_min_ps(_mm256_set1_ps(32767.), v));
            let exact = _mm256_round_ps::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(safe);
            _mm256_cvttps_epi32(exact)
        }
        let gain = _mm256_set1_ps(scale);
        let mut i = 0;
        while i + 16 <= x.len() {
            let p = x.as_ptr().add(i);
            let lo = part(p, gain);
            let hi = part(p.add(8), gain);
            // PACKSSDW empaqueta por mitades de 128 bits. Recuperar el orden de entrada.
            let v = _mm256_permute4x64_epi64::<0xd8>(_mm256_packs_epi32(lo, hi));
            _mm256_storeu_si256(out.as_mut_ptr().add(i).cast(), v);
            i += 16;
        }
        for (z, v) in out[i..].iter_mut().zip(&x[i..]) {
            *z = (*v * scale).round_ties_even() as i16;
        }
    }

    #[target_feature(enable = "avx512f")]
    pub unsafe fn round512(x: &[f32], out: &mut [i16], scale: f32) {
        let mut i = 0;
        while i + 16 <= x.len() {
            let v = _mm512_loadu_ps(x.as_ptr().add(i));
            let scaled = _mm512_mul_ps(v, _mm512_set1_ps(scale));
            let safe = _mm512_max_ps(_mm512_set1_ps(-32768.), _mm512_min_ps(_mm512_set1_ps(32767.), scaled));
            let ints = _mm512_cvt_roundps_epi32::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(safe);
            _mm256_storeu_si256(out.as_mut_ptr().add(i).cast(), _mm512_cvtsepi32_epi16(ints));
            i += 16;
        }
        while i < x.len() {
            out[i] = (x[i] * scale).round_ties_even() as i16;
            i += 1;
        }
    }
    #[target_feature(enable = "avx512f,avx512vnni")]
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn mul512(
        n: usize,
        pairs: usize,
        stride: usize,
        cols: usize,
        x: &[i16],
        w: &[i16],
        factors: &[f32],
        inv: f32,
        base: &[f32],
        delta: usize,
        out: &mut [f32],
    ) {
        #[inline(always)]
        // Índices compartidos por los acumuladores SIMD y los punteros de cada fila.
        #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
        unsafe fn dot<const R: usize>(
            pairs: usize,
            stride: usize,
            cols: usize,
            x: *const i16,
            w: *const i16,
            factors: *const f32,
            inv: f32,
            base: *const f32,
            delta: usize,
            y: *mut f32,
        ) {
            let mut sum = [[_mm512_setzero_si512(); 3]; R];
            for i in 0..pairs {
                let wp = w.add(i * 2 * PANEL);
                let a = _mm512_loadu_si512(wp.cast());
                let b = _mm512_loadu_si512(wp.add(32).cast());
                let c = _mm512_loadu_si512(wp.add(64).cast());
                for r in 0..R {
                    let d = _mm512_set1_epi32(x.add((r * stride + i) * 2).cast::<i32>().read_unaligned());
                    sum[r][0] = _mm512_dpwssd_epi32(sum[r][0], d, a);
                    sum[r][1] = _mm512_dpwssd_epi32(sum[r][1], d, b);
                    sum[r][2] = _mm512_dpwssd_epi32(sum[r][2], d, c);
                }
            }
            let scale = _mm512_set1_ps(inv);
            for j in 0..3 {
                let col = _mm512_loadu_ps(factors.add(j * 16));
                for r in 0..R {
                    let p = y.add(r * cols + j * 16);
                    let h = _mm512_mul_ps(_mm512_cvtepi32_ps(sum[r][j]), col);
                    _mm512_storeu_ps(
                        p,
                        _mm512_add_ps(_mm512_loadu_ps(base.add(r * delta + j * 16)), _mm512_mul_ps(h, scale)),
                    );
                }
            }
        }
        // El llamante comprueba las dimensiones. Cada panel tiene 48
        // columnas y las dos palabras de cada par van intercaladas.
        for p in 0..cols / PANEL {
            let wp = w.as_ptr().add(2 * p * pairs * PANEL);
            let mut r = 0;
            while r < n {
                let xp = x.as_ptr().add(r * stride * 2);
                let yp = out.as_mut_ptr().add(r * cols + p * PANEL);
                let bp = base.as_ptr().add(r * delta + p * PANEL);
                if n - r >= 8 {
                    dot::<8>(pairs, stride, cols, xp, wp, factors.as_ptr().add(p * PANEL), inv, bp, delta, yp);
                    r += 8
                } else if n - r >= 4 {
                    dot::<4>(pairs, stride, cols, xp, wp, factors.as_ptr().add(p * PANEL), inv, bp, delta, yp);
                    r += 4
                } else {
                    dot::<1>(pairs, stride, cols, xp, wp, factors.as_ptr().add(p * PANEL), inv, bp, delta, yp);
                    r += 1
                }
            }
        }
    }
    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn mul256(
        n: usize,
        pairs: usize,
        stride: usize,
        cols: usize,
        x: &[i16],
        w: &[i16],
        factors: &[f32],
        inv: f32,
        base: &[f32],
        delta: usize,
        out: &mut [f32],
    ) {
        #[inline(always)]
        // Índices compartidos por los acumuladores SIMD y los punteros de cada fila.
        #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
        unsafe fn dot<const R: usize>(
            pairs: usize,
            stride: usize,
            cols: usize,
            x: *const i16,
            w: *const i16,
            factors: *const f32,
            inv: f32,
            base: *const f32,
            delta: usize,
            y: *mut f32,
        ) {
            let mut sum = [[_mm256_setzero_si256(); 2]; R];
            for i in 0..pairs {
                let wp = w.add(i * 2 * PANEL);
                let a = _mm256_loadu_si256(wp.cast());
                let b = _mm256_loadu_si256(wp.add(16).cast());
                for r in 0..R {
                    let d = _mm256_set1_epi32(x.add((r * stride + i) * 2).cast::<i32>().read_unaligned());
                    sum[r][0] = _mm256_add_epi32(sum[r][0], _mm256_madd_epi16(d, a));
                    sum[r][1] = _mm256_add_epi32(sum[r][1], _mm256_madd_epi16(d, b));
                }
            }
            let scale = _mm256_set1_ps(inv);
            for j in 0..2 {
                let col = _mm256_loadu_ps(factors.add(j * 8));
                for r in 0..R {
                    let p = y.add(r * cols + j * 8);
                    let h = _mm256_mul_ps(_mm256_cvtepi32_ps(sum[r][j]), col);
                    _mm256_storeu_ps(
                        p,
                        _mm256_add_ps(_mm256_loadu_ps(base.add(r * delta + j * 8)), _mm256_mul_ps(h, scale)),
                    );
                }
            }
        }
        for p in 0..cols / PANEL {
            for c in [0, 16, 32] {
                let wp = w.as_ptr().add(2 * (p * pairs * PANEL + c));
                let mut r = 0;
                while r < n {
                    let xp = x.as_ptr().add(r * stride * 2);
                    let yp = out.as_mut_ptr().add(r * cols + p * PANEL + c);
                    let bp = base.as_ptr().add(r * delta + p * PANEL + c);
                    if n - r >= 4 {
                        dot::<4>(pairs, stride, cols, xp, wp, factors.as_ptr().add(p * PANEL + c), inv, bp, delta, yp);
                        r += 4
                    } else {
                        dot::<1>(pairs, stride, cols, xp, wp, factors.as_ptr().add(p * PANEL + c), inv, bp, delta, yp);
                        r += 1
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_peak_including_special_values_and_tails() {
        let mut state = 0x746e8261u32;
        let mut values: Vec<f32> = (0..541)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                f32::from_bits(state)
            })
            .collect();
        let check = |x: &[f32]| {
            let expected = scalar_peak(x);
            assert_eq!(expected, peak(crate::simd::detect(), x));
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("avx2") {
                assert_eq!(expected, peak(Isa::Avx2, x));
            }
        };
        for offset in 0..16 {
            for n in [0, 1, 7, 8, 15, 16, 19, 64, 127, 128, 129, 130, 142, 143, 144, 191, 257, 512] {
                check(&values[offset..offset + n]);
            }
        }
        values[137] = f32::NEG_INFINITY;
        values[351] = f32::from_bits(0xffc0_6123);
        values[540] = f32::from_bits(0x7fff_ffff);
        for n in [138, 350, 352, 411, 540, 541] {
            check(&values[..n]);
        }
    }

    #[test]
    fn odd_feature_prefix_is_independent_of_future_coefficients() {
        for cols in [48, 96] {
            for ni in [3, 6, 9, 45, 99, 144, 189] {
                let n = 13;
                let w: Vec<_> = (0..cols * ni).map(|i| ((i * 2027 % 9901) as f32 - 4950.) / 8192.).collect();
                let m = Dense::new(ni, cols, &w);
                let mut x: Vec<_> = (0..n * 192).map(|i| (i * 2347) as i16).collect();
                let calc = |isa, x: &[i16]| {
                    let mut y = vec![0.; n * cols];
                    let base: Vec<_> = (0..n * cols).map(|i| (i % 77) as f32 * 0.125).collect();
                    m.known(isa, n, x, &base, &mut y, &mut Scratch::default());
                    y
                };
                let expected = calc(Isa::Scalar, &x);
                for row in x.as_chunks_mut::<192>().0 {
                    row[ni..].fill(i16::MAX);
                }
                assert_eq!(expected, calc(Isa::Scalar, &x));
                assert_eq!(expected, calc(crate::simd::detect(), &x));
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") {
                    assert_eq!(expected, calc(Isa::Avx2, &x));
                }
            }
        }
    }

    #[test]
    fn exact_cross_cpu() {
        for n in [1, 3, 7, 8, 47, 114] {
            let cols = 96;
            for ni in [96, 112, 137] {
                let xs = if ni == 112 { 144 } else { ni };
                let x: Vec<_> = (0..n * xs).map(|i| ((i * 73 % 22011) as f32 - 10556.) / 1024.).collect();
                let w: Vec<_> = (0..cols * ni).map(|i| ((i * 33 % 6011) as f32 - 3100.) / 8192.).collect();
                let m = Dense::new(ni, cols, &w);
                let calc = |isa| {
                    let mut y = vec![0.; n * cols];
                    let base: Vec<_> = (0..cols).map(|i| i as f32 * -0.01).collect();
                    m.run(isa, n, &x, xs, &base, &mut y, &mut Scratch::default());
                    y
                };
                let expected = calc(Isa::Scalar);
                assert!(expected == calc(crate::simd::detect()));
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2") {
                    assert!(expected == calc(Isa::Avx2));
                }
            }
        }
    }
}
