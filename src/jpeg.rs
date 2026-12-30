//! JPEG secuencial (baseline/extended Huffman, un unico scan) <-> coeficientes DCT.
//!
//! `parse` separa el fichero en cabecera, coeficientes cuantizados y cola.
//! `write_scan` regenera el flujo de entropia. Quien llama debe comprobar que
//! la reconstruccion coincide byte a byte; si no, el fichero se guarda por la via generica.

pub const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63,
];

#[derive(Clone, Default, Debug)]
pub struct Component {
    pub id: u8,
    pub h: usize,
    pub v: usize,
    pub tq: usize,
    pub td: usize,
    pub ta: usize,
    /// Bloques por fila / columna, incluido el relleno hasta completar MCU.
    pub bw: usize,
    pub bh: usize,
    /// bw*bh*64 coeficientes en orden natural (fila*8+columna).
    pub coefs: Vec<i16>,
}

#[derive(Clone)]
struct Huff {
    /// Para cada simbolo: (codigo, longitud); longitud 0 = inexistente.
    enc: [(u16, u8); 256],
    /// Tabla directa de 16 bits: (simbolo, longitud).
    dec: Vec<(u8, u8)>,
}

impl Huff {
    fn new(bits: &[u8], vals: &[u8]) -> Option<Huff> {
        let mut enc = [(0u16, 0u8); 256];
        let mut dec = vec![(0u8, 0u8); 65536];
        let mut code = 0u32;
        let mut k = 0;
        for l in 1..=16u32 {
            for _ in 0..bits[l as usize - 1] {
                if code >= 1 << l {
                    return None;
                }
                let s = *vals.get(k)?;
                enc[s as usize] = (code as u16, l as u8);
                let a = (code << (16 - l)) as usize;
                let b = a + (1usize << (16 - l));
                dec[a..b].fill((s, l as u8));
                code += 1;
                k += 1;
            }
            code <<= 1;
        }
        Some(Huff { enc, dec })
    }
}

// Una sola lectura para código Huffman, ceros precedentes y magnitud AC.
// Cada tabla ocupa 8 KiB. No se crea al leer únicamente la cabecera.
const LOOK: u32 = 11;
#[derive(Clone, Copy, Default)]
struct ShortAc {
    len: u8,
    zeros: u8,
    value: i16,
}

fn short_ac(h: &Huff) -> Vec<ShortAc> {
    (0..1usize << LOOK)
        .map(|p| {
            let (rs, l) = h.dec[p << (16 - LOOK)];
            let s = rs & 15;
            if l == 0 || u32::from(l + s) > LOOK || (s == 0 && rs != 0) {
                return ShortAc::default();
            }
            let v = ((p >> (LOOK - u32::from(l + s))) & ((1 << s) - 1)) as i16;
            let value = if s != 0 && v < (1 << (s - 1)) { v + 1 - (1 << s) } else { v };
            ShortAc { len: l + s, zeros: rs >> 4, value }
        })
        .collect()
}

/// Todo lo que se deduce de la cabecera (el decodificador la relee igual que el codificador).
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub comps: Vec<Component>,
    pub qt: [[u16; 64]; 4],
    pub dri: usize,
    pub mcux: usize,
    pub mcuy: usize,
    dc: [Option<Huff>; 4],
    ac: [Option<Huff>; 4],
}

pub struct Jpeg {
    pub frame: Frame,
    /// Bytes [0, header_len) = todo hasta el primer byte de datos entropicos.
    pub header_len: usize,
    /// Final de los datos entropicos (posicion del siguiente marcador no RST).
    pub scan_end: usize,
    pub pad: u8,
}

fn be16(b: &[u8], i: usize) -> Option<usize> {
    Some(((*b.get(i)? as usize) << 8) | *b.get(i + 1)? as usize)
}

/// Lee los marcadores hasta SOS inclusive. Devuelve el marco y la longitud de cabecera.
pub fn parse_header(b: &[u8]) -> Option<(Frame, usize)> {
    if b.get(0..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut f = Frame {
        width: 0,
        height: 0,
        comps: vec![],
        qt: [[0; 64]; 4],
        dri: 0,
        mcux: 0,
        mcuy: 0,
        dc: [None, None, None, None],
        ac: [None, None, None, None],
    };
    let mut i = 2;
    loop {
        if *b.get(i)? != 0xff {
            return None;
        }
        let m = *b.get(i + 1)?;
        if m == 0xff {
            i += 1;
            continue;
        }
        let len = be16(b, i + 2)?;
        let s = b.get(i + 4..i + 2 + len)?;
        match m {
            0xdb => {
                let mut j = 0;
                while j < s.len() {
                    let (p, t) = (s[j] >> 4, (s[j] & 15) as usize);
                    j += 1;
                    if t > 3 {
                        return None;
                    }
                    for (k, &z) in ZIGZAG.iter().enumerate() {
                        let v = if p == 0 { *s.get(j + k)? as usize } else { be16(s, j + 2 * k)? };
                        f.qt[t][z] = v as u16;
                    }
                    j += if p == 0 { 64 } else { 128 };
                }
            }
            0xc4 => {
                let mut j = 0;
                while j < s.len() {
                    let (c, t) = (s[j] >> 4, (s[j] & 15) as usize);
                    if c > 1 || t > 3 {
                        return None;
                    }
                    let bits = s.get(j + 1..j + 17)?;
                    let n: usize = bits.iter().map(|&x| x as usize).sum();
                    let h = Huff::new(bits, s.get(j + 17..j + 17 + n)?)?;
                    if c == 0 {
                        f.dc[t] = Some(h)
                    } else {
                        f.ac[t] = Some(h)
                    }
                    j += 17 + n;
                }
            }
            0xc0 | 0xc1 => {
                if *s.first()? != 8 || !f.comps.is_empty() {
                    return None;
                }
                f.height = be16(s, 1)?;
                f.width = be16(s, 3)?;
                let n = *s.get(5)? as usize;
                if n == 0 || n > 4 || f.width == 0 || f.height == 0 {
                    return None;
                }
                for k in 0..n {
                    let c = s.get(6 + 3 * k..9 + 3 * k)?;
                    let (h, v) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
                    if h == 0 || h > 4 || v == 0 || v > 4 || c[2] > 3 {
                        return None;
                    }
                    f.comps.push(Component { id: c[0], h, v, tq: c[2] as usize, ..Default::default() });
                }
            }
            0xdd => f.dri = be16(s, 0)?,
            0xda => {
                let n = *s.first()? as usize;
                if n != f.comps.len() || n == 0 {
                    return None;
                }
                for k in 0..n {
                    let c = &mut f.comps[k];
                    if *s.get(1 + 2 * k)? != c.id {
                        return None;
                    }
                    let t = *s.get(2 + 2 * k)?;
                    c.td = (t >> 4) as usize;
                    c.ta = (t & 15) as usize;
                    if c.td > 3 || c.ta > 3 || f.dc[c.td].is_none() || f.ac[c.ta].is_none() {
                        return None;
                    }
                }
                if s.get(1 + 2 * n..4 + 2 * n)? != [0, 63, 0] {
                    return None;
                }
                if n == 1 {
                    f.comps[0].h = 1;
                    f.comps[0].v = 1;
                }
                let hm = f.comps.iter().map(|c| c.h).max()?;
                let vm = f.comps.iter().map(|c| c.v).max()?;
                f.mcux = f.width.div_ceil(8 * hm);
                f.mcuy = f.height.div_ceil(8 * vm);
                for c in f.comps.iter_mut() {
                    c.bw = f.mcux * c.h;
                    c.bh = f.mcuy * c.v;
                }
                if f.comps.iter().map(|c| c.bw * c.bh).sum::<usize>() > 4_000_000
                    || f.comps.iter().any(|c| f.qt[c.tq].contains(&0))
                {
                    return None;
                }
                return Some((f, i + 2 + len));
            }
            0xc2..=0xcf | 0xd8 | 0xd9 | 0x00 => return None,
            _ => {}
        }
        i += 2 + len;
    }
}

struct Bits<'a> {
    b: &'a [u8],
    i: usize,
    acc: u64,
    n: u32,
}

/// Cualquier FF obliga a comprobar el escape 00 o un marcador.
/// El préstamo entre octetos no puede provocar un falso positivo global.
#[inline]
fn plain_bytes(x: u32) -> bool {
    let v = !x;
    (v.wrapping_sub(0x0101_0101) & !v & 0x8080_8080) == 0
}

impl Bits<'_> {
    #[inline]
    fn fill(&mut self) {
        if self.n <= 32 {
            if let Some(s) = self.b.get(self.i..self.i + 4) {
                let w = u32::from_be_bytes(s.try_into().unwrap());
                if plain_bytes(w) {
                    self.acc = (self.acc << 32) | u64::from(w);
                    self.i += 4;
                    self.n += 32;
                    return;
                }
            }
        }
        while self.n <= 48 {
            let v = match self.b.get(self.i) {
                Some(&0xff) => match self.b.get(self.i + 1) {
                    Some(&0) => {
                        self.i += 2;
                        0xff
                    }
                    _ => return,
                },
                Some(&v) => {
                    self.i += 1;
                    v
                }
                None => return,
            };
            self.acc = (self.acc << 8) | v as u64;
            self.n += 8;
        }
    }
    #[inline]
    fn huff(&mut self, h: &Huff) -> Option<u8> {
        if self.n < 32 {
            self.fill();
        }
        let p = if self.n >= 16 {
            (self.acc >> (self.n - 16)) as u16
        } else {
            ((self.acc << (16 - self.n)) as u16) | ((1u32 << (16 - self.n)) - 1) as u16
        };
        let (s, l) = h.dec[p as usize];
        if l == 0 || l as u32 > self.n {
            return None;
        }
        self.n -= l as u32;
        Some(s)
    }
    #[inline]
    fn extend(&mut self, s: u32) -> Option<i32> {
        if s == 0 {
            return Some(0);
        }
        if self.n < s {
            self.fill();
            if self.n < s {
                return None;
            }
        }
        self.n -= s;
        let v = ((self.acc >> self.n) & ((1 << s) - 1)) as i32;
        Some(if v < 1 << (s - 1) { v - (1 << s) + 1 } else { v })
    }
}

pub fn parse(b: &[u8]) -> Option<Jpeg> {
    parse_route::<true>(b)
}

fn parse_route<const QUICK: bool>(b: &[u8]) -> Option<Jpeg> {
    let (mut f, header_len) = parse_header(b)?;
    let quick = f.ac.each_ref().map(|h| if QUICK { h.as_ref().map(short_ac) } else { None });
    for c in f.comps.iter_mut() {
        c.coefs = vec![0; c.bw * c.bh * 64];
    }
    let mut r = Bits { b, i: header_len, acc: 0, n: 0 };
    let mut pred = [0i32; 4];
    let mut pad = None;
    let total = f.mcux * f.mcuy;
    let mut rst = 0u8;
    let mut end_interval = |r: &mut Bits| -> Option<()> {
        // Bits de relleno: deben ser homogeneos.
        r.fill();
        if r.n >= 8 {
            return None;
        }
        if r.n > 0 {
            let v = r.acc & ((1 << r.n) - 1);
            let p = if v == 0 {
                0
            } else if v == (1 << r.n) - 1 {
                1
            } else {
                return None;
            };
            if *pad.get_or_insert(p) != p {
                return None;
            }
        }
        r.n = 0;
        r.acc = 0;
        Some(())
    };
    for m in 0..total {
        if f.dri > 0 && m > 0 && m % f.dri == 0 {
            end_interval(&mut r)?;
            if b.get(r.i..r.i + 2)? != [0xff, 0xd0 + rst] {
                return None;
            }
            r.i += 2;
            rst = (rst + 1) & 7;
            pred = [0; 4];
        }
        let (my, mx) = (m / f.mcux, m % f.mcux);
        for (ci, c) in f.comps.iter_mut().enumerate() {
            let (dc, ac) = (f.dc[c.td].as_ref()?, f.ac[c.ta].as_ref()?);
            let table = if QUICK { quick[c.ta].as_deref()? } else { &[] };
            for v in 0..c.v {
                for h in 0..c.h {
                    let at = ((my * c.v + v) * c.bw + mx * c.h + h) * 64;
                    let blk = &mut c.coefs[at..at + 64];
                    let s = r.huff(dc)? as u32;
                    if s > 11 {
                        return None;
                    }
                    pred[ci] += r.extend(s)?;
                    if pred[ci].abs() > 8191 {
                        return None;
                    }
                    blk[0] = pred[ci] as i16;
                    let mut k = 1;
                    while k < 64 {
                        if QUICK {
                            if r.n < LOOK {
                                r.fill()
                            }
                            if r.n >= LOOK {
                                let idx = (r.acc >> (r.n - LOOK)) as usize & ((1 << LOOK) - 1);
                                let t = table[idx];
                                if t.len != 0 {
                                    r.n -= u32::from(t.len);
                                    if t.value == 0 {
                                        break;
                                    }
                                    k += usize::from(t.zeros);
                                    if k >= 64 {
                                        return None;
                                    }
                                    blk[ZIGZAG[k]] = t.value;
                                    k += 1;
                                    continue;
                                }
                            }
                        }
                        let rs = r.huff(ac)?;
                        let (run, s) = ((rs >> 4) as usize, (rs & 15) as u32);
                        if s == 0 {
                            if run == 15 {
                                k += 16;
                                continue;
                            }
                            if run != 0 {
                                return None;
                            }
                            break;
                        }
                        k += run;
                        if k > 63 {
                            return None;
                        }
                        blk[ZIGZAG[k]] = r.extend(s)? as i16;
                        k += 1;
                    }
                }
            }
        }
    }
    end_interval(&mut r)?;
    Some(Jpeg { frame: f, header_len, scan_end: r.i, pad: pad.unwrap_or(1) })
}

struct Out {
    b: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Out {
    #[inline]
    fn byte(&mut self, x: u8) {
        self.b.push(x);
        if x == 0xff {
            self.b.push(0);
        }
    }

    /// Cada símbolo y su magnitud caben en un máximo de 32 bits.
    #[inline]
    fn put(&mut self, v: u32, l: u32) {
        debug_assert!(l <= 32 && self.n < 32);
        self.acc = (self.acc << l) | u64::from(v);
        self.n += l;
        if self.n >= 32 {
            self.n -= 32;
            let w = (self.acc >> self.n) as u32;
            if plain_bytes(w) {
                self.b.extend_from_slice(&w.to_be_bytes())
            } else {
                for x in w.to_be_bytes() {
                    self.byte(x)
                }
            }
        }
    }

    fn align(&mut self, pad: u8) {
        let k = (8 - self.n % 8) % 8;
        self.put(if pad == 1 { (1 << k) - 1 } else { 0 }, k);
        while self.n >= 8 {
            self.n -= 8;
            self.byte((self.acc >> self.n) as u8);
        }
    }
}

#[inline]
fn scalar_mask(block: &[i16; 64]) -> u64 {
    let mut mask = 0;
    for k in 1..64 {
        mask |= ((block[ZIGZAG[k]] != 0) as u64) << k;
    }
    mask
}

const SCAN_ORDER: [i16; 64] = permute_map(false);
const RASTER_ORDER: [i16; 64] = permute_map(true);
const fn permute_map(inverse: bool) -> [i16; 64] {
    let mut map = [0; 64];
    let mut i = 0;
    while i < 64 {
        if inverse {
            map[ZIGZAG[i]] = i as i16;
        } else {
            map[i] = ZIGZAG[i] as i16;
        }
        i += 1;
    }
    map
}

/// Reutilizar la memoria del decodificador ahorra una copia de hasta cientos
/// de MiB por foto. Las dos mitades se leen antes de sobrescribir el bloque.
pub(crate) fn reorder(v: &mut [i16], inverse: bool) {
    assert_eq!(v.len() % 64, 0);
    let map = if inverse { &RASTER_ORDER } else { &SCAN_ORDER };
    #[cfg(target_arch = "x86_64")]
    if crate::simd::detect() == crate::simd::Isa::Avx512 && is_x86_feature_detected!("avx512bw") {
        // Las instrucciones requeridas están disponibles y los bloques son completos.
        unsafe { reorder_wide(v, map) };
        return;
    }
    reorder_portable(v, map)
}

fn reorder_portable(v: &mut [i16], map: &[i16; 64]) {
    for block in v.as_chunks_mut::<64>().0 {
        let tmp: [i16; 64] = std::array::from_fn(|i| block[map[i] as usize]);
        block.copy_from_slice(&tmp);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw")]
unsafe fn reorder_wide(v: &mut [i16], map: &[i16; 64]) {
    use std::arch::x86_64::*;
    let m0 = _mm512_loadu_si512(map.as_ptr().cast());
    let m1 = _mm512_loadu_si512(map.as_ptr().add(32).cast());
    for block in v.as_chunks_mut::<64>().0 {
        let p = block.as_mut_ptr();
        let a = _mm512_loadu_si512(p.cast());
        let b = _mm512_loadu_si512(p.add(32).cast());
        _mm512_storeu_si512(p.cast(), _mm512_permutex2var_epi16(a, m0, b));
        _mm512_storeu_si512(p.add(32).cast(), _mm512_permutex2var_epi16(a, m1, b));
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw")]
unsafe fn vector_mask(block: &[i16; 64]) -> u64 {
    use std::arch::x86_64::*;
    // Las dos cargas leen exactamente 32 elementos de cada mitad.
    let a = _mm512_loadu_si512(block.as_ptr().cast());
    let b = _mm512_loadu_si512(block.as_ptr().add(32).cast());
    let lo = _mm512_permutex2var_epi16(a, _mm512_loadu_si512(SCAN_ORDER.as_ptr().cast()), b);
    let hi = _mm512_permutex2var_epi16(a, _mm512_loadu_si512(SCAN_ORDER.as_ptr().add(32).cast()), b);
    let z = _mm512_setzero_si512();
    let mask = u64::from(_mm512_cmpneq_epi16_mask(lo, z)) | (u64::from(_mm512_cmpneq_epi16_mask(hi, z)) << 32);
    mask & !1
}

#[inline]
fn cat(v: i32) -> (u32, u32) {
    let s = 32 - v.unsigned_abs().leading_zeros();
    (s, (if v < 0 { v + (1 << s) - 1 } else { v }) as u32)
}

/// Regenera los datos entropicos (RST y relleno incluidos). None si algun valor no es codificable.
pub fn write_scan(f: &Frame, pad: u8) -> Option<Vec<u8>> {
    write_rows(f, pad, 0..f.mcuy)
}

/// Igual que `write_scan`, solo para unas filas de MCU (sirve para medir lo que ocupan).
pub fn write_rows(f: &Frame, pad: u8, rows: std::ops::Range<usize>) -> Option<Vec<u8>> {
    let mut o = Out { b: Vec::with_capacity(f.width * rows.len() * 4), acc: 0, n: 0 };
    let mut pred = [0i32; 4];
    let mut rst = 0u8;
    #[cfg(target_arch = "x86_64")]
    let vector = crate::simd::detect() == crate::simd::Isa::Avx512 && is_x86_feature_detected!("avx512bw");
    let put = |o: &mut Out, h: &Huff, s: u32, bits: u32, len: u32| -> Option<()> {
        let (c, l) = h.enc[s as usize];
        if l == 0 {
            return None;
        }
        o.put((u32::from(c) << len) | bits, u32::from(l) + len);
        Some(())
    };
    let first = rows.start * f.mcux;
    for m in first..rows.end * f.mcux {
        if f.dri > 0 && m > first && m % f.dri == 0 {
            o.align(pad);
            o.b.extend([0xff, 0xd0 + rst]);
            rst = (rst + 1) & 7;
            pred = [0; 4];
        }
        let (my, mx) = (m / f.mcux, m % f.mcux);
        for (ci, c) in f.comps.iter().enumerate() {
            let (dc, ac) = (f.dc[c.td].as_ref()?, f.ac[c.ta].as_ref()?);
            for v in 0..c.v {
                for h in 0..c.h {
                    let at = ((my * c.v + v) * c.bw + mx * c.h + h) * 64;
                    let blk: &[i16; 64] = c.coefs.get(at..at + 64)?.try_into().ok()?;
                    let (s, x) = cat(blk[0] as i32 - pred[ci]);
                    pred[ci] = blk[0] as i32;
                    put(&mut o, dc, s, x, s)?;
                    #[cfg(target_arch = "x86_64")]
                    let mut mask = if vector {
                        // La detección anterior garantiza AVX-512 BW y F.
                        unsafe { vector_mask(blk) }
                    } else {
                        scalar_mask(blk)
                    };
                    #[cfg(not(target_arch = "x86_64"))]
                    let mut mask = scalar_mask(blk);
                    let mut prev = 1;
                    while mask != 0 {
                        let k = mask.trailing_zeros();
                        mask &= mask - 1;
                        let mut run = k - prev;
                        let v = blk[ZIGZAG[k as usize]] as i32;
                        while run > 15 {
                            put(&mut o, ac, 0xf0, 0, 0)?;
                            run -= 16;
                        }
                        let (s, x) = cat(v);
                        if s > 15 {
                            return None;
                        }
                        put(&mut o, ac, (run << 4) | s, x, s)?;
                        prev = k + 1;
                    }
                    if prev < 64 {
                        put(&mut o, ac, 0, 0, 0)?;
                    }
                }
            }
        }
    }
    o.align(pad);
    Some(o.b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_codes_match_full_huffman_lookup() {
        let im = image::RgbImage::from_fn(489, 277, |x, y| {
            image::Rgb([(x ^ y) as u8, (x * 3 + y * 7) as u8, (x * y * 17) as u8])
        });
        for quality in [15, 47, 85, 90, 95, 98, 100] {
            let mut data = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, quality).encode_image(&im).unwrap();
            let a = parse_route::<false>(&data).unwrap();
            let b = parse_route::<true>(&data).unwrap();
            assert_eq!((a.header_len, a.scan_end, a.pad), (b.header_len, b.scan_end, b.pad));
            for (p, q) in a.frame.comps.iter().zip(&b.frame.comps) {
                assert_eq!(p.coefs, q.coefs);
            }
            assert_eq!(write_scan(&b.frame, b.pad).unwrap(), data[b.header_len..b.scan_end]);
        }
    }

    #[test]
    fn fast_entropy_matches_serial_emission() {
        let mut state = 0xfe12_3456u32;
        for n in 0..128 {
            let mut out = Out { b: vec![], acc: 0, n: 0 };
            let mut plain = vec![];
            let mut items = vec![];
            for _ in 0..n {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let len = 1 + (state >> 27);
                let v = if state & 3 == 0 { u32::MAX } else { state } >> (32 - len);
                out.put(v, len);
                items.push((v, len));
                for k in (0..len).rev() {
                    plain.push((v >> k) & 1);
                }
            }
            let pad = (n % 2) as u8;
            out.align(pad);
            while plain.len() % 8 != 0 {
                plain.push(u32::from(pad));
            }
            let mut expected = vec![];
            for group in plain.as_chunks::<8>().0 {
                let value = group.iter().fold(0u8, |v, &x| (v << 1) | x as u8);
                expected.push(value);
                if value == 255 {
                    expected.push(0)
                }
            }
            assert_eq!(out.b, expected);
            out.b.extend([0xff, 0xd3]);
            let mut reader = Bits { b: &out.b, i: 0, n: 0, acc: 0 };
            for (v, len) in items {
                if reader.n < len {
                    reader.fill();
                }
                assert!(reader.n >= len);
                reader.n -= len;
                assert_eq!((reader.acc >> reader.n) & ((1u64 << len) - 1), u64::from(v));
            }
            reader.fill();
            assert!(reader.n < 8 && reader.i == expected.len());
        }
    }

    #[test]
    fn in_place_zigzag_matches_portable() {
        let orig: Vec<i16> = (-512..512).collect();
        let mut a = orig.clone();
        let mut b = orig.clone();
        reorder(&mut a, false);
        reorder_portable(&mut b, &SCAN_ORDER);
        assert_eq!(a, b);
        for i in 0..a.len() {
            assert_eq!(a[i], orig[(i & !63) + ZIGZAG[i % 64]]);
        }
        reorder(&mut a, true);
        reorder_portable(&mut b, &RASTER_ORDER);
        assert_eq!(a, orig);
        assert_eq!(b, orig);
    }

    #[test]
    fn nonzero_ac_mask_zigzag() {
        let mut block = [0i16; 64];
        block[0] = 252;
        let mut expected = 0u64;
        for i in 1..64 {
            let k = (i * 41) % 64;
            block[ZIGZAG[k]] = if i & 1 == 0 { i16::MIN } else { i16::MAX };
            expected |= 1 << k;
            assert_eq!(scalar_mask(&block), expected);
            #[cfg(target_arch = "x86_64")]
            if crate::simd::detect() == crate::simd::Isa::Avx512 && is_x86_feature_detected!("avx512bw") {
                assert_eq!(unsafe { vector_mask(&block) }, expected);
            }
        }
    }
}
