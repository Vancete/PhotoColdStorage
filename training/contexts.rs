//! Estima el coste de alternativas para los AC de la ruta rápida.
//! Comparte la partición de símbolos, la normalización y el coste de tablas
//! con el motor. Los coeficientes DC y la cabecera se mantienen constantes.
use super::{edge, symbol, Component, Table, FREQ, INV, N, TABLES, TOTAL};

const LABELS: &[&str] = &[
    "actual",
    "energia",
    "actividad",
    "posicion",
    "bandas",
    "vecinos",
    "vecinos_abs",
    "eje",
    "eje4",
    "eje_cb",
    "direccion",
    "direccion_abs",
    "tono_y_actividad",
    "tono_y_vecinos",
    "energía_y_vecinos",
    "ahorro",
    "mediana",
    "cero",
    "ceros",
    "rápida",
    "anterior",
    "fila",
    "cruz",
    "simetría",
    "otra_energia",
    "otra_tono",
    "otra_muestra",
    "tono_vecino",
    "local",
    "media",
    "ruido",
    "redondeo",
];
const ADVANCED: &[&str] = &[
    "actual",
    "región",
    "tonos",
    "vecinos",
    "vecinos_ruido",
    "textura",
    "textura_rápida",
    "grano",
    "ejes",
    "eje_corto",
    "eje_largo",
    "eje_neutro",
    "eje_predictor",
    "eje_mixto",
    "eje_y_textura",
    "eje_y_tono",
    "peso_1",
    "peso_2",
    "peso_3",
    "peso_4",
    "peso_5",
    "peso_6",
    "peso_7",
    "binario",
    "cero_simple",
    "cero_eje",
    "cero_escala",
    "cero_escalar",
    "cero_actividad",
    "cero_cruz",
    "cero_ajuste",
    "cero_preciso",
];
const FOCUS: &[&str] = &[
    "actual",
    "todos",
    "poco",
    "mucho",
    "muy_liso",
    "suma_vecinos",
    "suma_cruz",
    "vecinos_escala",
    "eje_ancho",
    "eje_corto",
    "interior",
    "energia_pura",
    "fino",
    "eje_exterior",
    "outliers",
    "saturado",
    "cero_actividad",
    "radio_doble",
    "radio_normal",
    "radio_mitad",
    "radio_cuarto",
    "radio_fuerte",
    "actividad_fina",
    "actividad_escala",
    "mezcla",
    "cero_ext",
    "cero_base",
    "cero_vecino",
    "cero_tono",
    "cero_cruz",
    "vecinos_cb",
    "otro_color",
];
const SIZE: usize = LABELS.len();
pub(super) struct Test(Vec<Table>);
impl Test {
    pub(super) fn dc() -> Self {
        Self(vec![[0; N]; 128])
    }
    fn new() -> Self {
        Self(vec![[0; N]; TABLES])
    }
    #[inline(always)]
    pub(super) fn add(&mut self, k: usize, sub: usize, scale: usize, value: i32) {
        let s = symbol(value).0 as usize;
        self.0[k * 128 + (sub & 7) * 16 + scale.min(15)][s] += 1
    }
    pub(super) fn bytes(self) -> f64 {
        let mut bits = 0.;
        let mut head = Vec::with_capacity(self.0.len() * N * 2);
        for row in self.0 {
            let n = row.iter().sum::<u32>();
            let mut freq = row;
            if n > 0 {
                let main = (0..N).max_by_key(|&j| row[j]).unwrap();
                for f in &mut freq {
                    if *f > 0 {
                        *f = ((*f as u64 * TOTAL as u64 + n as u64 / 2) / n as u64).max(1) as u32;
                    }
                }
                freq[main] = freq[main] + TOTAL - freq.iter().sum::<u32>();
                for i in 0..N {
                    if row[i] > 0 {
                        let tail = if i < 15 { 0. } else { (i - 11) as f64 };
                        bits += row[i] as f64 * ((TOTAL as f64 / freq[i] as f64).log2() + tail);
                    }
                }
            }
            for f in freq {
                head.extend((f as u16).to_le_bytes());
            }
        }
        let header = zstd::bulk::compress(&head, 3).unwrap();
        bits / 8. + header.len() as f64
    }
}

fn scale(sum: usize, k: usize) -> usize {
    let avg = 1 + ((sum * INV[k]) >> 12);
    ((((avg as f32).to_bits() >> 22) - 254) as usize).min(15)
}
fn sub(v: i32) -> usize {
    (v + 4).clamp(0, 7) as usize
}
fn band(v: usize) -> usize {
    (v + 1).ilog2().min(7) as usize
}

fn trial(p: &Component, old: &[Component], qt: &[u16; 64], stride: usize) -> [f64; SIZE] {
    let experiments = std::env::var("ASTRA_CONTEXTS").unwrap_or_default();
    let advanced = experiments == "advanced";
    let focus = experiments == "focus";
    let mut group: [Test; SIZE] = std::array::from_fn(|_| Test::new());
    let w = p.bw;
    let peer = old.get(1).filter(|c| c.bw == w && c.bh == p.bh);
    let luma = old.first().filter(|c| c.bw == 2 * w && c.bh == p.bh);
    let mut strength = vec![0usize; w];
    let mut previous = 0;
    for block in 0..w * p.bh {
        let c = block % w;
        let y = block / w;
        let i = block * 64;
        let b = &p.coefs[i..i + 64];
        let init = (strength[c] + previous + 16) >> 5;
        let above = strength[c];
        strength[c] = FREQ.iter().take(63).map(|&j| b[j].unsigned_abs().min(12) as usize).sum();
        let activity = (above + previous) >> 1;
        previous = strength[c];
        if y % stride != stride / 2 {
            continue;
        }
        let adj = |offset: usize| &p.coefs[(block - offset) * 64..(block - offset + 1) * 64];
        let zero = &[0i16; 64][..];
        let l = if c != 0 {
            adj(1)
        } else if y > 0 {
            adj(w)
        } else {
            zero
        };
        let u = if y != 0 { adj(w) } else { l };
        let ul = if y != 0 && c != 0 { adj(w + 1) } else { u };
        let med = (l[0] as i32 + u[0] as i32 - ul[0] as i32).clamp(l[0].min(u[0]) as i32, l[0].max(u[0]) as i32);
        let reference = luma.map(|r| &r.coefs[i * 2..i * 2 + 128]);
        let lum = reference.map_or(med * qt[0] as i32, |r| r[0] as i32);
        let tone = ((lum + 1024) >> 8).clamp(0, 7) as usize;
        let cb = peer.map(|r| &r.coefs[i..i + 64]);
        let other = reference.map_or(activity, |r| {
            r[1..64].iter().chain(&r[65..128]).map(|v| v.unsigned_abs().min(12) as usize).sum::<usize>() / 2
        });
        let mut sum = init;
        let mut nz = 0;
        let mut capped = init;
        let mut moving = init;
        let mut last = 0i32;
        let mut blocks = [0; 64];
        for (f, &i) in FREQ.iter().take(63).enumerate() {
            let k = f + 1;
            let col = i % 8;
            let row = i / 8;
            let value = b[i] as i32;
            let sib = cb.map_or(tone, |o| (3 + o[i].clamp(-3, 3)) as usize);
            let mut original = sib;
            let mut offset = 0;
            let mut pred = 0;
            let axis = f >= 49 && c > 0 && y > 0;
            if axis {
                let (d, base) =
                    if i < 8 { (edge::<8>(u, b, qt, i), u[i] as i32) } else { (edge::<1>(l, b, qt, i), l[i] as i32) };
                pred = base + ((d * 181) >> 7) / qt[i].max(1) as i32;
                if old.is_empty() {
                    offset = (pred + 5).div_euclid(10).clamp(-2048, 2048);
                } else if cb.is_none() {
                    original = sub(pred);
                }
            }
            let v = value - offset;
            let avg = scale(sum, k);
            let nsum = l[i] as i32 + u[i] as i32;
            let nabs = l[i].unsigned_abs() as usize + u[i].unsigned_abs() as usize;
            let direct = (if col % 2 == 0 { l[i] as i32 } else { -(l[i] as i32) })
                + (if row % 2 == 0 { u[i] as i32 } else { -(u[i] as i32) });
            let near = if col < row { u[i] } else { l[i] } as i32;
            let cross = if row > 0 { blocks[i - 8] } else { 0 } + if col > 0 { blocks[i - 1] } else { 0 };
            let refvalue = reference.map_or(nsum, |r| r[i] as i32 + r[i + 64] as i32);
            let scaled = (avg + band(activity) * 2) / 2;
            let mut j = 0;
            macro_rules! test {
                ($sub:expr,$scale:expr,$v:expr) => {{
                    group[j].add(k, $sub, $scale, $v);
                    j += 1
                }};
            }
            if focus {
                let ct = band(nabs + cross);
                let reg = if axis { sub(pred / 4) } else { ct };
                let t = if axis { sub(pred / 8) } else { ct };
                let smooth = scale(sum + activity / 8, k);
                let current = sum - init;
                let smooth2 = scale(sum + activity / 4, k);
                let full = if axis { sub(pred) } else { original };
                let alt = band(current + activity / 2) * 2;
                let power = |s: usize| ((((1 + s) as f32).to_bits() >> 22) as usize - 254).min(15);
                let small = power(2 * current + activity);
                let fine = power(2 * current + activity / 2);
                let mix = if axis { sub(pred / 2) } else { original };
                let merged = if original == 3 {
                    if axis {
                        sub(pred) / 2
                    } else {
                        band(cross + nabs).min(3)
                    }
                } else if original < 3 {
                    4 + usize::from(original < 2)
                } else {
                    6 + usize::from(original > 4)
                };
                test!(original, avg, v);
                test!(ct, smooth, v);
                test!(ct, scale(sum + activity / 16, k), v);
                test!(ct, smooth2, v);
                test!(ct, scale(sum + activity / 2, k), v);
                test!(band(nabs * 2 + cross), smooth, v);
                test!(band(nabs + cross * 2), smooth, v);
                test!(power(nabs + cross).min(7), smooth, v);
                test!(t, smooth, v);
                test!(reg, smooth2, v);
                test!(if f >= 49 { original } else { ct }, smooth, v);
                test!(band(activity / 4), smooth, v);
                test!(ct, scale(capped + activity / 8, k), v);
                test!(if axis { sub(pred / 2) } else { ct }, smooth2, v);
                test!(ct, scale(2 * current + activity / 4, k), v);
                test!(ct, scale(2 * current + activity / 2, k), v);
                test!(original, alt, v);
                test!(original, power(2 * current + activity * 2), v);
                test!(original, small, v);
                test!(original, fine, v);
                test!(original, power(2 * current + activity / 4), v);
                test!(original, power(4 * current + activity), v);
                test!(original, power(4 * current + activity * 2), v);
                test!(original, power(current + activity / 2), v);
                test!(mix, alt, v);
                test!(full, alt, v);
                test!(mix, small, v);
                test!(merged, small, v);
                test!(merged, fine, v);
                test!(original, scale(capped * 3 + activity / 2, k), v);
                test!(merged, smooth2, v);
                test!(merged, scale(capped * 3 + activity / 2, k), v);
            } else if advanced {
                let ct = band(nabs + cross);
                let reg = if axis { sub(pred / 4) } else { ct };
                let t = if axis { sub(pred / 4) } else { original };
                let m = if axis { sub(pred) } else { original };
                let smooth = scale(sum + activity / 8, k);
                let current = sum - init;
                let bell = band(nabs * 2 + cross);
                let alt = band(current + activity / 2) * 2;
                let q = (4 * (current + 1) + activity) >> 1;
                let group0 = scale((current + 1) * 4 + activity / 2, k);
                let sum4 = scale(capped * 3 + activity / 2, k);
                let q1 = ((8 * current + activity + 1) as f32).to_bits() >> 22;
                let q1 = (q1 as usize - 254).min(15);
                test!(original, avg, v);
                test!(ct, avg, v);
                test!(if axis { sub(pred / 4) } else { tone / 2 }, avg, v);
                test!(bell, avg, v);
                test!(ct, smooth, v);
                test!(reg, avg, v);
                test!(reg, smooth, v);
                test!(reg, scale(sum + activity / 4, k), v);
                test!(m, avg, v);
                test!(if axis { sub(pred / 2) } else { original }, smooth, v);
                test!(if axis { sub(pred / 8) } else { original }, smooth, v);
                test!(if axis { sub(pred / 4) } else { original }, smooth, value);
                test!(t, smooth, v);
                test!(if axis { sub(pred) } else { ct }, avg, v);
                test!(if axis { sub(pred / 2) } else { ct }, avg, v);
                test!(
                    if axis { sub(pred / 4) } else { ct },
                    avg,
                    if axis { value - (pred + 4).div_euclid(8) } else { v }
                );
                test!(original, scale(sum + activity / 16, k), v);
                test!(original, smooth, v);
                test!(original, scale(sum + activity / 4, k), v);
                test!(original, scale(sum + activity / 2, k), v);
                test!(original, scale(capped + activity / 8, k), v);
                test!(original, scale(current * 2 + activity / 4, k), v);
                test!(original, scale(current * 2 + activity / 2, k), v);
                test!(original, scale(3 * nz + activity / 4, k), v);
                test!(original, scaled, v);
                test!(m, scaled, v);
                test!(original, group0, v);
                test!(original, scale(q, k), v);
                test!(original, alt, v);
                test!(original, sum4, v);
                test!(m, q1, v);
                test!(original, q1, v);
            } else {
                test!(original, avg, v);
                test!(band(activity / 4), avg, v);
                test!(band(cross), avg, v);
                test!(original, scale(sum + init, k), v);
                test!(original, scale(capped, k), v);
                test!(sub(nsum), avg, v);
                test!(nabs.min(7), avg, v);
                test!(if axis { sub(pred) } else { original }, avg, value);
                test!(if axis { sub(pred / 4) } else { original }, avg, v);
                test!(if axis && cb.is_some() { sub(pred) } else { original }, avg, v);
                test!(sub(direct), avg, v);
                test!(sub(near), avg, v);
                test!((original / 2) * 2 + (cross > 0) as usize, avg, v);
                test!((original / 2) * 2 + (nabs > 0) as usize, avg, v);
                test!(band(nabs + cross), avg, v);
                test!(if f > 30 { 0 } else { original }, avg, v);
                test!(if f > 20 { original >> 1 } else { original }, avg, v);
                test!(original, scale(sum - init, k), v);
                test!(original, scale(nz * 3 + init, k), v);
                test!(original, scale(moving, 9.min(k)), v);
                test!(sub(last), avg, v);
                test!(sub(if col >= row { l[i] } else { u[i] } as i32), avg, v);
                test!(cross.min(7), avg, v);
                test!(sub((direct + 1) >> 1), avg, v);
                test!(band(other / 4), avg, v);
                test!(tone, avg, v);
                test!(sub(refvalue), avg, v);
                test!(if f < 20 { original } else { sub(direct) }, avg, v);
                test!(original, scale(sum + cross.min(20) * 3, k), v);
                test!(original, scaled, v);
                test!(original, scale(sum + activity / 8, k), v);
                test!(original, scale(sum * 2 + 1, k), v);
            }
            debug_assert_eq!(j, SIZE);
            let magnitude = value.unsigned_abs() as usize;
            blocks[i] = magnitude;
            sum += magnitude.min(12);
            capped += magnitude.min(4);
            moving = moving - (moving >> 3) + magnitude.min(12);
            nz += (value != 0) as usize;
            last = value;
        }
    }
    group.map(Test::bytes)
}
pub fn run(args: &[String]) -> Result<(), String> {
    let stride: usize = args[0].parse().map_err(|_| "Usa un salto de filas entero")?;
    let names = match std::env::var("ASTRA_CONTEXTS").ok().as_deref() {
        Some("advanced") => ADVANCED,
        Some("focus") => FOCUS,
        _ => LABELS,
    };
    assert_eq!(names.len(), SIZE);
    let mut scores = [[0.; SIZE]; 3];
    for (i, path) in args[1..].iter().enumerate() {
        let src = std::fs::read(path).map_err(|e| e.to_string())?;
        let f = crate::jpeg::parse(&src).ok_or("Imagen no compatible")?.frame;
        if f.comps.len() != 3 || stride == 0 {
            return Err("Faltan planos o salto incorrecto".into());
        }
        for (k, c) in f.comps.iter().enumerate() {
            let row = trial(c, &f.comps[..k], &f.qt[c.tq], stride);
            for j in 0..SIZE {
                scores[k][j] += row[j];
            }
        }
        println!("{} JPEG", i + 1);
    }
    for (k, score) in scores.iter().enumerate() {
        let mut sorted: Vec<_> = (0..SIZE).collect();
        sorted.sort_by(|&a, &b| score[a].total_cmp(&score[b]));
        println!("Plano {k} · {:.0} bytes de AC de referencia", score[0]);
        for i in sorted {
            println!("{:22} {:+.0}", names[i], score[i] - score[0]);
        }
    }
    Ok(())
}
