//! Videos QuickTime/MP4 con audio PCM sin comprimir: el audio se codifica con prediccion lineal
//! adaptativa (minimos cuadrados + cascada NLMS); el resto del fichero va por la via generica.
//! El video HEVC/H.264 ya esta en su limite practico y se guarda tal cual.

use crate::ac::{Coder, Decoder, Encoder};
use crate::bytes;

pub struct Track {
    /// (desplazamiento, longitud) de cada trozo de audio, en orden y sin solapes
    pub chunks: Vec<(u64, u64)>,
    pub big_endian: bool,
}

fn be(b: &[u8], i: usize, n: usize) -> Option<u64> {
    Some(b.get(i..i + n)?.iter().fold(0, |a, &x| a << 8 | x as u64))
}

fn boxes(b: &[u8], mut a: usize, e: usize) -> Vec<([u8; 4], usize, usize)> {
    let mut o = vec![];
    while a + 8 <= e {
        let (Some(mut n), Some(t)) = (be(b, a, 4), b.get(a + 4..a + 8)) else { break };
        let mut h = 8;
        if n == 1 {
            n = be(b, a + 8, 8).unwrap_or(0);
            h = 16;
        } else if n == 0 {
            n = (e - a) as u64;
        }
        if n < h as u64 || n > (e - a) as u64 {
            break;
        }
        o.push((t.try_into().unwrap(), a + h, a + n as usize));
        a += n as usize;
    }
    o
}

/// Pista PCM estereo de 24 bits, si la hay.
pub fn tracks(b: &[u8]) -> Option<Track> {
    if b.get(4..8)? != b"ftyp" {
        return None;
    }
    let find = |v: &[([u8; 4], usize, usize)], t: &[u8; 4]| v.iter().find(|x| &x.0 == t).map(|x| (x.1, x.2));
    let top = boxes(b, 0, b.len());
    let (a, e) = find(&top, b"moov")?;
    for (t, a, e) in boxes(b, a, e) {
        if &t != b"trak" {
            continue;
        }
        let r = (|| {
            let mut r = (a, e);
            for t in [b"mdia", b"minf", b"stbl"] {
                r = find(&boxes(b, r.0, r.1), t)?;
            }
            let v = boxes(b, r.0, r.1);
            let (sa, se) = find(&v, b"stsd")?;
            let d = boxes(b, sa + 8, se);
            let (fmt, x, _) = d.first()?;
            let (bits, chans, le) = match fmt {
                b"lpcm" => (be(b, x + 48, 4)?, be(b, x + 40, 4)?, be(b, x + 52, 4)? & 2 == 0),
                b"in24" | b"sowt" | b"twos" => return None,
                _ => return None,
            };
            if bits != 24 || chans != 2 {
                return None;
            }
            let (sc, _) = find(&v, b"stsc")?;
            let n = be(b, sc + 4, 4)? as usize;
            let (oo, w) = find(&v, b"co64").map(|x| (x.0, 8)).or(find(&v, b"stco").map(|x| (x.0, 4)))?;
            let nc = be(b, oo + 4, 4)? as usize;
            let (sz, _) = find(&v, b"stsz")?;
            let mut left = be(b, sz + 8, 4)?;
            let mut chunks = vec![];
            let mut k = 0;
            for c in 0..nc {
                while k + 1 < n && be(b, sc + 8 + (k + 1) * 12, 4)? as usize <= c + 1 {
                    k += 1;
                }
                let s = be(b, sc + 12 + k * 12, 4)?.min(left);
                left -= s;
                chunks.push((be(b, oo + 8 + c * w, w)?, s * 6));
            }
            chunks.sort();
            let mut p = 0;
            for &(o, l) in &chunks {
                if o < p || o + l > b.len() as u64 {
                    return None;
                }
                p = o + l;
            }
            Some(Track { chunks, big_endian: !le })
        })();
        if r.is_some() {
            return r;
        }
    }
    None
}

const L: usize = 8;
#[inline(always)]
fn dot(a: &[f64], b: &[f64]) -> f64 {
    let mut s = [0.0f64; L];
    let (ca, tail_a) = a.as_chunks::<L>();
    let (cb, tail_b) = b.as_chunks::<L>();
    let r: f64 = tail_a.iter().zip(tail_b).fold(0.0, |s, (x, y)| s + x * y);
    for (x, y) in ca.iter().zip(cb) {
        for i in 0..L {
            s[i] += x[i] * y[i];
        }
    }
    ((s[0] + s[4]) + (s[2] + s[6])) + ((s[1] + s[5]) + (s[3] + s[7])) + r
}

/// Minimos cuadrados con olvido exponencial, resueltos por Cholesky cada pocas muestras.
struct Ols {
    n: usize,
    c: Vec<f64>,
    v: Vec<f64>,
    w: Vec<f64>,
    k: usize,
}
impl Ols {
    fn new(n: usize) -> Ols {
        Ols { n, c: vec![0.0; n * n], v: vec![0.0; n], w: vec![0.0; n], k: 0 }
    }
    fn update(&mut self, x: &[f64], y: f64) {
        const LA: f64 = 0.9985;
        let n = self.n;
        for i in 0..n {
            let a = x[i] * (1.0 - LA);
            for (c, &xj) in self.c[i * n..(i + 1) * n].iter_mut().zip(x) {
                *c = *c * LA + a * xj;
            }
            self.v[i] = self.v[i] * LA + a * y;
        }
        self.k += 1;
        if self.k.is_multiple_of(24) {
            let mut l = vec![0.0f64; n * n];
            for i in 0..n {
                for j in 0..=i {
                    let s = self.c[i * n + j] - dot(&l[i * n..i * n + j], &l[j * n..j * n + j]);
                    if i == j {
                        let s = s + 0.5;
                        if s <= 0.0 {
                            return;
                        }
                        l[i * n + i] = s.sqrt();
                    } else {
                        l[i * n + j] = s / l[j * n + j];
                    }
                }
            }
            let mut z = vec![0.0; n];
            for i in 0..n {
                z[i] = (self.v[i] - dot(&l[i * n..i * n + i], &z[..i])) / l[i * n + i];
            }
            for i in (0..n).rev() {
                let mut s = z[i];
                for j in i + 1..n {
                    s -= l[j * n + i] * self.w[j];
                }
                self.w[i] = s / l[i * n + i];
            }
        }
    }
}

/// Filtro NLMS sobre un buffer deslizante.
struct Lms {
    n: usize,
    h: Vec<f64>,
    w: Vec<f64>,
    p: usize,
    e: f64,
    mu: f64,
}
impl Lms {
    fn new(n: usize, mu: f64) -> Lms {
        Lms { n, h: vec![0.0; n * 2 + 8192], w: vec![0.0; n], p: 0, e: 0.0, mu }
    }
    fn predict(&self) -> f64 {
        dot(&self.w, &self.h[self.p..self.p + self.n])
    }
    fn update(&mut self, x: f64, err: f64) {
        let g = self.mu * err / (self.e + 1.0 + self.n as f64);
        for (w, h) in self.w.iter_mut().zip(&self.h[self.p..self.p + self.n]) {
            *w += g * h;
        }
        let old = self.h[self.p];
        self.e = (self.e + x * x - old * old).max(0.0);
        if self.p + self.n + 1 > self.h.len() - 1 {
            self.h.copy_within(self.p..self.p + self.n, 0);
            self.p = 0;
        }
        self.h[self.p + self.n] = x;
        self.p += 1;
    }
}

struct Ch {
    ols: Ols,
    x: Vec<f64>,
    lms: [Lms; 3],
    /// medias moviles del |residuo|
    m: [f64; 2],
    bias: f64,
}

const NO: usize = 32;
const OWN: usize = 24;

struct Res {
    /// [cuantil rapido][cuantil lento][nodo]
    p: Vec<(u16, u16)>,
}
impl Res {
    #[inline(always)]
    fn bit<C: Coder>(&mut self, co: &mut C, i: usize, bit: u32) -> u32 {
        let (a, b) = self.p[i];
        let bit = co.code(bit, ((a as u32 + b as u32) >> 1).clamp(32, 65536 - 32));
        let t = if bit != 0 { 65535i32 } else { 0 };
        self.p[i] = ((a as i32 + ((t - a as i32) >> 4)) as u16, (b as i32 + ((t - b as i32) >> 7)) as u16);
        bit
    }
    /// Entero con signo: clase por numero de bits, 3 bits altos modelados, resto casi uniforme.
    fn code<C: Coder>(&mut self, co: &mut C, m: &[f64; 2], v: i32) -> i32 {
        let q = |x: f64| ((x + 1.0).to_bits() >> 51) as i64 - (1.0f64.to_bits() >> 51) as i64;
        let (a, b) = (q(m[0]).clamp(0, 47) as usize, q(m[1]).clamp(0, 47) as usize);
        let c = ((a as i32 - b as i32 + 4).clamp(0, 8) as usize * 48 + b) * 256;
        let u = v.unsigned_abs();
        let nb = 32 - u.leading_zeros();
        // unario centrado en la clase esperada
        let mut k = 0u32;
        while self.bit(co, c + k as usize, (nb > k) as u32) != 0 {
            k += 1;
            if k == 26 {
                break;
            }
        }
        if k == 0 {
            return 0;
        }
        let mut x = 1u32;
        let mut node = 1usize;
        for i in (0..k - 1).rev() {
            let bit = (u >> i) & 1;
            let top = k - 2 - i;
            let d = if top < 3 { self.bit(co, c + 32 + (k as usize) * 8 + node, bit) } else { co.code(bit, 32768) };
            if top < 3 {
                node = node * 2 + d as usize;
            }
            x = x * 2 + d;
        }
        let s = co.code((v < 0) as u32, 32768);
        if s != 0 {
            -(x as i32)
        } else {
            x as i32
        }
    }
}

pub(crate) fn run<C: Coder>(co: &mut C, s: &mut [[i32; 2]]) {
    let mut ch: Vec<Ch> = (0..2)
        .map(|_| Ch {
            ols: Ols::new(NO),
            x: vec![0.0; NO],
            lms: [Lms::new(256, 0.004), Lms::new(32, 0.006), Lms::new(16, 0.008)],
            m: [100.0; 2],
            bias: 0.0,
        })
        .collect();
    let mut res = Res { p: vec![(32768, 32768); 9 * 48 * 256] };
    let mut hist = [[0.0f64; OWN]; 2];
    for f in s.iter_mut() {
        for c in 0..2 {
            let st = &mut ch[c];
            st.x[..OWN].copy_from_slice(&hist[c]);
            // canal contrario: el derecho ve la muestra actual del izquierdo
            if c == 1 {
                st.x[OWN] = f[0] as f64;
                st.x[OWN + 1..NO].copy_from_slice(&hist[0][1..NO - OWN]);
            } else {
                st.x[OWN..NO].copy_from_slice(&hist[1][..NO - OWN]);
            }
            let p0 = dot(&st.ols.w, &st.x);
            let mut pr = [0.0; 3];
            let mut tot = p0;
            for (p, lms) in pr.iter_mut().zip(&mut st.lms) {
                *p = lms.predict();
                tot += *p;
            }
            let p = (tot + st.bias).round().clamp(-8388608.0, 8388607.0) as i32;
            let e = res.code(co, &st.m, f[c] - p);
            let v = p + e;
            f[c] = v;
            let ae = e.unsigned_abs() as f64;
            st.m[0] += (ae - st.m[0]) * 0.06;
            st.m[1] += (ae - st.m[1]) * 0.004;
            st.bias += (v as f64 - tot - st.bias) * 0.002;
            let mut r = v as f64 - p0;
            for (p, lms) in pr.into_iter().zip(&mut st.lms) {
                let er = r - p;
                lms.update(r, er);
                r = er;
            }
            let x = std::mem::take(&mut st.x);
            st.ols.update(&x, v as f64);
            st.x = x;
            if c == 1 {
                // desplaza historiales tras codificar ambos canales
                for d in 0..2 {
                    hist[d].copy_within(0..OWN - 1, 1);
                    hist[d][0] = f[d] as f64;
                }
            }
        }
    }
}

pub fn compress(b: &[u8]) -> Option<Vec<u8>> {
    let t = tracks(b)?;
    let mut rest = Vec::with_capacity(b.len());
    let mut s = vec![];
    let mut p = 0;
    let mut o = vec![t.big_endian as u8];
    o.extend((t.chunks.len() as u32).to_le_bytes());
    for &(a, l) in &t.chunks {
        o.extend(a.to_le_bytes());
        o.extend(l.to_le_bytes());
        rest.extend(&b[p..a as usize]);
        p = (a + l) as usize;
        for x in b[a as usize..p].as_chunks::<6>().0 {
            let g = |i: usize| {
                let (h, m, l) = if t.big_endian { (x[i], x[i + 1], x[i + 2]) } else { (x[i + 2], x[i + 1], x[i]) };
                i32::from_be_bytes([h, m, l, 0]) >> 8
            };
            s.push([g(0), g(3)]);
        }
    }
    rest.extend(&b[p..]);
    let mut e = Encoder::new();
    run(&mut e, &mut s);
    let a = e.finish();
    o.extend((a.len() as u64).to_le_bytes());
    o.extend(a);
    o.extend(bytes::compress(&rest));
    Some(o)
}

pub fn decompress(b: &[u8]) -> Option<Vec<u8>> {
    let bige = *b.first()? != 0;
    let u32_ = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let u64_ = |i: usize| Some(u64::from_le_bytes(b.get(i..i + 8)?.try_into().ok()?));
    let n = u32_(1)? as usize;
    let mut ch = vec![];
    let mut i = 5;
    for _ in 0..n {
        ch.push((u64_(i)? as usize, u64_(i + 8)? as usize));
        i += 16;
    }
    let la = u64_(i)? as usize;
    i += 8;
    let audio = b.get(i..i.checked_add(la)?)?;
    let rest = bytes::decompress(b.get(i + la..)?)?;
    let total = ch.iter().try_fold(0usize, |acc, c| acc.checked_add(c.1 / 6))?;
    if total > (512 << 20) / 6 {
        return None;
    }
    let mut s = vec![[0i32; 2]; total];
    run(&mut Decoder::new(audio), &mut s);
    let mut o = Vec::with_capacity(rest.len() + total * 6);
    let (mut r, mut k) = (0, 0);
    for (a, l) in ch {
        let gap = a.checked_sub(o.len())?;
        o.extend(rest.get(r..r + gap)?);
        r += gap;
        for f in &s[k..k + l / 6] {
            for v in f {
                let x = v.to_le_bytes();
                if bige {
                    o.extend([x[2], x[1], x[0]])
                } else {
                    o.extend([x[0], x[1], x[2]])
                }
            }
        }
        k += l / 6;
    }
    o.extend(rest.get(r..)?);
    Some(o)
}
