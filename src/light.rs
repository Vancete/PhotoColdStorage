//! Red ligera de Rápida. Cada foto es independiente y se divide en franjas horizontales que
//! tampoco dependen entre sí, de modo que una sola foto se puede abrir con varios hilos.
//!
//! La red ve cuatro bloques vecinos ya leídos, los otros planos y las estadísticas de la foto, en
//! bytes y con sumas enteras exactas, como `direct`. De cada coeficiente da la posición y la escala.
//! Las dos juntas eligen una tabla de frecuencias, que sale de una fórmula también aprendida. Con la
//! foto solo se guardan las pocas tablas que mejoran a esas. Los símbolos van en ocho estados rANS.
use crate::ac::{self, Coder};
use crate::int8::{Dense8, Input, Running};
use crate::jpeg::{self, Frame};
use crate::nn::Tensors;
use crate::simd::{fma, ln64, vexp, vsigmoid, Isa, V};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

/// Bloques por lote.
const LOT: usize = 64;
/// Filas de bloques por franja, en el plano con más filas.
const ROWS: usize = 64;
/// Bloques vecinos del mismo plano: (fila, columna).
const NEAR: [(i32, i32); 4] = [(0, -1), (-1, 0), (-1, -1), (-1, 1)];
/// Bytes por unidad de cada tipo de entrada, como en `direct`.
const UNIT: f32 = 21.;
const OCTAVE: f32 = 18.;
const LOGQ: f64 = 46.;
const LEVEL: f32 = 127.;
const MID: f32 = 128.;
const SIGNED: Input = (128, 254);
const LOG: Input = (0, 255);
const STEP: [Input; 16] = {
    let mut s = [SIGNED; 16];
    let mut i = 8;
    while i < 16 {
        s[i] = LOG;
        i += 1;
    }
    s
};
/// Escalas y distancias al entero que distinguen las tablas.
const LEVELS: usize = 96;
const PHASES: usize = 4;
const CONTEXTS: usize = LEVELS * PHASES;
const SPAN: f32 = 8.;
const FLOOR: f32 = 5.;
/// Símbolos: 15 valores exactos, 12 medias octavas y 4 octavas.
const N: usize = 31;
const EXACT: u16 = 15;
const BITS: u32 = 14;
const TOTAL: u32 = 1 << BITS;
const STATES: usize = 8;
const BASE: u32 = 1 << 16;
/// Marca de un símbolo que no aparece en una tabla.
const NONE: u8 = 255;

type Code = [u8; N];

pub struct Net {
    h: usize,
    a: usize,
    /// Planos que consulta: los cuatro vecinos y los ya leídos de la foto.
    planes: usize,
    sig: [f32; 64],
    inp: Dense8,
    fixed: Dense8,
    mid: Dense8,
    to_a: Dense8,
    lin: Dense8,
    ar: Running,
    /// Coeficientes que se leen de una vez, y la red que da sus ocho medias y sus ocho escalas.
    groups: Vec<(usize, Dense8)>,
    /// Corrección con los anteriores del mismo grupo: [k][lugar][valor, logaritmo][media, escala]
    inner: Vec<f32>,
    shape: Shape,
}

/// Forma de la distribución según la frecuencia y la escala: mezcla de tres logísticas.
struct Shape {
    /// Parte de la primera capa que solo depende de la frecuencia, peso de la escala y segunda capa.
    first: Vec<f32>,
    slope: Vec<f32>,
    last: Vec<f32>,
    bias: Vec<f32>,
}
const WIDTH: usize = 32;
const MIX: usize = 3;

impl Shape {
    fn new(emb: &[f32], w0: &[f32], b0: &[f32], w1: &[f32], b1: &[f32]) -> Option<Shape> {
        if emb.len() != 64 * 16 || w0.len() != WIDTH * 17 || b0.len() != WIDTH {
            return None;
        }
        if w1.len() != 3 * MIX * WIDTH || b1.len() != 3 * MIX {
            return None;
        }
        let row = |k: usize, j: usize| {
            let (e, w) = (&emb[k * 16..][..16], &w0[j * 17..][..16]);
            e.iter().zip(w).fold(b0[j], |s, (&e, &w)| fma(e, w, s))
        };
        Some(Shape {
            first: (0..64 * WIDTH).map(|i| row(i / WIDTH, i % WIDTH)).collect(),
            slope: (0..WIDTH).map(|j| w0[j * 17 + 16]).collect(),
            last: w1.to_vec(),
            bias: b1.to_vec(),
        })
    }
}

impl Net {
    fn from_tensors(t: &Tensors, pre: &str) -> Option<Net> {
        let g = |n: &str| t.0.get(&format!("{pre}{n}")).map(|(d, v)| (&d[..], &v[..]));
        let v = |n: &str| g(n).map(|x| x.1);
        let [comp, h, a] = v("shape")? else { return None };
        let (comp, h, a) = (*comp as usize, *h as usize, *a as usize);
        if comp > 2 || h % 64 != 0 || a % 64 != 0 || h == 0 || a == 0 || h.max(a) > 1024 {
            return None;
        }
        let planes = NEAR.len() + comp;
        let dense = |name: &str, zp: &[Input]| -> Option<Dense8> {
            let (d, w) = g(&format!("{name}.q"))?;
            let (d, w) = (d.first()?, w);
            Dense8::new(w.len() / d, *d, w, v(&format!("{name}.s"))?, v(&format!("{name}.b"))?, zp)
        };
        let mut zp = vec![SIGNED; planes * 64];
        zp.resize(planes * 128, LOG);
        zp.resize(planes * 128 + 2, SIGNED);
        let mut constant = vec![LOG; 64];
        constant.resize(128, (128, 255));
        let fixed = Dense8::new(128, h, v("fixed.q")?, v("inp.s")?, v("inp.b")?, &constant)?;
        let sizes: Vec<usize> = v("groups")?.iter().map(|&x| x as usize).collect();
        if sizes.iter().any(|&s| s != 4 && s != 8) || sizes.iter().sum::<usize>() != 64 {
            return None;
        }
        // Los valores de un grupo y después sus logaritmos.
        let step = |n: usize| if n == 4 { &STEP[4..12] } else { &STEP[..] };
        let from: Vec<&[Input]> = sizes[..sizes.len() - 1].iter().map(|&n| step(n)).collect();
        let ar = Running::varied(a, &from, v("ar.q")?, v("ar.s")?, v("ar.g")?, v("ar.b")?)?;
        let (w, s, b) = (v("out.q")?, v("out.s")?, v("out.b")?);
        if w.len() != sizes.len() * 16 * a || s.len() != sizes.len() * 16 || b.len() != s.len() {
            return None;
        }
        let groups = sizes
            .iter()
            .enumerate()
            .map(|(i, &size)| {
                let r = i * 16..(i + 1) * 16;
                let net = Dense8::new(a, 16, &w[r.start * a..r.end * a], &s[r.clone()], &b[r], &vec![LOG; a]);
                net.map(|net| (size, net))
            })
            .collect::<Option<Vec<_>>>()?;
        let net = Net {
            h,
            a,
            planes,
            sig: v("sig")?.try_into().ok()?,
            inp: dense("inp", &zp)?,
            fixed,
            mid: dense("mid", &vec![LOG; h])?,
            to_a: dense("toa", &vec![LOG; 2 * h])?,
            lin: dense("lin", &vec![SIGNED; planes * 64])?,
            ar,
            groups,
            inner: v("inner")?.to_vec(),
            shape: Shape::new(v("emb")?, v("shape0.w")?, v("shape0.b")?, v("shape2.w")?, v("shape2.b")?)?,
        };
        let fits = (net.inp.no, net.mid.no, net.to_a.no, net.lin.no) == (h, h, a, 64)
            && net.inner.len() == 64 * 8 * 4
            && net.sig.iter().all(|s| s.is_normal() && *s > 0.);
        fits.then_some(net)
    }
}

/// Las redes de los tres planos.
pub struct Light {
    nets: Vec<Net>,
}

impl Light {
    pub fn load(packed: &[u8]) -> Option<Light> {
        let t = Tensors::parse(packed)?;
        let nets = ["y.", "cb.", "cr."].iter().map(|p| Net::from_tensors(&t, p)).collect::<Option<Vec<_>>>()?;
        Some(Light { nets })
    }

    /// Una de las redes incluidas en el programa. Los números no se reutilizan: 1 para las copias
    /// recodificadas y 2 para los originales de calidad alta.
    pub fn included(id: u8) -> Option<&'static Light> {
        static NETS: [OnceLock<Light>; 2] = [const { OnceLock::new() }; 2];
        const DATA: [&[u8]; 2] = [include_bytes!("../models/light.pcsm"), include_bytes!("../models/light-fine.pcsm")];
        let i = usize::from(id).checked_sub(1)?;
        Some(NETS.get(i)?.get_or_init(|| Light::load(DATA[i]).expect("modelo incluido")))
    }
}

// --- tablas de frecuencias

type Row = [u32; N];

/// Primer valor absoluto de cada símbolo a partir de `EXACT`.
const ABOVE: [u32; 17] = [8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 1024, 2048, 4096, 8192];

/// Bordes entre símbolos: intervalos negativos, valores exactos e intervalos positivos.
const EDGES: [f32; 48] = {
    let mut e = [0.; 48];
    let mut i = 0;
    while i < 48 {
        e[i] = if i < 17 {
            0.5 - ABOVE[16 - i] as f32
        } else if i < 31 {
            i as f32 - 23.5
        } else {
            ABOVE[i - 31] as f32 - 0.5
        };
        i += 1;
    }
    e
};

/// De cada símbolo, el doble de su valor con el signo en el último bit (24 bits) y los bits sin
/// modelo que lo completan (8).
const VALUES: [u32; 32] = {
    let mut t = [0; 32];
    let mut s = 0;
    while s < N as u32 {
        t[s as usize] = if s < EXACT as u32 {
            s + 2 * (s & 1)
        } else {
            let i = s as usize - EXACT as usize;
            (2 * ABOVE[i]) | (((ABOVE[i + 1] - ABOVE[i]).ilog2() + 1) << 24)
        };
        s += 1;
    }
    t
};

/// Frecuencias de los `CONTEXTS` contextos de cada coeficiente para los pasos `q` de una foto.
unsafe fn formula<T: V>(net: &Net, q: &[f32; 64], out: &mut Vec<Row>) {
    let mut level = [0f32; LEVELS];
    for (i, l) in level.iter_mut().enumerate() {
        *l = (i as f32 + 0.5) / SPAN - FLOOR;
    }
    out.resize(64 * CONTEXTS, [0; N]);
    let (low, high, zero) = (T::splat(-9.), T::splat(6.), T::splat(0.));
    for k in 0..64 {
        let ratio = net.sig[k] / q[k];
        let shift = T::splat(ln64(f64::from(net.sig[k]) / f64::from(q[k])) as f32);
        let first = &net.shape.first[k * WIDTH..][..WIDTH];
        for at in (0..LEVELS).step_by(T::N) {
            let size = T::load(level[at..].as_ptr()).sub(shift).max(low).min(high);
            let half = size.mul(T::splat(0.5));
            let mut h = [zero; WIDTH];
            for (j, h) in h.iter_mut().enumerate() {
                let v = half.fma(T::splat(net.shape.slope[j]), T::splat(first[j]));
                *h = v.mul(vsigmoid(v));
            }
            let o: [T; 3 * MIX] = std::array::from_fn(|c| {
                let w = &net.shape.last[c * WIDTH..][..WIDTH];
                h.iter().zip(w).fold(T::splat(net.shape.bias[c]), |s, (h, &w)| h.fma(T::splat(w), s))
            });
            let top = o[0].max(o[1]).max(o[2]);
            let e: [T; MIX] = std::array::from_fn(|c| vexp(o[c].sub(top)));
            let sum = e[0].add(e[1]).add(e[2]);
            // Peso e inverso de la escala, en pasos de la foto.
            let part: [(T, T); MIX] = std::array::from_fn(|c| {
                let scale = vexp(size.add(o[2 * MIX + c]).max(low).min(high)).mul(T::splat(ratio));
                (e[c].div(sum), T::splat(1.).div(scale))
            });
            for phase in 0..PHASES {
                let mean = (phase as f32 + 0.5) / (2 * PHASES) as f32;
                let mut p = [zero; EDGES.len() - 1];
                for (w, inverse) in part {
                    for (i, p) in p.iter_mut().enumerate() {
                        let a = inverse.mul(T::splat(EDGES[i] - mean));
                        let b = inverse.mul(T::splat(EDGES[i + 1] - mean));
                        // Siempre en la cola negativa, donde la diferencia conserva la precisión.
                        let (lo, hi) = (a.min(zero.sub(b)), b.min(zero.sub(a)));
                        *p = vsigmoid(hi).sub(vsigmoid(lo)).fma(w, *p);
                    }
                }
                let mut lanes = [[0f32; 16]; N];
                for (s, l) in lanes.iter_mut().enumerate() {
                    let v = if s < 15 {
                        let u = s.div_ceil(2);
                        p[if s % 2 == 0 { 23 + u } else { 23 - u }]
                    } else {
                        p[30 - s].add(p[16 + s])
                    };
                    v.store(l.as_mut_ptr());
                }
                for lane in 0..T::N {
                    let row = &mut out[k * CONTEXTS + (at + lane) * PHASES + phase];
                    let (mut main, mut used) = (0, 0);
                    for s in 0..N {
                        let p = lanes[s][lane];
                        // Los símbolos casi imposibles no gastan sitio.
                        let f = (p * TOTAL as f32).round_ties_even() as u32;
                        row[s] = if f == 0 && p > 1. / 131_072. { 1 } else { f };
                        used += row[s];
                        if p > lanes[main][lane] {
                            main = s;
                        }
                    }
                    row[main] = (row[main] + TOTAL).saturating_sub(used);
                }
            }
        }
    }
}
crate::dispatch!(frequencies_of, formula, (net: &Net, q: &[f32; 64], out: &mut Vec<Row>));

/// Código, en octavos de bit, que mejor representa cada frecuencia.
fn code_of(f: u32) -> u8 {
    static CODES: OnceLock<Vec<u8>> = OnceLock::new();
    let t = CODES.get_or_init(|| {
        let bit = ln64(2.);
        let code = |f: u32| (ln64(f64::from(TOTAL) / f64::from(f)) / bit * 8.).round() as u8;
        (0..=TOTAL).map(|f| if f == 0 { NONE } else { code(f) }).collect()
    });
    t[f as usize]
}

/// 2^(20 − i/8), redondeado.
const POWERS: [u32; 8] = [1_048_576, 961_548, 881_744, 808_563, 741_455, 679_917, 623_487, 571_740];

/// Frecuencias que suman `TOTAL`. El símbolo más probable absorbe el redondeo.
fn frequencies(code: &Code) -> Row {
    let v = code.map(|c| {
        let e = u32::from(c) >> 3;
        if c == NONE {
            0
        } else {
            ((POWERS[usize::from(c & 7)] + ((1 << e) >> 1)) >> e).max(1)
        }
    });
    let sum = v.iter().map(|&v| u64::from(v)).sum::<u64>().max(1);
    let share = |v: u32| ((u64::from(v) * u64::from(TOTAL) + sum / 2) / sum).max(1) as u32;
    let mut f = v.map(|v| if v == 0 { 0 } else { share(v) });
    let main = (0..N).min_by_key(|&s| code[s]).unwrap_or(0);
    f[main] = 0;
    f[main] = TOTAL.saturating_sub(f.iter().sum());
    f
}

/// Valor absoluto exacto hasta 7 (con signo). Después, el intervalo y el resto sin modelo. |x| < 8192.
#[inline(always)]
fn symbol(x: i32) -> (u32, u32) {
    let u = x.unsigned_abs();
    if u < 8 {
        return (u * 2 - (x < 0) as u32, 0);
    }
    let k = u.ilog2();
    let s = if k < 9 { 9 + 2 * k + (u >> (k - 1) & 1) } else { 18 + k };
    (s, (u << 1 | (x < 0) as u32) - (VALUES[s as usize] & 0xff_ffff))
}

/// Recíproco exacto: x < 2^32 y f <= 2^14, así que el error de x·⌈2^63 / f⌉ no cambia el cociente.
static RECIPROCAL: [u64; TOTAL as usize + 1] = {
    let mut t = [0; TOTAL as usize + 1];
    let mut i = 1;
    while i < t.len() {
        t[i] = (1u64 << 63).div_ceil(i as u64);
        i += 1;
    }
    t
};

#[inline(always)]
fn next_state(x: u32, f: u32, start: u32) -> u32 {
    let quotient = ((u128::from(u64::from(x) << 1) * u128::from(RECIPROCAL[f as usize])) >> 64) as u32;
    x + quotient * (TOTAL - f) + start
}

/// Símbolos de un plano, a la espera de sus tablas: contexto << 5 | símbolo, y aparte los restos sin
/// modelo. `runs` guarda los bloques de cada lote, que tiene 64 columnas de esa altura.
#[derive(Default)]
struct Tokens {
    main: Vec<u16>,
    raw: Vec<u16>,
    runs: Vec<u8>,
}

/// Escribe hacia atrás los símbolos de una franja. Cada columna reparte sus símbolos entre los
/// estados de ocho en ocho, y los restos de cada ocho van después de sus ocho símbolos.
fn emit(tokens: &[u16], raw: &[u16], runs: &[u8], lines: &[Line], out: &mut Vec<u8>) {
    let mut state = [BASE; STATES];
    let mut words = vec![[0u8; 2]; tokens.len() + raw.len() + 1];
    let (mut at, mut left, mut rest) = (words.len(), tokens, raw);
    for &n in runs.iter().rev() {
        let lot;
        (left, lot) = left.split_at(left.len() - 64 * usize::from(n));
        for (column, lines) in lot.chunks_exact(usize::from(n)).zip(lines.as_chunks::<CONTEXTS>().0).rev() {
            for part in column.chunks(STATES).rev() {
                if part.iter().any(|t| t & 31 >= EXACT) {
                    for (x, t) in state.iter_mut().zip(part).rev().filter(|x| x.1 & 31 >= EXACT) {
                        let n = VALUES[usize::from(t & 31)] >> 24;
                        if *x >> (32 - n) != 0 {
                            at -= 1;
                            words[at] = (*x as u16).to_le_bytes();
                            *x >>= 16;
                        }
                        let (&word, before) = rest.split_last().expect("falta un resto");
                        rest = before;
                        *x = *x << n | u32::from(word);
                    }
                }
                for (x, t) in state.iter_mut().zip(part).rev() {
                    // Se escribe siempre y solo se avanza si hacía falta.
                    let (start, f) = lines[usize::from(t >> 5)].at(usize::from(t & 31));
                    words[at - 1] = (*x as u16).to_le_bytes();
                    let full = *x >> (32 - BITS) >= f;
                    at -= usize::from(full);
                    *x = next_state(*x >> (u32::from(full) << 4), f, start);
                }
            }
        }
    }
    for x in state {
        out.extend(x.to_le_bytes());
    }
    out.extend(words[at..].as_flattened());
}

/// Extensiones de AVX-512 que no comprueba `detect`.
#[cfg(target_arch = "x86_64")]
fn wide() -> bool {
    is_x86_feature_detected!("avx512bw") && is_x86_feature_detected!("avx512vl") && is_x86_feature_detected!("avx512dq")
}

/// Principio de cada símbolo dentro de `TOTAL`, en una sola línea de caché.
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Line([u16; 32]);

impl Line {
    fn new(f: &Row) -> Line {
        let mut line = [TOTAL as u16; 32];
        let mut start = 0;
        for (l, f) in line.iter_mut().zip(f) {
            *l = start as u16;
            start += f;
        }
        Line(line)
    }
    /// Principio y frecuencia.
    #[inline(always)]
    fn at(&self, s: usize) -> (u32, u32) {
        let start = u32::from(self.0[s & 31]);
        (start, u32::from(self.0[(s + 1) & 31]).wrapping_sub(start))
    }
    /// El último símbolo que empieza en `t` o antes, que nunca tiene frecuencia cero.
    #[inline(always)]
    fn find<T: V>(&self, t: u32) -> usize {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::*;
            // El tipo solo existe dentro de las rutas que ya han comprobado las instrucciones.
            if T::N == 8 {
                let t = _mm256_set1_epi16(t as i16);
                let part = |i| _mm256_cmpgt_epi16(_mm256_load_si256(self.0.as_ptr().add(i).cast()), t);
                let after = _mm256_movemask_epi8(_mm256_packs_epi16(part(0), part(16)));
                return 31 - after.count_ones() as usize;
            }
        }
        self.0.iter().map(|&l| u16::from(u32::from(l) <= t)).sum::<u16>() as usize - 1
    }
}

/// Coste de cada frecuencia en 1/4096 de bit.
fn costs() -> &'static [u32] {
    static COST: OnceLock<Vec<u32>> = OnceLock::new();
    COST.get_or_init(|| {
        let bit = ln64(2.);
        (0..=TOTAL)
            .map(
                |f| {
                    if f == 0 {
                        1 << 26
                    } else {
                        ((ln64(f64::from(TOTAL) / f64::from(f)) / bit) * 4096.).round() as u32
                    }
                },
            )
            .collect()
    })
}

/// Probabilidad adaptativa de un bit.
#[derive(Clone, Copy)]
struct Bit(u16);
impl Bit {
    #[inline]
    fn code<C: Coder>(&mut self, co: &mut C, bit: bool) -> bool {
        let bit = co.code(u32::from(bit), u32::from(self.0).clamp(64, 65472)) != 0;
        self.0 = if bit { self.0 + ((65535 - self.0) >> 4) } else { self.0 - (self.0 >> 4) };
        bit
    }
}

/// Las tablas propias de una foto, como diferencia con las comunes.
struct Changes {
    flag: [Bit; 4],
    /// Según la probabilidad que da la tabla común y si estaba el símbolo anterior.
    seen: [[Bit; 2]; 34],
    zero: [Bit; 2],
    sign: [Bit; 2],
    /// Longitud en unario y después los bits de la magnitud.
    long: [[Bit; 8]; 2],
}

impl Changes {
    fn new() -> Changes {
        let b = Bit(32768);
        Changes { flag: [Bit(8192); 4], seen: [[b; 2]; 34], zero: [b; 2], sign: [b; 2], long: [[b; 8]; 2] }
    }
    fn flag<C: Coder>(&mut self, co: &mut C, near: usize, bit: bool) -> bool {
        self.flag[near].code(co, bit)
    }
    fn delta<C: Coder>(&mut self, co: &mut C, kind: usize, v: i32) -> i32 {
        if self.zero[kind].code(co, v == 0) {
            return 0;
        }
        let negative = self.sign[kind].code(co, v < 0);
        let m = v.unsigned_abs();
        let mut n = 0;
        while n < 8 && self.long[kind][n].code(co, m >> (n + 1) != 0) {
            n += 1;
        }
        let mut u = 1;
        for i in (0..n).rev() {
            u = u << 1 | co.code(m >> i & 1, 32768);
        }
        if negative {
            -(u as i32)
        } else {
            u as i32
        }
    }
    fn table<C: Coder>(&mut self, co: &mut C, common: &Code, own: &mut Code) {
        let (mut last, mut previous) = (24i32, true);
        for s in 0..N {
            let bucket = if common[s] == NONE { 33 } else { (usize::from(common[s]) / 4).min(32) };
            let seen = self.seen[bucket][usize::from(previous)].code(co, own[s] != NONE);
            previous = seen;
            if !seen {
                own[s] = NONE;
                continue;
            }
            // Sin referencia en la tabla común se parte del último símbolo escrito.
            let (kind, base) = if common[s] == NONE { (1, last) } else { (0, i32::from(common[s])) };
            last = (base + self.delta(co, kind, i32::from(own[s]) - base)).clamp(0, 254);
            own[s] = last as u8;
        }
    }
}

/// Marcas de los contextos contiguos ya vistos.
fn beside(flags: &[bool], i: usize) -> usize {
    usize::from(i > 0 && flags[i - 1]) + 2 * usize::from(i >= PHASES && flags[i - PHASES])
}

/// Cambia las tablas que compensa guardar con la foto y las escribe.
fn adapt(hist: &[Row], table: &mut [Row], out: &mut Vec<u8>) {
    let cost = costs();
    let bit = ln64(2.);
    let price =
        |h: &Row, f: &Row| -> u64 { h.iter().zip(f).map(|(&h, &f)| u64::from(h) * u64::from(cost[f as usize])).sum() };
    let mut co = ac::Encoder::new();
    let mut model = Changes::new();
    let mut flags = vec![false; hist.len()];
    for (i, (h, f)) in hist.iter().zip(table).enumerate() {
        let n: u32 = h.iter().sum();
        let mut own = [NONE; N];
        if n > 0 {
            for (o, &h) in own.iter_mut().zip(h).filter(|x| *x.1 > 0) {
                *o = (ln64(f64::from(n) / f64::from(h)) / bit * 8.).round().min(254.) as u8;
            }
            // Unos cuatro bits por símbolo presente y diez por la tabla.
            let kept = h.iter().filter(|&&h| h > 0).count() as u64;
            flags[i] = price(h, &frequencies(&own)) + (kept * 4 + 10) * 4096 < price(h, f);
        }
        model.flag(&mut co, beside(&flags, i), flags[i]);
        if flags[i] {
            model.table(&mut co, &f.map(code_of), &mut own);
            *f = frequencies(&own);
        }
    }
    let data = co.finish();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
}

/// Aplica las tablas guardadas con la foto.
fn restore(data: &[u8], table: &mut [Row]) -> Option<()> {
    let mut co = ac::Decoder::new(data);
    let mut model = Changes::new();
    let mut flags = vec![false; table.len()];
    for (i, f) in table.iter_mut().enumerate() {
        flags[i] = model.flag(&mut co, beside(&flags, i), false);
        if flags[i] {
            let mut own = [NONE; N];
            model.table(&mut co, &f.map(code_of), &mut own);
            if own.iter().all(|&c| c == NONE) {
                return None;
            }
            *f = frequencies(&own);
        }
    }
    Some(())
}

// --- recorrido de una franja

type Lane = [i32; LOT];

/// Recibe o entrega los coeficientes `k` de un lote, siempre por columnas completas.
trait Channel {
    const DECODE: bool;
    /// `off` es el entero más próximo a la media y `flip` vale −1 si la media queda por debajo.
    fn column<T: V>(&mut self, k: usize, n: usize, at: &Lane, off: &Lane, flip: &Lane, v: &mut Lane);
    fn ok(&self) -> bool;
}

/// Cuentas de una frecuencia: [mitad][contexto][símbolo]. Dos mitades para que las sumas seguidas
/// sobre la misma celda no se esperen.
const CELLS: usize = CONTEXTS * 32;

struct Gather<'a> {
    hist: &'a mut [u32],
    tokens: &'a mut Tokens,
}

impl Channel for Gather<'_> {
    const DECODE: bool = false;
    #[inline(always)]
    fn column<T: V>(&mut self, k: usize, n: usize, at: &Lane, off: &Lane, flip: &Lane, v: &mut Lane) {
        let mut main = [0u16; LOT];
        let mut top = 0;
        for b in 0..LOT {
            let d = (v[b] - off[b]) * flip[b];
            top |= d.abs();
            main[b] = (at[b] << 5 | (d.abs() * 2 - (d < 0) as i32) & 31) as u16;
        }
        if top >= 8 {
            for b in 0..n {
                let (s, raw) = symbol((v[b] - off[b]) * flip[b]);
                main[b] = (at[b] << 5) as u16 | s as u16;
                if s >= u32::from(EXACT) {
                    self.tokens.raw.push(raw as u16);
                }
            }
        }
        let (even, odd) = self.hist[k * 2 * CELLS..(k + 1) * 2 * CELLS].split_at_mut(CELLS);
        for pair in main[..n].chunks(2) {
            even[usize::from(pair[0])] += 1;
            if let Some(&t) = pair.get(1) {
                odd[usize::from(t)] += 1;
            }
        }
        self.tokens.main.extend_from_slice(&main[..n]);
        if k == 0 {
            self.tokens.runs.push(n as u8);
        }
    }
    fn ok(&self) -> bool {
        true
    }
}

struct Decoder<'a> {
    lines: &'a [Line],
    state: [u32; STATES],
    src: &'a [[u8; 2]],
    /// Palabras leídas.
    place: usize,
}

impl<'a> Decoder<'a> {
    fn new(lines: &'a [Line], data: &'a [u8]) -> Option<Self> {
        let (head, src) = data.split_at_checked(4 * STATES)?;
        let state = std::array::from_fn(|i| u32::from_le_bytes(head[4 * i..4 * i + 4].try_into().unwrap()));
        (src.len() % 2 == 0 && state.iter().all(|&x| x >= BASE)).then_some(Decoder {
            lines,
            state,
            src: src.as_chunks().0,
            place: 0,
        })
    }
    fn finished(&self) -> bool {
        self.place == self.src.len() && self.state == [BASE; STATES]
    }
}

#[cfg(target_arch = "x86_64")]
impl Decoder<'_> {
    /// Añade una palabra a cada estado de `lanes` que la necesite, en orden.
    #[inline(always)]
    unsafe fn refill(&mut self, x: std::arch::x86_64::__m256i, lanes: u8) -> std::arch::x86_64::__m256i {
        use std::arch::x86_64::*;
        let mut words = [[0u8; 2]; STATES];
        let next = if self.place + STATES <= self.src.len() {
            _mm_loadu_si128(self.src.as_ptr().add(self.place).cast())
        } else {
            let left = self.src.get(self.place..).unwrap_or_default();
            words[..left.len()].copy_from_slice(left);
            _mm_loadu_si128(words.as_ptr().cast())
        };
        let short = _mm256_mask_cmplt_epu32_mask(lanes, x, _mm256_set1_epi32(BASE as i32));
        self.place += short.count_ones() as usize;
        let words = _mm256_maskz_expand_epi32(short, _mm256_cvtepu16_epi32(next));
        _mm256_mask_or_epi32(x, short, _mm256_slli_epi32::<16>(x), words)
    }

    /// Un símbolo de cada estado. Da el doble del valor, con el signo en el último bit.
    #[inline(always)]
    unsafe fn eight(&mut self, lines: &[Line], at: &[i32; STATES], lanes: u8) -> [i32; STATES] {
        use std::arch::x86_64::*;
        let set = |x: u32| _mm256_set1_epi32(x as i32);
        let x = _mm256_loadu_si256(self.state.as_ptr().cast());
        let t = _mm256_and_si256(x, set(TOTAL - 1));
        let mut low = [0i32; STATES];
        _mm256_storeu_si256(low.as_mut_ptr().cast(), t);
        let (mut symbols, mut pairs) = ([0u32; STATES], [0u32; STATES]);
        for j in 0..STATES {
            let line = &lines[at[j] as usize];
            let starts = _mm512_load_si512(line.0.as_ptr().cast());
            // La casilla 0 vale 0 y la 31 `TOTAL`, así que el símbolo está entre 0 y 30.
            let s = _mm512_cmple_epu16_mask(starts, _mm512_set1_epi16(low[j] as i16)).trailing_ones() - 1;
            symbols[j] = s;
            pairs[j] = line.0.as_ptr().add(s as usize).cast::<u32>().read_unaligned();
        }
        let (s, pair) = (_mm256_loadu_si256(symbols.as_ptr().cast()), _mm256_loadu_si256(pairs.as_ptr().cast()));
        let start = _mm256_and_si256(pair, set(0xffff));
        let f = _mm256_sub_epi32(_mm256_srli_epi32::<16>(pair), start);
        let y = _mm256_mullo_epi32(_mm256_srli_epi32::<{ BITS as i32 }>(x), f);
        let y = self.refill(_mm256_add_epi32(y, _mm256_sub_epi32(t, start)), lanes);
        let (low, high) = (VALUES.as_ptr(), VALUES.as_ptr().add(16));
        let (low, high) = (_mm512_loadu_si512(low.cast()), _mm512_loadu_si512(high.cast()));
        let value = _mm512_castsi512_si256(_mm512_permutex2var_epi32(low, _mm512_castsi256_si512(s), high));
        let bits = _mm256_srli_epi32::<24>(value);
        // El resto es menor que el hueco que deja el primer valor de cada intervalo.
        let rest = _mm256_andnot_si256(_mm256_sllv_epi32(set(!0), bits), y);
        let value = _mm256_add_epi32(_mm256_and_si256(value, set(0xff_ffff)), rest);
        let raw = _mm256_mask_test_epi32_mask(lanes, bits, bits);
        let y = self.refill(_mm256_srlv_epi32(y, bits), raw);
        _mm256_mask_storeu_epi32(self.state.as_mut_ptr().cast(), lanes, y);
        let mut v = [0; STATES];
        _mm256_storeu_si256(v.as_mut_ptr().cast(), value);
        v
    }
}

/// Valor de cada coeficiente a partir de los símbolos leídos.
#[inline(always)]
fn settle(d: &Lane, off: &Lane, flip: &Lane, v: &mut Lane) {
    for b in 0..LOT {
        let sign = d[b] & 1;
        v[b] = (((d[b] >> 1) ^ -sign) + sign) * flip[b] + off[b];
    }
}

impl Channel for Decoder<'_> {
    const DECODE: bool = true;
    #[inline(always)]
    fn column<T: V>(&mut self, k: usize, n: usize, at: &Lane, off: &Lane, flip: &Lane, v: &mut Lane) {
        let lines = &self.lines[k * CONTEXTS..][..CONTEXTS];
        let mut d = [0i32; LOT];
        #[cfg(target_arch = "x86_64")]
        if T::N == 16 {
            for (i, (at, d)) in at.as_chunks().0.iter().zip(d.as_chunks_mut().0).enumerate().take(n.div_ceil(STATES)) {
                let lanes = if n >= (i + 1) * STATES { 255 } else { (1 << (n % STATES)) - 1 };
                // El tipo solo existe en la ruta que ya ha comprobado las instrucciones.
                *d = unsafe { self.eight(lines, at, lanes) };
            }
            return settle(&d, off, flip, v);
        }
        let (src, mut place) = (self.src, self.place);
        let mut state = self.state;
        // Sin saltos: se lee siempre la palabra siguiente y solo se avanza si hacía falta.
        let mut refill = |x: u32| {
            let word = src.get(place).map_or(0, |w| u32::from(u16::from_le_bytes(*w)));
            let short = u32::from(x < BASE);
            place += short as usize;
            x << (16 * short) | (word & short.wrapping_neg())
        };
        for from in (0..n).step_by(STATES) {
            let mut top = 0;
            let part = STATES.min(n - from);
            for j in 0..part {
                let line = &lines[at[from + j] as usize];
                let t = state[j] & (TOTAL - 1);
                let s = line.find::<T>(t);
                let (start, f) = line.at(s);
                state[j] = refill((state[j] >> BITS) * f + t - start);
                d[from + j] = VALUES[s & 31] as i32;
                top = top.max(s);
            }
            if top >= usize::from(EXACT) {
                for j in 0..part {
                    let bits = d[from + j] as u32 >> 24;
                    if bits > 0 {
                        d[from + j] = (d[from + j] & 0xff_ffff) + (state[j] & ((1 << bits) - 1)) as i32;
                        state[j] = refill(state[j] >> bits);
                    }
                }
            }
        }
        settle(&d, off, flip, v);
        self.place = place;
        self.state = state;
    }
    fn ok(&self) -> bool {
        self.place <= self.src.len()
    }
}

/// Un plano ya conocido, o su parte en una franja. Coeficientes en zigzag.
#[derive(Clone, Copy)]
struct View<'a> {
    c: &'a [i16],
    bw: usize,
    /// Bloques de este plano por cada bloque del que se está leyendo.
    fh: usize,
    fv: usize,
    q: &'a [f32; 64],
}

/// Un byte con signo y otro con log2(1+|v|), lineal por tramos.
#[inline(always)]
#[allow(clippy::manual_clamp)] // el mismo orden en todas las rutas
fn signed(v: f32, unit: f32) -> u8 {
    let u = (v * unit).max(-126.).min(126.).round_ties_even() + MID;
    // Acotado a [2, 254].
    unsafe { u.to_int_unchecked::<i32>() as u8 }
}
#[inline(always)]
fn log(v: f32) -> u8 {
    let l = ((1. + v.abs()).to_bits() - 0x3f80_0000) as i32 as f32 * (OCTAVE / 8_388_608.);
    unsafe { l.round_ties_even().min(255.).to_int_unchecked::<i32>() as u8 }
}

/// Traspone n filas de `cols` valores a columnas de `LOT`.
#[inline(always)]
unsafe fn turn<T: V>(n: usize, cols: usize, src: &[f32], dst: &mut [f32]) {
    assert!(cols.is_multiple_of(16) && n <= LOT && src.len() >= LOT * cols && dst.len() >= cols * LOT);
    for r in (0..n).step_by(16) {
        for c in (0..cols).step_by(16) {
            T::columns(src.as_ptr().add(r * cols + c), cols, dst.as_mut_ptr().add(c * LOT + r), LOT);
        }
    }
}

/// Lo que solo depende de la foto y del plano.
struct Setup {
    q: [f32; 64],
    bias: Vec<f32>,
}

impl Setup {
    fn new(isa: Isa, net: &Net, q: &[f32; 64], stats: &[i8; 64]) -> Setup {
        let mut c = [0u8; 128];
        for k in 0..64 {
            c[k] = (ln64(f64::from(q[k])) * LOGQ).round().clamp(0., 255.) as u8;
            c[64 + k] = (i32::from(stats[k]) + 128) as u8;
        }
        let mut bias = vec![];
        net.fixed.floats(isa, 1, &c, 128, &mut bias);
        Setup { q: *q, bias }
    }
}

/// Traspone palabras de 32 bits: [bloque][cols] a [columna][LOT], o al revés.
#[inline(always)]
unsafe fn swap<T: V>(rows: usize, cols: usize, src: &[u32], dst: &mut [u32]) {
    assert!(cols.is_multiple_of(16) && rows.is_multiple_of(16));
    assert!(src.len() >= rows * cols && dst.len() >= rows * cols);
    for r in (0..rows).step_by(16) {
        for c in (0..cols).step_by(16) {
            // Solo se mueven bits: ninguna operación los interpreta como números.
            T::columns(src.as_ptr().add(r * cols + c).cast(), cols, dst.as_mut_ptr().add(c * rows + r).cast(), rows);
        }
    }
}

fn bytes(w: &[u32]) -> &[u8] {
    // Todos los equipos admitidos guardan primero el byte menor.
    unsafe { std::slice::from_raw_parts(w.as_ptr().cast(), w.len() * 4) }
}
fn words(c: &[i16; 64]) -> [u32; 32] {
    std::array::from_fn(|i| u32::from(c[2 * i] as u16) | u32::from(c[2 * i + 1] as u16) << 16)
}

/// Lee o escribe una franja de un plano, por diagonales (columna + 2·fila = t).
#[allow(clippy::too_many_arguments)]
fn strip<C: Channel>(isa: Isa, net: &Net, set: &Setup, own: &mut [i16], bw: usize, prev: &[View], ch: &mut C) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx512dq,avx2,fma,bmi1,bmi2,lzcnt,popcnt")]
        unsafe fn a512<C: Channel>(
            net: &Net,
            set: &Setup,
            own: &mut [i16],
            bw: usize,
            prev: &[View],
            ch: &mut C,
        ) -> bool {
            run::<__m512, C>(Isa::Avx512, net, set, own, bw, prev, ch)
        }
        #[target_feature(enable = "avx2,fma,bmi1,bmi2,lzcnt,popcnt")]
        unsafe fn a256<C: Channel>(
            isa: Isa,
            net: &Net,
            set: &Setup,
            own: &mut [i16],
            bw: usize,
            prev: &[View],
            ch: &mut C,
        ) -> bool {
            run::<__m256, C>(isa, net, set, own, bw, prev, ch)
        }
        match isa {
            Isa::Avx512 if wide() => return unsafe { a512(net, set, own, bw, prev, ch) },
            Isa::Avx512 | Isa::Avx2 => return unsafe { a256(isa, net, set, own, bw, prev, ch) },
            _ => {}
        }
    }
    #[cfg(target_arch = "aarch64")]
    if isa == Isa::Neon {
        return unsafe { run::<crate::simd::Neon, C>(isa, net, set, own, bw, prev, ch) };
    }
    unsafe { run::<f32, C>(isa, net, set, own, bw, prev, ch) }
}

#[inline(always)]
#[allow(clippy::manual_clamp, clippy::needless_range_loop)]
unsafe fn run<T: V, C: Channel>(
    isa: Isa,
    net: &Net,
    set: &Setup,
    own: &mut [i16],
    bw: usize,
    prev: &[View],
    ch: &mut C,
) -> bool {
    let bh = own.len() / 64 / bw;
    let (np, q) = (net.planes, &set.q);
    assert!(own.len() == bw * bh * 64 && prev.len() + NEAR.len() == np);
    assert!(prev.iter().all(|p| p.c.len() >= bw * bh * p.fh * p.fv * 64 && p.bw == bw * p.fh));
    let unit: [f32; 64] = std::array::from_fn(|k| UNIT / net.sig[k]);
    let level: [f32; 64] = std::array::from_fn(|k| ln64(f64::from(net.sig[k]) / f64::from(q[k])) as f32 + FLOOR);
    let scale: [f32; 64] = std::array::from_fn(|k| net.sig[k] / q[k]);
    let width = (np * 128 + 2).next_multiple_of(4);
    let hs = 2 * net.h;
    let mut x = vec![0u8; LOT * width];
    let mut hidden = vec![0u8; LOT * hs];
    let mut layer = vec![0u8; LOT * net.h];
    let mut z = vec![0u8; LOT * net.a];
    let mut sums = vec![0i32; LOT * net.a];
    let (mut wide, mut mean, mut o) = (vec![], vec![0f32; LOT * 64], vec![0f32; LOT * 16]);
    let (mut means, mut columns) = (vec![0f32; 64 * LOT], vec![0f32; 16 * LOT]);
    // Los últimos ocho bloques de cada fila, ya en bytes: valores y logaritmos.
    let mut ring = vec![[0u32; 32]; bh * 8];
    // Coeficientes y bytes del lote, de dos en dos y de cuatro en cuatro, por bloques y por columnas.
    let (mut blocks, mut pairs, mut known) = ([0u32; 32 * LOT], [0u32; 32 * LOT], [0u32; 32 * LOT]);
    let mut fresh = [0u32; 4 * LOT];
    let mut refs = [0f32; LOT];
    for t in 0..bw + 2 * (bh - 1) {
        let r0 = (t + 1).saturating_sub(bw).div_ceil(2);
        let r1 = bh.min(t / 2 + 1);
        for start in (r0..r1).step_by(LOT) {
            let n = LOT.min(r1 - start);
            let place = |b: usize| (start + b, t - 2 * (start + b));
            for b in 0..n {
                let (r, c) = place(b);
                let row = &mut x[b * width..(b + 1) * width];
                let find = |dy: i32, dx: i32| -> Option<(usize, usize)> {
                    let cc = (c as i32 + dx).clamp(0, bw as i32 - 1) as usize;
                    let inside = c as i32 + dx >= 0 && c as i32 + dx < bw as i32;
                    if r as i32 + dy >= 0 && inside {
                        Some(((r as i32 + dy) as usize, cc))
                    } else if r > 0 {
                        Some((r - 1, c))
                    } else if c > 0 {
                        Some((r, c - 1))
                    } else {
                        None
                    }
                };
                let dc = |p: Option<(usize, usize)>| p.map_or(0., |(r, c)| f32::from(own[(r * bw + c) * 64]) * q[0]);
                let places = NEAR.map(|(dy, dx)| find(dy, dx));
                let mean = (dc(places[0]) + dc(places[1])) * 0.5;
                refs[b] = mean;
                let (values, rest) = row.split_at_mut(np * 64);
                let (logs, tone) = rest.split_at_mut(np * 64);
                for (i, at) in places.iter().enumerate() {
                    let (v, l) = (&mut values[i * 64..(i + 1) * 64], &mut logs[i * 64..(i + 1) * 64]);
                    if let Some((r, c)) = *at {
                        let data = bytes(&ring[r * 8 + c % 8]);
                        v.copy_from_slice(&data[..64]);
                        l.copy_from_slice(&data[64..]);
                    } else {
                        v.fill(128);
                        l.fill(0);
                    }
                    let d = dc(*at) - mean;
                    (v[0], l[0]) = (signed(d, unit[0]), log(d));
                }
                let mut light = mean;
                for (i, p) in prev.iter().enumerate() {
                    let i = i + NEAR.len();
                    let (mut sum, mut size) = ([0i32; 64], [0i32; 64]);
                    for y in 0..p.fv {
                        for x in 0..p.fh {
                            let at = ((r * p.fv + y) * p.bw + c * p.fh + x) * 64;
                            for (k, &v) in p.c[at..at + 64].iter().enumerate() {
                                sum[k] += i32::from(v);
                                size[k] += i32::from(v).abs();
                            }
                        }
                    }
                    let share = 1. / (p.fh * p.fv) as f32;
                    if i == NEAR.len() {
                        light = sum[0] as f32 * (p.q[0] * share);
                    }
                    (sum[0], size[0]) = (0, 0);
                    let (v, l) = (&mut values[i * 64..(i + 1) * 64], &mut logs[i * 64..(i + 1) * 64]);
                    for k in 0..64 {
                        let f = p.q[k] * share;
                        v[k] = signed(sum[k] as f32 * f, unit[k]);
                        l[k] = log(size[k] as f32 * f);
                    }
                }
                let e = light * (1. / 1024.);
                tone[0] = signed(e, LEVEL);
                tone[1] = signed(e * e, LEVEL);
                if !C::DECODE {
                    let i = (r * bw + c) * 64;
                    blocks[b * 32..(b + 1) * 32].copy_from_slice(&words(own[i..i + 64].try_into().unwrap()));
                }
            }
            if !C::DECODE {
                swap::<T>(LOT, 32, &blocks, &mut pairs);
            }
            // --- tronco
            net.inp.bytes(isa, n, &x, width, &set.bias, None, &mut hidden, hs);
            net.mid.bytes(isa, n, &hidden, hs, &net.mid.bias, None, &mut layer, net.h);
            for (h, l) in hidden.chunks_exact_mut(hs).zip(layer.chunks_exact(net.h)).take(n) {
                h[net.h..].copy_from_slice(l);
            }
            net.to_a.floats(isa, n, &hidden, hs, &mut wide);
            net.lin.floats(isa, n, &x, width, &mut mean);
            turn::<T>(n, 64, &mean, &mut means);
            net.ar.begin(isa, n, &wide, &mut sums);
            // --- coeficientes, por grupos
            let mut first = 0;
            for (g, (size, out)) in net.groups.iter().enumerate() {
                net.ar.step(isa, g, n, bytes(&fresh), &mut sums, &mut z);
                out.floats(isa, n, &z, net.a, &mut o);
                turn::<T>(n, 16, &o, &mut columns);
                let mut near = [[[0f32; LOT]; 2]; 8];
                let mut packed = [[0u32; LOT]; 4];
                for j in 0..*size {
                    let k = first + j;
                    let mut mu: [f32; LOT] = columns[j * LOT..][..LOT].try_into().unwrap();
                    let mut spread: [f32; LOT] = columns[(8 + j) * LOT..][..LOT].try_into().unwrap();
                    for ([u, l], w) in near[..j].iter().zip(net.inner[k * 32..].as_chunks::<4>().0) {
                        for b in 0..LOT {
                            mu[b] = mu[b] + u[b] * w[0] + l[b] * w[2];
                            spread[b] = spread[b] + u[b] * w[1] + l[b] * w[3];
                        }
                    }
                    let mut shift = [0f32; LOT];
                    if k == 0 {
                        shift = refs.map(|r| r * (1. / q[0]));
                    }
                    let (mut off, mut flip, mut at) = ([0i32; LOT], [0i32; LOT], [0i32; LOT]);
                    let means: &[f32; LOT] = means[k * LOT..][..LOT].try_into().unwrap();
                    let (scale, add) = (scale[k], level[k]);
                    for b in 0..LOT {
                        let v = ((mu[b] + means[b]) * scale + shift[b]).max(-4096.).min(4096.);
                        let o = v.round_ties_even();
                        let f = v - o;
                        // Todos los valores están acotados antes de convertirlos.
                        off[b] = o.to_int_unchecked::<i32>();
                        flip[b] = if f < 0. { -1 } else { 1 };
                        let phase = (f.abs() * (2 * PHASES) as f32).min((PHASES - 1) as f32).to_int_unchecked::<i32>();
                        let s = ((spread[b] + add) * SPAN).max(0.).min((LEVELS - 1) as f32).to_int_unchecked::<i32>();
                        at[b] = s * PHASES as i32 + phase;
                    }
                    // Dos coeficientes por palabra y cuatro bytes de entrada por palabra.
                    let pair: &mut [u32; LOT] = (&mut pairs[k / 2 * LOT..][..LOT]).try_into().unwrap();
                    let mut v = [0i32; LOT];
                    if !C::DECODE {
                        for b in 0..LOT {
                            v[b] = if k % 2 == 0 { i32::from(pair[b] as i16) } else { pair[b] as i32 >> 16 };
                        }
                    }
                    ch.column::<T>(k, n, &at, &off, &flip, &mut v);
                    if C::DECODE {
                        for b in 0..LOT {
                            let low = v[b] as u32 & 0xffff;
                            pair[b] = if k % 2 == 0 { low } else { pair[b] | low << 16 };
                        }
                    }
                    let mut origin = [0f32; LOT];
                    if k == 0 {
                        origin = refs;
                    }
                    let (step, unit, byte) = (q[k], unit[k], 8 * (k % 4));
                    let [u, l] = &mut near[j];
                    let (values, logs) = packed.split_at_mut(2);
                    let (values, logs) = (&mut values[j / 4], &mut logs[j / 4]);
                    for b in 0..LOT {
                        let real = v[b] as f32 * step - origin[b];
                        let x = (real * unit).max(-126.).min(126.).round_ties_even();
                        let y = ((1. + real.abs()).to_bits() as i32 - 0x3f80_0000) as f32 * (OCTAVE / 8_388_608.);
                        let y = y.round_ties_even().min(255.);
                        u[b] = x;
                        l[b] = y;
                        values[b] |= ((x + MID).to_int_unchecked::<i32>() as u32) << byte;
                        logs[b] |= (y.to_int_unchecked::<i32>() as u32) << byte;
                    }
                }
                for i in 0..size / 4 {
                    known[(first / 4 + i) * LOT..][..LOT].copy_from_slice(&packed[i]);
                    known[(16 + first / 4 + i) * LOT..][..LOT].copy_from_slice(&packed[2 + i]);
                }
                if *size == 4 {
                    for b in 0..LOT {
                        fresh[2 * b] = packed[0][b];
                        fresh[2 * b + 1] = packed[2][b];
                    }
                } else {
                    for b in 0..LOT {
                        fresh[4 * b..4 * b + 4].copy_from_slice(&[
                            packed[0][b],
                            packed[1][b],
                            packed[2][b],
                            packed[3][b],
                        ]);
                    }
                }
                first += size;
            }
            if !ch.ok() {
                return false;
            }
            swap::<T>(32, LOT, &known, &mut blocks);
            for (b, w) in blocks.as_chunks::<32>().0.iter().enumerate().take(n) {
                let (r, c) = place(b);
                ring[r * 8 + c % 8] = *w;
            }
            if C::DECODE {
                swap::<T>(32, LOT, &pairs, &mut blocks);
                for (b, w) in blocks.as_chunks::<32>().0.iter().enumerate().take(n) {
                    let (r, c) = place(b);
                    let own = &mut own[(r * bw + c) * 64..][..64];
                    for (o, w) in own.as_chunks_mut::<2>().0.iter_mut().zip(w) {
                        *o = [*w as i16, (*w >> 16) as i16];
                    }
                }
            }
        }
    }
    true
}

// --- foto completa

/// Filas de MCU de cada franja.
fn rows(f: &Frame) -> usize {
    (ROWS / f.comps.iter().map(|c| c.v).max().unwrap_or(1)).max(1)
}

/// Solo fotos en color con el brillo sin reducir y tablas de ocho bits.
pub fn suits(f: &Frame) -> bool {
    f.comps.len() == 3
        && f.comps
            .iter()
            .all(|c| c.h.is_power_of_two() && c.v.is_power_of_two() && c.h <= f.comps[0].h && c.v <= f.comps[0].v)
        && (f.comps[1].h, f.comps[1].v) == (f.comps[2].h, f.comps[2].v)
        && f.comps.iter().all(|c| f.qt[c.tq].iter().all(|&q| (1..=255).contains(&q)))
        && f.comps.iter().all(|c| c.bw > 0 && c.bh > 0)
}

fn steps(f: &Frame, c: usize) -> [f32; 64] {
    std::array::from_fn(|k| f32::from(f.qt[f.comps[c].tq][jpeg::ZIGZAG[k]]))
}

fn stats(c: &[i16], q: &[f32; 64]) -> [i8; 64] {
    let mut s = [0u64; 64];
    for row in c.chunks(64 * 4096) {
        let mut part = [0u32; 64];
        for b in row.as_chunks::<64>().0 {
            for k in 0..64 {
                part[k] += u32::from(b[k].unsigned_abs());
            }
        }
        for k in 0..64 {
            s[k] += u64::from(part[k]);
        }
    }
    let n = (c.len() / 64) as f64;
    std::array::from_fn(|k| (ln64(s[k] as f64 / n * f64::from(q[k]) + 0.05) * 16.).round().clamp(-127., 127.) as i8)
}

/// Los otros planos que ve el componente `c` en la franja `i`.
fn views<'a>(f: &Frame, c: usize, i: usize, known: &[&'a [i16]], q: &'a [[f32; 64]]) -> Vec<View<'a>> {
    let me = &f.comps[c];
    known
        .iter()
        .enumerate()
        .map(|(p, data)| {
            let o = &f.comps[p];
            let line = rows(f) * o.v * o.bw * 64;
            let end = data.len().min((i + 1) * line);
            View { c: &data[(i * line).min(end)..end], bw: o.bw, fh: o.h / me.h, fv: o.v / me.v, q: &q[p] }
        })
        .collect()
}

/// Escribe los coeficientes de la foto. `None` si no es de las que admite.
pub fn encode(isa: Isa, light: &Light, f: &mut Frame, out: &mut Vec<u8>) -> Option<()> {
    if !suits(f) || f.comps.iter().any(|c| c.coefs.iter().any(|x| x.unsigned_abs() > 2048)) {
        return None;
    }
    let count = f.mcuy.div_ceil(rows(f));
    let q: Vec<_> = (0..3).map(|c| steps(f, c)).collect();
    let mut planes: Vec<Vec<i16>> = f.comps.iter_mut().map(|c| std::mem::take(&mut c.coefs)).collect();
    planes.iter_mut().for_each(|p| jpeg::reorder(p, false));
    for c in 0..3 {
        let net = &light.nets[c];
        let (before, rest) = planes.split_at_mut(c);
        let known: Vec<&[i16]> = before.iter().map(|p| &p[..]).collect();
        let own = &mut rest[0];
        let stats = stats(own, &q[c]);
        out.extend(stats.map(|s| s as u8));
        let set = Setup::new(isa, net, &q[c], &stats);
        let mut counts = vec![0u32; 64 * 2 * CELLS];
        let mut tokens = Tokens { main: Vec::with_capacity(own.len()), ..Default::default() };
        let mut ends = vec![];
        let bw = f.comps[c].bw;
        for (i, part) in own.chunks_mut(rows(f) * f.comps[c].v * bw * 64).enumerate() {
            let prev = views(f, c, i, &known, &q);
            strip(isa, net, &set, part, bw, &prev, &mut Gather { hist: &mut counts, tokens: &mut tokens });
            ends.push((tokens.main.len(), tokens.raw.len(), tokens.runs.len()));
        }
        debug_assert_eq!(ends.len(), count);
        let hist: Vec<[u32; N]> = (0..64 * CONTEXTS)
            .map(|i| {
                let at = i / CONTEXTS * 2 * CELLS + i % CONTEXTS * 32;
                std::array::from_fn(|s| counts[at + s] + counts[at + CELLS + s])
            })
            .collect();
        let mut table = vec![];
        frequencies_of(isa, net, &q[c], &mut table);
        adapt(&hist, &mut table, out);
        // Un símbolo sin frecuencia no se podría leer: antes que eso, la foto va por otro método.
        if hist.iter().zip(&table).any(|(h, f)| h.iter().zip(f).any(|(&h, &f)| h > 0 && f == 0)) {
            return None;
        }
        let lines: Vec<Line> = table.iter().map(Line::new).collect();
        let mut from = (0, 0, 0);
        for end in ends {
            let at = out.len();
            out.extend([0; 4]);
            let Tokens { main, raw, runs } = &tokens;
            emit(&main[from.0..end.0], &raw[from.1..end.1], &runs[from.2..end.2], &lines, out);
            let n = (out.len() - at - 4) as u32;
            out[at..at + 4].copy_from_slice(&n.to_le_bytes());
            from = end;
        }
    }
    for (c, mut p) in f.comps.iter_mut().zip(planes) {
        jpeg::reorder(&mut p, true);
        c.coefs = p;
    }
    Some(())
}

fn take<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (n, rest) = input.split_first_chunk::<4>()?;
    let (a, b) = rest.split_at_checked(u32::from_le_bytes(*n) as usize)?;
    *input = b;
    Some(a)
}

/// Una franja pendiente: su parte de cada plano y los datos comprimidos.
type Task<'a> = ([&'a mut [i16]; 3], [&'a [u8]; 3]);

/// Lee los coeficientes de la foto, en orden natural, con hasta `threads` hilos.
pub fn decode(isa: Isa, light: &Light, f: &mut Frame, mut input: &[u8], threads: usize) -> Option<()> {
    if !suits(f) {
        return None;
    }
    let line = rows(f);
    let count = f.mcuy.div_ceil(line);
    let q: Vec<_> = (0..3).map(|c| steps(f, c)).collect();
    let (mut sets, mut readers, mut data) = (vec![], vec![], vec![[&[][..]; 3]; count]);
    for c in 0..3 {
        let (s, rest) = input.split_first_chunk::<64>()?;
        input = rest;
        sets.push(Setup::new(isa, &light.nets[c], &q[c], &s.map(|x| x as i8)));
        let mut table = vec![];
        frequencies_of(isa, &light.nets[c], &q[c], &mut table);
        restore(take(&mut input)?, &mut table)?;
        readers.push(table.iter().map(Line::new).collect::<Vec<_>>());
        for d in &mut data {
            d[c] = take(&mut input)?;
        }
    }
    if !input.is_empty() {
        return None;
    }
    let mut planes: Vec<Vec<i16>> = f.comps.iter().map(|c| vec![0; c.bw * c.bh * 64]).collect();
    {
        let mut parts: Vec<_> =
            planes.iter_mut().zip(&f.comps).map(|(p, c)| p.chunks_mut(line * c.v * c.bw * 64)).collect();
        let tasks: Vec<Mutex<Option<Task>>> = data
            .into_iter()
            .map(|d| Some(Mutex::new(Some(([parts[0].next()?, parts[1].next()?, parts[2].next()?], d)))))
            .collect::<Option<_>>()?;
        let next = AtomicUsize::new(0);
        let failed = AtomicUsize::new(0);
        let work = || {
            while let Some(task) = tasks.get(next.fetch_add(1, Ordering::Relaxed)) {
                let (mut own, data) = task.lock().unwrap().take().expect("franja repetida");
                for c in 0..3 {
                    let (before, rest) = own.split_at_mut(c);
                    let prev: Vec<View> = before
                        .iter()
                        .enumerate()
                        .map(|(p, d)| {
                            let (o, me) = (&f.comps[p], &f.comps[c]);
                            View { c: d, bw: o.bw, fh: o.h / me.h, fv: o.v / me.v, q: &q[p] }
                        })
                        .collect();
                    let fine = Decoder::new(&readers[c], data[c]).is_some_and(|mut d| {
                        strip(isa, &light.nets[c], &sets[c], rest[0], f.comps[c].bw, &prev, &mut d) && d.finished()
                    });
                    if !fine {
                        failed.fetch_add(1, Ordering::Relaxed);
                        next.store(usize::MAX / 2, Ordering::Relaxed);
                        return;
                    }
                }
                own.into_iter().for_each(|p| jpeg::reorder(p, true));
            }
        };
        if threads > 1 && count > 1 {
            std::thread::scope(|s| (0..threads.min(count)).for_each(|_| drop(s.spawn(work))));
        } else {
            work();
        }
        if failed.into_inner() > 0 {
            return None;
        }
    }
    for (c, p) in f.comps.iter_mut().zip(planes) {
        c.coefs = p;
    }
    Some(())
}

/// Instrucciones de este equipo.
pub fn isa() -> Isa {
    crate::simd::detect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Una foto con bordes, ruido y algunos valores extremos. `ratio` es el submuestreo del color.
    pub fn frame(w: usize, h: usize, ratio: (u8, u8), quality: u8, seed: u32) -> Frame {
        let im = image::RgbImage::from_fn(16, 16, |a, b| image::Rgb([a as u8 * 9, b as u8 * 7, 80]));
        let mut b = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, quality).encode_image(&im).unwrap();
        let at = b.windows(2).position(|m| m == [255, 192]).unwrap();
        b[at + 5..at + 9].copy_from_slice(&[(h >> 8) as u8, h as u8, (w >> 8) as u8, w as u8]);
        b[at + 11] = ratio.0 << 4 | ratio.1;
        let mut f = jpeg::parse_header(&b).unwrap().0;
        let mut s = seed;
        let mut rnd = || {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 9) as i32
        };
        for c in &mut f.comps {
            c.coefs = vec![0; c.bw * c.bh * 64];
            let mut dc = 0;
            for (i, b) in c.coefs.as_chunks_mut::<64>().0.iter_mut().enumerate() {
                dc = (dc + rnd() % 41 - 20).clamp(-900, 900);
                b[0] = dc as i16;
                for (k, v) in b.iter_mut().enumerate().skip(1) {
                    let top = 60 / (k as i32 % 8 + k as i32 / 8 + 1) + 1;
                    *v = ((rnd() % top) * (rnd() % 3 - 1)) as i16;
                }
                if i % 97 == 5 {
                    b[rnd() as usize % 64] = [2047, -2047, 2048, -2048][rnd() as usize % 4];
                }
            }
        }
        f
    }

    fn all() -> Vec<Isa> {
        let mut all = vec![Isa::Scalar, isa()];
        #[cfg(target_arch = "x86_64")]
        if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") && is_x86_feature_detected!("bmi2") {
            all.push(Isa::Avx2);
        }
        all
    }

    /// Casos independientes repartidos entre todos los hilos del equipo.
    fn share(n: usize, f: impl Fn(usize) + Sync) {
        let next = AtomicUsize::new(0);
        let work = || {
            while let Some(i) = Some(next.fetch_add(1, Ordering::Relaxed)).filter(|&i| i < n) {
                f(i)
            }
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        std::thread::scope(|s| (0..threads.min(n)).for_each(|_| drop(s.spawn(work))));
    }

    fn check(mut f: Frame) -> Vec<u8> {
        let net = Light::included(1).unwrap();
        let want: Vec<_> = f.comps.iter().map(|c| c.coefs.clone()).collect();
        let mut base = vec![];
        for isa in all() {
            let mut out = vec![];
            encode(isa, net, &mut f, &mut out).unwrap();
            assert!(f.comps.iter().zip(&want).all(|(c, w)| c.coefs == *w));
            if base.is_empty() {
                base = out;
            } else {
                assert!(base == out, "{isa:?} no escribe lo mismo");
            }
        }
        for isa in all() {
            for threads in [1, 3] {
                f.comps.iter_mut().for_each(|c| c.coefs.clear());
                decode(isa, net, &mut f, &base, threads).unwrap();
                assert!(f.comps.iter().zip(&want).all(|(c, w)| c.coefs == *w), "{isa:?} no lee lo mismo");
            }
        }
        base
    }

    #[test]
    fn exact_on_every_cpu() {
        check(frame(610, 1090, (2, 1), 97, 1));
        check(frame(200, 600, (1, 1), 90, 2));
        check(frame(1300, 140, (2, 2), 80, 3));
    }

    #[test]
    fn odd_sizes() {
        let sizes = [(1, 1), (8, 530), (530, 8), (17, 33), (90, 1030)];
        let ratios = [(1, 1), (2, 1), (1, 2), (2, 2), (4, 1)];
        share(25, |i| {
            let (w, h) = sizes[i / 5];
            check(frame(w, h, ratios[i % 5], 95, i as u32 / 5 + 7));
        });
    }

    #[test]
    fn plain_and_extreme_photos() {
        let mut f = frame(200, 150, (2, 1), 95, 4);
        f.comps.iter_mut().for_each(|c| c.coefs.fill(0));
        check(f);
        let mut f = frame(200, 150, (2, 1), 100, 4);
        for c in &mut f.comps {
            for (i, v) in c.coefs.iter_mut().enumerate() {
                *v = if (i * 7919) % 13 < 6 { 2048 } else { -2048 };
            }
        }
        check(f);
        // Fuera del intervalo que admite un JPEG normal.
        let mut f = frame(200, 150, (2, 1), 100, 4);
        f.comps[1].coefs[77] = 2049;
        assert!(encode(isa(), Light::included(1).unwrap(), &mut f, &mut vec![]).is_none());
    }

    #[test]
    fn damaged_data_is_refused() {
        let net = Light::included(1).unwrap();
        let mut f = frame(90, 560, (2, 1), 95, 5);
        let want: Vec<_> = f.comps.iter().map(|c| c.coefs.clone()).collect();
        let mut good = vec![];
        encode(isa(), net, &mut f, &mut good).unwrap();
        let empty = || {
            let mut f = frame(90, 560, (2, 1), 95, 5);
            f.comps.iter_mut().for_each(|c| c.coefs.clear());
            f
        };
        share(60, |i| {
            let (mut bad, mut f) = (good.clone(), empty());
            let at = i * 7919 % bad.len();
            bad[at] ^= 1 << (i % 8);
            for isa in all() {
                // Puede dar otros coeficientes, que rechaza la suma del original, pero nunca fallar.
                let fine = decode(isa, net, &mut f, &bad, 1 + i % 2).is_some();
                assert!(!fine || f.comps.iter().zip(&want).any(|(c, w)| c.coefs != *w));
            }
        });
        for n in [0, 1, 63, 64, 70, good.len() / 2, good.len() - 1] {
            assert!(decode(isa(), net, &mut f, &good[..n], 2).is_none());
        }
        good.push(0);
        assert!(decode(isa(), net, &mut f, &good, 2).is_none());
    }

    #[test]
    fn tables_are_complete() {
        let net = Light::included(1).unwrap();
        for step in [1., 4., 17., 255.] {
            let mut base: Vec<Row> = vec![];
            for isa in all() {
                for net in &net.nets {
                    let mut t = vec![];
                    frequencies_of(isa, net, &[step; 64], &mut t);
                    assert!(t.iter().all(|r| r.iter().sum::<u32>() == TOTAL));
                    for (s, line) in t.iter().step_by(977).map(Line::new).enumerate() {
                        let at = (s as u32 * 2857) % TOTAL;
                        let (start, f) = line.at(line.find::<f32>(at));
                        assert!((start..start + f).contains(&at));
                    }
                    base = if base.is_empty() || base.len() != t.len() { t } else { base };
                }
            }
        }
    }
}
