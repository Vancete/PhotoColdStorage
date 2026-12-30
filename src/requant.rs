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
}

/// Reconoce las tablas de las copias ya exportadas. Seleccionar la red
/// especializada no implica recodificar ni tocar el contenido del JPEG.
pub(crate) fn tables(frame: &jpeg::Frame) -> Tables {
    let all = |test: &dyn Fn(usize, usize, u16) -> bool| {
        frame.comps.iter().enumerate().all(|(ci, c)| frame.qt[c.tq].iter().enumerate().all(|(i, &x)| test(ci, i, x)))
    };
    if all(&|_, _, x| x == EVEN) {
        Tables::Even
    } else if all(&|ci, i, x| x == step(if ci == 0 { QY[i] } else { QC[i] }, 95, 1)) {
        Tables::Standard95
    } else {
        Tables::Other
    }
}

pub fn convert(b: &[u8]) -> Option<Vec<u8>> {
    let mut j = jpeg::parse(b)?;
    if !matches!(j.frame.comps.len(), 1 | 3) || b.get(j.scan_end..j.scan_end + 2)? != [255, 217] {
        return None;
    }
    let luma = j.frame.comps[0].tq;
    let fine = j.frame.comps.iter().all(|c| j.frame.qt[c.tq].iter().all(|&x| x <= EVEN));
    let new: [[u16; 64]; 4] = std::array::from_fn(|t| {
        std::array::from_fn(|i| {
            let old = j.frame.qt[t][i];
            if fine {
                old.max(EVEN)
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
    for c in &mut j.frame.comps {
        let (a, z) = (j.frame.qt[c.tq], new[c.tq]);
        if a != z {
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
}
