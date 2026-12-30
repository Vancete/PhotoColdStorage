//! Lectura de imágenes para mostrarlas: orientación EXIF, reducción y diferencia entre dos fotos.
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use std::io::Cursor;
use std::path::Path;

/// Límite de píxeles para no agotar la memoria con un fichero mal formado.
const MAX_PIXELS: u64 = 260_000_000;

fn decode(b: &[u8]) -> Option<RgbImage> {
    // Un decodificador puede fallar de forma inesperada con un fichero dañado.
    std::panic::catch_unwind(|| {
        let mut reader = ImageReader::new(Cursor::new(b)).with_guessed_format().ok()?;
        reader.no_limits();
        let mut d = reader.into_decoder().ok()?;
        let (w, h) = d.dimensions();
        if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS {
            return None;
        }
        let turn = d.orientation().ok()?;
        let mut im = DynamicImage::from_decoder(d).ok()?;
        im.apply_orientation(turn);
        Some(im.into_rgb8())
    })
    .ok()
    .flatten()
}
/// La foto completa, ya girada.
pub fn full(b: &[u8]) -> Option<RgbImage> {
    decode(b)
}
pub fn full_file(p: &Path) -> Option<RgbImage> {
    decode(&std::fs::read(p).ok()?)
}

/// Reduce hasta que cubra (`cover`) o quepa en `w`×`h`. Nunca amplía.
pub fn reduce(im: RgbImage, w: u32, h: u32, cover: bool) -> RgbImage {
    let (iw, ih) = im.dimensions();
    let (a, b) = (w as f64 / iw as f64, h as f64 / ih as f64);
    let k = if cover { a.max(b) } else { a.min(b) };
    if k >= 1.0 {
        return im;
    }
    let size = |n: u32, k: f64| ((n as f64 * k).round() as u32).max(1);
    // Primero un promedio rápido al doble y después el filtro bueno.
    let im = if k < 0.4 { image::imageops::thumbnail(&im, size(iw, 2.0 * k), size(ih, 2.0 * k)) } else { im };
    image::imageops::resize(&im, size(iw, k), size(ih, k), image::imageops::FilterType::CatmullRom)
}

/// Diferencia absoluta por ocho entre dos fotos del mismo tamaño.
pub struct Difference {
    pub image: RgbImage,
    samples: u64,
    sum: u64,
    squares: u64,
}
impl Difference {
    pub fn new(a: &RgbImage, b: &RgbImage) -> Option<Difference> {
        if a.dimensions() != b.dimensions() {
            return None;
        }
        let (mut sum, mut squares) = (0u64, 0u64);
        let mut out = Vec::with_capacity(a.as_raw().len());
        for (x, y) in a.as_raw().chunks(1 << 20).zip(b.as_raw().chunks(1 << 20)) {
            let (mut s, mut q) = (0u64, 0u64);
            for (x, y) in x.iter().zip(y) {
                let d = x.abs_diff(*y) as u32;
                s += d as u64;
                q += (d * d) as u64;
                out.push((d * 8).min(255) as u8);
            }
            sum += s;
            squares += q;
        }
        let samples = out.len() as u64;
        RgbImage::from_raw(a.width(), a.height(), out).map(|image| Difference { image, samples, sum, squares })
    }
    pub fn describe(&self) -> String {
        if self.squares == 0 {
            return crate::i18n::DIFF_NONE.into();
        }
        let mean = self.sum as f64 / self.samples as f64;
        let psnr = 10.0 * (255.0 * 255.0 * self.samples as f64 / self.squares as f64).log10();
        crate::i18n::DIFF_TEXT.f(&[&crate::format::number(mean, 2), &crate::format::number(psnr, 1)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reducir_y_restar() {
        let a = RgbImage::from_fn(900, 600, |x, y| image::Rgb([(x / 4) as u8, (y / 3) as u8, 90]));
        assert_eq!(reduce(a.clone(), 180, 100, true).dimensions(), (180, 120));
        assert_eq!(reduce(a.clone(), 180, 100, false).dimensions(), (150, 100));
        assert_eq!(reduce(a.clone(), 2000, 2000, false).dimensions(), (900, 600));
        let mut b = a.clone();
        b.get_pixel_mut(3, 4).0[2] = 80;
        let d = Difference::new(&a, &b).unwrap();
        assert_eq!((d.sum, d.squares, d.image.get_pixel(3, 4).0), (10, 100, [0, 0, 80]));
        assert!(Difference::new(&a, &reduce(b, 90, 60, true)).is_none());
        let _one = crate::test_lock();
        crate::i18n::set(crate::i18n::Lang::Es);
        assert_eq!(Difference::new(&a, &a).unwrap().describe(), "Los píxeles RGB son idénticos.");
        assert!(d.describe().ends_with("PSNR 90,2 dB"), "{}", d.describe());
    }

    #[test]
    fn un_fichero_danado_no_se_muestra() {
        assert!(full(b"\xff\xd8\xff\xe0basura").is_none() && full(b"").is_none());
    }
}
