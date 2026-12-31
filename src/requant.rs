//! Recodificación CON PÉRDIDA: baja la calidad de un JPEG sin decodificarlo a pixeles.
//!
//! Las fotos de cuantizacion fina pasan a un mismo paso en todas las frecuencias. A igual tamaño, ese reparto
//! conserva mas detalle que la tabla estandar al 95 %. Las que ya traen algun paso mayor siguen esa tabla.
//! Se redondean los coeficientes y se conservan EXIF, notas del fabricante y miniaturas byte a byte.
//! En MPF solo se actualizan los tamaños y desplazamientos necesarios.

use crate::jpeg::{self, ZIGZAG};

/// Tablas del anexo K del estandar JPEG, en orden natural.
#[rustfmt::skip]
const QY: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62,
    18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99];
#[rustfmt::skip]
const QC: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99, 47, 66, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99];

/// Segmentos DHT con las cuatro tablas Huffman del mismo anexo.
#[rustfmt::skip]
const DHT: [u8; 432] = [
    255, 196, 0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0,
    181, 16, 0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1, 2, 3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113,
    20, 50, 129, 145, 161, 8, 35, 66, 177, 193, 21, 82, 209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40, 41, 42, 52, 53, 54, 55,
    56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 131,
    132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195,
    196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 241, 242, 243, 244, 245, 246, 247, 248, 249, 250,
    255, 196, 0, 31, 1, 0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0,
    181, 17, 0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3, 17, 4, 5, 33, 49, 6, 18, 65, 81, 7, 97, 113, 19, 34,
    50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82, 240, 21, 98, 114, 209, 10, 22, 36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53, 54,
    55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122,
    130, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186,
    194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218, 226, 227, 228, 229, 230, 231, 232, 233, 234, 242, 243, 244, 245, 246, 247, 248, 249, 250];

/// División exacta para todos los coeficientes de 16 bits. Para x=|coef|
/// y 0 < a <= z, se toma primero t=floor(x*floor(65536*a/z)/65536).
/// El error x*a/z-t está en [0,1.5), porque x<=32768. Redondear al
/// entero más próximo con empate hacia cero equivale por tanto a sumar
/// uno si x*a-t*z > floor(z/2). El resto es pequeño aunque los dos
/// productos truncados a 16 bits sean grandes.
struct Scale {
    old: [u16; 64],
    step: [u16; 64],
    half: [u16; 64],
    ratio: [u16; 64],
}

impl Scale {
    fn new(mut old: [u16; 64], mut step: [u16; 64]) -> Self {
        let mut ratio = [0; 64];
        let mut half = [0; 64];
        for i in 0..64 {
            if old[i] == step[i] {
                // Identidad exacta también para tablas de 16 bits. Con
                // factor 65535 la primera aproximación de x>0 es x-1.
                old[i] = 1;
                step[i] = 1;
            }
            debug_assert!(old[i] <= step[i] && (1..=255).contains(&step[i]));
            ratio[i] = ((u32::from(old[i]) << 16) / u32::from(step[i])).min(65535) as u16;
            half[i] = step[i] / 2;
        }
        Scale { old, step, half, ratio }
    }

    fn apply(&self, coeffs: &mut [i16]) {
        assert_eq!(coeffs.len() % 64, 0);
        #[cfg(target_arch = "x86_64")]
        if crate::simd::detect() != crate::simd::Isa::Scalar && is_x86_feature_detected!("avx2") {
            // Las dos tablas y cada bloque contienen 64 elementos de 16 bits.
            unsafe { self.apply_wide(coeffs) }
            return;
        }
        self.portable(coeffs)
    }
    fn portable(&self, coeffs: &mut [i16]) {
        for block in coeffs.as_chunks_mut::<64>().0 {
            for (i, c) in block.iter_mut().enumerate() {
                let x = c.unsigned_abs();
                let t = ((u32::from(x) * u32::from(self.ratio[i])) >> 16) as u16;
                let rem = x.wrapping_mul(self.old[i]).wrapping_sub(t.wrapping_mul(self.step[i]));
                let v = (t + u16::from(rem > self.half[i])) as i16;
                *c = if *c < 0 { v.wrapping_neg() } else { v };
            }
        }
    }
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn apply_wide(&self, coeffs: &mut [i16]) {
        use std::arch::x86_64::*;
        for block in coeffs.as_chunks_mut::<64>().0 {
            for i in [0, 16, 32, 48] {
                let p = block.as_mut_ptr().add(i).cast();
                let c = _mm256_loadu_si256(p);
                let x = _mm256_abs_epi16(c);
                let t = _mm256_mulhi_epu16(x, _mm256_loadu_si256(self.ratio.as_ptr().add(i).cast()));
                let a = _mm256_mullo_epi16(x, _mm256_loadu_si256(self.old.as_ptr().add(i).cast()));
                let b = _mm256_mullo_epi16(t, _mm256_loadu_si256(self.step.as_ptr().add(i).cast()));
                // El resto cabe en [0,383), por lo que la comparación con signo
                // produce la misma máscara que la comparación sin signo.
                let plus =
                    _mm256_cmpgt_epi16(_mm256_sub_epi16(a, b), _mm256_loadu_si256(self.half.as_ptr().add(i).cast()));
                _mm256_storeu_si256(p, _mm256_sign_epi16(_mm256_sub_epi16(t, plus), c));
            }
        }
    }
}

/// Paso de las copias de Rapida. Al ser mas fino que `EVEN` deja margen para bajar los valores que mas
/// cuesta guardar sin que el error supere al de las copias normales.
const FINE: u16 = 4;

/// Bits que ahorra bajar un nivel, en treintaidosavos: hasta cero y entre niveles mayores. Dependen de la
/// magnitud media alrededor del coeficiente, en 1/64 de paso, segun una distribucion de Laplace.
#[rustfmt::skip]
const SAVING: [[u8; 256]; 2] = [
    [
        255, 255, 255, 255, 255, 255, 255, 228, 205, 186, 171, 158, 147, 137, 129, 122, 115, 110, 104, 100, 95, 91,
        88, 84, 81, 78, 76, 73, 71, 69, 67, 65, 63, 61, 59, 58, 56, 55, 54, 52, 51, 50, 49, 48, 47, 46, 45, 44, 43,
        42, 42, 41, 40, 39, 39, 38, 37, 37, 36, 36, 35, 34, 34, 33, 33, 32, 32, 32, 31, 31, 30, 30, 29, 29, 29, 28,
        28, 28, 27, 27, 27, 26, 26, 26, 25, 25, 25, 25, 24, 24, 24, 24, 23, 23, 23, 23, 22, 22, 22, 22, 21, 21, 21,
        21, 21, 20, 20, 20, 20, 20, 20, 19, 19, 19, 19, 19, 19, 18, 18, 18, 18, 18, 18, 18, 17, 17, 17, 17, 17, 17,
        17, 17, 16, 16, 16, 16, 16, 16, 16, 16, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 14, 14, 14, 14, 14, 14, 14,
        14, 14, 14, 14, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 12, 12, 12, 12, 12, 12, 12, 12, 12,
        12, 12, 12, 12, 12, 12, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 10, 10, 10,
        10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9,
        9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9, 9,
    ],
    [
        255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 236, 219, 204, 191, 179, 169, 160, 152, 144, 137,
        131, 126, 121, 116, 111, 107, 104, 100, 97, 94, 91, 88, 86, 83, 81, 79, 77, 75, 73, 71, 70, 68, 66, 65, 64,
        62, 61, 60, 59, 57, 56, 55, 54, 53, 52, 51, 51, 50, 49, 48, 47, 47, 46, 45, 44, 44, 43, 43, 42, 41, 41, 40,
        40, 39, 39, 38, 38, 37, 37, 36, 36, 35, 35, 35, 34, 34, 33, 33, 33, 32, 32, 32, 31, 31, 31, 30, 30, 30, 29,
        29, 29, 29, 28, 28, 28, 27, 27, 27, 27, 26, 26, 26, 26, 26, 25, 25, 25, 25, 25, 24, 24, 24, 24, 24, 23, 23,
        23, 23, 23, 22, 22, 22, 22, 22, 22, 21, 21, 21, 21, 21, 21, 21, 20, 20, 20, 20, 20, 20, 20, 20, 19, 19, 19,
        19, 19, 19, 19, 19, 18, 18, 18, 18, 18, 18, 18, 18, 18, 17, 17, 17, 17, 17, 17, 17, 17, 17, 17, 16, 16, 16,
        16, 16, 16, 16, 16, 16, 16, 16, 16, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 14, 14, 14, 14, 14,
        14, 14, 14, 14, 14, 14, 14, 14, 14, 14, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13, 13,
        12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12,
    ],
];

/// Peso total de los vecinos de cada frecuencia, como inverso de 16 bits: 48 de los ocho bloques que
/// rodean al propio y 10 por cada frecuencia contigua, sin contar la continua.
const SHARE: [u16; 64] = {
    let mut t = [0; 64];
    let mut k = 0;
    while k < 64 {
        let mut near = 0;
        let mut i = 0;
        while i < 64 {
            let (dy, dx): (i32, i32) = (k / 8 - i / 8, k % 8 - i % 8);
            near += (i != 0 && i != k && dy * dy <= 1 && dx * dx <= 1) as u32;
            i += 1;
        }
        t[k as usize] = ((16 << 16) / (48 + 10 * near)) as u16;
        k += 1;
    }
    t
};

/// Lleva las magnitudes de una fila de bloques a unidades reales, con un bloque repetido a cada lado.
#[inline(always)]
fn magnitudes(row: &[i16], old: &[u16; 64], out: &mut [u8]) {
    let n = row.len();
    for (b, o) in row.as_chunks::<64>().0.iter().zip(out[64..].as_chunks_mut::<64>().0) {
        for k in 0..64 {
            o[k] = b[k].unsigned_abs().saturating_mul(old[k]).min(255) as u8;
        }
        o[0] = 0;
    }
    out.copy_within(64..128, 0);
    out.copy_within(n..n + 64, n + 64);
}

/// Indice de `SAVING` de cada coeficiente. Las sumas no pasan de 32640.
#[inline(always)]
#[allow(clippy::needless_range_loop)]
fn surroundings(rows: [&[u8]; 3], c: usize) -> [u8; 64] {
    let at = |r: usize, c: usize| -> &[u8; 64] { rows[r][c * 64..][..64].try_into().unwrap() };
    let (up, down, left, right, me) = (at(0, c + 1), at(2, c + 1), at(1, c), at(1, c + 2), at(1, c + 1));
    let (a, b, d, e) = (at(0, c), at(0, c + 2), at(2, c), at(2, c + 2));
    let (mut sum, mut mix) = ([0u16; 64], [0u16; 64]);
    for k in 0..64 {
        let near = u16::from(up[k]) + u16::from(down[k]) + u16::from(left[k]) + u16::from(right[k]);
        let far = u16::from(a[k]) + u16::from(b[k]) + u16::from(d[k]) + u16::from(e[k]);
        sum[k] = 8 * near + 4 * far;
        mix[k] = 6 * u16::from(me[k]) + near;
    }
    // Suma de las ocho frecuencias contiguas, con un borde de ceros.
    let mut pad = [[0u16; 16]; 10];
    for (p, m) in pad[1..9].iter_mut().zip(mix.as_chunks::<8>().0) {
        p[1..9].copy_from_slice(m);
    }
    let mut wide = [[0u16; 8]; 10];
    for (w, p) in wide.iter_mut().zip(&pad) {
        for (w, p) in w.iter_mut().zip(p.windows(3)) {
            *w = p[0] + p[1] + p[2];
        }
    }
    let mut out = [0; 64];
    for y in 0..8 {
        for x in 0..8 {
            let k = y * 8 + x;
            let total = sum[k] + wide[y][x] + wide[y + 1][x] + wide[y + 2][x] - mix[k];
            out[k] = ((u32::from(total) * u32::from(SHARE[k])) >> 16).min(255) as u8;
        }
    }
    out
}

/// Energia del bloque, en unidades reales al cuadrado, a partir de la cual el detalle disimula que se
/// pierda la mitad. Equivale a unas 4,5 unidades de desviacion.
const DETAIL: i64 = 64 * 20;

/// Coeficientes que se pueden bajar, con su ahorro, los que hay que subir y margen de error por gastar.
#[derive(Default)]
struct Choice {
    place: Vec<u32>,
    saving: Vec<u8>,
    raise: Vec<u32>,
    room: i64,
}

/// Recorre un componente y decide, bloque a bloque, que valores se pueden bajar sin quitarle el grano.
///
/// Un bloque liso debe conservar su energia: solo se bajan valores si el redondeo la habia aumentado. Con
/// detalle puede perder una parte creciente, que ahi no se aprecia. En el brillo (`grain`), si el redondeo
/// deja menos del 80 %, se suben valores a medio camino entre dos niveles, que no cambian el error.
#[inline(always)]
fn survey(coeffs: &[i16], width: usize, old: &[u16; 64], grain: bool) -> Choice {
    let line = width * 64;
    let height = coeffs.len() / line;
    let mut rows: [Vec<u8>; 3] = std::array::from_fn(|_| vec![0; line + 128]);
    let row = |y: usize| &coeffs[y * line..][..line];
    magnitudes(row(0), old, &mut rows[1]);
    rows[0] = rows[1].clone();
    let mut found = Choice::default();
    for y in 0..height {
        magnitudes(row((y + 1).min(height - 1)), old, &mut rows[2]);
        for (c, b) in row(y).as_chunks::<64>().0.iter().enumerate() {
            let (mut above, mut half) = ([0u8; 64], [0u8; 64]);
            let (mut spent, mut energy, mut extra) = (0i32, 0i64, 0i64);
            for k in 0..64 {
                let v = b[k].unsigned_abs() * old[k];
                // Un paso que ya era de cinco no cambia.
                let live = old[k] < EVEN;
                let (r, f) = (i32::from(v % EVEN), i32::from(v % FINE));
                let (r, n) = (r.min(5 - r), f.min(4 - f));
                spent += i32::from(live) * (r * r - n * n);
                above[k] = (live && f == 3) as u8;
                half[k] = (live && f == 2) as u8;
                // Cambio de energia al redondear: de v a v+1, o a v-f.
                let (v, d) = (i64::from(v), i64::from(live) * i64::from(if f == 3 { 1 } else { -f }));
                let ac = i64::from(k != 0);
                energy += ac * v * v;
                extra += ac * d * (2 * v + d);
            }
            found.room += i64::from(spent);
            let bits = |t: &[u8; 64]| t.iter().enumerate().skip(1).fold(0u64, |m, (k, u)| m | u64::from(*u) << k);
            let at = (y * width + c) * 64;
            let (mut up, mut tie) = (bits(&above), bits(&half));
            // Energia que puede perder todavia y la que falta para llegar al 80 %.
            let mut left = extra + energy - energy * DETAIL / (energy + DETAIL);
            let mut lack = -extra - energy / 5;
            // Bajar un valor quita al menos 16 y se admite si queda margen para la mitad.
            if left < 8 {
                up = 0;
            }
            if !grain || lack < 8 {
                tie = 0;
            }
            if up | tie == 0 {
                continue;
            }
            let near = surroundings([&rows[0], &rows[1], &rows[2]], c);
            // Ahorro y posicion en un solo numero, para ordenarlos juntos.
            let list = |mut mask: u64, order: &mut [u16; 64]| {
                let mut n = 0;
                while mask != 0 {
                    let k = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let low = b[k].unsigned_abs() * old[k] >= FINE;
                    order[n] = u16::from(SAVING[usize::from(low)][usize::from(near[k])]) << 8 | k as u16;
                    n += 1;
                }
                n
            };
            let mut order = [0u16; 64];
            if tie != 0 {
                let n = list(tie, &mut order);
                order[..n].sort_unstable();
                for o in &order[..n] {
                    let k = usize::from(o & 63);
                    // De v-2 a v+2.
                    let gain = 8 * i64::from(b[k].unsigned_abs() * old[k]);
                    if 2 * lack < gain {
                        break;
                    }
                    lack -= gain;
                    found.raise.push((at + k) as u32);
                }
            }
            if up != 0 {
                let n = list(up, &mut order);
                for o in &mut order[..n] {
                    *o ^= 0xff00;
                }
                order[..n].sort_unstable();
                for o in &order[..n] {
                    let k = usize::from(o & 63);
                    // De v+1 a v-3.
                    let loss = 8 * i64::from(b[k].unsigned_abs() * old[k]) - 8;
                    if 2 * left >= loss {
                        left -= loss;
                        found.place.push((at + k) as u32);
                        found.saving.push(!(o >> 8) as u8);
                    }
                }
            }
        }
        rows.rotate_left(1);
    }
    found
}

/// Pasa un componente al paso `FINE`. De los valores que quedan justo por debajo de un nivel y se pueden
/// bajar, baja primero los que mas bits ahorran, hasta igualar el error de las copias normales.
fn thrift(coeffs: &mut [i16], width: usize, old: &[u16; 64], new: &[u16; 64], grain: bool) {
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn wide(coeffs: &[i16], width: usize, old: &[u16; 64], grain: bool) -> Choice {
        survey(coeffs, width, old, grain)
    }
    #[cfg(target_arch = "x86_64")]
    let found = if crate::simd::detect() != crate::simd::Isa::Scalar && is_x86_feature_detected!("avx2") {
        unsafe { wide(coeffs, width, old, grain) }
    } else {
        survey(coeffs, width, old, grain)
    };
    #[cfg(not(target_arch = "x86_64"))]
    let found = survey(coeffs, width, old, grain);
    // Los valores que suben pueden valer cero tras redondear: el signo se toma antes.
    let raise: Vec<i16> = found.raise.iter().map(|&i| coeffs[i as usize].signum()).collect();
    Scale::new(*old, *new).apply(coeffs);
    for (&i, s) in found.raise.iter().zip(raise) {
        coeffs[i as usize] += s;
    }
    let mut count = [0i64; 256];
    for &s in &found.saving {
        count[usize::from(s)] += 1;
    }
    // Bajar un nivel cambia un error de 1 por otro de 3: ocho unidades mas al cuadrado.
    let (mut room, mut least) = (found.room, 256);
    while least > 0 && room >= 8 * count[least - 1] {
        least -= 1;
        room -= 8 * count[least];
    }
    for (&i, &s) in found.place.iter().zip(&found.saving) {
        if usize::from(s) >= least {
            let c = &mut coeffs[i as usize];
            *c -= c.signum();
        }
    }
}

/// Paso estandar (libjpeg) a calidad `q`, sin bajar nunca del que ya tenia: afinar no recupera nada.
fn step(base: u8, q: u32, old: u16) -> u16 {
    let s = if q < 50 { 5000 / q } else { 200 - 2 * q };
    ((base as u32 * s + 50) / 100).clamp(1, 255).max(old as u32) as u16
}

/// Paso comun de las copias. Tambien es el mayor que puede traer una foto para usarlo.
const EVEN: u16 = 5;

/// Origen probable de una foto segun sus tablas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tables {
    Other,
    /// Tabla estandar al 95 %, la de las copias de versiones anteriores.
    Standard95,
    /// El mismo paso en todas las frecuencias.
    Even,
    /// El paso mas fino de las copias de Rapida.
    Thrifty,
}

/// Reconoce las tablas de las copias ya exportadas. Seleccionar la red
/// especializada no implica recodificar ni tocar el contenido del JPEG.
pub(crate) fn tables(frame: &jpeg::Frame) -> Tables {
    let all = |test: &dyn Fn(usize, usize, u16) -> bool| {
        frame.comps.iter().enumerate().all(|(ci, c)| frame.qt[c.tq].iter().enumerate().all(|(i, &x)| test(ci, i, x)))
    };
    if all(&|_, _, x| x == EVEN) {
        Tables::Even
    } else if all(&|_, _, x| (FINE..=EVEN).contains(&x)) {
        Tables::Thrifty
    } else if all(&|ci, i, x| x == step(if ci == 0 { QY[i] } else { QC[i] }, 95, 1)) {
        Tables::Standard95
    } else {
        Tables::Other
    }
}

pub fn convert(b: &[u8]) -> Option<Vec<u8>> {
    recode(b, false)
}

/// Como `convert`, con el redondeo que ahorra mas espacio a igual error en las fotos finas.
pub fn convert_thrifty(b: &[u8]) -> Option<Vec<u8>> {
    recode(b, true)
}

fn recode(b: &[u8], thrifty: bool) -> Option<Vec<u8>> {
    let mut j = jpeg::parse(b)?;
    if !matches!(j.frame.comps.len(), 1 | 3) || b.get(j.scan_end..j.scan_end + 2)? != [255, 217] {
        return None;
    }
    // Una copia ya recodificada no vuelve a perder calidad con otro perfil.
    if tables(&j.frame) == Tables::Thrifty {
        return Some(b.to_vec());
    }
    let luma = j.frame.comps[0].tq;
    let fine = j.frame.comps.iter().all(|c| j.frame.qt[c.tq].iter().all(|&x| x <= EVEN));
    let new: [[u16; 64]; 4] = std::array::from_fn(|t| {
        std::array::from_fn(|i| {
            let old = j.frame.qt[t][i];
            if fine {
                old.max(if thrifty { FINE } else { EVEN })
            } else {
                step(if t == luma { QY[i] } else { QC[i] }, 95, old)
            }
        })
    });
    if j.frame.comps.iter().all(|c| new[c.tq] == j.frame.qt[c.tq]) {
        return Some(b.to_vec());
    }
    let mut head = b[..j.header_len].to_vec();
    let mut directory = None;
    let mut i = 2;
    while *head.get(i + 1)? != 0xda {
        if head[i + 1] == 0xff {
            i += 1;
            continue;
        }
        let n = (head[i + 2] as usize) << 8 | head[i + 3] as usize;
        if head[i + 1] == 0xe2 && head.get(i + 4..i + 2 + n)?.starts_with(b"MPF\0") {
            if directory.is_some() {
                return None;
            }
            directory = Some(crate::mpf::Directory::read(b, i + 8, i + 2 + n, j.scan_end + 2)?);
        }
        if head[i + 1] == 0xdb {
            let mut k = i + 4;
            while k < i + 2 + n {
                let (wide, t) = (head[k] >> 4 != 0, head[k] as usize & 15);
                k += 1;
                for z in ZIGZAG {
                    if wide {
                        head[k] = (new[t][z] >> 8) as u8;
                        k += 1;
                    }
                    head[k] = new[t][z] as u8;
                    k += 1;
                }
            }
        }
        i += 2 + n;
    }
    for (i, c) in j.frame.comps.iter_mut().enumerate() {
        let (a, z) = (j.frame.qt[c.tq], new[c.tq]);
        if a == z {
            continue;
        }
        // Mas alla de 13 bits el valor no cabe en un JPEG de 8 bits por muestra.
        if thrifty && fine && c.coefs.iter().all(|x| x.unsigned_abs() < 8192) {
            thrift(&mut c.coefs, c.bw, &a, &z, i == 0);
        } else {
            Scale::new(a, z).apply(&mut c.coefs);
        }
    }
    if let Some(scan) = jpeg::write_scan(&j.frame, j.pad) {
        head.extend(scan);
    } else {
        // La nueva cuantización puede necesitar símbolos ausentes en una tabla
        // optimizada. Instalar tablas completas justo antes de SOS conserva la
        // posición de todos los bloques APP, EXIF y comentarios precedentes.
        let sos = head.split_off(i);
        head.extend(DHT);
        head.extend(sos);
        let (mut f, _) = jpeg::parse_header(&head)?;
        for (c, old) in f.comps.iter_mut().zip(j.frame.comps) {
            c.coefs = old.coefs;
        }
        head.extend(jpeg::write_scan(&f, j.pad)?);
    }
    if let Some(dir) = directory {
        dir.relocate(&mut head)?;
    }
    head.extend(&b[j.scan_end..]);
    Some(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn requantization_matches_integer_division() {
        let input: Vec<_> = (i16::MIN..=i16::MAX).collect();
        let check = |a: u16, z: u16| {
            let s = Scale::new([a; 64], [z; 64]);
            let expected: Vec<_> = input
                .iter()
                .map(|&v| {
                    let x = i64::from(v).abs() * i64::from(a);
                    let r = (2 * x + i64::from(z) - 1) / (2 * i64::from(z));
                    if v < 0 {
                        -r as i16
                    } else {
                        r as i16
                    }
                })
                .collect();
            let mut portable = input.clone();
            s.portable(&mut portable);
            assert_eq!(portable, expected);
            let mut auto = input.clone();
            s.apply(&mut auto);
            assert_eq!(auto, expected);
        };
        for z in 1..=12 {
            for a in 0..=z {
                check(a, z);
            }
        }
        for (a, z) in [(13, 17), (25, 49), (1, 255), (254, 255), (255, 255), (65535, 65535)] {
            check(a, z);
        }
    }

    /// Las fotos finas pasan al paso comun. Las demas, incluidas las copias
    /// anteriores al 95 %, reciben la misma tabla que hasta ahora.
    #[test]
    fn even_steps_only_replace_fine_tables() {
        let image = image::RgbImage::from_fn(160, 96, |x, y| {
            let v = (x * 7 + y * 13 + (x * y) % 31) as u8;
            image::Rgb([v, v.wrapping_mul(3), 255 - v])
        });
        let encode = |quality| {
            let mut b = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, quality).encode_image(&image).unwrap();
            b
        };
        let frame = |b: &[u8]| jpeg::parse(b).unwrap().frame;
        for quality in [98, 99, 100] {
            let copy = convert(&encode(quality)).unwrap();
            assert_eq!(tables(&frame(&copy)), Tables::Even);
            assert_eq!(convert(&copy).unwrap(), copy, "repetir no cambia nada");
        }
        let old = convert(&encode(96)).unwrap();
        assert_eq!(tables(&frame(&old)), Tables::Standard95);
        for b in [encode(95), encode(90), encode(60), old] {
            assert_eq!(convert(&b).unwrap(), b);
        }
        // Un solo paso mayor basta para seguir la tabla estandar.
        let mixed = convert(&encode(97)).unwrap();
        assert_eq!(tables(&frame(&mixed)), Tables::Standard95);
    }

    /// En una zona lisa las copias de Rapida conservan casi toda la energia del grano.
    #[test]
    fn thrifty_copies_keep_the_grain() {
        let mut s = 11u32;
        // Cuanto mas detalle, mas puede perder: la varianza de cada caso es 2,5, 5,8 y 13,3.
        for (spread, least) in [(4, 0.78), (6, 0.76), (9, 0.6)] {
            let image = image::GrayImage::from_fn(512, 512, |_, _| {
                let mut one = || {
                    s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (s >> 16) % spread
                };
                image::Luma([(120 + one() + one()) as u8])
            });
            let mut b = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 100).encode_image(&image).unwrap();
            let energy = |b: &[u8]| -> f64 {
                let f = jpeg::parse(b).unwrap().frame;
                let (c, q) = (&f.comps[0], &f.qt[f.comps[0].tq]);
                let each = c.coefs.iter().enumerate().filter(|(i, _)| i % 64 != 0);
                each.map(|(i, &v)| (f64::from(v) * f64::from(q[i % 64])).powi(2)).sum()
            };
            let kept = energy(&convert_thrifty(&b).unwrap()) / energy(&b);
            assert!((least..1.1).contains(&kept), "{spread}: {kept}");
        }
    }

    /// Las copias de Rapida tienen el mismo error que las normales y ocupan menos.
    #[test]
    fn thrifty_copies_keep_the_error() {
        let mut s = 7u32;
        let image = image::RgbImage::from_fn(640, 480, |x, y| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = 60 + ((x + y) / 9 % 90) as u8 + (s >> 28) as u8;
            image::Rgb([v, v + 20, 220 - v])
        });
        for quality in [98, 100] {
            let mut b = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, quality).encode_image(&image).unwrap();
            let (normal, thrifty) = (convert(&b).unwrap(), convert_thrifty(&b).unwrap());
            let source = jpeg::parse(&b).unwrap().frame;
            let error = |copy: &[u8]| -> Vec<i64> {
                let f = jpeg::parse(copy).unwrap().frame;
                let plane = |(a, b): (&jpeg::Component, &jpeg::Component)| {
                    let (p, q) = (&f.qt[a.tq], &source.qt[b.tq]);
                    let real = |v: i16, q: u16| i64::from(v) * i64::from(q);
                    let each = a.coefs.iter().zip(&b.coefs).enumerate();
                    each.map(|(i, (&x, &y))| (real(x, p[i % 64]) - real(y, q[i % 64])).pow(2)).sum()
                };
                f.comps.iter().zip(&source.comps).map(plane).collect()
            };
            let (a, z) = (error(&normal), error(&thrifty));
            assert!(z.iter().zip(&a).all(|(z, a)| z <= a), "{z:?} {a:?}");
            assert!(thrifty.len() < normal.len(), "{} {}", thrifty.len(), normal.len());
            assert_eq!(tables(&jpeg::parse(&thrifty).unwrap().frame), Tables::Thrifty);
            // Ningun perfil vuelve a quitarle calidad.
            assert_eq!(convert_thrifty(&thrifty).unwrap(), thrifty);
            assert_eq!(convert(&thrifty).unwrap(), thrifty);
        }
        // Con pasos mayores es la misma copia.
        let mut b = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 96).encode_image(&image).unwrap();
        assert_eq!(convert_thrifty(&b).unwrap(), convert(&b).unwrap());
    }
}
