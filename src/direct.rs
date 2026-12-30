//! Camino neuronal de 8 bits. La red ve cada coeficiente como dos bytes: su
//! valor respecto a la desviación típica y el logaritmo de su magnitud. Todas
//! las capas anchas son sumas enteras exactas y cada valor se guarda con un
//! solo intervalo de la distribución que resulta.
//!
//! Los bloques se recorren en diagonales (columna + 2·fila = t). Todos los de
//! una diagonal disponen ya de sus vecinos y se evalúan por lotes.
use crate::coef::{Link, Plane, LAM};
use crate::int8::{Dense8, Input, Running};
use crate::mixture::Batch;
use crate::nn::Tensors;
use crate::range::Range;
use crate::simd::{ln64, Isa, V};
use std::sync::atomic::Ordering;

/// Bloques por lote. Los datos intermedios de un lote caben en la caché L2.
const LOT: usize = 96;
/// Bytes por unidad de cada tipo de entrada.
const UNIT: f32 = 21.;
const OCTAVE: f32 = 18.;
const LOGQ: f32 = 46.;
const LEVEL: f32 = 127.;
/// Valores centrados por debajo de los signos: 128 significa cero.
const MID: u8 = 128;

pub struct Net8 {
    group: usize,
    h: usize,
    a: usize,
    pub nf: usize,
    /// (plano, dy, dx) de cada bloque de contexto. 0 = propio, 1.. = planos anteriores
    ctx: Vec<(usize, i32, i32)>,
    sig: [f32; 64],
    fsig: [f32; 64],
    dec: Vec<f32>,
    /// Entradas que cambian con el bloque y constantes de la foto.
    inp: Dense8,
    fixed: Dense8,
    /// Cada capa del tronco recibe las salidas de todas las anteriores.
    res: Vec<Dense8>,
    to_a: Dense8,
    gate: Option<Dense8>,
    ar: Head,
    out: Vec<Dense8>,
    /// Corrección lineal con los coeficientes del mismo grupo: [k][2·j][16]
    inner: Vec<f32>,
    lin: Vec<Dense8>,
}

/// Cómo llegan al cabezal los coeficientes que ya se conocen.
enum Head {
    /// Cada grupo proyecta con sus propios pesos todos los coeficientes anteriores.
    Whole(Vec<(Dense8, Vec<f32>)>),
    /// Todos comparten la proyección, que va sumando los coeficientes de cada
    /// grupo que termina. Solo cambian la escala y el sesgo.
    Shared(Running),
}

/// Entradas con signo, logaritmos y activaciones.
const SIGNED: Input = (MID, 254);
const LOG: Input = (0, 255);
const ACTIVE: Input = (0, 255);

/// Pares (valor, logaritmo), entrelazados de cuatro en cuatro.
fn pairs(n: usize) -> Vec<Input> {
    (0..2 * n).map(|i| if i % 8 < 4 { SIGNED } else { LOG }).collect()
}

impl Net8 {
    /// Red del componente `which`, que solo puede consultar los planos anteriores.
    pub fn from_tensors(t: &Tensors, pre: &str, which: usize) -> Option<Net8> {
        let g = |n: &str| t.0.get(&format!("{pre}{n}")).map(|(d, v)| (&d[..], &v[..]));
        let v = |n: &str| g(n).map(|x| x.1);
        let shape = v("shape")?;
        let at = |i: usize| shape.get(i).map(|&x| x as usize);
        let (group, h, a, layers, gates, nf) = (at(0)?, at(1)?, at(2)?, at(3)?, at(4)?, at(5)?);
        if !(1..=16).contains(&group) || h % 64 != 0 || a % 64 != 0 || h == 0 || a == 0 || h.max(a) > 4096 {
            return None;
        }
        if !group.is_power_of_two() || layers > 8 || gates > 16 || nf > 4 {
            return None;
        }
        let ctx: Vec<_> =
            v("ctx")?.as_chunks::<3>().0.iter().map(|c| (c[0] as usize, c[1] as i32, c[2] as i32)).collect();
        let nin = ctx.len() * 128 + nf * 64 + 4;
        let mut zp = vec![];
        ctx.iter().for_each(|_| zp.extend(pairs(64)));
        zp.resize(nin, SIGNED);
        // Los pesos llegan por filas de salida, cada una con su escala y su sesgo.
        let dense = |name: &str, zp: &[Input]| -> Option<Dense8> {
            let (d, w) = g(&format!("{name}.q"))?;
            Dense8::new(d[1], d[0], w, v(&format!("{name}.s"))?, v(&format!("{name}.b"))?, zp)
        };
        let inp = dense("inp", &zp)?;
        let mut zc = vec![LOG; 64];
        zc.resize(128, (MID, 255));
        let fixed = Dense8::new(128, h, v("fixed.q")?, v("inp.s")?, v("inp.b")?, &zc)?;
        let res =
            (0..layers).map(|i| dense(&format!("res{i}"), &vec![ACTIVE; h * (i + 1)])).collect::<Option<Vec<_>>>()?;
        let wide = vec![ACTIVE; h * (layers + 1)];
        let to_a = dense("toa", &wide)?;
        let gate = if gates > 0 { Some(dense("gate", &wide)?) } else { None };
        // Cabezal: cada grupo usa los coeficientes que lo preceden.
        let groups = 64 / group;
        let (aw, sc, bi, gain) = (v("ar.q")?, v("ar.s")?, v("ar.b")?, v("ar.g")?);
        let ar = if at(6).unwrap_or(0) != 0 {
            // Los valores del grupo y después sus logaritmos.
            let zp: Vec<_> = (0..2 * group).map(|j| if j < group { SIGNED } else { LOG }).collect();
            Head::Shared(Running::new(a, &zp, aw, sc, gain, bi).filter(|_| gain.len() == groups * a)?)
        } else {
            if [sc, bi, gain].iter().any(|x| x.len() != groups * a) {
                return None;
            }
            let mut ar = vec![];
            let mut from = 0;
            for i in 0..groups {
                let ni = (2 * i * group).next_multiple_of(8);
                let w = aw.get(from..from + ni * a)?;
                from += ni * a;
                let r = i * a..(i + 1) * a;
                ar.push((Dense8::new(ni, a, w, &sc[r.clone()], &bi[r.clone()], &pairs(ni / 2))?, gain[r].to_vec()));
            }
            if from != aw.len() {
                return None;
            }
            Head::Whole(ar)
        };
        let (ow, os, ob) = (v("out.q")?, v("out.s")?, v("out.b")?);
        if ow.len() != 64 * 16 * a || os.len() != 1024 || ob.len() != 1024 {
            return None;
        }
        let out = (0..64)
            .map(|k| {
                let r = k * 16..(k + 1) * 16;
                Dense8::new(a, 16, &ow[r.start * a..r.end * a], &os[r.clone()], &ob[r], &vec![ACTIVE; a])
            })
            .collect::<Option<Vec<_>>>()?;
        let inner = v("inner")?.to_vec();
        let mut lin = vec![];
        if gates > 0 {
            let (lw, ls) = (v("lin.q")?, v("lin.s")?);
            if gates != 16 || lw.len() != 64 * 16 * 64 || ls.len() != 1024 {
                return None;
            }
            for k in 0..64 {
                let w: Vec<f32> = (0..16).flat_map(|l| &lw[(k * 16 + l) * 64..][..k]).copied().collect();
                lin.push(Dense8::new(k, 16, &w, &ls[k * 16..(k + 1) * 16], &[0.; 16], &vec![SIGNED; k])?);
            }
        }
        let fits = inp.ni == nin
            && inp.no == h
            && res.iter().enumerate().all(|(i, r)| r.ni == h * (i + 1) && r.no == h)
            && (to_a.ni, to_a.no) == (wide.len(), a)
            && gate.as_ref().is_none_or(|g| (g.ni, g.no) == (wide.len(), 16))
            && inner.len() == 64 * 2 * group * 16
            && ctx.iter().all(|c| {
                c.0 <= which && c.1.abs() <= 2 && c.2.abs() <= 2 && (c.0 > 0 || c.1 < 0 || c.1 == 0 && c.2 < 0)
            });
        let scales = |n: &str| -> Option<[f32; 64]> {
            v(n)?.try_into().ok().filter(|s: &[f32; 64]| s.iter().all(|s| s.is_normal() && *s > 0. && *s < 1e6))
        };
        fits.then_some(Net8 {
            group,
            h,
            a,
            nf,
            ctx,
            sig: scales("sig")?,
            fsig: scales("fsig")?,
            dec: v("dec").filter(|d| d.len() == nf)?.to_vec(),
            inp,
            fixed,
            res,
            to_a,
            gate,
            ar,
            out,
            inner,
            lin,
        })
    }
}

/// Dos bytes por valor: múltiplos de la desviación típica y log2(1+|v|) lineal por tramos.
#[inline(always)]
#[allow(clippy::manual_clamp)] // max y min descartan además un NaN
fn pair(v: f32, unit: f32) -> (u8, u8) {
    let u = (v * unit).max(-126.).min(126.).round_ties_even();
    let log = ((1. + v.abs()).to_bits() - 0x3f80_0000) as i32 as f32 * (OCTAVE / 8_388_608.);
    // Ambos resultados están acotados antes de convertirlos.
    unsafe {
        ((u + 128.).to_int_unchecked::<i32>() as u8, log.round_ties_even().min(255.).to_int_unchecked::<i32>() as u8)
    }
}

/// Los 128 bytes de un bloque, sin descontar todavía la referencia de k=0.
#[inline(always)]
fn block(c: &[i16; 64], q: &[f32; 64], unit: &[f32; 64], out: &mut [u8]) {
    let (mut u, mut l) = ([0u8; 64], [0u8; 64]);
    for k in 0..64 {
        (u[k], l[k]) = pair(f32::from(c[k]) * q[k], unit[k]);
    }
    for (i, o) in out.as_chunks_mut::<8>().0.iter_mut().enumerate().take(16) {
        o[..4].copy_from_slice(&u[4 * i..4 * i + 4]);
        o[4..].copy_from_slice(&l[4 * i..4 * i + 4]);
    }
}

/// Últimos bloques ya convertidos de cada fila de un plano anterior.
struct Ring {
    tag: Vec<usize>,
    data: Vec<u8>,
}
const RING: usize = 16;
impl Ring {
    fn new(rows: usize) -> Ring {
        Ring { tag: vec![usize::MAX; rows * RING], data: vec![0; rows * RING * 128] }
    }
}

/// Traspone n filas de 64 valores a columnas de paso `step`, o al revés.
#[inline(always)]
unsafe fn turn<T: V>(rows: usize, cols: usize, src: &[f32], from: usize, dst: &mut [f32], step: usize) {
    let (r16, c16) = (rows.next_multiple_of(16), cols.next_multiple_of(16));
    assert!(src.len() >= (r16 - 1) * from + c16 && dst.len() >= (c16 - 1) * step + r16);
    for r in (0..rows).step_by(16) {
        for c in (0..cols).step_by(16) {
            T::columns(src.as_ptr().add(r * from + c), from, dst.as_mut_ptr().add(c * step + r), step);
        }
    }
}

/// Guarda o lee `pl`. Al leer se rellena `pl.c`. `prev` son los planos ya conocidos.
/// Devuelve false si se abandona a medias.
#[allow(clippy::too_many_arguments)]
pub fn code_plane<C: Range>(
    isa: Isa,
    net: &Net8,
    st: &[i8; 64],
    pl: &mut Plane,
    prev: &[&Plane],
    link: &Link,
    co: &mut C,
) -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        #[target_feature(enable = "avx512f,avx2,fma,bmi2")]
        unsafe fn a512<C: Range>(
            net: &Net8,
            st: &[i8; 64],
            pl: &mut Plane,
            prev: &[&Plane],
            link: &Link,
            co: &mut C,
        ) -> bool {
            plane::<__m512, C>(Isa::Avx512, net, st, pl, prev, link, co)
        }
        #[target_feature(enable = "avx2,fma,bmi2")]
        unsafe fn a256<C: Range>(
            net: &Net8,
            st: &[i8; 64],
            pl: &mut Plane,
            prev: &[&Plane],
            link: &Link,
            co: &mut C,
        ) -> bool {
            plane::<__m256, C>(Isa::Avx2, net, st, pl, prev, link, co)
        }
        match isa {
            Isa::Avx512 => return unsafe { a512(net, st, pl, prev, link, co) },
            Isa::Avx2 => return unsafe { a256(net, st, pl, prev, link, co) },
            _ => {}
        }
    }
    #[cfg(target_arch = "aarch64")]
    if isa == Isa::Neon {
        return unsafe { plane::<crate::simd::Neon, C>(isa, net, st, pl, prev, link, co) };
    }
    unsafe { plane::<f32, C>(isa, net, st, pl, prev, link, co) }
}

#[inline(always)]
#[allow(clippy::manual_clamp)] // también aquí se descartan los NaN
unsafe fn plane<T: V, C: Range>(
    isa: Isa,
    net: &Net8,
    st: &[i8; 64],
    pl: &mut Plane,
    prev: &[&Plane],
    link: &Link,
    co: &mut C,
) -> bool {
    let (bw, bh, nf, q) = (pl.bw, pl.bh, net.nf, pl.q);
    assert!(link.fp.nf == nf && pl.c.len() == bw * bh * 64);
    assert!(net.ctx.iter().all(|c| c.0 <= prev.len()));
    let unit: [f32; 64] = std::array::from_fn(|k| UNIT / net.sig[k]);
    let funit: [f32; 64] = std::array::from_fn(|k| UNIT / net.fsig[k]);
    let iq: [f32; 64] = std::array::from_fn(|k| 1. / q[k]);
    let width = net.inp.ni;
    // Las entradas constantes se incorporan una sola vez al sesgo.
    let mut bias = vec![];
    {
        let mut c = [0u8; 128];
        for k in 0..64 {
            c[k] = (ln64(f64::from(q[k])) * f64::from(LOGQ)).round().clamp(0., 255.) as u8;
            c[64 + k] = (i32::from(st[k]) + i32::from(MID)) as u8;
        }
        net.fixed.floats(isa, 1, &c, 128, &mut bias);
    }
    let mut own = vec![0u8; bh * 8 * 128];
    let mut rings: Vec<_> = prev.iter().map(|p| Ring::new(p.bh)).collect();
    let mut x = vec![0u8; LOT * width];
    let hs = net.h * (net.res.len() + 1);
    let mut hidden = vec![0u8; LOT * hs];
    let mut layer = vec![0u8; LOT * net.h];
    let (mut av, mut gates, mut mix) = (vec![], vec![], vec![]);
    // Las columnas de la mezcla se leen de 16 en 16 bloques.
    let mut out = vec![0f32; LOT * 16];
    let mut z = vec![0u8; LOT * net.a];
    let mut known = vec![0u8; LOT * 128];
    // Coeficientes del último grupo y suma de su proyección con las anteriores.
    let (fw, sums) = if let Head::Shared(ar) = &net.ar { (ar.width, LOT * net.a) } else { (0, 0) };
    let (mut fresh, mut sums) = (vec![0u8; LOT * fw], vec![0i32; sums]);
    let mut signed = vec![0u8; LOT * 64];
    let mut refs = [0f32; LOT];
    let mut shift = [0f32; LOT];
    let mut vals = vec![0i16; 64 * LOT];
    // Huella por bloques y por columnas: [k][acumulador][bloque]
    let mut frow = vec![0f32; nf * LOT * 64];
    let mut fcol = vec![0f32; 64 * nf * LOT];
    let mut stats = [vec![0f32; 64 * LOT], vec![0f32; 64 * LOT], vec![0f32; 64 * LOT]];
    let mut rows = [vec![0f32; 64 * LOT], vec![0f32; 64 * LOT], vec![0f32; 64 * LOT]];
    let mut near = vec![0f32; net.group * 2 * LOT];
    let mut bt = Batch::default();
    bt.reserve(LOT);
    let empty = link.fp.is_empty();

    for t in 0..bw + 2 * (bh - 1) {
        let r0 = (t + 1).saturating_sub(bw).div_ceil(2);
        let r1 = bh.min(t / 2 + 1);
        if r0 >= r1 {
            continue;
        }
        if co.full() || !link.wait(t) {
            return false;
        }
        for start in (r0..r1).step_by(LOT) {
            let n = LOT.min(r1 - start);
            let place = |b: usize| (start + b, t - 2 * (start + b));
            // --- entradas del tronco
            for b in 0..n {
                let (r, c) = place(b);
                let row = &mut x[b * width..(b + 1) * width];
                // Posición real del vecino pedido, o ninguna en la primera esquina.
                let find = |dy: i32, dx: i32| -> Option<(usize, usize)> {
                    let cc = (c as i32 + dx).clamp(0, bw as i32 - 1) as usize;
                    if dy < 0 && r as i32 + dy >= 0 || dy == 0 && c as i32 + dx >= 0 {
                        Some(((r as i32 + dy) as usize, cc))
                    } else if r > 0 {
                        Some((r - 1, c))
                    } else if c > 0 {
                        Some((r, c - 1))
                    } else {
                        None
                    }
                };
                let dc = |p: Option<(usize, usize)>| p.map_or(0., |(r, c)| f32::from(pl.c[(r * bw + c) * 64]) * q[0]);
                let mean = (dc(find(0, -1)) + dc(find(-1, 0))) * 0.5;
                refs[b] = mean;
                for (o, &(p, dy, dx)) in row.as_chunks_mut::<128>().0.iter_mut().zip(&net.ctx) {
                    let level = if p == 0 {
                        let at = find(dy, dx);
                        if let Some((r, c)) = at {
                            o.copy_from_slice(&own[(r * 8 + c % 8) * 128..][..128]);
                        } else {
                            for o in o.as_chunks_mut::<8>().0 {
                                *o = [MID, MID, MID, MID, 0, 0, 0, 0];
                            }
                        }
                        dc(at) - mean
                    } else {
                        let s = prev[p - 1];
                        let near = |dy: i32, dx: i32| {
                            let rr = ((r * s.vs / pl.vs) as i32 + dy).clamp(0, s.bh as i32 - 1) as usize;
                            let cc = ((c * s.hs / pl.hs) as i32 + dx).clamp(0, s.bw as i32 - 1) as usize;
                            (rr, cc)
                        };
                        let (rr, cc) = near(dy, dx);
                        let ring = &mut rings[p - 1];
                        let slot = rr * RING + cc % RING;
                        let data = &mut ring.data[slot * 128..(slot + 1) * 128];
                        let src = s.blk(rr, cc);
                        if ring.tag[slot] != cc {
                            ring.tag[slot] = cc;
                            block(src.try_into().unwrap(), &s.q, &unit, data);
                        }
                        o.copy_from_slice(data);
                        let (rr, cc) = near(0, 0);
                        f32::from(src[0]) * s.q[0] - f32::from(s.blk(rr, cc)[0]) * s.q[0]
                    };
                    (o[0], o[4]) = pair(level, unit[0]);
                }
                let mut o = net.ctx.len() * 128;
                let acc = link.fp.blk(r * bw + c);
                for j in 0..nf {
                    let f = &mut frow[(j * LOT + b) * 64..][..64];
                    if !empty {
                        let (num, den) = acc[j * 128..(j + 1) * 128].split_at(64);
                        for k in 0..64 {
                            f[k] = num[k] / (den[k] + LAM);
                        }
                    }
                    for (k, o) in row[o..o + 64].iter_mut().enumerate() {
                        let v = (f[k] * funit[k]).max(-126.).min(126.).round_ties_even() + 128.;
                        *o = v.to_int_unchecked::<i32>() as u8;
                    }
                    o += 64;
                }
                let e = mean * (1. / 1024.);
                for (o, e) in row[o..o + 4].iter_mut().zip([e, e * e, e * e * e, e * e * e * e]) {
                    *o = ((e * LEVEL).clamp(-126., 126.).round_ties_even() + 128.) as u8;
                }
                if !C::DECODING {
                    let i = (r * bw + c) * 64;
                    for (k, &v) in pl.c[i..i + 64].iter().enumerate() {
                        vals[k * LOT + b] = v;
                    }
                }
            }
            if !empty {
                for j in 0..nf {
                    turn::<T>(n, 64, &frow[j * LOT * 64..(j + 1) * LOT * 64], 64, &mut fcol[j * LOT..], nf * LOT);
                }
            }
            // --- tronco
            net.inp.bytes(isa, n, &x, width, &bias, None, &mut hidden, hs);
            for (i, m) in net.res.iter().enumerate() {
                m.bytes(isa, n, &hidden, hs, &m.bias, None, &mut layer, net.h);
                for (h, l) in hidden.chunks_exact_mut(hs).zip(layer.chunks_exact(net.h)).take(n) {
                    h[(i + 1) * net.h..(i + 2) * net.h].copy_from_slice(l);
                }
            }
            net.to_a.floats(isa, n, &hidden, hs, &mut av);
            if let Some(g) = &net.gate {
                g.floats(isa, n, &hidden, hs, &mut gates);
            }
            // --- cabezal
            for k in 0..64 {
                let inside = k % net.group;
                if inside == 0 {
                    match &net.ar {
                        Head::Whole(ar) => {
                            let (ar, gain) = &ar[k / net.group];
                            ar.bytes(isa, n, &known, 128, &ar.bias, Some((&av, gain)), &mut z, net.a);
                        }
                        Head::Shared(ar) => {
                            if k == 0 {
                                ar.begin(isa, n, &av, &mut sums);
                            }
                            ar.step(isa, k / net.group, n, &fresh, &mut sums, &mut z);
                        }
                    }
                }
                net.out[k].floats(isa, n, &z, net.a, &mut out);
                if inside > 0 {
                    let w = &net.inner[k * 2 * net.group * 16..][..2 * inside * 16];
                    for b in 0..n {
                        let o = out.as_mut_ptr().add(b * 16);
                        for i in (0..16).step_by(T::N) {
                            let mut s = T::load(o.add(i));
                            for j in 0..2 * inside {
                                s = T::splat(*near.get_unchecked(j * LOT + b))
                                    .fma(T::load(w.as_ptr().add(j * 16 + i)), s);
                            }
                            s.store(o.add(i));
                        }
                    }
                }
                if k == 0 {
                    shift[..n].copy_from_slice(&refs[..n]);
                } else if net.gate.is_some() {
                    net.lin[k].floats(isa, n, &signed, 64, &mut mix);
                    for b in 0..n {
                        let (g, m) = (&gates[b * 16..b * 16 + 16], &mix[b * 16..b * 16 + 16]);
                        // Orden de suma fijo para todas las rutas.
                        let a: [f32; 8] = std::array::from_fn(|i| g[i] * m[i] + g[i + 8] * m[i + 8]);
                        let a: [f32; 4] = std::array::from_fn(|i| a[i] + a[i + 4]);
                        shift[b] = ((a[0] + a[2]) + (a[1] + a[3])) * net.sig[k];
                    }
                } else {
                    shift[..n].fill(0.);
                }
                bt.prepare::<T>(
                    n,
                    &out,
                    net.sig[k],
                    iq[k],
                    &shift,
                    &fcol[k * nf * LOT..(k + 1) * nf * LOT],
                    nf,
                    !empty,
                );
                let v = &mut vals[k * LOT..(k + 1) * LOT];
                if C::DECODING {
                    for (b, v) in v.iter_mut().enumerate().take(n) {
                        *v = bt.decode::<T, C>(co, k, b, q[k]);
                    }
                } else {
                    bt.encode::<T, C>(co, k, n, q[k], v);
                }
                // --- entradas para los siguientes coeficientes
                let (mut u, mut l, mut real) = ([0u8; LOT], [0u8; LOT], [0f32; LOT]);
                for b in 0..n {
                    real[b] = f32::from(v[b]) * q[k];
                    (u[b], l[b]) = pair(if k == 0 { real[b] - refs[b] } else { real[b] }, unit[k]);
                }
                let at = k / 4 * 8 + k % 4;
                for b in 0..n {
                    known[b * 128 + at] = u[b];
                    known[b * 128 + at + 4] = l[b];
                    signed[b * 64 + k] = u[b];
                }
                if fw > 0 {
                    for b in 0..n {
                        fresh[b * fw + inside] = u[b];
                        fresh[b * fw + net.group + inside] = l[b];
                    }
                }
                if inside + 1 < net.group {
                    let (a, c) = near[2 * inside * LOT..][..2 * LOT].split_at_mut(LOT);
                    for b in 0..n {
                        a[b] = f32::from(u[b]) - f32::from(MID);
                        c[b] = f32::from(l[b]);
                    }
                }
                if !empty {
                    let r = k * LOT..(k + 1) * LOT;
                    stats[0][r.clone()].copy_from_slice(&bt.mean[..LOT]);
                    stats[1][r.clone()].copy_from_slice(&bt.var[..LOT]);
                    stats[2][r].copy_from_slice(&real);
                }
            }
            if !empty {
                for (s, r) in stats.iter().zip(&mut rows) {
                    turn::<T>(64, n, s, LOT, r, 64);
                }
            }
            for b in 0..n {
                let (r, c) = place(b);
                own[(r * 8 + c % 8) * 128..][..128].copy_from_slice(&known[b * 128..(b + 1) * 128]);
                if C::DECODING {
                    let i = (r * bw + c) * 64;
                    for (k, v) in pl.c[i..i + 64].iter_mut().enumerate() {
                        *v = vals[k * LOT + b];
                    }
                }
                if empty {
                    continue;
                }
                let line = |i: usize| -> &[f32; 64] { rows[i][b * 64..(b + 1) * 64].try_into().unwrap() };
                let (mean, var, real) = (line(0), line(1), line(2));
                let (mut w, mut e) = ([0f32; 64], [0f32; 64]);
                for k in 0..64 {
                    // Residuo recortado a cuatro desviaciones, con peso 1/varianza.
                    let v = var[k] + q[k] * q[k] * (1. / 12.);
                    let lim = 4. * v.sqrt();
                    w[k] = 1. / v;
                    e[k] = (real[k] - mean[k]).max(-lim).min(lim) * w[k];
                }
                let acc = link.fp.blk(r * bw + c);
                for (a, &d) in acc.as_chunks_mut::<128>().0.iter_mut().zip(&net.dec) {
                    let (num, den) = a.split_at_mut(64);
                    for k in 0..64 {
                        num[k] = num[k] * d + e[k];
                        den[k] = den[k] * d + w[k];
                    }
                }
            }
        }
        link.me.store(t + 1, Ordering::Release);
        co.advance(r1 - r0);
        link.pulse.add(r1 - r0);
    }
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::coef::Fingerprint;
    use crate::job::Pulse;
    use crate::range::{Meter, Reader, Writer};
    use crate::stream::Nets;
    use std::sync::atomic::AtomicUsize;

    /// Tres planos 4:2:2 con textura, zonas lisas y valores extremos.
    pub(crate) fn photo(seed: u32, step: f32) -> Vec<Plane> {
        let mut s = seed;
        let mut rnd = |n: u32| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            ((s >> 8) % n) as i32
        };
        [2, 1, 1]
            .map(|hs| {
                let (bw, bh) = (13 * hs, 11);
                let mut c = vec![0i16; bw * bh * 64];
                for (i, c) in c.iter_mut().enumerate() {
                    let (block, k) = (i / 64, i % 64);
                    let spread = if block % 5 == 0 { 1 } else { 60 / (k as u32 + 1) + 2 };
                    *c = (rnd(2 * spread + 1) - spread as i32) as i16;
                    if k == 0 {
                        *c += 300 - (block % bw) as i16 * 9;
                    }
                    if rnd(900) == 0 {
                        *c = [-32768, 32767, -2047, 1023][rnd(4) as usize];
                    }
                }
                Plane { bw, bh, q: std::array::from_fn(|k| step + (k / 9) as f32), c, hs, vs: 1, samp: 3 }
            })
            .into()
    }

    /// Recorre dos fotos seguidas, con la huella de la primera en la segunda.
    fn series(isa: Isa, nets: &[Net8; 3], photos: &mut [Vec<Plane>], data: Option<&[Vec<u8>]>) -> Vec<Vec<u8>> {
        let fps: Vec<_> = photos[0].iter().zip(nets).map(|(p, n)| Fingerprint::new(p.bw * p.bh, n.nf)).collect();
        let mut out = vec![];
        for (i, planes) in photos.iter_mut().enumerate() {
            for (c, net) in nets.iter().enumerate() {
                let (before, rest) = planes.split_at_mut(c);
                let prev: Vec<&Plane> = before.iter().collect();
                let done = AtomicUsize::new(0);
                let link = Link { fp: &fps[c], prev: None, me: &done, pulse: Pulse::NONE };
                let st = [7i8; 64];
                if let Some(data) = data {
                    rest[0].c.fill(0);
                    let mut r = Reader::new(&data[i * 3 + c]);
                    assert!(code_plane(isa, net, &st, &mut rest[0], &prev, &link, &mut r));
                } else {
                    let mut w = Writer::new();
                    assert!(code_plane(isa, net, &st, &mut rest[0], &prev, &link, &mut w));
                    out.push(w.finish());
                }
            }
        }
        out
    }

    #[test]
    fn planes_match_on_every_cpu() {
        for (model, step) in [
            (&include_bytes!("../models/swift.pcsm")[..], 1.),
            (include_bytes!("../models/swift95.pcsm"), 4.),
            (include_bytes!("../models/deep.pcsm"), 1.),
            (include_bytes!("../models/deep5.pcsm"), 5.),
        ] {
            let Nets::Narrow(nets) = crate::archive::Model::load(model).unwrap().nets else { panic!() };
            let source = [photo(3, step), photo(8, step)];
            let copy = || source.iter().map(|p| p.iter().map(|p| crate::bench::crop(p, 0, p.bh)).collect()).collect();
            let mut photos: Vec<Vec<Plane>> = copy();
            let data = series(Isa::Scalar, &nets, &mut photos, None);
            let mut all = vec![Isa::Scalar];
            #[cfg(target_arch = "x86_64")]
            if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
                all.push(Isa::Avx2);
            }
            all.push(crate::simd::detect());
            for isa in all {
                assert!(data == series(isa, &nets, &mut photos, None));
                let mut back: Vec<Vec<Plane>> = copy();
                series(isa, &nets, &mut back, Some(&data));
                assert!(back.iter().flatten().zip(source.iter().flatten()).all(|(a, b)| a.c == b.c));
            }
        }
    }

    /// El tamaño previsto por el contador coincide con el de los datos escritos.
    #[test]
    fn meter_agrees_with_the_writer() {
        let model = include_bytes!("../models/swift.pcsm");
        let Nets::Narrow(nets) = crate::archive::Model::load(model).unwrap().nets else { panic!() };
        let mut p = photo(5, 2.);
        // Una foto suelta no guarda huella.
        let (fp, done) = (Fingerprint::new(0, nets[0].nf), AtomicUsize::new(0));
        let link = Link { fp: &fp, prev: None, me: &done, pulse: Pulse::NONE };
        let isa = crate::simd::detect();
        let (mut w, mut m) = (Writer::new(), Meter::default());
        assert!(code_plane(isa, &nets[0], &[0; 64], &mut p[0], &[], &link, &mut w));
        assert!(code_plane(isa, &nets[0], &[0; 64], &mut p[0], &[], &link, &mut m));
        let bytes = w.finish().len() as f64;
        assert!((m.bits / 8. - bytes).abs() < 12., "{} {bytes}", m.bits / 8.);
    }
}
