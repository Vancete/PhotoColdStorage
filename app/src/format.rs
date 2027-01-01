//! Números, tamaños, fechas y tiempos con la escritura de cada idioma.
use crate::i18n::{lang, Lang, Noun, TODAY};
pub use astra::lang::size as bytes;
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use std::time::Duration;

/// Separador de miles y de decimales.
fn marks() -> (char, char) {
    match lang() {
        Lang::En => (',', '.'),
        Lang::Fr => ('\u{a0}', ','),
        _ => ('.', ','),
    }
}
pub fn number(v: f64, decimals: usize) -> String {
    let (thousands, point) = marks();
    let s = format!("{:.*}", decimals, v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let mut out = String::new();
    if v < 0.0 && s.bytes().any(|c| (b'1'..=b'9').contains(&c)) {
        out.push('-');
    }
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            out.push(thousands);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(point);
        out += frac;
    }
    out
}
pub fn int(n: u64) -> String {
    number(n as f64, 0)
}
pub fn count(n: u64, noun: Noun) -> String {
    let single = if lang() == Lang::Fr { n < 2 } else { n == 1 };
    if single { noun.0 } else { noun.1 }.f(&[&int(n)])
}
/// Porcentaje de una fracción.
pub fn percent(v: f64, decimals: usize) -> String {
    let gap = if matches!(lang(), Lang::En | Lang::It) { "" } else { "\u{a0}" };
    format!("{}{gap}%", number(v * 100.0, decimals))
}
pub fn ratio(a: u64, b: u64) -> String {
    if b == 0 {
        "—".into()
    } else {
        percent(a as f64 / b as f64, 1)
    }
}
pub fn clock(t: Duration) -> String {
    let s = t.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
pub fn elapsed(t: Duration) -> String {
    match t.as_secs_f64() {
        s if s < 0.001 => "< 1 ms".into(),
        s if s < 1.0 => format!("{} ms", (s * 1000.0).floor() as u32),
        s if s < 60.0 => format!("{} s", number(s, 1)),
        _ => clock(t),
    }
}

const MONTHS: [[&str; 12]; 5] = [
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
    ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
    ["gen", "feb", "mar", "apr", "mag", "giu", "lug", "ago", "set", "ott", "nov", "dic"],
    ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic"],
];
fn month(m: u32) -> &'static str {
    MONTHS[crate::i18n::index()][(m as usize + 11) % 12]
}
fn day(d: &DateTime<Local>) -> String {
    let (y, m, n) = (d.year(), d.month(), d.day());
    match lang() {
        Lang::En => format!("{n} {} {y}", month(m)),
        Lang::De => format!("{n:02}.{m:02}.{y}"),
        _ => format!("{n:02}/{m:02}/{y}"),
    }
}
/// Fecha y hora locales de un instante en nanosegundos desde 1970.
pub fn date_time(ns: i64) -> String {
    let d = Local.timestamp_nanos(ns);
    format!("{} {}:{:02}", day(&d), d.hour(), d.minute())
}
/// Fecha de un archivo reciente, en segundos desde 1970.
pub fn seen(seconds: i64) -> String {
    let Some(d) = Local.timestamp_opt(seconds, 0).single() else { return String::new() };
    if d.date_naive() == Local::now().date_naive() {
        TODAY.f(&[&format!("{:02}:{:02}", d.hour(), d.minute())])
    } else {
        let gap = if lang() == Lang::De { "." } else { "" };
        format!("{:02}{gap} {} {}", d.day(), month(d.month()), d.year())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set, FILES, LANGS};

    #[test]
    fn numeros_por_idioma() {
        let _one = crate::test_lock();
        let show = |v, d| {
            LANGS.map(|l| {
                set(l.0);
                number(v, d)
            })
        };
        assert_eq!(
            show(1234567.891, 2),
            ["1,234,567.89", "1.234.567,89", "1\u{a0}234\u{a0}567,89", "1.234.567,89", "1.234.567,89"]
        );
        assert_eq!(show(-0.04, 1)[0], "0.0");
        set(Lang::Es);
        assert_eq!(ratio(251, 1000), "25,1\u{a0}%");
        assert_eq!(count(1, FILES), "1 archivo");
        assert_eq!(count(20_000, FILES), "20.000 archivos");
        set(Lang::Fr);
        assert_eq!(count(0, FILES), "0 fichier");
        assert_eq!(bytes(12), "12\u{a0}octets");
        assert_eq!(bytes(2_259_036_693), if cfg!(windows) { "2,10\u{a0}Go" } else { "2,26\u{a0}Go" });
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
        set(Lang::En);
        assert_eq!(elapsed(Duration::from_millis(12_340)), "12.3 s");
    }

    /// Tamaños en los límites de cada unidad y otros repartidos por todas.
    fn sizes() -> Vec<u64> {
        let mut v = vec![0, 1, 74_002, 913_385_480, 934_101_405, 1_055_746_396, 2_259_036_693, 3_124_336_870];
        for unit in (0..5).flat_map(|i| [1000u64.pow(i), 1024u64.pow(i)]) {
            for n in [1, 2, 10, 100, 999, 1000, 1023] {
                v.extend([unit * n, unit * n + unit / 200, (unit * n).saturating_sub(1)]);
            }
        }
        // Justo a la mitad entre dos valores.
        v.extend([1_500, 2_500, 74_500, 1_250_000, 1_350_000, 12_050_000, 1_015_000_000, 2_125_000_000]);
        v.extend((0..4000u64).map(|i| i.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (14 + i % 50)));
        v
    }

    #[test]
    #[cfg(windows)]
    fn tamanos_como_el_explorador() {
        let _one = crate::test_lock();
        set(Lang::En);
        for n in sizes() {
            let mut b = [0u16; 64];
            unsafe { windows::Win32::UI::Shell::StrFormatByteSizeW(n as i64, &mut b) };
            let shell = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap()]);
            // Según el sistema, con coma.
            assert_eq!(bytes(n).replace('\u{a0}', " "), shell.replace(',', "."), "{n}");
        }
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn tamanos_como_el_finder() {
        let _one = crate::test_lock();
        set(Lang::En);
        // Sin el cero, que se escribe con letra, ni los que al redondear cambian de unidad.
        let mut v = sizes();
        v.retain(|n| *n > 0 && !bytes(*n).starts_with("1000"));
        let script = format!(
            "{v:?}.map(n => ObjC.unwrap($.NSByteCountFormatter.stringFromByteCountCountStyle(n, 0))).join('\\n')"
        );
        let out = std::process::Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).output().unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        assert_eq!(out.lines().count(), v.len());
        let plain = |s: &str| s.replace(',', ".").split_whitespace().collect::<String>();
        let all = v.iter().zip(out.lines()).map(|(n, finder)| (n, plain(&bytes(*n)), plain(finder)));
        let wrong: Vec<_> = all.filter(|(_, ours, finder)| ours != finder).collect();
        assert!(wrong.is_empty(), "{} de {}: {:?}", wrong.len(), v.len(), &wrong[..wrong.len().min(60)]);
    }
}
