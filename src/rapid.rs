//! Una foto de Rápida: cabecera, imágenes incrustadas y coeficientes con la red de `light`. No
//! depende de ninguna otra foto del archivo.
use crate::archive::{self, Res};
use crate::light::{self, Light};
use crate::requant::{tables, Tables};
use crate::{fallback, jpeg, mini};
use lepton_jpeg::SingleThreadPool;
use std::io::Cursor;

const HEAD: usize = 8 << 20;
/// Bloques de todos los planos, unos 330 MB de coeficientes.
const BLOCKS: usize = 2_600_000;

fn put(out: &mut Vec<u8>, n: usize) {
    out.extend((n as u32).to_le_bytes());
}
fn get(input: &mut &[u8]) -> Option<usize> {
    let (n, rest) = input.split_first_chunk::<4>()?;
    *input = rest;
    Some(u32::from_le_bytes(*n) as usize)
}
fn take<'a>(input: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (a, rest) = input.split_at_checked(n)?;
    *input = rest;
    Some(a)
}

/// Miniatura JPEG dentro de la cabecera o la cola: posición, tamaño y datos comprimidos.
struct Inner {
    at: usize,
    size: usize,
    data: Vec<u8>,
}

/// Imágenes JPEG incrustadas que ocupan menos por separado.
fn inner(head: &[u8]) -> Vec<Inner> {
    let mut list = vec![];
    let mut i = 2;
    while i + 1024 < head.len() && list.len() < 8 {
        if head[i..i + 3] == [255, 216, 255] {
            if let Some(end) = jpeg::parse(&head[i..]).map(|j| i + j.scan_end) {
                let end = if head[end..].starts_with(&[255, 217]) { end + 2 } else { end };
                let image = &head[i..end];
                let packed = std::panic::catch_unwind(|| {
                    lepton_jpeg::encode_lepton_verify(image, &fallback::features(), &SingleThreadPool {})
                });
                if let Ok(Ok((data, _))) = packed {
                    if data.len() + 64 < image.len() {
                        list.push(Inner { at: i, size: image.len(), data });
                    }
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }
    list
}

/// Las tablas dicen si la foto es una copia recodificada o un original con mucho más detalle.
fn net_of(f: &jpeg::Frame) -> u8 {
    let fine = f.comps.iter().all(|c| f.qt[c.tq].iter().all(|&x| x <= 5));
    if fine && tables(f) == Tables::Other {
        2
    } else {
        1
    }
}

/// Datos y miniatura de galería. `None` si la foto no es de las que admite la red.
pub fn compress(data: &[u8], px: usize) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    {
        let (f, _) = jpeg::parse_header(data)?;
        if !light::suits(&f) || f.comps.iter().map(|c| c.bw * c.bh).sum::<usize>() > BLOCKS {
            return None;
        }
    }
    let mut j = jpeg::parse(data)?;
    // La recomposición Huffman debe coincidir con la entrada antes de comprimir.
    if jpeg::write_scan(&j.frame, j.pad)? != data[j.header_len..j.scan_end] {
        return None;
    }
    let mut head = data[..j.header_len].to_vec();
    head.extend_from_slice(&data[j.scan_end..]);
    if head.len() > HEAD {
        return None;
    }
    let mut out = Vec::with_capacity(data.len());
    let net = net_of(&j.frame);
    out.extend([net, j.pad]);
    put(&mut out, j.header_len);
    let images = inner(&head);
    out.push(images.len() as u8);
    let mut rest = vec![];
    let mut from = 0;
    for m in &images {
        rest.extend_from_slice(&head[from..m.at]);
        from = m.at + m.size;
        for n in [m.at, m.size, m.data.len()] {
            put(&mut out, n);
        }
    }
    rest.extend_from_slice(&head[from..]);
    let rest = zstd::bulk::compress(&rest, 12).ok()?;
    put(&mut out, rest.len());
    out.extend(rest);
    images.iter().for_each(|m| out.extend(&m.data));
    light::encode(light::isa(), Light::included(net)?, &mut j.frame, &mut out)?;
    let preview = (px != 0).then(|| {
        let pl = archive::planes(&mut j.frame, true);
        mini::from_planes(&head, &pl, j.frame.width, j.frame.height, mini::orientation(&head), px)
            .or_else(|| mini::from_bytes(data, px))
    });
    Some((out, preview.flatten()))
}

/// Recompone el JPEG con hasta `threads` hilos.
pub fn decompress(bytes: &[u8], threads: usize) -> Res<Vec<u8>> {
    if bytes.first().is_some_and(|&n| Light::included(n).is_none()) {
        return Err("El archivo requiere un modelo que no incluye esta versión de Photo Cold Storage".into());
    }
    decode(bytes, threads).ok_or("JPEG de Photo Cold Storage dañado".into())
}

fn decode(bytes: &[u8], threads: usize) -> Option<Vec<u8>> {
    let ([net, pad], mut input) = bytes.split_first_chunk::<2>()?;
    let split = get(&mut input)?;
    let count = take(&mut input, 1)?[0];
    let images = (0..count.min(9)).map(|_| Some([get(&mut input)?, get(&mut input)?, get(&mut input)?]));
    let images: Vec<_> = images.collect::<Option<_>>()?;
    let n = get(&mut input)?;
    let mut rest = &fallback::unzip(take(&mut input, n)?, HEAD).ok()?[..];
    let mut head = vec![];
    for [at, size, n] in images {
        head.extend(take(&mut rest, at.checked_sub(head.len())?)?);
        let mut image = vec![];
        let data = Cursor::new(take(&mut input, n)?);
        if size > HEAD || head.len() + size > HEAD {
            return None;
        }
        lepton_jpeg::decode_lepton(&mut { data }, &mut image, &fallback::features(), &SingleThreadPool {}).ok()?;
        if image.len() != size {
            return None;
        }
        head.extend(image);
    }
    head.extend(rest);
    let (mut f, n) = jpeg::parse_header(&head)?;
    if split != n || *pad > 1 || f.comps.iter().map(|c| c.bw * c.bh).sum::<usize>() > BLOCKS {
        return None;
    }
    light::decode(light::isa(), Light::included(*net)?, &mut f, input, threads)?;
    let scan = jpeg::write_scan(&f, *pad)?;
    let mut out = Vec::with_capacity(head.len() + scan.len());
    out.extend_from_slice(&head[..n]);
    out.extend(scan);
    out.extend_from_slice(&head[n..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(w: u32, h: u32, quality: u8, seed: u32) -> Vec<u8> {
        let mut s = seed;
        let im = image::RgbImage::from_fn(w, h, |a, b| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let y = 40 + (((a + b) / 8) % 130) as u8 + (s >> 27) as u8;
            image::Rgb([y, y + 23, y - 14])
        });
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&im).unwrap();
        out
    }

    /// Un JPEG con otro en la cabecera, otro detrás y bytes sueltos.
    fn nested() -> (Vec<u8>, usize) {
        let (big, small) = (jpeg(700, 540, 96, 1), jpeg(320, 240, 85, 2));
        let mut b = big[..2].to_vec();
        b.extend([255, 225]);
        b.extend((small.len() as u16 + 9).to_be_bytes());
        b.extend(b"Exif\0\0\xff");
        b.extend(&small);
        b.extend(&big[2..]);
        b.extend(b"entre medias \xff\xd8\xff y nada");
        b.extend(jpeg(400, 300, 90, 3));
        b.extend([0; 300]);
        (b, small.len())
    }

    #[test]
    fn inner_images_travel_apart() {
        let (b, small) = nested();
        assert!(small < 60_000);
        let (packed, thumb) = compress(&b, 100).unwrap();
        assert_eq!(packed[6], 2);
        assert!(packed.len() < b.len() * 9 / 10 && thumb.is_some());
        for threads in [1, 4] {
            assert!(decompress(&packed, threads).unwrap() == b);
        }
        // Sin imágenes incrustadas ni galería.
        let plain = jpeg(700, 540, 96, 1);
        let (packed, thumb) = compress(&plain, 0).unwrap();
        assert!(packed[6] == 0 && thumb.is_none() && decompress(&packed, 2).unwrap() == plain);
    }

    #[test]
    fn damage_never_goes_unnoticed_as_a_crash() {
        let (b, _) = nested();
        let packed = compress(&b, 0).unwrap().0;
        for i in 0..200 {
            let mut bad = packed.clone();
            let at = if i < 60 { i } else { i * 7919 % bad.len() };
            bad[at] = bad[at].wrapping_add(1 + i as u8);
            assert!(decompress(&bad, 1).map_or(true, |d| d != b || at < 60));
        }
        for n in [0, 1, 6, 20, packed.len() / 2, packed.len() - 1] {
            assert!(decompress(&packed[..n], 1).is_err());
        }
        assert!(decompress(&[200, 0, 1], 1).unwrap_err().contains("no incluye esta versión"));
    }

    #[test]
    fn unsupported_photos_are_left_to_other_methods() {
        let gray = image::GrayImage::from_fn(300, 200, |a, b| image::Luma([(a ^ b) as u8]));
        let mut out = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&gray).unwrap();
        assert!(compress(&out, 0).is_none());
        assert!(compress(b"no es una foto", 0).is_none());
        let b = jpeg(300, 200, 90, 4);
        assert!(compress(&b[..b.len() / 2], 0).is_none());
    }
}
