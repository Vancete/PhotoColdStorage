//! Los mismos bytes en cualquier procesador: un archivo creado en Windows se tiene que poder
//! abrir en un Mac, y al revés. Las huellas se calcularon en Windows x64 con AVX-512.
use crate::archive::{Model, BUILTIN, TUNE};
use crate::coef::{Fingerprint, Link, Plane};
use crate::job::Pulse;
use crate::simd::{detect, Isa};
use crate::stream::{Sink, Source, Stream};
use crate::{ac, bytes, coef, direct, fast, pcm, rapid, requant};
use std::sync::atomic::AtomicUsize;

fn mark(b: &[u8]) -> String {
    blake3::hash(b).to_hex()[..16].into()
}
fn rnd(s: &mut u32) -> u32 {
    *s = s.wrapping_mul(1664525).wrapping_add(1013904223);
    *s >> 9
}
/// Enseña todas las diferencias de una vez.
fn check(all: &[(String, String)], known: &[(&str, &str)]) {
    let list = |v: Vec<(&str, &str)>| v.iter().map(|(a, b)| format!("(\"{a}\", \"{b}\"),\n")).collect::<String>();
    let found = list(all.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect());
    assert!(found == list(known.to_vec()), "Han cambiado los bytes. Ahora:\n{found}");
}

#[test]
fn networks() {
    let mut all = vec![];
    for (name, packed) in BUILTIN {
        let model = Model::load_for_archive(packed).unwrap();
        let photo = direct::tests::photo(4, if name.contains('5') { 5. } else { 1. });
        let code = |isa: Isa, data: Option<&[u8]>| -> (Vec<u8>, Vec<Plane>) {
            let mut planes: Vec<Plane> = photo.iter().map(|p| crate::bench::crop(p, 0, p.bh)).collect();
            let stats: Vec<_> = planes.iter().map(coef::stats).collect();
            let mut sink = Sink::smaller_than(&model.nets, usize::MAX / 4);
            let mut source = Source::new(&model.nets, data.unwrap_or(&[]));
            for (c, stat) in stats.iter().enumerate() {
                let (before, rest) = planes.split_at_mut(c);
                let prev: Vec<&Plane> = before.iter().collect();
                let fp = Fingerprint::new(rest[0].bw * rest[0].bh, model.nets.prints(c));
                let link = Link { fp: &fp, prev: None, me: &AtomicUsize::new(0), pulse: Pulse::NONE };
                if data.is_some() {
                    rest[0].c.fill(0);
                    assert!(source.plane(isa, &model.nets, c, stat, &mut rest[0], &prev, &link, &TUNE));
                } else {
                    assert!(sink.plane(isa, &model.nets, c, stat, &mut rest[0], &prev, &link, &TUNE));
                }
            }
            (sink.finish(), planes)
        };
        let data = code(detect(), None).0;
        let back = code(detect(), Some(&data)).1;
        assert!(back.iter().zip(&photo).all(|(a, b)| a.c == b.c), "{name}");
        all.push((name.to_string(), mark(&data)));
    }
    check(
        &all,
        &[
            ("xtrans422", "2314cfc3244a8eee"),
            ("generico", "b94e95ec0491700c"),
            ("astra", "253629de29cbcd21"),
            ("astra95", "d2623156bfbbde4e"),
            ("medium", "68af12eec76e44b4"),
            ("fine", "f803422e18332208"),
            ("fine95", "3f6d09b3ed36ad65"),
            ("dense", "90a007500063f8c4"),
            ("dense95", "23f0ba610086c49d"),
            ("swift", "6d50f795357a19c6"),
            ("swift95", "08fc682d68b87459"),
            ("swift5", "033b391c7d7d8fe1"),
            ("deep", "c991be6bce0d2da3"),
            ("deep5", "8f5a81a52136466e"),
        ],
    );
}

#[test]
fn everything_else() {
    let mut s = 11;
    let mut all: Vec<(String, String)> = vec![];
    let mut add = |name: &str, b: &[u8]| all.push((name.into(), mark(b)));
    for (name, q) in [("jpeg", 97), ("jpeg 100", 100)] {
        let im = image::RgbImage::from_fn(1200, 900, |a, b| {
            let y = 40 + (((a + b) / 8) % 130) as u8 + (rnd(&mut s) >> 18) as u8;
            image::Rgb([y, y + 23, y - 14])
        });
        let mut jpeg = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, q).encode_image(&im).unwrap();
        add(name, &jpeg);
        let packed = fast::compress(&jpeg, 0).unwrap().0;
        assert!(fast::decompress(&packed).unwrap() == jpeg);
        add(&format!("{name}, rápida"), &packed);
        add(&format!("{name}, recodificado"), &requant::convert(&jpeg).unwrap_or_default());
        // El 97 usa la red de las copias y el 100, la de los originales finos.
        let packed = rapid::compress(&jpeg, 0).unwrap().0;
        assert!(rapid::decompress(&packed, 3).unwrap() == jpeg);
        add(&format!("{name}, red ligera"), &packed);
        add(&format!("{name}, recodificado para Rápida"), &requant::convert_thrifty(&jpeg).unwrap_or_default());
    }
    // Zonas lisas con poco grano, donde las copias de Rápida limitan qué valores bajan y suben otros.
    let mut t = 5;
    let im = image::RgbImage::from_fn(640, 480, |a, b| {
        let y = 90 + ((a + b) / 40) as u8 + (rnd(&mut t) >> 21) as u8 + (rnd(&mut t) >> 21) as u8 * (a / 320) as u8;
        image::Rgb([y, y + 9, y - 6])
    });
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100).encode_image(&im).unwrap();
    add("grano, recodificado para Rápida", &requant::convert_thrifty(&jpeg).unwrap());
    let mut text = b"una y otra vez ".repeat(900);
    text.extend((0..20_000).map(|i| (rnd(&mut s) as u8 & 15) * (i as u8 & 3)));
    let packed = bytes::compress(&text);
    assert!(bytes::decompress(&packed).unwrap() == text);
    add("bytes", &packed);
    let (mut a, mut b) = (0i32, 40_000i32);
    let sound: Vec<[i32; 2]> = (0..30_000)
        .map(|_| {
            // Un oscilador entero con algo de ruido.
            a += b >> 5;
            b -= a >> 5;
            [a * 9 + (rnd(&mut s) & 63) as i32, b * 7 - (rnd(&mut s) & 127) as i32]
        })
        .collect();
    let mut coder = ac::Encoder::new();
    pcm::run(&mut coder, &mut sound.clone());
    let packed = coder.finish();
    let mut back = vec![[0; 2]; sound.len()];
    pcm::run(&mut ac::Decoder::new(&packed), &mut back);
    assert!(back == sound);
    add("sonido", &packed);
    let photo = direct::tests::photo(9, 2.);
    let small: Vec<_> = [(32, 24), (48, 16)].iter().map(|_| direct::tests::photo(5, 3.)).collect();
    let bits: Vec<u8> = coef::predict_thumbs(detect(), &photo, 208, 88, &small, &[(32, 24), (48, 16)])
        .iter()
        .flatten()
        .flatten()
        .flat_map(|v| v.to_bits().to_le_bytes())
        .collect();
    add("miniaturas", &bits);
    check(
        &all,
        &[
            ("jpeg", "2d6ae1655793793d"),
            ("jpeg, rápida", "769a59a51152e6e8"),
            ("jpeg, recodificado", "3f7316af0bdbcbf0"),
            ("jpeg, red ligera", "c1d8bef024643864"),
            ("jpeg, recodificado para Rápida", "3f7316af0bdbcbf0"),
            ("jpeg 100", "2021da538442abdb"),
            ("jpeg 100, rápida", "cff2cf9503993404"),
            ("jpeg 100, recodificado", "1ede8b7d130b5635"),
            ("jpeg 100, red ligera", "6409afd1970c3593"),
            ("jpeg 100, recodificado para Rápida", "01a566a2fd1fa84e"),
            ("grano, recodificado para Rápida", "1cfd33a209315edb"),
            ("bytes", "11af157d5ef31405"),
            ("sonido", "768a51677e40bf9c"),
            ("miniaturas", "05a74c0ad8a407dc"),
        ],
    );
}
