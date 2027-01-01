//! Idiomas de la aplicación. El motor escribe sus mensajes en español y se traducen al salir.
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    De,
    Fr,
    It,
    Es,
}
pub const LANGS: [(Lang, &str, &str); 5] = [
    (Lang::En, "en", "English"),
    (Lang::De, "de", "Deutsch"),
    (Lang::Fr, "fr", "Français"),
    (Lang::It, "it", "Italiano"),
    (Lang::Es, "es", "Español"),
];
/// Posición del español en `LANGS` y en cada texto.
const SOURCE: usize = 4;
static CURRENT: AtomicUsize = AtomicUsize::new(SOURCE);

pub fn index() -> usize {
    CURRENT.load(Ordering::Relaxed) % LANGS.len()
}
pub fn lang() -> Lang {
    LANGS[index()].0
}
/// Código de dos letras del idioma en uso.
pub fn code() -> &'static str {
    LANGS[index()].1
}
pub fn set(lang: Lang) {
    CURRENT.store(LANGS.iter().position(|l| l.0 == lang).unwrap_or(0), Ordering::Relaxed);
}
/// Idioma de un código como `es`, `es-ES` o `fr_CA`.
pub fn parse(code: &str) -> Option<Lang> {
    let code = code.to_lowercase();
    LANGS.iter().find(|l| code.split(['-', '_', '.']).next() == Some(l.1)).map(|l| l.0)
}
/// El del sistema si está entre los disponibles, y si no, inglés.
pub fn system() -> Lang {
    sys_locale::get_locales().find_map(|l| parse(&l)).unwrap_or(Lang::En)
}
/// Coma o punto.
pub fn decimal(s: String) -> String {
    if lang() == Lang::En {
        s
    } else {
        s.replace('.', ",")
    }
}

/// Un tamaño escrito como lo hace el explorador de archivos del sistema, en el idioma en uso.
pub fn size(n: u64) -> String {
    size_in(n, cfg!(windows))
}
/// - Windows cuenta de 1024 en 1024 y corta en la tercera cifra, sin redondear: 1.055.746.396 son
///   0,98 GB. Es lo que hace `StrFormatByteSizeW`.
/// - El Finder cuenta de 1000 en 1000 y redondea: los KB, sin decimales; los MB, con uno, y a partir de
///   ahí con dos, sin ceros al final. Es lo que hace `NSByteCountFormatter`.
fn size_in(n: u64, windows: bool) -> String {
    let step = if windows { 1024 } else { 1000 };
    if n < step {
        let word = match lang() {
            Lang::Fr if n == 1 && !windows => "octet",
            Lang::Fr => "octets",
            Lang::De if windows => "Bytes",
            Lang::De => "Byte",
            Lang::It => "byte",
            _ if n == 1 && !windows => "byte",
            _ => "bytes",
        };
        return format!("{n}\u{a0}{word}");
    }
    let (mut unit, mut scale) = (0, step);
    while n / scale >= 1000 {
        (unit, scale) = (unit + 1, scale * step);
    }
    let decimals = match n / scale {
        _ if !windows => unit.min(2),
        0..=9 => 2,
        10..=99 => 1,
        _ => 0,
    };
    // Windows descarta lo que no llega a una unidad de las anteriores: 53,3002 MB los deja en 53,2.
    let (n, scale) = if windows { (n / (scale / step), step) } else { (n, scale) };
    // Con enteros: el corte y las mitades tienen que ser exactos.
    let (ten, scale) = (10u128.pow(decimals as u32), scale as u128);
    let (mut v, rest) = (n as u128 * ten / scale, n as u128 * ten % scale);
    if !windows && rest * 2 >= scale {
        v += 1;
    }
    let mut number = (v / ten).to_string();
    if decimals > 0 {
        number += &format!(".{:0decimals$}", v % ten);
        if !windows {
            number = number.trim_end_matches('0').trim_end_matches('.').to_owned();
        }
    }
    let letter = if lang() == Lang::Fr { 'o' } else { 'B' };
    format!("{}\u{a0}{}{letter}", decimal(number), ["K", "M", "G", "T", "P", "E"][unit])
}

/// Un texto en los cinco idiomas, en el orden de `LANGS`. `{0}`, `{1}`… son valores.
#[derive(Clone, Copy)]
pub struct Text(pub [&'static str; 5]);
impl Text {
    pub fn s(&self) -> &'static str {
        self.0[index()]
    }
    pub fn f(&self, values: &[&str]) -> String {
        fill(self.s(), values)
    }
}
impl From<Text> for String {
    fn from(t: Text) -> String {
        t.s().to_owned()
    }
}

pub fn fill(s: &str, values: &[&str]) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        let digit = rest.as_bytes().get(i + 1).map_or(usize::MAX, |c| (*c as usize).wrapping_sub(48));
        match values.get(digit) {
            Some(v) if rest.as_bytes().get(i + 2) == Some(&b'}') => {
                out += v;
                rest = &rest[i + 3..];
            }
            _ => {
                out.push('{');
                rest = &rest[i + 1..];
            }
        }
    }
    out + rest
}

/// Pasa un mensaje del motor al idioma en uso. Los nombres de fichero y lo que diga el sistema
/// operativo se quedan como están.
pub fn translate(s: &str) -> String {
    to(index(), s)
}
fn to(lang: usize, s: &str) -> String {
    if lang == SOURCE || s.is_empty() {
        return s.to_owned();
    }
    for m in crate::messages::MESSAGES {
        if let Some(found) = find(m[SOURCE], s) {
            let found: Vec<String> = found.into_iter().map(|v| to(lang, v)).collect();
            return fill(m[lang], &found.iter().map(String::as_str).collect::<Vec<_>>());
        }
    }
    match s.split_once(" · ") {
        Some((a, b)) => format!("{} · {}", to(lang, a), to(lang, b)),
        None => s.to_owned(),
    }
}
/// Valores de `s` en los huecos `{0}`, `{1}`… de `pattern`, si coincide todo lo demás.
/// Los huecos `{#0}` solo admiten números.
fn find<'a>(pattern: &str, s: &'a str) -> Option<Vec<&'a str>> {
    let Some(at) = pattern.find('{') else { return (pattern == s).then(Vec::new) };
    let (mut rest, mut left, mut out) = (s.strip_prefix(&pattern[..at])?, &pattern[at..], vec![]);
    while !left.is_empty() {
        let end = left.find('}')?;
        let number = left.as_bytes()[1] == b'#';
        left = &left[end + 1..];
        let literal = &left[..left.find('{').unwrap_or(left.len())];
        let n = if literal.is_empty() {
            rest.len()
        } else if literal.len() == left.len() {
            rest.strip_suffix(literal)?.len()
        } else {
            rest.find(literal)?
        };
        let value = &rest[..n];
        if value.is_empty() || number && !value.bytes().all(|b| b.is_ascii_digit() || b"., ".contains(&b)) {
            return None;
        }
        out.push(value);
        rest = &rest[n + literal.len()..];
        left = &left[literal.len()..];
    }
    rest.is_empty().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::MESSAGES;

    #[test]
    fn mensajes_con_ficheros_y_numeros() {
        assert_eq!(to(0, "Ruta no segura · a/../b"), "Unsafe path · a/../b");
        assert_eq!(to(0, "C:\\Fotos\\a · b.pcs ya existe"), "C:\\Fotos\\a · b.pcs already exists");
        assert_eq!(
            to(0, "3 errores. fotos/a.jpg · Bloque dañado en el byte 88"),
            "3 errors. fotos/a.jpg · Damaged block at byte 88"
        );
        assert_eq!(to(2, "foto.jpg · Acceso denegado (os error 5)"), "foto.jpg · Acceso denegado (os error 5)");
        assert_eq!(to(4, "Ruta no segura · x"), "Ruta no segura · x");
        assert_eq!(find("{#0} archivos", "dos archivos"), None);
    }
    /// Los errores escritos en el código, con los valores cambiados por huecos.
    fn literals(source: &str) -> Vec<String> {
        let source = source.split("#[cfg(test)]").next().unwrap();
        let mut out = vec![];
        let starts = [
            "Err(\"",
            "Err(format!(\"",
            "ok_or(\"",
            "map_err(|_| \"",
            "ok_or_else(|| format!(\"",
            "map_err(|e| format!(\"",
            "say(\"",
            "say(&format!(\"",
            "Some(\"",
        ];
        let flat = source.split_whitespace().collect::<Vec<_>>().join(" ").replace("( ", "(");
        for start in starts {
            for (i, _) in flat.match_indices(start) {
                let body = &flat[i + start.len()..];
                out.push(body[..body.find('"').unwrap()].to_owned());
            }
        }
        out
    }
    #[test]
    fn todos_los_errores_tienen_traduccion() {
        let sources = [
            include_str!("archive.rs"),
            include_str!("archive/audit.rs"),
            include_str!("archive/batches.rs"),
            include_str!("archive/container.rs"),
            include_str!("archive/pack.rs"),
            include_str!("archive/paths.rs"),
            include_str!("archive/protected.rs"),
            include_str!("archive/restore.rs"),
            include_str!("fallback.rs"),
            include_str!("cli.rs"),
        ];
        let mut missing = vec![];
        let mut n = 0;
        for l in sources.iter().flat_map(|s| literals(s)) {
            // Se escribe un valor en cada hueco, como al formatear.
            let (mut s, mut rest) = (String::new(), l.as_str());
            while let Some(i) = rest.find('{') {
                s += &rest[..i];
                s.push('7');
                rest = rest[i..].split_once('}').unwrap().1;
            }
            s += rest;
            let words = s.split(" · ").filter(|p| p.chars().any(char::is_alphabetic)).count();
            if words == 0 || s.contains("X-E5") {
                continue;
            }
            n += 1;
            let out = to(0, &s);
            let same = s
                .split(" · ")
                .any(|p| p.len() > 3 && !p.contains("(byte 7)") && p.contains(char::is_alphabetic) && out.contains(p));
            if same && !missing.contains(&l) {
                missing.push(l);
            }
        }
        assert!(n > 90, "{n}");
        assert!(missing.is_empty(), "sin traducir: {missing:#?}");
    }
    #[test]
    fn tamanos() {
        let show = |n| [true, false].map(|windows| size_in(n, windows).replace('\u{a0}', " "));
        assert_eq!(show(0), ["0 bytes", "0 bytes"]);
        assert_eq!(show(1), ["1 bytes", "1 byte"]);
        assert_eq!(show(1010), ["1010 bytes", "1 KB"]);
        assert_eq!(show(532_100), ["519 KB", "532 KB"]);
        assert_eq!(show(1_250_000), ["1,19 MB", "1,3 MB"]);
        assert_eq!(show(11_990_000), ["11,4 MB", "12 MB"]);
        assert_eq!(show(55_889_317), ["53,2 MB", "55,9 MB"]);
        assert_eq!(show(934_101_405), ["890 MB", "934,1 MB"]);
        assert_eq!(show(1_055_746_396), ["0,98 GB", "1,06 GB"]);
        assert_eq!(show(1_005_000_000), ["958 MB", "1,01 GB"]);
        assert_eq!(show(2_259_036_693), ["2,10 GB", "2,26 GB"]);
        assert_eq!(show(u64::MAX), ["15,9 EB", "18,45 EB"]);
    }
    #[test]
    fn mismos_huecos_en_cada_idioma() {
        for m in MESSAGES {
            let holes = m[SOURCE].matches('{').count();
            for s in m {
                assert!(
                    !s.is_empty()
                        && (0..holes).all(|i| s.contains(&format!("{{{i}}}")) || s.contains(&format!("{{#{i}}}"))),
                    "{s}"
                );
            }
        }
    }
}
