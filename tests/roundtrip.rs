use astra::archive::{self, Kind, Opts, Profile};
use astra::job::{Event, Job, CANCELED};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use tempfile::tempdir;
fn jpeg(q: u8, seed: u32) -> Vec<u8> {
    let mut x = seed;
    let im = image::RgbImage::from_fn(247, 153, |u, v| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        let y = 40 + ((u + v) / 4) as u8 + (x >> 27) as u8;
        image::Rgb([y, y + 30, y - 10])
    });
    let mut data = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, q).encode_image(&im).unwrap();
    data
}
fn job() -> Job {
    Job::new(|_| {})
}
fn files(p: &Path) -> Vec<(std::path::PathBuf, String)> {
    archive::inputs(&[p.into()]).unwrap()
}
#[test]
fn nested_duplicate_selective_and_corruption() {
    let root = tempdir().unwrap();
    let inp = root.path().join("origen");
    let original = jpeg(95, 4);
    fs::create_dir_all(inp.join("día")).unwrap();
    fs::write(inp.join("a.jpg"), &original).unwrap();
    fs::write(inp.join("día/uno.jpg"), &original).unwrap();
    fs::write(inp.join("empty.txt"), []).unwrap();
    fs::write(inp.join("catálogo.txt"), b"fotos ".repeat(4000)).unwrap();
    let o = Opts { profile: Profile::Rapid, ..Opts::default() };
    let a = root.path().join("prueba.pcs");
    let s = archive::create(&a, files(&inp), &o, &job()).unwrap();
    assert_eq!(s.files, 4);
    assert!(s.packed < s.size);
    let list = archive::open(&a, true).unwrap();
    let j = list.ent.iter().position(|e| matches!(e.kind, Kind::Duplicate(0))).unwrap();
    let preview = list.minis().unwrap();
    assert!(preview[0].is_some());
    assert_eq!(preview[j], preview[0]);
    assert!(std::sync::Arc::ptr_eq(preview[j].as_ref().unwrap(), preview[0].as_ref().unwrap()));
    archive::check(&a, &job()).unwrap();
    let dest = root.path().join("fuera");
    let r = archive::extract(&a, Some(&dest), Some(&HashSet::from([j])), &o, &job()).unwrap();
    assert!(r.errors.is_empty());
    assert_eq!(r.files, 1);
    assert!(!dest.join("a.jpg").exists());
    assert_eq!(fs::read(dest.join("día/uno.jpg")).unwrap(), original);
    assert!(archive::extract(&a, Some(&dest), None, &o, &job()).is_err());
    assert!(!dest.join("a.jpg").exists());
    assert!(archive::create(&a, files(&inp), &o, &job()).is_err());
    let data = fs::read(&a).unwrap();
    for at in [0, 8, data.len() / 2, data.len() - 49, data.len() - 1] {
        let mut b = data.clone();
        b[at] ^= 1;
        fs::write(&a, b).unwrap();
        assert!(archive::check(&a, &job()).is_err(), "daño no detectado en {at}");
    }
}
#[test]
fn resume_validates_every_existing_copy_before_writing() {
    let root = tempdir().unwrap();
    let source = root.path().join("origen");
    let output = root.path().join("destino");
    fs::create_dir(&source).unwrap();
    fs::create_dir(&output).unwrap();
    let arc = root.path().join("fotos.pcs");
    let original = jpeg(100, 4);
    for name in ["a.jpg", "c.jpg"] {
        fs::write(source.join(name), &original).unwrap();
    }
    fs::write(source.join("b.jpg"), jpeg(99, 2)).unwrap();
    let o = Opts { profile: Profile::Rapid, resume: true, ..Default::default() };
    archive::create(&arc, files(&source), &o, &job()).unwrap();
    let mut different = original.clone();
    different[37] ^= 128;
    let last = output.join("c.jpg");
    fs::write(&last, &different).unwrap();
    let restore = || archive::extract(&arc, Some(&output), None, &o, &job());
    assert!(restore().is_err());
    assert_eq!(fs::read_dir(&output).unwrap().count(), 1);
    assert_eq!(fs::read(&last).unwrap(), different);
    fs::write(&last, &original).unwrap();
    let date = fs::metadata(&last).unwrap().modified().unwrap();
    assert_eq!(restore().unwrap().existing, 1);
    assert_eq!(fs::metadata(&last).unwrap().modified().unwrap(), date);
    let r = restore().unwrap();
    assert_eq!((r.files, r.existing), (3, 3));
    assert!(r.errors.is_empty());
    assert_eq!(fs::read(output.join("a.jpg")).unwrap(), original);

    let q = root.path().join("95");
    let recode = || archive::export95(&q, files(&source), &o, &job()).unwrap();
    let first = recode();
    assert!(first.converted > 0);
    let again = recode();
    assert_eq!((again.existing, again.converted, again.packed), (3, first.converted, first.packed));
    let copy = fs::read(q.join("b.jpg")).unwrap();
    fs::remove_file(q.join("a.jpg")).unwrap();
    fs::write(q.join("b.jpg"), vec![1u8; copy.len()]).unwrap();
    assert!(!recode().errors.is_empty());
    assert!(!q.join("a.jpg").exists());
    fs::write(q.join("b.jpg"), &copy).unwrap();
    assert_eq!(recode().existing, 2);
    assert_eq!(fs::read(q.join("a.jpg")).unwrap(), fs::read(q.join("c.jpg")).unwrap());
    assert!(archive::export95(&source, files(&source), &o, &job()).is_err());
    assert_eq!(fs::read(source.join("a.jpg")).unwrap(), original);
}
#[test]
fn safe_relative_paths() {
    for name in [
        "/foto",
        "D:foto",
        "externo\\foto",
        "carpeta/..",
        "a/../b",
        "./f",
        "f/",
        "a//b",
        "NUL.jpg",
        "aux",
        "com1.txt",
        "COM².jpg",
        "a:stream",
        "uno. ",
        ".. /b",
        "a\0b",
        "a|b",
    ] {
        assert!(!archive::valid_name(name), "{name}");
    }
    for name in ["día 1/niños.jpg", "fotos/boda 🎞.JPG", "旅/葉.jpg", "2025.05/archivo"] {
        assert!(archive::valid_name(name));
    }
}
#[test]
fn cancellation_preserves_existing_destination() {
    let d = tempdir().unwrap();
    let p = d.path().join("in");
    fs::create_dir(&p).unwrap();
    fs::write(p.join("x"), b"hola").unwrap();
    let out = d.path().join("actual.pcs");
    fs::write(&out, b"anterior").unwrap();
    let j = Arc::new_cyclic(|w: &std::sync::Weak<Job>| {
        let w = w.clone();
        Job::new(move |e| {
            if matches!(e, Event::Closing) {
                w.upgrade().unwrap().cancel()
            }
        })
    });
    let o = Opts { force: true, profile: Profile::Rapid, ..Default::default() };
    assert_eq!(archive::create(&out, files(&p), &o, &j).unwrap_err(), CANCELED);
    assert_eq!(fs::read(out).unwrap(), b"anterior");
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
}
#[test]
fn quality95_is_explicit_and_never_touches_input() {
    let d = tempdir().unwrap();
    let src = d.path().join("cámara.JPG");
    let data = jpeg(100, 77);
    fs::write(&src, &data).unwrap();
    let recoded = astra::requant::convert_thrifty(&data).unwrap();
    assert!(recoded.len() < data.len());
    for quality in [false, true] {
        let opts = Opts { profile: Profile::Rapid, q95: quality, ..Default::default() };
        let arch = d.path().join(format!("{quality}.pcs"));
        let dest = d.path().join(format!("out-{quality}"));
        let result = archive::create(&arch, files(&src), &opts, &job()).unwrap();
        assert_eq!(result.converted, quality as usize);
        assert!(archive::extract(&arch, Some(&dest), None, &opts, &job()).unwrap().errors.is_empty());
        assert_eq!(&fs::read(dest.join("cámara.JPG")).unwrap(), if quality { &recoded } else { &data });
        assert_eq!(fs::read(&src).unwrap(), data);
    }
}
#[test]
fn neural_roundtrip_and_embedded_model() {
    let d = tempdir().unwrap();
    let src = d.path().join("jpeg");
    fs::create_dir_all(&src).unwrap();
    for i in 1..=3 {
        let mut seed = 100 + i;
        let frame = image::RgbImage::from_fn(540, 370, |u, v| {
            let mut channel = |phase: f32| {
                seed = u32::wrapping_add(u32::wrapping_mul(seed, 1664525), 1013904223);
                let value = 110. + 55. * (u as f32 / 36. + phase).sin() * (v as f32 / 26. - phase).sin();
                (value + (seed >> 28) as f32) as u8
            };
            image::Rgb([channel(0.), channel(0.5), channel(1.)])
        });
        let file = fs::File::create(src.join(format!("{i}.jpg"))).unwrap();
        image::codecs::jpeg::JpegEncoder::new_with_quality(file, [86, 93, 97][i as usize - 1])
            .encode_image(&frame)
            .unwrap();
    }
    let opts = Opts { profile: Profile::Balanced, embed: Some(true), ..Default::default() };
    let out = d.path().join("ser ie.pcs");
    let stats = archive::create(&out, files(&src), &opts, &job()).unwrap();
    let list = archive::open(&out, true).unwrap();
    assert!(list.self_contained());
    assert!(
        stats.parts[2] > 0 && list.ent.iter().any(|e| matches!(e.kind, Kind::Jpeg { .. })),
        "No se ha probado la red"
    );
    let j = job();
    let r = archive::extract(&out, None, None, &opts, &j).unwrap();
    assert!(r.errors.is_empty(), "{r:?}");
    assert_eq!(j.fraction(), 1.);
}

#[test]
fn dct_ans_dc_and_tail() {
    for seed in 0..5 {
        for q in [95, 98, 99, 100] {
            let mut original = jpeg(q, seed + 1);
            original.extend([42, 0, 254, 123]);
            let (d, thumb) = astra::fast::compress(&original, 120).expect("jpeg");
            assert!(thumb.is_some());
            assert!(astra::fast::decompress(&d).unwrap() == original);
            assert!(astra::fast::decompress(&d[..d.len() - 3]).is_none());
        }
    }
}

#[test]
fn high_quality_camera_uses_dct() {
    let root = tempdir().unwrap();
    let mut x = 11_u32;
    let im = image::RgbImage::from_fn(3008, 2016, |a, b| {
        x = x.wrapping_mul(1664525).wrapping_add(1013904223);
        let y = 40 + (((a + b) / 8) % 130) as u8 + (x >> 27) as u8;
        image::Rgb([y, y + 23, y - 14])
    });
    let src = root.path().join("cam.jpg");
    image::codecs::jpeg::JpegEncoder::new_with_quality(fs::File::create(&src).unwrap(), 100).encode_image(&im).unwrap();
    let arc = root.path().join("foto.pcs");
    let opts = Opts { profile: Profile::Rapid, ..Default::default() };
    archive::create(&arc, files(&src), &opts, &job()).unwrap();
    let a = archive::open(&arc, false).unwrap();
    assert!(matches!(a.ent[0].kind, Kind::Dct));
    let out = root.path().join("extraido");
    assert!(archive::extract(&arc, Some(&out), None, &opts, &job()).unwrap().errors.is_empty());
    assert!(fs::read(src).unwrap() == fs::read(out.join("cam.jpg")).unwrap());
}

#[test]
fn path_prefix_is_rejected_before_publication() {
    let root = tempdir().unwrap();
    let file = root.path().join("dato");
    fs::write(&file, b"contenido").unwrap();
    let input = vec![(file.clone(), "Foto".to_string()), (file, "foto/sesion.txt".to_string())];
    let out = root.path().join("salida.pcs");
    assert!(archive::create(&out, input, &Opts::default(), &job()).is_err());
    assert!(!out.exists());
}

/// Muestra PCS con tres JPEG sintéticos 4:4:4, 4:2:2 y 4:2:0.
#[test]
fn archived_neural_photos() {
    let arc = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fotos.bin");
    let opened = archive::open(&arc, true).unwrap();
    assert_eq!(opened.ent.len(), 3);
    assert!(opened.ent.iter().all(|e| matches!(e.kind, Kind::Jpeg { .. })));
    let result = archive::extract(&arc, None, None, &Opts::default(), &job()).unwrap();
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.files, 3);
}

/// Un cambio posterior al análisis invalida la copia en RAM aunque no cambie
/// la longitud del fichero. La publicación del destino debe ser atómica.
#[test]
fn changed_source_invalidates_cached_recode() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("fotos");
    fs::create_dir(&src).unwrap();
    let file = src.join("original.jpg");
    let mut image = jpeg(100, 31);
    assert!(astra::requant::convert_thrifty(&image).unwrap().len() < image.len());
    fs::write(&file, &image).unwrap();
    image[12] ^= 1;
    let replacement = image.clone();
    let source = file.clone();
    let j = Job::new(move |event| {
        if matches!(event, Event::Work { .. }) {
            fs::write(&source, &replacement).unwrap();
        }
    });
    let dest = dir.path().join("pendiente.pcs");
    let opts = Opts { profile: Profile::Rapid, q95: true, ..Opts::default() };
    let error = archive::create(&dest, files(&src), &opts, &j).unwrap_err();
    assert!(error.contains("modificó"), "{error}");
    assert_eq!(fs::read(&file).unwrap(), image);
    assert!(!dest.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn exact_and_recoded_duplicates_keep_distinct_source_identity() {
    let dir = tempdir().unwrap();
    let src = dir.path().join("fotos");
    fs::create_dir(&src).unwrap();
    let original = jpeg(100, 29);
    let copy = astra::requant::convert_thrifty(&original).unwrap();
    assert!(copy.len() < original.len());
    for name in ["a.jpg", "b.jpg"] {
        fs::write(src.join(name), &original).unwrap();
    }
    fs::write(src.join("c.jpg"), &copy).unwrap();
    fs::write(src.join("d.bin"), &original).unwrap();
    for workers in [1, 4] {
        let arc = dir.path().join(format!("prueba-{workers}.pcs"));
        let dest = dir.path().join(format!("fuera-{workers}"));
        let o = Opts { threads: workers, profile: Profile::Rapid, q95: true, ..Opts::default() };
        let result = archive::create(&arc, files(&src), &o, &job()).unwrap();
        assert_eq!(result.files, 4);
        let opened = archive::open(&arc, true).unwrap();
        assert_eq!(opened.ent.iter().filter(|e| matches!(e.kind, Kind::Duplicate(_))).count(), 2);
        for (i, e) in opened.ent.iter().enumerate() {
            assert_eq!(e.source.is_some(), i < 2);
        }
        let report = archive::extract(&arc, Some(&dest), None, &o, &job()).unwrap();
        assert!(report.errors.is_empty());
        for name in ["a.jpg", "b.jpg", "c.jpg"] {
            assert_eq!(fs::read(dest.join(name)).unwrap(), copy);
        }
        assert_eq!(fs::read(dest.join("d.bin")).unwrap(), original);
    }
}

#[test]
fn distinguishes_original_date_copy_and_damaged_files() {
    use archive::Status::{Changed, Copy95, Date, Missing, Unreadable};
    use std::time::{Duration, UNIX_EPOCH};
    let root = tempdir().unwrap();
    let src = root.path().join("fotos");
    fs::create_dir(&src).unwrap();
    let f = |name: &str| src.join(name);
    let touch = |name: &str, secs| {
        fs::File::options()
            .write(true)
            .open(f(name))
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap()
    };
    let original = jpeg(100, 254);
    let copy = astra::requant::convert_thrifty(&original).unwrap();
    assert!(copy.len() < original.len());
    for name in ["a.jpg", "b.jpg", "c.jpg", "d.jpg", "e.jpg", "f.jpg"] {
        fs::write(f(name), &original).unwrap();
        touch(name, 1_720_000_000);
    }
    let arc = root.path().join("album.pcs");
    let o = Opts { profile: Profile::Rapid, q95: true, ..Default::default() };
    archive::create(&arc, files(&src), &o, &job()).unwrap();
    let check = |ids: Option<&HashSet<usize>>| archive::compare(&arc, &src, ids, 3, &job());
    fs::write(f("extra.jpg"), b"Se debe ignorar.").unwrap();
    let exact = check(None).unwrap();
    assert_eq!((exact.files, exact.identical, exact.differences.len()), (6, 6, 0));
    touch("b.jpg", 1_700_000_000);
    fs::write(f("c.jpg"), &copy).unwrap();
    let mut broken = original.clone();
    broken[36] ^= 1;
    fs::write(f("d.jpg"), &broken).unwrap();
    touch("d.jpg", 1_720_000_000);
    fs::remove_file(f("e.jpg")).unwrap();
    fs::remove_file(f("f.jpg")).unwrap();
    fs::create_dir(f("f.jpg")).unwrap();
    let report = check(None).unwrap();
    assert_eq!(
        (
            report.files,
            report.identical,
            report.dates,
            report.copies,
            report.changed,
            report.missing,
            report.unreadable
        ),
        (6, 1, 1, 1, 1, 1, 1)
    );
    let diff: Vec<_> = report.differences.iter().map(|d| (d.id, d.status)).collect();
    assert_eq!(diff, [(1, Date), (2, Copy95), (3, Changed), (4, Missing), (5, Unreadable)]);
    assert!(!report.differences[4].detail.is_empty());
    let partial = check(Some(&HashSet::from([0, 2]))).unwrap();
    assert_eq!((partial.files, partial.identical, partial.copies, partial.differences.len()), (2, 1, 1, 1));
    assert!(check(Some(&HashSet::from([6]))).is_err());
    assert!(check(Some(&HashSet::new())).is_err());
    assert_eq!(fs::read(f("d.jpg")).unwrap(), broken);
    assert!(!f("e.jpg").exists());
    assert!(f("f.jpg").is_dir());
}

#[test]
fn batches_cancel_resume_and_verify_before_writing() {
    let base = tempdir().unwrap();
    let src = base.path().join("fotos");
    let parts = base.path().join("partes");
    let out = base.path().join("restaurado");
    fs::create_dir(&src).unwrap();
    for i in 0..7 {
        fs::write(src.join(format!("{i}.jpg")), jpeg(100, 200 + i)).unwrap();
    }
    let opts = Opts { profile: Profile::Rapid, resume: true, threads: 2, ..Default::default() };
    let run = |opts: &Opts, j: &Job, verify| {
        let mut input = files(&src);
        input.reverse();
        archive::batch_create(&parts, input, opts, 3, "Lote", verify, j)
    };
    let j = Arc::new_cyclic(|w: &std::sync::Weak<Job>| {
        let weak = w.clone();
        Job::new(move |event| {
            if matches!(event, Event::Batch { part: 2, phase: "create", .. }) {
                weak.upgrade().unwrap().cancel()
            }
        })
    });
    let part = |n| parts.join(format!("Lote {n:04}.pcs"));
    assert_eq!(run(&opts, &j, false).unwrap_err(), CANCELED);
    assert_eq!(fs::read_dir(&parts).unwrap().count(), 1);
    let initial = fs::read(part(1)).unwrap();
    let first_date = fs::metadata(part(1)).unwrap().modified().unwrap();
    let mut changed = Opts { profile: Profile::Rapid, resume: true, q95: true, ..Default::default() };
    assert!(run(&changed, &job(), true).is_err());
    changed.q95 = false;
    changed.mini = 0;
    assert!(run(&changed, &job(), false).is_err());
    assert!(archive::batch_create(&parts, files(&src), &opts, 2, "Lote", false, &job()).is_err());
    assert_eq!(fs::read_dir(&parts).unwrap().count(), 1);
    let completed = run(&opts, &job(), true).unwrap();
    assert_eq!((completed.files, completed.existing, completed.converted), (7, 3, 0));
    assert_eq!(completed.size, completed.restored.unwrap());
    assert_eq!(fs::read(part(1)).unwrap(), initial);
    assert_eq!(fs::metadata(part(1)).unwrap().modified().unwrap(), first_date);
    assert_eq!(completed.packed, (1..=3).map(|i| fs::metadata(part(i)).unwrap().len()).sum::<u64>());
    assert_eq!(run(&opts, &job(), false).unwrap().existing, 7);
    for i in [3, 1, 2] {
        let opened = archive::open(&part(i), false).unwrap();
        let batch = opened.batch.unwrap();
        assert_eq!((batch.part, batch.total), (i, 3));
        assert!(archive::extract(&part(i), Some(&out), None, &opts, &job()).unwrap().errors.is_empty());
    }
    for (p, name) in files(&src) {
        assert_eq!(fs::read(p).unwrap(), fs::read(out.join(name)).unwrap());
    }
    fs::remove_file(part(1)).unwrap();
    let last = src.join("6.jpg");
    let bytes = fs::read(&last).unwrap();
    let when = fs::metadata(&last).unwrap().modified().unwrap();
    let mut damaged = bytes.clone();
    damaged[45] ^= 64;
    fs::write(&last, &damaged).unwrap();
    let date = |t| fs::File::options().write(true).open(&last).unwrap().set_modified(t).unwrap();
    date(when);
    assert!(run(&opts, &job(), false).is_err());
    assert!(!part(1).exists());
    fs::write(&last, &bytes).unwrap();
    date(when - std::time::Duration::from_secs(60));
    assert!(run(&opts, &job(), false).is_err());
    assert!(!part(1).exists());
    date(when);
    let good = fs::read(part(3)).unwrap();
    let mut bad = good.clone();
    bad[10] ^= 8;
    fs::write(part(3), &bad).unwrap();
    assert!(run(&opts, &job(), false).is_err());
    assert!(run(&opts, &job(), true).is_err());
    assert!(!part(1).exists());
    assert_eq!(fs::read(part(3)).unwrap(), bad);
    fs::write(part(3), &good).unwrap();
    let final_result = run(&opts, &job(), false).unwrap();
    assert_eq!(final_result.existing, 4);
    assert_eq!(completed.size, final_result.size);
    assert_eq!(final_result.packed, (1..=3).map(|i| fs::metadata(part(i)).unwrap().len()).sum::<u64>());
}

#[test]
fn batches_keep_identity_of_originals_after_requantization() {
    let base = tempdir().unwrap();
    let src = base.path().join("imágenes");
    fs::create_dir(&src).unwrap();
    let root = base.path().join("lotes");
    let opts = Opts { profile: Profile::Rapid, resume: true, q95: true, ..Default::default() };
    let h = jpeg(100, 87);
    for n in ["A.jpg", "C.jpg", "B.jpg"] {
        fs::write(src.join(n), &h).unwrap();
    }
    // Otro idioma sigue la serie que ya existe en vez de empezar otra.
    let create = |name| archive::batch_create(&root, files(&src), &opts, 2, name, true, &job());
    let first = create("Batch").unwrap();
    assert_eq!((first.files, first.existing, first.converted), (3, 0, 3));
    let second = create("Teil").unwrap();
    assert!(root.join("Batch 0002.pcs").exists() && fs::read_dir(&root).unwrap().count() == 2);
    assert_eq!((second.files, second.existing, second.converted), (3, 3, 3));
    assert_eq!((first.size, first.restored, first.packed), (second.size, second.restored, second.packed));
    assert!(first.restored.unwrap() < first.size);
    let copy = astra::requant::convert_thrifty(&h).unwrap();
    fs::write(src.join("B.jpg"), copy).unwrap();
    assert!(create("Lote").unwrap_err().contains("Copia recodificada"));
}
