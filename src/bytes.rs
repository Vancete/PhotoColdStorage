//! Compresor generico de bytes (mezcla de contextos) para cabeceras, metadatos y ficheros no JPEG.
//! Los bloques incompresibles se guardan tal cual.

use crate::ac::{Coder, Decoder, Encoder};
use crate::simd::{ln64, vsigmoid};

const NI: usize = 16;
const ORD: usize = 7;

struct St(Vec<f32>);
impl St {
    fn new() -> St {
        St((0..4096)
            .map(|i| {
                let p = (i as f64 + 0.5) / 4096.0;
                (ln64(p) - ln64(1.0 - p)) as f32
            })
            .collect())
    }
    #[inline(always)]
    fn get(&self, p22: u32) -> f32 {
        self.0[(p22 >> 10) as usize]
    }
}

/// Contador adaptativo: 22 bits de probabilidad + 10 de cuenta.
#[inline(always)]
fn upd(s: &mut u32, bit: u32, lim: u32) {
    let (p, n) = (*s >> 10, *s & 1023);
    let t = if bit != 0 { (1 << 22) - 1 } else { 0i32 };
    let d = ((t - p as i32) as i64 * 65536 / (n as i64 * 65536 + 98304)) as i32;
    *s = (((p as i32 + d).clamp(0, (1 << 22) - 1) as u32) << 10) | if n < lim { n + 1 } else { n };
}

#[inline(always)]
fn sig(x: f32) -> f32 {
    unsafe { vsigmoid::<f32>(x) }
}

#[inline(always)]
fn hash(a: u64, k: u64) -> u32 {
    ((a.wrapping_add(k)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as u32
}

struct Model {
    bits: u32,
    st: St,
    t: Vec<u32>,
    base: [u32; ORD],
    o1: Vec<u32>,
    mm: Vec<u32>,
    mhash: Vec<u32>,
    mptr: usize,
    mlen: u32,
    w: Vec<[f32; NI]>,
    apm: Vec<u32>,
}

impl Model {
    /// `n` = bytes que se van a procesar (fija el tamano de las tablas).
    fn new(n: usize) -> Model {
        let bits = (34 - (n as u32).leading_zeros()).clamp(12, 22);
        let mut w0 = [0.0; NI];
        w0[..=ORD + 1].fill(0.25);
        Model {
            bits,
            st: St::new(),
            t: vec![1 << 31; ORD << bits],
            base: [0; ORD],
            o1: vec![1 << 31; 65536],
            mm: vec![1 << 31; 64 * 2],
            mhash: vec![0; 1 << bits.min(20)],
            mptr: 0,
            mlen: 0,
            w: vec![w0; 256 * 4],
            apm: vec![1 << 31; 65536 * 4],
        }
    }

    /// Codifica un byte; `h` = bytes ya procesados.
    #[inline(always)]
    fn byte<C: Coder>(&mut self, co: &mut C, h: &[u8], c: u8) -> u8 {
        let n = h.len();
        let g = |i: usize| if n >= i { h[n - i] as u64 } else { 0 };
        let mut ctx = [0u64; ORD];
        let mut a = 0u64;
        for (i, slot) in [2usize, 3, 4, 5, 6].iter().enumerate() {
            a = 0;
            for j in 1..=*slot {
                a = (a << 8) | g(j);
            }
            ctx[i] = a;
        }
        let _ = a;
        ctx[5] = g(2) | g(3) << 8 | 1 << 60;
        ctx[6] = g(4) | g(8) << 8 | g(12) << 16 | 2 << 60;
        for (i, &key) in ctx.iter().enumerate().take(ORD) {
            self.base[i] = hash(key, (i as u64 + 1) << 56);
        }
        // coincidencia larga
        if self.mlen > 0 && self.mptr < n && h[self.mptr] == h[n - 1] {
            self.mptr += 1;
            self.mlen = (self.mlen + 1).min(65535);
        } else {
            self.mlen = 0;
        }
        if n >= 6 {
            let mut k = 0u64;
            for j in 1..=6 {
                k = (k << 8) | g(j);
            }
            let k = hash(k, 77) as usize & (self.mhash.len() - 1);
            if self.mlen == 0 {
                let p = self.mhash[k] as usize;
                if p > 0 {
                    let mut l = 0;
                    while l < 400 && l < p && h[p - 1 - l] == h[n - 1 - l] {
                        l += 1;
                    }
                    if l >= 6 {
                        self.mptr = p;
                        self.mlen = l as u32;
                    }
                }
            }
            self.mhash[k] = n as u32;
        }
        let mb = if self.mlen > 0 && self.mptr < n { h[self.mptr] as u32 | 256 } else { 0 };
        let lb = (32 - self.mlen.leading_zeros()).clamp(1, 15) * 2 + (self.mlen & 1);
        let c1 = g(1) as usize;
        let mut c0 = 1u32;
        for i in 0..8 {
            let bit = (c as u32 >> (7 - i)) & 1;
            let mut idx = [0usize; ORD];
            let mut x = [0.0f32; NI];
            for j in 0..ORD {
                let v = (self.base[j].wrapping_add(c0.wrapping_mul(0x9E37_79B1)) ^ (c0 << 9)).wrapping_mul(0x2545_F491)
                    >> (32 - self.bits);
                idx[j] = (j << self.bits) + v as usize;
                let s = self.t[idx[j]];
                let nn = s & 1023;
                x[j] = self.st.get(s >> 10)
                    * if nn == 0 {
                        0.0
                    } else if nn < 3 {
                        0.6
                    } else {
                        1.0
                    };
            }
            let o1 = c1 << 8 | c0 as usize;
            x[ORD] = self.st.get(self.o1[o1] >> 10);
            let ok = mb != 0 && (mb >> (8 - i)) == c0;
            let eb = (mb >> (7 - i)) & 1;
            let mi = (lb * 2 + eb) as usize;
            if ok {
                x[ORD + 1] = self.st.get(self.mm[mi] >> 10);
            }
            x[ORD + 2] = 0.3;
            let ws = &mut self.w
                [(if ok { 1 + (self.mlen > 31) as usize + (self.mlen > 400) as usize } else { 0 }) * 256 + c0 as usize];
            let mut l = 0.0f32;
            for j in 0..NI {
                l += ws[j] * x[j];
            }
            let p = sig(l);
            let ai = c0 as usize * 64 + ((l.clamp(-7.9, 7.9) + 8.0) * 4.0) as usize;
            let pa = (self.apm[ai] >> 10) as f32 * (1.0 / 4194304.0);
            let pf = if (self.apm[ai] & 1023) > 20 { (p + pa) * 0.5 } else { p };
            let bit = co.code(bit, ((pf * 65536.0) as u32).clamp(1, 65535));
            let e = (bit as f32 - p) * 0.02;
            for j in 0..NI {
                ws[j] += e * x[j];
            }
            for &k in &idx {
                upd(&mut self.t[k], bit, 250);
            }
            upd(&mut self.o1[o1], bit, 250);
            upd(&mut self.apm[ai], bit, 1000);
            if ok {
                upd(&mut self.mm[mi], bit, 1000);
            }
            c0 = c0 << 1 | bit;
        }
        c0 as u8
    }
}

const BLK: usize = 4 << 20;

/// Entropia de orden 0 en bits/byte.
fn entropy(b: &[u8]) -> f64 {
    let mut c = [0u32; 256];
    b.iter().for_each(|&x| c[x as usize] += 1);
    c.iter()
        .filter(|&&x| x > 0)
        .map(|&x| {
            let p = x as f64 / b.len() as f64;
            -p * p.log2()
        })
        .sum()
}

/// Hay repeticiones de 4 bytes (relleno con patron, datos duplicados) aunque la entropia sea alta?
fn repeats(b: &[u8]) -> bool {
    let mut t = vec![0u32; 1 << 14];
    let mut hits = 0;
    for w in b.windows(4) {
        let v = u32::from_le_bytes(w.try_into().unwrap());
        let s = &mut t[(v.wrapping_mul(0x9E37_79B1) >> 18) as usize];
        hits += (*s == v) as usize;
        *s = v;
    }
    hits * 50 > b.len()
}

/// El trozo no parece compresible.
fn hard(c: &[u8]) -> bool {
    c.len() >= 4096 && entropy(c) > 7.99 - 200.0 / c.len() as f64 && !repeats(c)
}

/// Bytes que pasaran por el modelo, que es lo lento; el resto se copia.
pub fn slow_bytes(b: &[u8]) -> usize {
    b.chunks(65536).filter(|c| !hard(c)).map(|c| c.len()).sum()
}

/// Formato: por bloque, u8 modo (0=crudo, 1=CM), u32 longitud original, u32 longitud comprimida, datos.
pub fn compress(b: &[u8]) -> Vec<u8> {
    let mut o = vec![];
    // tramos homogeneos: se agrupan los trozos de 64 KiB segun parezcan o no compresibles
    let mut i = 0;
    while i < b.len() {
        let step = 65536;
        let h = hard(&b[i..(i + step).min(b.len())]);
        let mut j = (i + step).min(b.len());
        while j < b.len() && j - i < BLK * 4 && hard(&b[j..(j + step).min(b.len())]) == h {
            j = (j + step).min(b.len());
        }
        let c = if h { None } else { Some(cm(&b[i..j])).filter(|c| c.len() < j - i) };
        o.push(c.is_some() as u8);
        o.extend(((j - i) as u32).to_le_bytes());
        let d = c.as_deref().unwrap_or(&b[i..j]);
        o.extend((d.len() as u32).to_le_bytes());
        o.extend(d);
        i = j;
    }
    o
}

pub fn cm(b: &[u8]) -> Vec<u8> {
    let mut e = Encoder::new();
    let mut m = Model::new(b.len());
    for i in 0..b.len() {
        m.byte(&mut e, &b[..i], b[i]);
    }
    e.finish()
}

pub fn decompress(b: &[u8]) -> Option<Vec<u8>> {
    let mut o: Vec<u8> = vec![];
    let mut i = 0;
    while i < b.len() {
        let mode = b[i];
        let n = u32::from_le_bytes(b.get(i + 1..i + 5)?.try_into().ok()?) as usize;
        let l = u32::from_le_bytes(b.get(i + 5..i + 9)?.try_into().ok()?) as usize;
        let d = b.get(i + 9..i + 9 + l)?;
        i += 9 + l;
        if n > BLK * 4 || o.len().checked_add(n)? > 512 << 20 || mode > 1 || (mode == 0 && l != n) {
            return None;
        }
        if mode == 0 {
            o.extend(d);
        } else {
            let mut dec = Decoder::new(d);
            let mut m = Model::new(n);
            let mut v: Vec<u8> = Vec::with_capacity(n.min(1 << 28));
            for _ in 0..n {
                let c = m.byte(&mut dec, &v, 0);
                v.push(c);
            }
            o.extend(v);
        }
    }
    Some(o)
}

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let mut s = 1u32;
        let mut v: Vec<u8> = b"hola hola hola fotos fotos ".repeat(50);
        for _ in 0..200_000 {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            v.push((s >> 24) as u8);
        }
        v.extend(vec![0; 100_000]);
        for x in [&v[..], &v[..0], &v[..1], &v[..5000]] {
            let c = super::compress(x);
            assert!(super::decompress(&c).unwrap() == x);
        }
        assert!(super::compress(&v).len() < 202_000);
    }
}
