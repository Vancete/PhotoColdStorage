//! Lo que interesa ver de los datos EXIF de una foto. Lector minimo y tolerante: lo que no entiende, no lo da.

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Exif {
    pub camera: Option<String>,
    pub lens: Option<String>,
    /// Fecha EXIF con separadores ISO.
    pub date: Option<String>,
    /// "1/250 s · f/2,8 · ISO 400 · 35 mm"
    pub shot: Option<String>,
    pub width: usize,
    pub height: usize,
}

struct Tiff<'a> {
    b: &'a [u8],
    be: bool,
}

impl Tiff<'_> {
    fn n(&self, at: usize, len: usize) -> Option<usize> {
        let s = self.b.get(at..at.checked_add(len)?)?;
        Some(s.iter().enumerate().fold(0, |a, (k, &v)| a | (v as usize) << (8 * if self.be { len - 1 - k } else { k })))
    }
    /// Posicion y longitud en bytes del valor de una etiqueta.
    fn find(&self, ifd: usize, tag: usize) -> Option<(usize, usize, usize)> {
        let e = (0..self.n(ifd, 2)?).map(|k| ifd + 2 + 12 * k).find(|&e| self.n(e, 2) == Some(tag))?;
        let (kind, count) = (self.n(e + 2, 2)?, self.n(e + 4, 4)?);
        let len = count.checked_mul(*[0, 1, 1, 2, 4, 8, 1, 1, 2, 4, 8].get(kind)?)?;
        Some((if len <= 4 { e + 8 } else { self.n(e + 8, 4)? }, len, kind))
    }
    fn text(&self, ifd: usize, tag: usize) -> Option<String> {
        let (at, len, _) = self.find(ifd, tag)?;
        let s = self.b.get(at..at.checked_add(len.min(256))?)?;
        let s = String::from_utf8_lossy(s.split(|&c| c == 0).next()?).trim().to_owned();
        (!s.is_empty()).then_some(s)
    }
    fn int(&self, ifd: usize, tag: usize) -> Option<usize> {
        let (at, _, kind) = self.find(ifd, tag)?;
        self.n(at, if kind == 3 { 2 } else { 4 })
    }
    fn ratio(&self, ifd: usize, tag: usize) -> Option<(usize, usize)> {
        let (at, len, _) = self.find(ifd, tag)?;
        let r = (self.n(at, 4)?, self.n(at + 4, 4)?);
        (len >= 8 && r.0 > 0 && r.1 > 0).then_some(r)
    }
}

/// Lee la cabecera de un JPEG (todo lo que va antes de los datos de imagen).
pub fn read(head: &[u8]) -> Exif {
    let mut x = Exif::default();
    if let Some((f, _)) = crate::jpeg::parse_header(head) {
        (x.width, x.height) = (f.width, f.height);
    }
    if x.width == 0 && head.starts_with(&[255, 216]) {
        let mut i = 2usize;
        while i + 9 < head.len() && head[i] == 255 {
            let tag = head[i + 1];
            if tag == 255 {
                i += 1;
                continue;
            }
            if matches!(tag, 0xc0..=0xc3) {
                x.width = u16::from_be_bytes([head[i + 7], head[i + 8]]) as usize;
                x.height = u16::from_be_bytes([head[i + 5], head[i + 6]]) as usize;
                break;
            }
            if tag == 0xda {
                break;
            }
            i += 2 + u16::from_be_bytes([head[i + 2], head[i + 3]]) as usize;
        }
    }
    let _ = fill(head, &mut x);
    x
}

fn fill(head: &[u8], x: &mut Exif) -> Option<()> {
    let i = head.get(..head.len().min(1 << 16))?.windows(6).position(|w| w == b"Exif\0\0")? + 6;
    let b = &head[i..];
    let t = Tiff { b, be: b.get(..2)? == b"MM" };
    let root = t.n(4, 4)?;
    let (make, model) = (t.text(root, 0x10f), t.text(root, 0x110));
    x.camera = match (make, model) {
        // muchas marcas repiten su nombre en el modelo
        (Some(a), Some(m)) if !m.to_lowercase().starts_with(&a.to_lowercase()) => Some(format!("{a} {m}")),
        (a, m) => m.or(a),
    };
    let e = t.int(root, 0x8769)?;
    x.lens = t.text(e, 0xa434);
    x.date = t.text(e, 0x9003).map(|d| d.replacen(':', "-", 2));
    let dec =
        |v: f64| if (v - v.round()).abs() < 0.05 { format!("{v:.0}") } else { format!("{v:.1}").replace('.', ",") };
    let parts = [
        t.ratio(e, 0x829a).map(|(a, b)| {
            let v = a as f64 / b as f64;
            if v < 0.35 {
                format!("1/{:.0} s", 1.0 / v)
            } else {
                format!("{} s", dec(v))
            }
        }),
        t.ratio(e, 0x829d).map(|(a, b)| format!("f/{}", dec(a as f64 / b as f64))),
        t.int(e, 0x8827).map(|v| format!("ISO {v}")),
        t.ratio(e, 0x920a).map(|(a, b)| format!("{} mm", dec(a as f64 / b as f64))),
    ];
    let s = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    x.shot = (!s.is_empty()).then_some(s);
    Some(())
}
