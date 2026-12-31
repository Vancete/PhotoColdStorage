//! Red neuronal que predice la distribucion de cada coeficiente DCT.
//!
//! tronco: contexto (bloques vecinos ya decodificados) -> vector A por bloque
//! cabezal autorregresivo: para k=0..63 combina A con los coeficientes 0..k-1 del propio bloque
//! y produce una mezcla de logisticas para el coeficiente k.

use crate::ac::{Coder, Decoder, Encoder};
use crate::simd::{self, Isa, PANEL};
use std::collections::HashMap;

pub struct Mat {
    pub ni: usize,
    pub no: usize,
    /// no redondeado a multiplo de PANEL
    pub ns: usize,
    w: Vec<f32>,
    b: Vec<f32>,
    fixed: Option<crate::fixed::Dense>,
}

impl Mat {
    /// `w` por filas de entrada: w[i*no+o].
    fn new(ni: usize, no: usize, w: &[f32], b: &[f32]) -> Mat {
        let ns = no.div_ceil(PANEL) * PANEL;
        let mut p = vec![0.0; ns * ni];
        for i in 0..ni {
            for o in 0..no {
                p[(o / PANEL) * ni * PANEL + i * PANEL + o % PANEL] = w[i * no + o];
            }
        }
        let mut bb = b.to_vec();
        bb.resize(ns, 0.0);
        Mat { ni, no, ns, w: p, b: bb, fixed: None }
    }
    fn output(ni: usize, no: usize, w: &[f32], bias: &[f32]) -> Mat {
        if no > 16 {
            return Self::new(ni, no, w, bias);
        }
        let mut packed = vec![0.; ni * 16];
        for i in 0..ni {
            packed[16 * i..16 * i + no].copy_from_slice(&w[no * i..no * i + no]);
        }
        let mut b = bias.to_vec();
        b.resize(16, 0.);
        Mat { ni, no, ns: 16, w: packed, b, fixed: None }
    }
    fn quantize(&mut self) {
        if self.fixed.is_none() {
            self.fixed = Some(crate::fixed::Dense::new(self.ni, self.ns, &self.w));
            // No conservar también la matriz de flotantes en las capas
            // que ya tienen su representación entera definitiva.
            self.w = Vec::new();
        }
    }
    fn wide(&self, isa: Isa, n: usize, x: &[f32], xs: usize, y: &mut Vec<f32>, tmp: &mut crate::fixed::Scratch) {
        if let Some(q) = &self.fixed {
            y.resize(n * self.ns, 0.);
            q.run(isa, n, x, xs, &self.b, y, tmp);
        } else {
            self.run(isa, n, x, xs, y)
        }
    }
    /// y (paso ns) = b + x*w
    fn run(&self, isa: Isa, n: usize, x: &[f32], xs: usize, y: &mut Vec<f32>) {
        if self.ns == 16 {
            assert_eq!(xs, self.ni);
            y.resize(16 * n, 0.);
            simd::output(isa, n, self.ni, x, &self.w, &self.b, y);
            return;
        }
        y.clear();
        for _ in 0..n {
            y.extend_from_slice(&self.b);
        }
        simd::gemm(isa, n, self.ni, self.no, x, xs, &self.w, y, self.ns);
    }
}

// redondeadas asi en el formato: no se cambian por las de la biblioteca
#[allow(clippy::approx_constant)]
const OCT: [f32; 8] = [1.0, 1.090_507_7, 1.189_207_1, 1.296_839_6, 1.414_213_5, 1.542_210_8, 1.681_792_9, 1.834_008_1];
/// Paso de cuantizacion codificado en un byte (0 = fila nula).
fn scale(e: u8) -> f32 {
    if e == 0 {
        0.0
    } else {
        OCT[e as usize & 7] * f32::from_bits(((e as u32 >> 3) + 127 - 22) << 23)
    }
}

/// Simbolos con signo en [-127, 127]: arbol binario adaptativo de orden 0.
struct Sym([(u16, u16); 256]);
impl Sym {
    fn new() -> Sym {
        Sym([(32768, 32768); 256])
    }
    fn code<C: Coder>(&mut self, co: &mut C, v: i32) -> i32 {
        let u = (v + 128) as u32;
        let mut n = 1usize;
        for i in (0..8).rev() {
            let s = &mut self.0[n];
            let bit = co.code(u >> i & 1, ((s.0 as u32 + s.1 as u32) / 2).clamp(32, 65504));
            let t = if bit != 0 { 65535i32 } else { 0 };
            *s = ((s.0 as i32 + ((t - s.0 as i32) >> 6)) as u16, (s.1 as i32 + ((t - s.1 as i32) >> 9)) as u16);
            n = n * 2 + bit as usize;
        }
        n as i32 - 256 - 128
    }
}

/// Convierte tensores f32 al formato compacto. `c` = paso relativo a la desviacion tipica de cada fila.
pub fn pack(t: &[u8], c: f32) -> Option<Vec<u8>> {
    let t = Tensors::parse(t)?;
    let mut names: Vec<_> = t.0.keys().collect();
    names.sort();
    // Las redes de 8 bits ya vienen cuantizadas. Sus escalas se guardan sin tocar.
    let exact = names.iter().any(|n| n.ends_with(".q"));
    // La red ligera se abre al extraer una sola foto y prima que cargue deprisa.
    let quick = names.iter().any(|n| n.ends_with(".groups"));
    let mut o = (names.len() as u32).to_le_bytes().to_vec();
    for n in names {
        let (d, v) = &t.0[n];
        o.push(n.len() as u8);
        o.extend(n.as_bytes());
        o.push(d.len() as u8);
        d.iter().for_each(|&x| o.extend((x as u32).to_le_bytes()));
        if v.len() < 4096 && !quick || exact && !n.ends_with(".q") {
            o.push(0);
            v.iter().for_each(|x| o.extend(x.to_le_bytes()));
            continue;
        }
        if n.ends_with(".q") && quick {
            o.push(3);
            let bytes: Option<Vec<u8>> =
                v.iter().map(|x| (x.abs() <= 128. && x.fract() == 0.).then_some(*x as i8 as u8)).collect();
            let b = zstd::bulk::compress(&bytes?, 19).ok()?;
            o.extend((b.len() as u32).to_le_bytes());
            o.extend(b);
            continue;
        }
        if n.ends_with(".q") {
            // Pesos ya enteros: se guardan sin otra cuantización.
            o.push(2);
            let mut e = Encoder::new();
            let mut md = Sym::new();
            for &x in v {
                if x.abs() > 127. || x.fract() != 0. {
                    return None;
                }
                md.code(&mut e, x as i32);
            }
            let b = e.finish();
            o.extend((b.len() as u32).to_le_bytes());
            o.extend(b);
            continue;
        }
        o.push(1);
        let row = *d.last()?;
        let mut e = Encoder::new();
        let mut md = Sym::new();
        let mut sc = vec![];
        for r in v.chunks_exact(row) {
            let rms = (r.iter().map(|x| x * x).sum::<f32>() / row as f32).sqrt();
            let mx = r.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            let step = (rms * c).max(mx / 127.0);
            let q = if mx == 0.0 { 0 } else { (((step.log2() + 22.0) * 8.0).ceil()).clamp(1.0, 255.0) as u8 };
            sc.push(q);
            if q > 0 {
                r.iter().for_each(|x| {
                    md.code(&mut e, (x / scale(q)).round().clamp(-127.0, 127.0) as i32);
                });
            }
        }
        o.extend(&sc);
        let b = e.finish();
        o.extend((b.len() as u32).to_le_bytes());
        o.extend(b);
    }
    Some(o)
}

pub struct Tensors(pub HashMap<String, (Vec<usize>, Vec<f32>)>);

impl Tensors {
    /// Formato: u32 n; por tensor: u8 len, nombre, u8 ndim, u32 dims.., u8 tipo (0=f32, 1=entero cuantizado, 2=entero, 3=entero con zstd), datos.
    pub fn parse(b: &[u8]) -> Option<Tensors> {
        let mut i = 0;
        let mut take = |n: usize| {
            let r = b.get(i..i + n);
            i += n;
            r
        };
        let u32_ = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap()) as usize;
        let n = u32_(take(4)?);
        let mut m = HashMap::new();
        for _ in 0..n {
            let l = take(1)?[0] as usize;
            let name = String::from_utf8(take(l)?.to_vec()).ok()?;
            let nd = take(1)?[0] as usize;
            let mut dims = vec![];
            for _ in 0..nd {
                dims.push(u32_(take(4)?));
            }
            let total: usize = dims.iter().product();
            if total > 1 << 28 {
                return None;
            }
            let ty = take(1)?[0];
            let v = match ty {
                0 => take(total * 4)?.as_chunks::<4>().0.iter().copied().map(f32::from_le_bytes).collect(),
                // enteros con codificacion aritmetica y escala por fila 2^((e-160)/8)
                1 => {
                    let row = (*dims.last()?).max(1);
                    let sc: Vec<f32> = take(total / row)?.iter().map(|&e| scale(e)).collect();
                    let n = u32_(take(4)?);
                    let mut d = Decoder::new(take(n)?);
                    let mut md = Sym::new();
                    (0..total)
                        .map(|j| if sc[j / row] == 0.0 { 0.0 } else { md.code(&mut d, 0) as f32 * sc[j / row] })
                        .collect()
                }
                2 => {
                    let n = u32_(take(4)?);
                    let mut d = Decoder::new(take(n)?);
                    let mut md = Sym::new();
                    (0..total).map(|_| md.code(&mut d, 0) as f32).collect()
                }
                3 => {
                    let n = u32_(take(4)?);
                    let b = crate::fallback::unzip(take(n)?, total).ok().filter(|b| b.len() == total)?;
                    b.into_iter().map(|x| f32::from(x as i8)).collect()
                }
                _ => return None,
            };
            m.insert(name, (dims, v));
        }
        Some(Tensors(m))
    }
    fn get(&self, n: &str) -> Option<(&[usize], &[f32])> {
        self.0.get(n).map(|(d, v)| (&d[..], &v[..]))
    }
}

pub const K: usize = 4;
/// Salidas por coeficiente: K pesos, K medias, K log-escalas (+ 1 ganancia de huella si existe).
pub struct Net {
    pub nin: usize,
    pub h: usize,
    pub a: usize,
    /// (plano, dy, dx) de cada bloque de contexto. plano 0 = propio, 1.. = planos ya decodificados
    pub ctx: Vec<(usize, i32, i32)>,
    pub sig: [f32; 64],
    /// La entrada incluye la clase de submuestreo (red generica).
    pub phase: bool,
    pub stat: bool,
    /// Huella del sensor: numero de acumuladores, su olvido y la escala por frecuencia.
    pub nf: usize,
    pub dec: Vec<f32>,
    pub fsig: Vec<f32>,
    inp: Mat,
    res: Vec<(Mat, Mat)>,
    to_a: Mat,
    ar: Vec<Mat>,
    g1: Vec<f32>,
    e1: Vec<f32>,
    mid: Vec<Mat>,
    e2: Vec<f32>,
    out: Vec<Mat>,
}

#[derive(Default)]
pub struct Work {
    scratch: crate::fixed::Scratch,
    h: Vec<f32>,
    t: Vec<f32>,
    u: Vec<f32>,
    pub av: Vec<f32>,
    z: Vec<f32>,
    m: Vec<f32>,
    pub out: Vec<f32>,
}

impl Net {
    pub fn from_tensors(t: &Tensors, pre: &str) -> Option<Net> {
        let g = |n: &str| t.get(&format!("{pre}{n}"));
        let mat = |w: &str, b: &str| -> Option<Mat> {
            let (d, wv) = g(w)?;
            let (_, bv) = g(b)?;
            Some(Mat::new(d[0], d[1], wv, bv))
        };
        let (cd, cv) = g("ctx")?;
        let ctx: Vec<_> =
            (0..cd[0]).map(|i| (cv[i * 3] as usize, cv[i * 3 + 1] as i32, cv[i * 3 + 2] as i32)).collect();
        let inp = mat("inp.w", "inp.b")?;
        let mut res = vec![];
        while let Some(m1) = mat(&format!("res{}.0.w", res.len()), &format!("res{}.0.b", res.len())) {
            let m2 = mat(&format!("res{}.1.w", res.len()), &format!("res{}.1.b", res.len()))?;
            res.push((m1, m2));
        }
        let to_a = mat("toA.w", "toA.b")?;
        let a = to_a.no;
        if a % PANEL != 0 {
            return None;
        }
        let mut mid = vec![];
        while let Some(m) = mat(&format!("mid{}.w", mid.len()), &format!("mid{}.b", mid.len())) {
            mid.push(m);
        }
        // ar: [63*3 (intercalado j*3+f), 64, A]
        let (_, arw) = g("ar")?;
        let ar = (0..64)
            .map(|k| {
                let mut w = vec![0.0; 3 * k * a];
                for i in 0..3 * k {
                    w[i * a..(i + 1) * a].copy_from_slice(&arw[(i * 64 + k) * a..(i * 64 + k + 1) * a]);
                }
                Mat::new(3 * k, a, &w, &vec![0.0; a])
            })
            .collect();
        let (od, ow) = g("out")?;
        let no = od[2];
        let (_, ob) = g("ob")?;
        let out =
            (0..64).map(|k| Mat::output(a, no, &ow[k * a * no..(k + 1) * a * no], &ob[k * no..(k + 1) * no])).collect();
        let (_, fl) = g("flags")?;
        Some(Net {
            nin: inp.ni,
            h: inp.no,
            a,
            ctx,
            sig: g("sig")?.1.try_into().ok()?,
            phase: fl[0] != 0.0,
            stat: fl[1] != 0.0,
            nf: fl.get(2).map_or(0, |&x| x as usize),
            dec: g("dec").map_or(vec![], |x| x.1.to_vec()),
            fsig: g("fsig").map_or(vec![1.0; 64], |x| x.1.to_vec()),
            inp,
            res,
            to_a,
            ar,
            g1: g("g1")?.1.to_vec(),
            e1: g("e1")?.1.to_vec(),
            mid,
            e2: g("e2")?.1.to_vec(),
            out,
        })
    }
    pub fn quantize(&mut self) {
        self.inp.quantize();
        for (one, two) in &mut self.res {
            one.quantize();
            two.quantize();
        }
        self.to_a.quantize();
    }
    pub fn quantize_head(&mut self, ar: bool, mid: bool) {
        if ar {
            for m in &mut self.ar[1..] {
                m.quantize();
            }
        }
        if mid {
            for m in &mut self.mid {
                m.quantize();
            }
        }
    }
    pub fn integer_features(&self) -> bool {
        self.ar[1].fixed.is_some()
    }

    /// x: n filas de nin entradas -> w.av
    pub fn trunk(&self, isa: Isa, n: usize, x: &[f32], w: &mut Work) {
        self.inp.wide(isa, n, x, self.nin, &mut w.h, &mut w.scratch);
        simd::silu(isa, &mut w.h);
        for (m1, m2) in &self.res {
            m1.wide(isa, n, &w.h, self.inp.ns, &mut w.t, &mut w.scratch);
            simd::silu(isa, &mut w.t);
            m2.wide(isa, n, &w.t, m1.ns, &mut w.u, &mut w.scratch);
            for (h, u) in w.h.iter_mut().zip(&w.u) {
                *h += u;
            }
        }
        self.to_a.wide(isa, n, &w.h, self.inp.ns, &mut w.av, &mut w.scratch);
    }
    /// Paso k: feat = n filas de 192 (u,v,|v| intercalados) -> w.out (paso out_stride)
    pub fn step(&self, isa: Isa, n: usize, k: usize, feat: &[f32], short: &[i16], w: &mut Work) {
        let a = self.a;
        // El coeficiente cero carece de entradas previas y su matriz no se cuantiza.
        if let Some(q) = &self.ar[k].fixed {
            w.z.resize(n * a, 0.);
            q.known(isa, n, short, &w.av[..n * a], &mut w.z, &mut w.scratch);
        } else {
            w.z.clear();
            w.z.extend_from_slice(&w.av[..n * a]);
            if k > 0 {
                simd::gemm(isa, n, 3 * k, a, feat, 192, &self.ar[k].w, &mut w.z, a);
            }
        }
        let (g, e) = (&self.g1[k * a..(k + 1) * a], &self.e1[k * a..(k + 1) * a]);
        simd::activate(isa, &mut w.z, g, e);
        for (i, m) in self.mid.iter().enumerate() {
            m.wide(isa, n, &w.z, a, &mut w.m, &mut w.scratch);
            let e = &self.e2[(i * 64 + k) * a..(i * 64 + k + 1) * a];
            simd::residual(isa, &mut w.z, &w.m, e);
        }
        self.out[k].run(isa, n, &w.z, a, &mut w.out);
    }
    pub fn out_stride(&self) -> usize {
        self.out[0].ns
    }
}
