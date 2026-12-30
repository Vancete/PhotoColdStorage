//! Experimento del coeficiente continuo. Estima el coste agregado de varias
//! predicciones de continuidad del borde cambiando solo la tabla de DC.
//! La salida no incluye rutas ni coeficientes de las fotos de entrada.
use super::{contexts::Test, Component};

const WINDOWS: [[i32; 7]; 12] = [
    [181; 7],
    [178, 167, 151, 128, 101, 69, 35],
    [185, 216, 244, 256, 244, 188, 104],
    [181, 181, 172, 154, 128, 91, 54],
    [179, 164, 136, 97, 54, 23, 6],
    [192, 179, 167, 186, 205, 270, 159],
    [191, 162, 151, 171, 187, 234, 128],
    [212, 226, 120, 59, 20, 19, -7],
    [215, 205, 75, 35, 10, 11, -5],
    [215, 265, 185, 135, 97, 42, 49],
    [221, 269, 165, 108, 76, 30, 27],
    [192, 174, 160, 185, 200, 225, 129],
];
const OPTIONS: &[&str] = &[
    "actual",
    "comparar",
    "suave",
    "plano",
    "directo",
    "mediana",
    "cercano",
    "lejos",
    "estable",
    "interior",
    "lineal",
    "redondo",
    "eje",
    "mitad",
    "amplitud",
    "pequeño",
    "actividad",
    "borde",
    "borde_suave",
    "dirección",
    "energía",
    "uniforme",
    "desacuerdo",
    "gradiente",
    "radio1",
    "radio2",
    "radio3",
    "radio4",
    "radio5",
    "radio6",
    "radio7",
    "radio8",
    "bloque1",
    "bloque2",
    "bloque3",
    "bloque4",
    "fino1",
    "fino2",
    "fino3",
    "fino4",
    "fino5",
    "fino6",
    "fino7",
    "fino8",
    "pico1",
    "pico2",
    "pico3",
    "pico4",
    "pico5",
    "pico6",
    "pico7",
    "pico8",
    "medio1",
    "medio2",
    "medio3",
    "medio4",
    "medio5",
    "medio6",
    "medio7",
    "medio8",
];
const COUNT: usize = OPTIONS.len();

fn edge<const STEP: usize>(near: &[i16], b: &[i16], qt: &[u16; 64], win: usize) -> [i32; 3] {
    let mut d = [0i32; 3];
    for j in 1..8 {
        let i = j * STEP;
        let x = if j % 2 == 0 { near[i] as i32 } else { -(near[i] as i32) };
        let delta = (x - b[i] as i32) * qt[i] as i32;
        d[0] += 181 * delta;
        d[1] += WINDOWS[win][j - 1] * delta;
    }
    let q0 = qt[0].max(1) as i32;
    d[2] = d[1] + near[0] as i32 * 128 * q0;
    for x in d.iter_mut().take(2) {
        *x = near[0] as i32 + (*x >> 7) / q0;
    }
    d
}

fn trial(p: &Component, qt: &[u16; 64], win: usize) -> [f64; COUNT] {
    let w = p.bw;
    let mut states: [Test; COUNT] = std::array::from_fn(|_| Test::dc());
    let mut strength = vec![0usize; w];
    let mut previous = 0;
    for block in 0..w * p.bh {
        let x = block % w;
        let row = |b: usize| &p.coefs[b * 64..b * 64 + 64];
        let b = row(block);
        let cur = b[0] as i32;
        let energy = b[1..].iter().map(|v| v.unsigned_abs().min(12) as usize).sum::<usize>();
        let activity = (previous + strength[x] + 16) >> 5;
        let total = energy + activity;
        let detail = (total / 80).min(7);
        let near = (strength[x] + previous) >> 1;
        previous = energy;
        strength[x] = energy;
        if x == 0 || block < w {
            continue;
        }
        let (left, up) = (row(block - 1), row(block - w));
        let (l, u, ul) = (left[0] as i32, up[0] as i32, row(block - w - 1)[0] as i32);
        let med = (l + u - ul).clamp(l.min(u), l.max(u));
        let diff = |a: i32, b: i32| (a - b).unsigned_abs() as usize;
        let grad = diff(l, u) + diff(u, ul) + diff(l, ul);
        let px = edge::<1>(left, b, qt, win);
        let py = edge::<8>(up, b, qt, win);
        let old = (11 * (px[0] + py[0]) + 10 * med + 16) >> 5;
        let old_scale = diff(px[0], py[0]) + grad / 8;
        let (a, b) = (px[1], py[1]);
        let blend = |weight: i32| (weight * (a + b) + (32 - 2 * weight) * med + 16) >> 5;
        let g = diff(a, b);
        let avg = (a + b + 1) >> 1;
        let spread = g + grad / 8;
        let log = |x: usize| (x + 1).ilog2() as usize;
        let act = log(energy / 3);
        let level = log(total / 4);
        let hill = log(near / 4);
        let sub = log(grad / 2);
        let clamped = med.clamp(a.min(b), a.max(b));
        let stable = if diff(a, med) <= diff(b, med) { a } else { b };
        let unstable = if diff(a, med) <= diff(b, med) { b } else { a };
        let edge = log(g);
        let center = blend(11);
        let small = log(g + grad / 32);
        let large = log(g + grad / 2);
        let freq = log(spread);
        let speed = log(energy / 2);
        let mut index = 0;
        macro_rules! test {
            ($pred:expr,$sub:expr,$scale:expr) => {{
                states[index].add(0, ($sub).min(7), $scale, cur - ($pred));
                index += 1;
            }};
        }
        test!(old, detail, log(old_scale));
        test!(center, detail, freq);
        test!(blend(14), detail, freq);
        test!(blend(8), detail, freq);
        test!(avg, detail, freq);
        test!(clamped, detail, freq);
        test!((avg * 2 + stable + med + 2) >> 2, detail, freq);
        test!((avg * 2 + unstable + med + 2) >> 2, detail, freq);
        test!((2 * clamped + avg + med + 2) >> 2, detail, freq);
        test!(blend(5), detail, freq);
        test!(blend(15), detail, freq);
        test!(blend(13), detail, freq);
        test!(center, act, edge);
        test!(center, level, freq);
        test!(center, level, large);
        test!(center, level, small);
        test!(center, hill, freq);
        test!(center, sub, edge);
        test!(center, sub, small);
        test!(center, log(diff(med, avg)), freq);
        test!(center, speed, edge);
        test!(center, log(energy), freq);
        test!(center, log(diff(med, avg)), edge);
        test!(center, sub, log(g + energy / 8));
        test!(blend(14), act, edge);
        test!(blend(14), level, freq);
        test!(blend(14), level, small);
        test!(blend(14), sub, edge);
        test!(blend(14), level, log(g + diff(avg, med) / 4));
        test!(blend(14), log(diff(avg, med) / 2), log(g + energy / 4));
        test!(blend(14), level, log(g + grad / 16));
        test!(blend(14), log((energy + near) / 4), log(g + grad / 16));
        test!(avg, level, log(g + grad / 16));
        test!(avg, act, edge);
        test!(avg, level, freq);
        test!(avg, sub, edge);
        let disagreement = diff(avg, med);
        test!(blend(15), log(disagreement / 2), log(g + energy / 4));
        test!(blend(15), log(disagreement), log(g + energy / 8));
        test!(blend(15), log(disagreement / 2), log(g + energy / 8));
        test!(blend(15), level, log(g + disagreement / 4));
        test!(blend(15), level, log(g + grad / 16));
        test!(blend(15), log(energy), freq);
        test!(blend(15), log(energy / 4), log(g + grad / 16));
        test!(blend(15), log(near / 4), freq);
        let q0 = qt[0].max(1) as i64 * 128;
        let scalars = px[2] as i64 + py[2] as i64;
        let combined = |t: i64| ((scalars * t + (32 - 2 * t) * med as i64 * q0 + 16 * q0).div_euclid(32 * q0)) as i32;
        let error = diff(combined(16), med);
        let smooth = (diff(px[2], py[2]) + q0 as usize / 2) / q0 as usize;
        for t in [15, 16] {
            let est = combined(t);
            test!(est, log(error / 2), log(smooth + energy / 4));
            test!(est, log(error / 2), log(smooth + energy / 8));
            test!(est, log(error), log(smooth + energy / 8));
            test!(est, log(error), log(smooth + energy / 2));
            test!(est, log(energy), log(smooth + grad / 8));
            test!(est, level, log(smooth + grad / 8));
            test!(est, level, log(smooth + error / 4));
            test!(est, level, log(smooth + grad / 16));
        }
        debug_assert_eq!(index, COUNT);
    }
    states.map(Test::bytes)
}

pub fn run(args: &[String]) -> Result<(), String> {
    let windows = if args[0] == "all" {
        (0..WINDOWS.len()).collect::<Vec<_>>()
    } else {
        vec![args[0].parse::<usize>().ok().filter(|&i| i < WINDOWS.len()).ok_or("Ventana incorrecta")?]
    };
    let mut results = vec![[[0.; COUNT]; 3]; WINDOWS.len()];
    for (i, path) in args[1..].iter().enumerate() {
        let src = std::fs::read(path).map_err(|e| e.to_string())?;
        let f = crate::jpeg::parse(&src).ok_or("Imagen no compatible")?.frame;
        if f.comps.len() != 3 {
            return Err("Se necesitan tres planos".into());
        }
        for (c, p) in f.comps.iter().enumerate() {
            for &w in &windows {
                let data = trial(p, &f.qt[p.tq], w);
                for j in 0..COUNT {
                    results[w][c][j] += data[j];
                }
            }
        }
        println!("{} JPEG", i + 1);
    }
    for (k, reference) in results[windows[0]].iter().enumerate() {
        let mut modes = Vec::new();
        for &w in &windows {
            let scores = &results[w][k];
            for j in 1..COUNT {
                modes.push((w, OPTIONS[j], scores[j] - scores[0]));
            }
        }
        modes.sort_by(|a, b| a.2.total_cmp(&b.2));
        println!("Plano {k} · {:.0} bytes de DC de referencia", reference[0]);
        for (w, name, delta) in modes {
            println!("{w} {name:20} {delta:+.0}");
        }
    }
    Ok(())
}
