//! Miniaturas de previsualización: WebP pequeños en un bloque aparte, para ver el contenido de un archivo
//! sin descomprimir las fotos. No intervienen en la restauración de los originales.

use crate::archive::{planes, R, W};
use crate::coef::{reduce, Plane};
use crate::jpeg;
use libwebp_sys as webp;
use std::sync::Arc;

/// Lado mayor por defecto, en píxeles.
pub const SIDE: usize = 480;
const QUALITY: f32 = 70.0;
/// Primer byte del bloque. Identifica el formato de lo que sigue.
const TAG: u8 = b'W';

/// Orientación EXIF (1..8) declarada en la cabecera de un JPEG; 1 si no hay.
pub fn orientation(b: &[u8]) -> u8 {
    let find = || {
        let i = b.get(..b.len().min(1 << 16))?.windows(6).position(|w| w == b"Exif\0\0")? + 6;
        let t = &b[i..];
        let be = t.get(..2)? == b"MM";
        let n = |at: usize, len: usize| -> Option<usize> {
            t.get(at..at + len).map(|s| {
                s.iter().enumerate().fold(0, |a, (k, &v)| a | (v as usize) << (8 * if be { len - 1 - k } else { k }))
            })
        };
        let ifd = n(4, 4)?;
        (0..n(ifd, 2)?).map(|k| ifd + 2 + 12 * k).find(|&e| n(e, 2) == Some(0x112)).and_then(|e| n(e + 8, 2))
    };
    find().filter(|v| (1..=8).contains(v)).unwrap_or(1) as u8
}

/// Los tres canales son YCbCr (o gris): los RGB y CMYK se decodifican aparte.
pub(crate) fn viewable(head: &[u8], pl: &[Plane]) -> bool {
    let adobe = head[..head.len().min(1 << 16)].windows(5).position(|w| w == b"Adobe").and_then(|i| head.get(i + 11));
    pl.len() == 1 || pl.len() == 3 && adobe != Some(&0)
}

/// Medidas con lado mayor `px`, sin ampliar.
fn fit(w: usize, h: usize, px: usize) -> (usize, usize) {
    let m = w.max(h);
    let px = px.min(m);
    (((w * px + m / 2) / m).max(1), ((h * px + m / 2) / m).max(1))
}

/// Miniatura de una foto cuyos coeficientes ya se conocen. `px` = lado mayor.
pub fn from_planes(head: &[u8], pl: &[Plane], w: usize, h: usize, ori: u8, px: usize) -> Option<Vec<u8>> {
    if !viewable(head, pl) {
        return None;
    }
    let (tw, th) = fit(w, h, px);
    let (hm, vm) = (pl.iter().map(|p| p.hs).max()?, pl.iter().map(|p| p.vs).max()?);
    let size = |p: &Plane| ((w * p.hs).div_ceil(hm), (h * p.vs).div_ceil(vm));
    let half = (tw.div_ceil(2), th.div_ceil(2));
    let color = |i: usize| pl.get(i).map_or(vec![0.0; half.0 * half.1], |p| reduce(p, size(p), half));
    encode((tw, th), [reduce(&pl[0], size(&pl[0]), (tw, th)), color(1), color(2)], ori)
}

/// Codifica luminancia y color a mitad de resolución, con los valores centrados en cero. La miniatura se
/// guarda ya girada según `ori`.
fn encode((w, h): (usize, usize), yuv: [Vec<f32>; 3], ori: u8) -> Option<Vec<u8>> {
    // WebP reserva los extremos: 16-235 para la luminancia y 16-240 para el color.
    let turn = |p: &[f32], w: usize, h: usize, base: f32, scale: f32| -> Vec<u8> {
        let (ow, oh) = if ori >= 5 { (h, w) } else { (w, h) };
        let mut o = Vec::with_capacity(w * h);
        for y in 0..oh {
            for x in 0..ow {
                let (sx, sy) = match ori {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    8 => (w - 1 - y, x),
                    _ => (x, y),
                };
                o.push((base + p[sy * w + sx].clamp(-128.0, 127.0) * scale).round() as u8);
            }
        }
        o
    };
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut y = turn(&yuv[0], w, h, 16.0 + 128.0 * 219.0 / 255.0, 219.0 / 255.0);
    let mut u = turn(&yuv[1], cw, ch, 128.0, 224.0 / 255.0);
    let mut v = turn(&yuv[2], cw, ch, 128.0, 224.0 / 255.0);
    let ((w, h), cw) = if ori >= 5 { ((h, w), ch) } else { ((w, h), cw) };

    /// Recibe cada tramo comprimido. `custom_ptr` apunta al vector de salida.
    unsafe extern "C" fn write(data: *const u8, size: usize, pic: *const webp::WebPPicture) -> std::ffi::c_int {
        // SAFETY: libwebp pasa `size` bytes legibles y el puntero que recibió en `custom_ptr`.
        unsafe {
            let out = &mut *(*pic).custom_ptr.cast::<Vec<u8>>();
            out.extend_from_slice(std::slice::from_raw_parts(data, size));
        }
        1
    }
    let mut out = Vec::<u8>::new();
    let mut config = webp::WebPConfig::new().ok()?;
    config.quality = QUALITY;
    config.method = 6;
    let mut pic = webp::WebPPicture::new().ok()?;
    pic.use_argb = 0;
    pic.colorspace = webp::WebPEncCSP::WEBP_YUV420;
    (pic.width, pic.height) = (w as _, h as _);
    (pic.y, pic.u, pic.v) = (y.as_mut_ptr(), u.as_mut_ptr(), v.as_mut_ptr());
    (pic.y_stride, pic.uv_stride) = (w as _, cw as _);
    pic.writer = Some(write);
    pic.custom_ptr = (&raw mut out).cast();
    // SAFETY: los tres planos y `out` viven hasta después de la llamada y tienen las medidas indicadas.
    let ok = unsafe {
        let ok = webp::WebPEncode(&config, &mut pic);
        webp::WebPPictureFree(&mut pic);
        ok
    };
    (ok != 0 && !out.is_empty()).then_some(out)
}

/// Miniatura de cualquier otro fichero que sea o lleve dentro algún JPEG (progresivos, RAW, vídeos).
pub fn from_bytes(b: &[u8], px: usize) -> Option<Vec<u8>> {
    let inner = embedded(b);
    // Una vista incrustada menor de lo pedido solo se usa si no se puede leer la foto completa.
    let big = inner.iter().filter(|x| x.0 >= px).min_by_key(|x| x.0);
    big.and_then(|x| from_inner(b, x.1, px))
        .or_else(|| decoded(b, px))
        .or_else(|| inner.iter().max_by_key(|x| x.0).and_then(|x| from_inner(b, x.1, px)))
}

/// Lado mayor y posición de los primeros JPEG secuenciales que contiene.
fn embedded(b: &[u8]) -> Vec<(usize, usize)> {
    b.windows(3)
        .enumerate()
        .filter(|w| w.1 == [0xff, 0xd8, 0xff])
        .filter_map(|(i, _)| jpeg::parse_header(&b[i..]).map(|(f, _)| (f.width.max(f.height), i)))
        .take(16)
        .collect()
}

fn from_inner(b: &[u8], at: usize, px: usize) -> Option<Vec<u8>> {
    let s = &b[at..];
    let mut j = jpeg::parse(s)?;
    let pl = planes(&mut j.frame, true);
    from_planes(&s[..j.header_len], &pl, j.frame.width, j.frame.height, orientation(b), px)
}

/// Progresivos y espacios de color que el lector de coeficientes no admite.
fn decoded(b: &[u8], px: usize) -> Option<Vec<u8>> {
    if !b.starts_with(&[255, 216, 255]) {
        return None;
    }
    std::panic::catch_unwind(|| {
        use image::{ImageFormat, ImageReader};
        let read = || ImageReader::with_format(std::io::Cursor::new(b), ImageFormat::Jpeg);
        // Limitar las dimensiones antes de decodificar.
        let (w, h) = read().into_dimensions().ok()?;
        if w as u64 * h as u64 > 48_000_000 {
            return None;
        }
        let mut reader = read();
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(256 << 20);
        reader.limits(limits);
        let (w, h) = fit(w as usize, h as usize, px);
        let rgb = image::imageops::thumbnail(&reader.decode().ok()?.into_rgb8(), w as u32, h as u32);
        let mut y = Vec::with_capacity(w * h);
        let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
        let (mut u, mut v, mut n) = (vec![0.0f32; cw * ch], vec![0.0f32; cw * ch], vec![0.0f32; cw * ch]);
        for (i, p) in rgb.pixels().enumerate() {
            let [r, g, b] = p.0.map(|x| x as f32);
            let l = 0.299 * r + 0.587 * g + 0.114 * b;
            y.push(l - 128.0);
            let c = i / w / 2 * cw + i % w / 2;
            u[c] += (b - l) / 1.772;
            v[c] += (r - l) / 1.402;
            n[c] += 1.0;
        }
        for (i, n) in n.into_iter().enumerate() {
            u[i] /= n;
            v[i] /= n;
        }
        encode((w, h), [y, u, v], orientation(b))
    })
    .ok()
    .flatten()
}

/// Bloque de miniaturas: marca, longitud de cada una (cero si no hay) y, detrás, los WebP seguidos.
pub fn pack(v: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut w = W(vec![TAG]);
    v.iter().for_each(|x| w.u(x.as_ref().map_or(0, |b| b.len()) as u64));
    v.iter().flatten().for_each(|b| w.0.extend(b));
    w.0
}

/// Las `n` miniaturas de un bloque. Los de otro formato se tratan como si no hubiera ninguna.
pub fn unpack(b: &[u8], n: usize) -> Option<Vec<Option<Arc<[u8]>>>> {
    let (&tag, b) = b.split_first()?;
    if tag != TAG {
        return Some(vec![None; n]);
    }
    let mut r = R(b);
    let sizes = (0..n).map(|_| r.n().ok()).collect::<Option<Vec<_>>>()?;
    let mut rest = r.0;
    let mut out = Vec::with_capacity(n);
    for size in sizes {
        let (b, next) = rest.split_at_checked(size)?;
        out.push((size > 0).then(|| b.into()));
        rest = next;
    }
    rest.is_empty().then_some(out)
}

/// La misma miniatura en JPEG, para los equipos cuyo Windows no lee WebP.
pub fn to_jpeg(b: &[u8]) -> Option<Vec<u8>> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: libwebp lee solo `b` y devuelve nulo o `w`*`h`*3 bytes, que se copian antes de liberarlos.
    let rgb = unsafe {
        if webp::WebPGetInfo(b.as_ptr(), b.len(), &mut w, &mut h) == 0 || w.max(h) > 4096 {
            return None;
        }
        let p = webp::WebPDecodeRGB(b.as_ptr(), b.len(), &mut w, &mut h);
        if p.is_null() {
            return None;
        }
        let rgb = std::slice::from_raw_parts(p, w as usize * h as usize * 3).to_vec();
        webp::WebPFree(p.cast());
        rgb
    };
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
        .encode(&rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(out)
}

/// Pasa a JPEG todas las miniaturas, repartidas entre varios hilos.
pub fn all_to_jpeg(v: &mut [Option<Arc<[u8]>>], threads: usize) {
    let size = v.len().div_ceil(threads.max(1)).max(1);
    std::thread::scope(|s| {
        for part in v.chunks_mut(size) {
            s.spawn(|| part.iter_mut().for_each(|x| *x = x.as_deref().and_then(to_jpeg).map(Arc::from)));
        }
    });
}

pub fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            s.push(if i <= c.len() { A[(v >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un degradado de `w`x`h` con una esquina clara, como JPEG 4:2:0 de calidad alta.
    fn photo(w: usize, h: usize) -> Vec<u8> {
        let px = image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
            if (x as usize) < w / 4 && (y as usize) < h / 4 {
                image::Rgb([250, 240, 20])
            } else {
                image::Rgb([(x * 90 / w as u32) as u8, (y * 90 / h as u32) as u8, 60])
            }
        });
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95).encode_image(&px).unwrap();
        out
    }
    fn open(b: &[u8]) -> image::RgbImage {
        image::load_from_memory(&to_jpeg(b).unwrap()).unwrap().into_rgb8()
    }

    #[test]
    fn medidas_y_colores() {
        for (w, h) in [(4000, 2667), (2667, 4000), (700, 467), (333, 500), (40, 30), (9, 1200), (1, 1)] {
            let b = photo(w, h);
            for t in [from_bytes(&b, 480).unwrap(), decoded(&b, 480).unwrap()] {
                assert!(t.starts_with(b"RIFF") && &t[8..12] == b"WEBP");
                let im = open(&t);
                assert_eq!((im.width() as usize, im.height() as usize), fit(w, h, 480));
                if w.min(h) > 300 {
                    let full = image::load_from_memory(&b).unwrap().into_rgb8();
                    for (x, y) in [(0.1, 0.1), (0.6, 0.2), (0.9, 0.9)] {
                        let at = |im: &image::RgbImage| {
                            im.get_pixel((im.width() as f32 * x) as u32, (im.height() as f32 * y) as u32).0
                        };
                        let (a, b) = (at(&im), at(&full));
                        assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 9), "{w}x{h}: {a:?} {b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn se_guardan_giradas() {
        let b = photo(1200, 800);
        let mut j = jpeg::parse(&b).unwrap();
        let pl = planes(&mut j.frame, true);
        // Dónde queda la esquina clara en cada orientación: derecha, abajo.
        for (ori, right, down) in
            [(1, 0, 0), (2, 1, 0), (3, 1, 1), (4, 0, 1), (5, 0, 0), (6, 1, 0), (7, 1, 1), (8, 0, 1)]
        {
            let im = open(&from_planes(&b[..j.header_len], &pl, 1200, 800, ori, 480).unwrap());
            assert_eq!((im.width(), im.height()), if ori >= 5 { (320, 480) } else { (480, 320) });
            for (r, d) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = im.get_pixel(20 + r * (im.width() - 40), 20 + d * (im.height() - 40)).0;
                assert_eq!(p[0] > 180, (r, d) == (right, down), "orientación {ori}: {p:?}");
            }
        }
    }

    #[test]
    fn bloque_de_ida_y_vuelta() {
        let v = vec![Some(vec![1, 2, 3]), None, Some(vec![7; 300]), None];
        let b = pack(&v);
        let u: Vec<_> = unpack(&b, 4).unwrap().into_iter().map(|x| x.map(|x| x.to_vec())).collect();
        assert_eq!(u, v);
        assert!(unpack(&b[..b.len() - 1], 4).is_none() && unpack(&b, 3).is_none() && unpack(&[], 0).is_none());
        assert_eq!(unpack(&[192, 2, 0], 2).unwrap(), vec![None, None]);
    }

    #[test]
    fn base64_conocido() {
        for (a, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")] {
            assert_eq!(base64(a.as_bytes()), b);
        }
    }
}
