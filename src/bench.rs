//! Banco de pruebas de desarrollo: coste en bits por bloque de una franja de cada foto, en cadena.
//! lab bench -n netY,netCb,netCr [-r filas] [-r0 inicio] [-c 0,1,2] [-t hilos] [-check] [-cada] [-sola] fotos...
use crate::ac::{Cost, Decoder, Encoder};
use crate::calibration::Adapt;
use crate::coef::{code_plane, stats, Fingerprint, Link, Plane, Tune};
use crate::nn::{Net, Tensors};
use crate::stream::Nets;
use crate::{jpeg, simd};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

pub fn arg(a: &[String], n: &str) -> Option<String> {
    a.iter().position(|x| x == n).map(|i| a[i + 1].clone())
}

pub fn crop(p: &Plane, r0: usize, n: usize) -> Plane {
    Plane {
        bw: p.bw,
        bh: n,
        q: p.q,
        c: p.c[r0 * p.bw * 64..(r0 + n) * p.bw * 64].to_vec(),
        hs: p.hs,
        vs: p.vs,
        samp: p.samp,
    }
}

pub fn run(a: &[String]) {
    let isa = simd::detect();
    let mut nets: Vec<Net> = match arg(a, "-model") {
        Some(f) => match crate::archive::Model::load(&std::fs::read(f).unwrap()).unwrap().nets {
            Nets::Wide(n) => Vec::from(*n),
            Nets::Narrow(n) => return direct(a, &n[..]),
        },
        None => arg(a, "-n")
            .unwrap()
            .split(',')
            .map(|f| Net::from_tensors(&Tensors::parse(&std::fs::read(f).unwrap()).unwrap(), "").expect("red"))
            .collect(),
    };
    if a.iter().any(|a| a == "-int16") {
        for net in &mut nets {
            net.quantize();
            net.quantize_head(a.iter().any(|a| a == "-iar"), a.iter().any(|a| a == "-imid"));
        }
        #[cfg(target_arch = "x86_64")]
        println!("AVX-512 VNNI · {}", is_x86_feature_detected!("avx512vnni"));
    }
    let num = |n: &str, d: usize| arg(a, n).map_or(d, |s| s.parse().unwrap());
    let (rows, r0, threads) = (num("-r", 24), num("-r0", 300), num("-t", 16));
    let comps: Vec<usize> = arg(a, "-c").map_or(vec![0, 1, 2], |s| s.split(',').map(|x| x.parse().unwrap()).collect());
    let f = |n: &str, d: f32| arg(a, n).map_or(d, |s| s.parse().unwrap());
    let tune = Tune {
        mix: if a.iter().any(|a| a == "-tone") {
            Adapt::Tone
        } else if a.iter().any(|a| a == "-fast") {
            Adapt::Initial
        } else {
            Adapt::Legacy
        },
        lr: f("-lr", 0.3),
        lrw: f("-lrw", 0.0005),
        mask: arg(a, "-m").map_or(!0, |s| s.parse().unwrap()),
        h0: f("-h0", 20.0),
        hm: f("-hm", 3000.0),
    };
    // cada foto por su cuenta, sin la huella que dejan las anteriores
    let alone = a.iter().any(|x| x == "-sola");
    let check = a.iter().any(|x| x == "-check");
    let files: Vec<&String> = a.iter().filter(|x| x.to_lowercase().ends_with(".jpg")).collect();
    let n = files.len();
    assert!(n > 0 && threads > 0 && rows > 0 && !comps.is_empty() && comps.iter().all(|i| *i < 3) && nets.len() == 3);
    // Las franjas de este banco son para el formato X-E5, con resolución 4:2:2.
    // Verificar la geometría antes de arrancar la cadena de hilos.
    use std::io::Read;
    for file in &files {
        let mut b = vec![];
        std::fs::File::open(file).unwrap().take(8 << 20).read_to_end(&mut b).unwrap();
        let f = jpeg::parse_header(&b).expect("Cabecera no compatible").0;
        assert!(
            f.width == 7728
                && f.height == 5152
                && f.comps.len() == 3
                && f.comps.iter().map(|c| (c.bw, c.bh)).eq([(966, 644), (483, 644), (483, 644)])
                && r0.checked_add(rows).is_some_and(|r| r <= 644),
            "Se requieren fotos 7728 × 5152 4:2:2 y una franja dentro del cuadro"
        );
    }
    let res = Mutex::new(vec![]);
    let t0 = std::time::Instant::now();
    let fps: Vec<Vec<Fingerprint>> = (0..2)
        .map(|_| {
            nets.iter()
                .enumerate()
                .map(|(i, m)| Fingerprint::new(rows * if i == 0 { 966 } else { 483 }, m.nf))
                .collect()
        })
        .collect();
    let prog: Vec<[[AtomicUsize; 3]; 2]> = (0..n).map(|_| Default::default()).collect();
    let broken = AtomicBool::new(false);
    struct Guard<'a>(&'a AtomicBool);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                self.0.store(true, Ordering::Release)
            }
        }
    }
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let _guard = Guard(&broken);
                if broken.load(Ordering::Acquire) {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let mut j = jpeg::parse(&std::fs::read(files[i]).unwrap()).unwrap();
                let fr = &mut j.frame;
                let pl: Vec<Plane> =
                    fr.comps.iter_mut().map(|c| Plane::take_component(c, &fr.qt[c.tq], true)).collect();
                let cr: Vec<Plane> = pl.iter().map(|p| crop(p, r0, rows)).collect();
                for &ci in &comps {
                    let st = stats(&pl[ci]);
                    let prev: Vec<&Plane> = cr[..ci].iter().collect();
                    let own: Vec<Fingerprint> = if alone {
                        (0..2).map(|_| Fingerprint::new(rows * pl[ci].bw, nets[ci].nf)).collect()
                    } else {
                        vec![]
                    };
                    let link = |w: usize| Link {
                        fp: if alone { &own[w] } else { &fps[w][ci] },
                        prev: if i > 0 && !alone { Some(&prog[i - 1][w][ci]) } else { None },
                        me: &prog[i][w][ci],
                        pulse: crate::job::Pulse { job: None, broken: Some(&broken), count: false },
                    };
                    let mut me = crop(&pl[ci], r0, rows);
                    let t = std::time::Instant::now();
                    let bits;
                    if check {
                        let mut e = Encoder::new();
                        code_plane(isa, &nets[ci], &st, &mut me, &prev, &link(0), &mut e, &tune);
                        let o = e.finish();
                        bits = o.len() as f64 * 8.0;
                        let mut z = crop(&pl[ci], r0, rows);
                        z.c.fill(0);
                        code_plane(isa, &nets[ci], &st, &mut z, &prev, &link(1), &mut Decoder::new(&o), &tune);
                        assert!(z.c == cr[ci].c, "ida y vuelta incorrecta");
                    } else {
                        let mut e = Cost::default();
                        code_plane(isa, &nets[ci], &st, &mut me, &prev, &link(0), &mut e, &tune);
                        bits = e.bits;
                    }
                    let nb = (rows * me.bw) as f64;
                    res.lock().unwrap().push((i, ci, bits / nb, t.elapsed().as_secs_f64() / nb));
                }
            });
        }
    });
    let r = res.into_inner().unwrap();
    if a.iter().any(|x| x == "-cada") {
        // evolucion a lo largo de la cadena: bits por MCU de cada foto
        for (i, file) in files.iter().enumerate().take(n) {
            println!(
                "{} {:.3}",
                file.rsplit(['/', '\\']).next().unwrap(),
                r.iter().filter(|x| x.0 == i).map(|x| x.2 * if x.1 == 0 { 2.0 } else { 1.0 }).sum::<f64>()
            );
        }
    }
    let mut tot = 0.0;
    for &ci in &comps {
        let x: Vec<_> = r.iter().filter(|x| x.1 == ci).collect();
        let m = x.iter().map(|x| x.2).sum::<f64>() / x.len() as f64;
        tot += m * if ci == 0 { 2.0 } else { 1.0 };
        println!(
            "c{} bits/bloque {:.3}  {:.1} us/bloque",
            ci,
            m,
            x.iter().map(|x| x.3).sum::<f64>() / x.len() as f64 * 1e6
        );
    }
    println!(
        "bits por MCU {:.3} -> {:.0} bytes/foto   ({:.1}s)",
        tot,
        tot * (483 * 644) as f64 / 8.0,
        t0.elapsed().as_secs_f64()
    );
}

/// Banco de las redes de 8 bits, con las mismas opciones. La lectura de las fotos queda fuera del reloj.
fn direct(a: &[String], nets: &[crate::direct::Net8]) {
    use crate::direct::code_plane;
    use crate::range::{Meter, Reader, Writer};
    let isa = simd::detect();
    let num = |n: &str, d: usize| arg(a, n).map_or(d, |s| s.parse().unwrap());
    let (rows, r0, threads) = (num("-r", 40), num("-r0", 320), num("-t", 16));
    let comps: Vec<usize> = arg(a, "-c").map_or(vec![0, 1, 2], |s| s.split(',').map(|x| x.parse().unwrap()).collect());
    let check = a.iter().any(|x| x == "-check");
    let files: Vec<&String> = a.iter().filter(|x| x.to_lowercase().ends_with(".jpg")).collect();
    let n = files.len();
    type Photo = (Vec<Plane>, Vec<[i8; 64]>);
    let data: Vec<Mutex<Option<Photo>>> = (0..n).map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    // Lectura previa: la medida solo incluye la red y el codificador.
    std::thread::scope(|s| {
        for _ in 0..16 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let mut j = jpeg::parse(&std::fs::read(files[i]).unwrap()).unwrap();
                let fr = &mut j.frame;
                let pl: Vec<Plane> =
                    fr.comps.iter_mut().map(|c| Plane::take_component(c, &fr.qt[c.tq], true)).collect();
                let st = pl.iter().map(stats).collect();
                *data[i].lock().unwrap() =
                    Some((pl.iter().map(|p| crop(p, r0.min(p.bh - rows.min(p.bh)), rows.min(p.bh))).collect(), st));
            });
        }
    });
    let blocks = |ci: usize| rows.min(644) * if ci == 0 { 966 } else { 483 };
    let fps: Vec<Vec<Fingerprint>> =
        (0..2).map(|_| nets.iter().enumerate().map(|(i, m)| Fingerprint::new(blocks(i), m.nf)).collect()).collect();
    let prog: Vec<[[AtomicUsize; 3]; 2]> = (0..n).map(|_| Default::default()).collect();
    let next = AtomicUsize::new(0);
    let res = Mutex::new(vec![]);
    let t0 = std::time::Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= n {
                    break;
                }
                let (pl, st) = data[i].lock().unwrap().take().unwrap();
                for &ci in &comps {
                    let prev: Vec<&Plane> = pl[..ci].iter().collect();
                    let link = |w: usize| Link {
                        fp: &fps[w][ci],
                        prev: if i > 0 { Some(&prog[i - 1][w][ci]) } else { None },
                        me: &prog[i][w][ci],
                        pulse: crate::job::Pulse::NONE,
                    };
                    let mut me = crop(&pl[ci], 0, pl[ci].bh);
                    let nb = (me.bw * me.bh) as f64;
                    let t = std::time::Instant::now();
                    let (bits, mut back) = if check {
                        let mut w = Writer::new();
                        code_plane(isa, &nets[ci], &st[ci], &mut me, &prev, &link(0), &mut w);
                        let o = w.finish();
                        let enc = t.elapsed().as_secs_f64();
                        me.c.fill(0);
                        let t = std::time::Instant::now();
                        code_plane(isa, &nets[ci], &st[ci], &mut me, &prev, &link(1), &mut Reader::new(&o));
                        assert!(me.c == pl[ci].c, "ida y vuelta incorrecta");
                        let h = blake3::hash(&o);
                        (o.len() as f64 * 8., vec![enc, t.elapsed().as_secs_f64(), f64::from(h.as_bytes()[0])])
                    } else {
                        let mut m = Meter::default();
                        code_plane(isa, &nets[ci], &st[ci], &mut me, &prev, &link(0), &mut m);
                        (m.bits, vec![t.elapsed().as_secs_f64(), 0., 0.])
                    };
                    back[0] /= nb;
                    back[1] /= nb;
                    res.lock().unwrap().push((ci, bits / nb, back));
                }
            });
        }
    });
    let wall = t0.elapsed().as_secs_f64();
    let r = res.into_inner().unwrap();
    for &ci in &comps {
        let x: Vec<_> = r.iter().filter(|x| x.0 == ci).collect();
        let m = |f: fn(&(usize, f64, Vec<f64>)) -> f64| x.iter().map(|x| f(x)).sum::<f64>() / x.len() as f64;
        println!(
            "c{ci} bits/bloque {:.3} · {:.2} us guardar · {:.2} us leer · control {:.0}",
            m(|x| x.1),
            m(|x| x.2[0]) * 1e6,
            m(|x| x.2[1]) * 1e6,
            m(|x| x.2[2]) * x.len() as f64
        );
    }
    println!("{wall:.2} s");
}
