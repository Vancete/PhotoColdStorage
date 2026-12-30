//! Ajuste robusto de una estimación de la media del bloque a partir de
//! los bordes. No exporta coeficientes ni pares de muestras.
use super::Component;
type Row = [f64; 9];

fn gather(samples: &mut Vec<Row>, p: &Component, q: &[u16; 64]) {
    let w = p.bw;
    let block = |i: usize| &p.coefs[64 * i..64 * i + 64];
    let step = q[0].max(1) as f64;
    for k in (w + 1..w * p.bh).step_by(29) {
        if k % w == 0 {
            continue;
        }
        let (b, left, up, corner) = (block(k), block(k - 1), block(k - w), block(k - 1 - w));
        let (l, u, c) = (left[0] as f64, up[0] as f64, corner[0] as f64);
        let med = (l + u - c).clamp(l.min(u), l.max(u));
        let mut row = [0.; 9];
        row[8] = b[0] as f64 - med;
        row[0] = l + u - 2. * med;
        for i in 1..8 {
            let sign = if i % 2 == 0 { 1. } else { -1. };
            let x = (sign * left[i] as f64 - b[i] as f64) * q[i] as f64;
            let y = (sign * up[8 * i] as f64 - b[8 * i] as f64) * q[8 * i] as f64;
            row[i] = (x + y) / step;
        }
        samples.push(row);
    }
}

fn estimate(data: &[Row], old: [f64; 8], mode: &str) -> [f64; 8] {
    let mut gram = [[0f64; 9]; 8];
    for row in data {
        let error = (row[8] - old.iter().zip(row).map(|(a, b)| a * b).sum::<f64>()).abs();
        let weight = match mode {
            "l1" => 1. / (1. + error),
            "lap" => 1. / (4. + error * error),
            "sharp" => 1. / (1. + error * error),
            _ => 1.,
        };
        for i in 0..8 {
            let x = row[i] * weight;
            for k in i..=8 {
                gram[i][k] += x * row[k];
            }
        }
    }
    // Completar la mitad inferior por simetría y regularizar la diagonal.
    for i in 0..gram.len() {
        let (before, tail) = gram.split_at_mut(i);
        let row = &mut tail[0];
        row[i] += 1.;
        for (value, previous) in row[..i].iter_mut().zip(before.iter()) {
            *value = previous[i];
        }
    }
    for i in 0..gram.len() {
        let divisor = gram[i][i];
        for value in &mut gram[i][i..] {
            *value /= divisor;
        }
        let pivot = gram[i];
        for (j, row) in gram.iter_mut().enumerate() {
            if i == j {
                continue;
            }
            let rate = row[i];
            for (value, &x) in row[i..].iter_mut().zip(&pivot[i..]) {
                *value -= x * rate;
            }
        }
    }
    gram.map(|r| r[8])
}

pub fn run(args: &[String]) -> Result<(), String> {
    let mut samples = [vec![], vec![], vec![]];
    for path in args {
        let src = std::fs::read(path).map_err(|e| e.to_string())?;
        let f = crate::jpeg::parse(&src).ok_or("Imagen no compatible")?.frame;
        if f.comps.len() != 3 {
            return Err("Se necesitan tres componentes".into());
        }
        for (c, p) in f.comps.iter().enumerate() {
            gather(&mut samples[c], p, &f.qt[p.tq]);
        }
    }
    for (c, rows) in samples.iter().enumerate() {
        println!("Plano {c} · {} muestras", rows.len());
        let mut fit = [0.; 8];
        for mode in ["l2", "l1", "lap", "sharp"] {
            for _ in 0..if mode == "l2" { 1 } else { 15 } {
                fit = estimate(rows, fit, mode);
            }
            let weights = fit.map(|v| (v * 128.).round() as i32);
            let mut relative = fit.map(|v| (v / fit[0] * 128.).round() as i32);
            relative[0] = (fit[0] * 64.).round() as i32;
            println!("{mode:5} · escala 128 {weights:?} · mezcla/64 y ventana/128 {relative:?}");
        }
    }
    Ok(())
}
