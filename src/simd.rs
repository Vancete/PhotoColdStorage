//! Aritmetica f32 determinista: mismos bits en AVX-512, AVX2+FMA, NEON y escalar.
//!
//! Reglas: solo +, -, *, /, FMA, min/max, redondeo al par y operaciones de bits (todas exactas
//! segun IEEE-754); ninguna reduccion depende del ancho de vector.

pub trait V: Copy {
    const N: usize;
    unsafe fn load(p: *const f32) -> Self;
    unsafe fn store(self, p: *mut f32);
    unsafe fn splat(x: f32) -> Self;
    unsafe fn add(self, b: Self) -> Self;
    unsafe fn sub(self, b: Self) -> Self;
    unsafe fn mul(self, b: Self) -> Self;
    unsafe fn div(self, b: Self) -> Self;
    /// self*b + c
    unsafe fn fma(self, b: Self, c: Self) -> Self;
    unsafe fn min(self, b: Self) -> Self;
    unsafe fn max(self, b: Self) -> Self;
    /// (redondeo al par, 2^redondeo) para |x| <= 126
    unsafe fn round_pow2(self) -> (Self, Self);
    /// Entero más próximo, con empate al par. |x| < 2^31.
    unsafe fn round_i32(self, p: *mut i32);
    /// Traspone 16 filas de 16 valores, con paso `row`. La columna c queda en dst + c*step.
    #[inline(always)]
    unsafe fn columns(src: *const f32, row: usize, dst: *mut f32, step: usize) {
        for r in 0..16 {
            for c in 0..16 {
                *dst.add(c * step + r) = *src.add(r * row + c);
            }
        }
    }
}

/// a*b + c con un solo redondeo, igual que la instrucción del procesador.
///
/// `f32::mul_add` llama a la biblioteca del sistema si el código no se compila para un procesador con
/// FMA, y el formato no debe depender de ella. El producto es exacto en f64. La suma se redondea a impar
/// (Boldo y Melquiond, 2008) y así el paso final a f32 no redondea dos veces.
#[inline(always)]
pub fn fma(a: f32, b: f32, c: f32) -> f32 {
    if cfg!(any(target_feature = "fma", target_arch = "aarch64")) {
        return a.mul_add(b, c);
    }
    let (p, c) = (f64::from(a) * f64::from(b), f64::from(c));
    let s = p + c;
    let t = s - p;
    let lost = (p - (s - t)) + (c - t);
    let bits = s.to_bits();
    // Un paso hacia el lado de lo perdido, solo si la mantisa es par.
    let step = u64::from(lost.abs() > 0.0) & !bits & 1;
    let outward = (lost > 0.0) == (s > 0.0);
    f64::from_bits(if outward { bits + step } else { bits - step }) as f32
}

impl V for f32 {
    const N: usize = 1;
    #[inline(always)]
    unsafe fn load(p: *const f32) -> f32 {
        *p
    }
    #[inline(always)]
    unsafe fn store(self, p: *mut f32) {
        *p = self
    }
    #[inline(always)]
    unsafe fn splat(x: f32) -> f32 {
        x
    }
    #[inline(always)]
    unsafe fn add(self, b: f32) -> f32 {
        self + b
    }
    #[inline(always)]
    unsafe fn sub(self, b: f32) -> f32 {
        self - b
    }
    #[inline(always)]
    unsafe fn mul(self, b: f32) -> f32 {
        self * b
    }
    #[inline(always)]
    unsafe fn div(self, b: f32) -> f32 {
        self / b
    }
    #[inline(always)]
    unsafe fn fma(self, b: f32, c: f32) -> f32 {
        fma(self, b, c)
    }
    // Semantica de MINPS/MAXPS (devuelve b si no hay orden estricto).
    #[inline(always)]
    unsafe fn min(self, b: f32) -> f32 {
        if self < b {
            self
        } else {
            b
        }
    }
    #[inline(always)]
    unsafe fn max(self, b: f32) -> f32 {
        if self > b {
            self
        } else {
            b
        }
    }
    #[inline(always)]
    unsafe fn round_pow2(self) -> (f32, f32) {
        let r = self.round_ties_even();
        (r, f32::from_bits(((r as i32 + 127) << 23) as u32))
    }
    #[inline(always)]
    unsafe fn round_i32(self, p: *mut i32) {
        *p = self.round_ties_even() as i32
    }
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use super::V;
    use std::arch::x86_64::*;
    macro_rules! imp {
        ($t:ty,$n:expr,$load:ident,$store:ident,$set:ident,$add:ident,$sub:ident,$mul:ident,$div:ident,$fma:ident,$min:ident,$max:ident,$round:expr,$cvt:ident,$iadd:ident,$iset:ident,$sll:ident,$cast:ident,$istore:ident $(,$columns:ident)?) => {
            impl V for $t {
                const N: usize = $n;
                #[inline(always)]
                unsafe fn load(p: *const f32) -> Self {
                    $load(p)
                }
                #[inline(always)]
                unsafe fn store(self, p: *mut f32) {
                    $store(p, self)
                }
                #[inline(always)]
                unsafe fn splat(x: f32) -> Self {
                    $set(x)
                }
                #[inline(always)]
                unsafe fn add(self, b: Self) -> Self {
                    $add(self, b)
                }
                #[inline(always)]
                unsafe fn sub(self, b: Self) -> Self {
                    $sub(self, b)
                }
                #[inline(always)]
                unsafe fn mul(self, b: Self) -> Self {
                    $mul(self, b)
                }
                #[inline(always)]
                unsafe fn div(self, b: Self) -> Self {
                    $div(self, b)
                }
                #[inline(always)]
                unsafe fn fma(self, b: Self, c: Self) -> Self {
                    $fma(self, b, c)
                }
                #[inline(always)]
                unsafe fn min(self, b: Self) -> Self {
                    $min(self, b)
                }
                #[inline(always)]
                unsafe fn max(self, b: Self) -> Self {
                    $max(self, b)
                }
                #[inline(always)]
                unsafe fn round_pow2(self) -> (Self, Self) {
                    let r = $round(self);
                    (r, $cast($sll::<23>($iadd($cvt(r), $iset(127)))))
                }
                #[inline(always)]
                unsafe fn round_i32(self, p: *mut i32) {
                    $istore(p.cast(), $cvt(self))
                }
                $(#[inline(always)]
                unsafe fn columns(src: *const f32, row: usize, dst: *mut f32, step: usize) {
                    $columns(src, row, dst, step)
                })?
            }
        };
    }
    imp!(
        __m256,
        8,
        _mm256_loadu_ps,
        _mm256_storeu_ps,
        _mm256_set1_ps,
        _mm256_add_ps,
        _mm256_sub_ps,
        _mm256_mul_ps,
        _mm256_div_ps,
        _mm256_fmadd_ps,
        _mm256_min_ps,
        _mm256_max_ps,
        |x| _mm256_round_ps::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(x),
        _mm256_cvtps_epi32,
        _mm256_add_epi32,
        _mm256_set1_epi32,
        _mm256_slli_epi32,
        _mm256_castsi256_ps,
        _mm256_storeu_si256
    );
    imp!(
        __m512,
        16,
        _mm512_loadu_ps,
        _mm512_storeu_ps,
        _mm512_set1_ps,
        _mm512_add_ps,
        _mm512_sub_ps,
        _mm512_mul_ps,
        _mm512_div_ps,
        _mm512_fmadd_ps,
        _mm512_min_ps,
        _mm512_max_ps,
        |x| _mm512_roundscale_ps::<{ _MM_FROUND_TO_NEAREST_INT | _MM_FROUND_NO_EXC }>(x),
        _mm512_cvtps_epi32,
        _mm512_add_epi32,
        _mm512_set1_epi32,
        _mm512_slli_epi32,
        _mm512_castsi512_ps,
        _mm512_storeu_si512,
        columns16
    );
    #[inline(always)]
    unsafe fn columns16(src: *const f32, row: usize, dst: *mut f32, step: usize) {
        let r: [__m512; 16] = std::array::from_fn(|i| _mm512_loadu_ps(src.add(row * i)));
        // Trasposición 4 × 4 dentro de cada mitad de 128 bits y luego entre mitades.
        let mut a = [_mm512_setzero_ps(); 16];
        for g in 0..4 {
            let (x, y, z, w) = (r[4 * g], r[4 * g + 1], r[4 * g + 2], r[4 * g + 3]);
            let (p, q) = (_mm512_unpacklo_ps(x, y), _mm512_unpackhi_ps(x, y));
            let (s, t) = (_mm512_unpacklo_ps(z, w), _mm512_unpackhi_ps(z, w));
            a[4 * g] = _mm512_shuffle_ps::<0x44>(p, s);
            a[4 * g + 1] = _mm512_shuffle_ps::<0xee>(p, s);
            a[4 * g + 2] = _mm512_shuffle_ps::<0x44>(q, t);
            a[4 * g + 3] = _mm512_shuffle_ps::<0xee>(q, t);
        }
        for i in 0..4 {
            let (x, y) =
                (_mm512_shuffle_f32x4::<0x88>(a[i], a[4 + i]), _mm512_shuffle_f32x4::<0x88>(a[8 + i], a[12 + i]));
            let (z, w) =
                (_mm512_shuffle_f32x4::<0xdd>(a[i], a[4 + i]), _mm512_shuffle_f32x4::<0xdd>(a[8 + i], a[12 + i]));
            _mm512_storeu_ps(dst.add(i * step), _mm512_shuffle_f32x4::<0x88>(x, y));
            _mm512_storeu_ps(dst.add((4 + i) * step), _mm512_shuffle_f32x4::<0x88>(z, w));
            _mm512_storeu_ps(dst.add((8 + i) * step), _mm512_shuffle_f32x4::<0xdd>(x, y));
            _mm512_storeu_ps(dst.add((12 + i) * step), _mm512_shuffle_f32x4::<0xdd>(z, w));
        }
    }
}

/// Ocho carriles en dos registros, como AVX2.
#[cfg(target_arch = "aarch64")]
#[derive(Clone, Copy)]
pub struct Neon(std::arch::aarch64::float32x4_t, std::arch::aarch64::float32x4_t);
#[cfg(target_arch = "aarch64")]
mod arm {
    use super::{Neon, V};
    use std::arch::aarch64::*;
    macro_rules! both {
        ($f:ident, $a:expr $(, $b:expr)*) => {
            Neon($f($a.0 $(, $b.0)*), $f($a.1 $(, $b.1)*))
        };
    }
    impl V for Neon {
        const N: usize = 8;
        #[inline(always)]
        unsafe fn load(p: *const f32) -> Self {
            Neon(vld1q_f32(p), vld1q_f32(p.add(4)))
        }
        #[inline(always)]
        unsafe fn store(self, p: *mut f32) {
            vst1q_f32(p, self.0);
            vst1q_f32(p.add(4), self.1);
        }
        #[inline(always)]
        unsafe fn splat(x: f32) -> Self {
            Neon(vdupq_n_f32(x), vdupq_n_f32(x))
        }
        #[inline(always)]
        unsafe fn add(self, b: Self) -> Self {
            both!(vaddq_f32, self, b)
        }
        #[inline(always)]
        unsafe fn sub(self, b: Self) -> Self {
            both!(vsubq_f32, self, b)
        }
        #[inline(always)]
        unsafe fn mul(self, b: Self) -> Self {
            both!(vmulq_f32, self, b)
        }
        #[inline(always)]
        unsafe fn div(self, b: Self) -> Self {
            both!(vdivq_f32, self, b)
        }
        #[inline(always)]
        unsafe fn fma(self, b: Self, c: Self) -> Self {
            both!(vfmaq_f32, c, self, b)
        }
        // FMIN y FMAX tratan de otro modo los NaN y el cero negativo.
        #[inline(always)]
        unsafe fn min(self, b: Self) -> Self {
            let least = |a, b| vbslq_f32(vcltq_f32(a, b), a, b);
            Neon(least(self.0, b.0), least(self.1, b.1))
        }
        #[inline(always)]
        unsafe fn max(self, b: Self) -> Self {
            let most = |a, b| vbslq_f32(vcgtq_f32(a, b), a, b);
            Neon(most(self.0, b.0), most(self.1, b.1))
        }
        #[inline(always)]
        unsafe fn round_pow2(self) -> (Self, Self) {
            let r = both!(vrndnq_f32, self);
            let power = |r| vreinterpretq_f32_s32(vshlq_n_s32::<23>(vaddq_s32(vcvtq_s32_f32(r), vdupq_n_s32(127))));
            (r, Neon(power(r.0), power(r.1)))
        }
        #[inline(always)]
        unsafe fn round_i32(self, p: *mut i32) {
            vst1q_s32(p, vcvtnq_s32_f32(self.0));
            vst1q_s32(p.add(4), vcvtnq_s32_f32(self.1));
        }
        #[inline(always)]
        unsafe fn columns(src: *const f32, row: usize, dst: *mut f32, step: usize) {
            for r in (0..16).step_by(4) {
                for c in (0..16).step_by(4) {
                    // Cuadros de 4 × 4.
                    let v: [float32x4_t; 4] = std::array::from_fn(|i| vld1q_f32(src.add((r + i) * row + c)));
                    let (a, b) = (vtrnq_f32(v[0], v[1]), vtrnq_f32(v[2], v[3]));
                    let low = |x, y| vcombine_f32(vget_low_f32(x), vget_low_f32(y));
                    let high = |x, y| vcombine_f32(vget_high_f32(x), vget_high_f32(y));
                    let t = [low(a.0, b.0), low(a.1, b.1), high(a.0, b.0), high(a.1, b.1)];
                    for (i, t) in t.into_iter().enumerate() {
                        vst1q_f32(dst.add((c + i) * step + r), t);
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Isa {
    Scalar,
    Avx2,
    Avx512,
    /// ARM de 64 bits con productos de enteros de 8 bits.
    Neon,
}

pub fn detect() -> Isa {
    #[cfg(target_arch = "x86_64")]
    {
        let f = std::env::var("PCS_ISA").unwrap_or_default();
        if f != "avx2"
            && f != "scalar"
            && is_x86_feature_detected!("avx512f")
            && is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("bmi2")
            && is_x86_feature_detected!("fma")
        {
            return Isa::Avx512;
        }
        if f != "scalar"
            && is_x86_feature_detected!("bmi2")
            && is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
        {
            return Isa::Avx2;
        }
    }
    #[cfg(target_arch = "aarch64")]
    if std::arch::is_aarch64_feature_detected!("dotprod") && std::env::var("PCS_ISA").unwrap_or_default() != "scalar" {
        return Isa::Neon;
    }
    Isa::Scalar
}

/// Genera la version publica `$name(isa, ...)` que despacha a la implementacion generica `$g::<V>`.
#[macro_export]
macro_rules! dispatch {
    ($name:ident, $g:ident, ($($a:ident : $t:ty),*) $(-> $r:ty)?) => {
        #[allow(clippy::too_many_arguments)]
        pub fn $name(isa: $crate::simd::Isa, $($a: $t),*) $(-> $r)? {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx512f,avx2,fma,bmi2")]
                #[allow(clippy::too_many_arguments)]
                unsafe fn a512($($a: $t),*) $(-> $r)? { $g::<std::arch::x86_64::__m512>($($a),*) }
                #[target_feature(enable = "avx2,fma,bmi2")]
                #[allow(clippy::too_many_arguments)]
                unsafe fn a256($($a: $t),*) $(-> $r)? { $g::<std::arch::x86_64::__m256>($($a),*) }
                match isa {
                    $crate::simd::Isa::Avx512 => return unsafe { a512($($a),*) },
                    $crate::simd::Isa::Avx2 => return unsafe { a256($($a),*) },
                    _ => {}
                }
            }
            #[cfg(target_arch = "aarch64")]
            if isa == $crate::simd::Isa::Neon {
                return unsafe { $g::<$crate::simd::Neon>($($a),*) };
            }
            let _ = isa;
            unsafe { $g::<f32>($($a),*) }
        }
    };
}

/// exp(x) con error relativo ~1e-7; satura fuera de [-87, 87].
#[inline(always)]
pub unsafe fn vexp<T: V>(x: T) -> T {
    let x = x.max(T::splat(-87.0)).min(T::splat(87.0));
    let (n, p) = x.mul(T::splat(std::f32::consts::LOG2_E)).round_pow2();
    let r = n.fma(T::splat(-0.693_359_4), x);
    let r = n.fma(T::splat(2.121_944_4e-4), r);
    let mut y = T::splat(1.987_569_1e-4);
    for c in [1.398_199_9e-3, 8.333_452e-3, 4.166_579_6e-2, 0.166_666_66, 0.5, 1.0, 1.0] {
        y = y.fma(r, T::splat(c));
    }
    y.mul(p)
}

#[inline(always)]
pub unsafe fn vsigmoid<T: V>(x: T) -> T {
    let one = T::splat(1.0);
    one.div(one.add(vexp(T::splat(0.0).sub(x))))
}

/// ln determinista en f64 (solo operaciones basicas).
pub fn ln64(x: f64) -> f64 {
    let b = x.to_bits();
    let mut e = ((b >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits((b & 0x000f_ffff_ffff_ffff) | 0x3ff0_0000_0000_0000);
    if m > std::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let t = (m - 1.0) / (m + 1.0);
    let t2 = t * t;
    let mut s = 0.0;
    let mut k = 41;
    while k > 0 {
        s = s * t2 + 1.0 / k as f64;
        k -= 2;
    }
    2.0 * t * s + e as f64 * std::f64::consts::LN_2
}

pub fn asinh64(x: f64) -> f64 {
    let a = x.abs();
    let r = ln64(a + (a * a + 1.0).sqrt());
    if x < 0.0 {
        -r
    } else {
        r
    }
}

/// Ancho de panel de los pesos empaquetados.
pub const PANEL: usize = 48;

/// y[b][o] = y[b][o] + sum_i x[b][i]*w[i][o], con la suma encadenada por FMA en orden de i.
/// `w` va en paneles: w[(o/48)*ni*48 + i*48 + o%48]. `y` tiene paso `ys` (multiplo de 48).
#[inline(always)]
#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
unsafe fn gemm_g<T: V>(b: usize, ni: usize, no: usize, x: &[f32], xs: usize, w: &[f32], y: &mut [f32], ys: usize) {
    let panels = no.div_ceil(PANEL);
    assert!(b == 0 || (x.len() >= (b - 1) * xs + ni && y.len() >= (b - 1) * ys + panels * PANEL));
    assert!(w.len() >= panels * ni * PANEL);
    #[inline(always)]
    unsafe fn kern<T: V, const R: usize, const C: usize>(
        ni: usize,
        x: *const f32,
        xs: usize,
        w: *const f32,
        y: *mut f32,
        ys: usize,
    ) {
        let mut a = [[T::splat(0.0); C]; R];
        for r in 0..R {
            for c in 0..C {
                a[r][c] = T::load(y.add(r * ys + c * T::N));
            }
        }
        for i in 0..ni {
            let mut wv = [T::splat(0.0); C];
            for c in 0..C {
                wv[c] = T::load(w.add(i * PANEL + c * T::N));
            }
            for r in 0..R {
                let xv = T::splat(*x.add(r * xs + i));
                for c in 0..C {
                    a[r][c] = xv.fma(wv[c], a[r][c]);
                }
            }
        }
        for r in 0..R {
            for c in 0..C {
                a[r][c].store(y.add(r * ys + c * T::N));
            }
        }
    }
    for p in 0..panels {
        let wp = w.as_ptr().add(p * ni * PANEL);
        let mut r = 0;
        while r < b {
            let (xp, yp) = (x.as_ptr().add(r * xs), y.as_mut_ptr().add(r * ys + p * PANEL));
            if T::N == 16 {
                if b - r >= 8 {
                    kern::<T, 8, 3>(ni, xp, xs, wp, yp, ys);
                    r += 8;
                } else if b - r >= 4 {
                    kern::<T, 4, 3>(ni, xp, xs, wp, yp, ys);
                    r += 4;
                } else {
                    kern::<T, 1, 3>(ni, xp, xs, wp, yp, ys);
                    r += 1;
                }
            } else {
                let rows = if b - r >= 4 { 4 } else { 1 };
                let mut c = 0;
                while c < PANEL {
                    if rows == 4 {
                        kern::<T, 4, 2>(ni, xp, xs, wp.add(c), yp.add(c), ys);
                    } else {
                        kern::<T, 1, 2>(ni, xp, xs, wp.add(c), yp.add(c), ys);
                    }
                    c += 2 * T::N;
                    if c < PANEL && PANEL - c < 2 * T::N {
                        // cola del panel con una sola columna de vectores
                        for q in 0..rows {
                            kern::<T, 1, 1>(ni, xp.add(q * xs), xs, wp.add(c), yp.add(q * ys + c), ys);
                        }
                        c += T::N;
                    }
                }
                r += rows;
            }
        }
    }
}
dispatch!(gemm, gemm_g, (b: usize, ni: usize, no: usize, x: &[f32], xs: usize, w: &[f32], y: &mut [f32], ys: usize));

/// y = silu(x)
#[inline(always)]
unsafe fn silu_g<T: V>(x: &mut [f32]) {
    assert!(x.len().is_multiple_of(16));
    let mut i = 0;
    while i < x.len() {
        let p = x.as_mut_ptr().add(i);
        let v = T::load(p);
        v.mul(vsigmoid(v)).store(p);
        i += T::N;
    }
}
dispatch!(silu, silu_g, (x: &mut [f32]));

/// Última proyección. Los pesos útiles de cada fila caben en 16 flotantes.
/// Cargar el sesgo en los acumuladores evita inicializar la salida cada fila.
#[inline(always)]
unsafe fn output_g<T: V>(b: usize, ni: usize, x: &[f32], w: &[f32], bias: &[f32], y: &mut [f32]) {
    assert!(x.len() >= b * ni && w.len() == ni * 16 && bias.len() == 16 && y.len() == b * 16);
    #[inline(always)]
    #[allow(clippy::needless_range_loop)]
    unsafe fn batch<T: V, const R: usize, const C: usize>(
        n: usize,
        x: *const f32,
        w: *const f32,
        bias: *const f32,
        y: *mut f32,
    ) {
        let start = std::array::from_fn::<_, C, _>(|j| T::load(bias.add(j * T::N)));
        let mut a = [start; R];
        for i in 0..n {
            let weights = std::array::from_fn::<_, C, _>(|j| T::load(w.add(16 * i + j * T::N)));
            for r in 0..R {
                let v = T::splat(*x.add(r * n + i));
                for j in 0..C {
                    a[r][j] = v.fma(weights[j], a[r][j]);
                }
            }
        }
        for r in 0..R {
            for j in 0..C {
                a[r][j].store(y.add(16 * r + j * T::N));
            }
        }
    }
    let mut i = 0;
    while i < b {
        macro_rules! copy_rows {
            ($rows:expr,$cols:expr) => {{
                batch::<T, $rows, $cols>(
                    ni,
                    x.as_ptr().add(i * ni),
                    w.as_ptr(),
                    bias.as_ptr(),
                    y.as_mut_ptr().add(16 * i),
                );
                i += $rows;
            }};
        }
        match (T::N, b - i) {
            (16, 12..) => copy_rows!(12, 1),
            (16, 4..) => copy_rows!(4, 1),
            (16, _) => copy_rows!(1, 1),
            (8, 5..) => copy_rows!(5, 2),
            (8, _) => copy_rows!(1, 2),
            (1, _) => copy_rows!(1, 16),
            _ => unreachable!(),
        }
    }
}
dispatch!(output,output_g,(b:usize,ni:usize,x:&[f32],w:&[f32],bias:&[f32],y:&mut[f32]));

/// Combinar los recorridos de activaciones sin cambiar los redondeos:
/// la parte afín usa dos operaciones y el residual una FMA.
#[inline(always)]
unsafe fn activate_g<T: V>(x: &mut [f32], g: &[f32], e: &[f32]) {
    assert!(g.len() == e.len() && g.len().is_multiple_of(16) && !g.is_empty());
    for row in x.chunks_exact_mut(g.len()) {
        for j in (0..g.len()).step_by(T::N) {
            let h = row.as_mut_ptr().add(j);
            let v = T::load(h).mul(T::load(g.as_ptr().add(j))).add(T::load(e.as_ptr().add(j)));
            v.mul(vsigmoid(v)).store(h);
        }
    }
}
dispatch!(activate,activate_g,(x:&mut[f32],g:&[f32],e:&[f32]));
#[inline(always)]
unsafe fn residual_g<T: V>(x: &mut [f32], h: &[f32], e: &[f32]) {
    assert!(x.len() == h.len() && e.len().is_multiple_of(16) && !e.is_empty());
    for (row, src) in x.chunks_exact_mut(e.len()).zip(h.chunks_exact(e.len())) {
        for j in (0..e.len()).step_by(T::N) {
            let a = row.as_mut_ptr().add(j);
            let v = T::load(src.as_ptr().add(j)).add(T::load(e.as_ptr().add(j)));
            v.fma(vsigmoid(v), T::load(a)).store(a);
        }
    }
}
dispatch!(residual,residual_g,(x:&mut[f32],h:&[f32],e:&[f32]));
#[cfg(test)]
mod tests {
    use super::*;

    /// La suma con un solo redondeo coincide con la del procesador, también en los empates.
    #[test]
    fn soft_fma() {
        let hard = |a: f32, b: f32, c: f32| -> f32 {
            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "fma")]
                fn one(a: f32, b: f32, c: f32) -> f32 {
                    a.mul_add(b, c)
                }
                if is_x86_feature_detected!("fma") {
                    return unsafe { one(a, b, c) };
                }
            }
            // Sin instrucción, por enteros: válido para los exponentes de esta prueba.
            if [a, b, c].iter().any(|x| !x.is_finite()) || cfg!(target_arch = "aarch64") {
                return a.mul_add(b, c);
            }
            fma(a, b, c)
        };
        let mut n = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = || {
            n ^= n << 13;
            n ^= n >> 7;
            n ^= n << 17;
            (n >> 16) as u32
        };
        for i in 0..4_000_000 {
            let (mut a, mut b, mut c) = (f32::from_bits(rnd()), f32::from_bits(rnd()), f32::from_bits(rnd()));
            if i % 4 > 0 {
                // Valores parecidos entre sí, y con pocos bits para que abunden los empates.
                let mut near = |bits: u32| {
                    let r = rnd();
                    let mantissa = (r & 0x7f_ffff) >> bits << bits;
                    f32::from_bits((r & 0x8000_0000) | ((100 + (r >> 23 & 31)) << 23) | mantissa)
                };
                (a, b, c) = (near(i % 13), near(i % 7), near(0));
                if i % 4 == 2 {
                    c = -a * b * (1.0 + (i % 5) as f32 * f32::EPSILON);
                }
            }
            let (x, y) = (fma(a, b, c), hard(a, b, c));
            assert!(x.to_bits() == y.to_bits() || x.is_nan() && y.is_nan(), "{a:e} {b:e} {c:e}: {x:e} {y:e}");
        }
        // 4097² cae justo entre dos f32: lo decide un sumando que ya no cabe en f64.
        for (tiny, r) in [(-1f32, 16_785_408.), (0., 16_785_408.), (1., 16_785_410.)] {
            assert_eq!(fma(4097., 4097., tiny * 2f32.powi(-60)), r);
            assert_eq!(fma(-4097., 4097., -tiny * 2f32.powi(-60)), -r);
        }
    }
    #[test]
    fn head_matches_full_gemm_and_separate_passes() {
        let mut state = 1u32;
        let mut rand = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 8) as f32 / (1 << 22) as f32 - 2.0
        };
        for n in [48, 96] {
            let bias: Vec<f32> = (0..16).map(|_| rand()).collect();
            let weights: Vec<_> = (0..n * 16).map(|_| rand()).collect();
            let mut padded = vec![0.; n * 48];
            for i in 0..n {
                padded[i * 48..i * 48 + 16].copy_from_slice(&weights[i * 16..i * 16 + 16]);
            }
            let gain: Vec<_> = (0..n).map(|_| rand()).collect();
            let shift: Vec<_> = (0..n).map(|_| rand()).collect();
            for batch in [1, 3, 7, 9, 12, 23, 36] {
                let x: Vec<_> = (0..batch * n).map(|_| rand()).collect();
                let h: Vec<_> = (0..batch * n).map(|_| rand()).collect();
                let mut activation = x.clone();
                let mut all = vec![0.; batch * 48];
                for row in all.as_chunks_mut::<48>().0 {
                    row[..16].copy_from_slice(&bias);
                }
                gemm(Isa::Scalar, batch, n, 48, &x, n, &padded, &mut all, 48);
                for i in 0..activation.len() {
                    let v = activation[i] * gain[i % n] + shift[i % n];
                    activation[i] = unsafe { v * vsigmoid(v) };
                    let z = h[i] + shift[i % n];
                    activation[i] = unsafe { z.mul_add(vsigmoid(z), activation[i]) };
                }
                let mut routes = vec![Isa::Scalar];
                #[cfg(target_arch = "x86_64")]
                if is_x86_feature_detected!("avx2")
                    && is_x86_feature_detected!("fma")
                    && is_x86_feature_detected!("bmi2")
                {
                    routes.push(Isa::Avx2);
                    if is_x86_feature_detected!("avx512f") {
                        routes.push(Isa::Avx512);
                    }
                }
                #[cfg(target_arch = "aarch64")]
                routes.push(detect());
                for isa in routes {
                    let mut y = vec![0.; batch * 16];
                    output(isa, batch, n, &x, &weights, &bias, &mut y);
                    for i in 0..y.len() {
                        assert_eq!(y[i].to_bits(), all[i / 16 * 48 + i % 16].to_bits());
                    }
                    let mut tmp = x.clone();
                    activate(isa, &mut tmp, &gain, &shift);
                    residual(isa, &mut tmp, &h, &shift);
                    for i in 0..tmp.len() {
                        assert_eq!(tmp[i].to_bits(), activation[i].to_bits());
                    }
                }
            }
        }
    }
    #[test]
    fn isas_bit_exact() {
        let (b, ni, no) = (13, 37, 96);
        let mut s = 1u32;
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 8) as f32 / (1 << 23) as f32 - 1.0
        };
        let x: Vec<f32> = (0..b * ni).map(|_| rnd()).collect();
        let w: Vec<f32> = (0..ni * no).map(|_| rnd()).collect();
        let y0: Vec<f32> = (0..b * no).map(|_| rnd()).collect();
        let run = |isa| {
            let mut y = y0.clone();
            gemm(isa, b, ni, no, &x, ni, &w, &mut y, no);
            silu(isa, &mut y);
            y.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
        };
        let r = run(Isa::Scalar);
        #[cfg(target_arch = "x86_64")]
        {
            if is_x86_feature_detected!("avx2") {
                assert!(r == run(Isa::Avx2));
            }
            if is_x86_feature_detected!("avx512f") {
                assert!(r == run(Isa::Avx512));
            }
        }
        assert!(r == run(detect()));
        for v in [0.001f64, 0.5, 1.0, 3.7, 12345.0] {
            assert!((ln64(v) - v.ln()).abs() < 1e-14 * (1.0 + v.ln().abs()));
        }
        for i in -800..800 {
            let v = i as f32 * 0.1;
            let e = unsafe { vexp(v) };
            assert!((e / v.exp() - 1.0).abs() < 1e-5, "{v} {e}");
        }
    }
}
