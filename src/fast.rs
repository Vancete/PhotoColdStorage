//! JPEG con histogramas por frecuencia, energía y tono, y cuatro estados rANS.
//! Una tabla se obtiene directamente de cada plano. El decodificador calcula
//! los contextos con la parte del bloque que ya ha podido reconstruir.
use crate::requant::{tables, Tables};
use crate::{archive, fallback, jpeg, mini};
#[cfg(feature = "study")]
#[path = "../training/contexts.rs"]
pub mod contexts;
#[cfg(feature = "study")]
#[path = "../training/continuous.rs"]
pub mod continuous;
#[cfg(feature = "study")]
#[path = "../training/edgefit.rs"]
pub mod edgefit;
use jpeg::{Component, ZIGZAG};

const N: usize = 26;
const TABLES: usize = 64 * 8 * 16;
const LOG: u32 = 12;
const TOTAL: u32 = 1 << LOG;
const BASE: u32 = 1 << 16;
const SYMBOL_MASK: u32 = 31;
type Table = [u32; N];

fn put(out: &mut Vec<u8>, n: usize) {
    out.extend((n as u32).to_le_bytes())
}
fn get(input: &mut &[u8]) -> Option<usize> {
    let (a, b) = input.split_at_checked(4)?;
    *input = b;
    Some(u32::from_le_bytes(a.try_into().ok()?) as usize)
}
fn take<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = get(input)?;
    let (a, b) = input.split_at_checked(n)?;
    *input = b;
    Some(a)
}

/// Valor absoluto exacto hasta 7 (con signo). Después se codifica el
/// exponente y se guardan el signo y los bits restantes sin modelo.
#[inline(always)]
fn symbol(x: i32) -> (u32, u32) {
    let u = x.unsigned_abs();
    let v = (u << 1) | (x < 0) as u32;
    if u < 8 {
        (u * 2 - (x < 0) as u32, 0)
    } else {
        let k = u.ilog2();
        (12 + k, v - (2 << k))
    }
}
trait Channel {
    const DECODE: bool;
    fn value(&mut self, context: usize, x: i32) -> i32;
}
struct Gather {
    hist: Vec<Table>,
    tokens: Vec<u32>,
    ok: bool,
}
impl Channel for Gather {
    const DECODE: bool = false;
    #[inline(always)]
    fn value(&mut self, context: usize, x: i32) -> i32 {
        if x.unsigned_abs() >= 16384 {
            self.ok = false;
            return x;
        }
        let (s, raw) = symbol(x);
        self.hist[context][s as usize] += 1;
        self.tokens.push(((context as u32) << 19) | (s << 14) | raw);
        x
    }
}

/// Recíproco exacto para los estados rANS normalizados. Antes de dividir
/// se cumple x < f * 2^20 y 1 <= f <= 4096. El error tras redondear hacia
/// arriba es menor que x / 2^44 <= 1 / f. Por tanto no cambia el cociente
/// entero. También x * ceil(2^44 / f) < 2^64 incluso en el último estado.
static RECIPROCAL: [u64; TOTAL as usize + 1] = {
    let mut t = [0; TOTAL as usize + 1];
    let mut i = 1;
    while i < t.len() {
        t[i] = (1u64 << 44).div_ceil(i as u64);
        i += 1;
    }
    t
};

#[inline(always)]
fn next_state(x: u32, f: u32, start: u32) -> u32 {
    let quotient = ((u64::from(x) * RECIPROCAL[f as usize]) >> 44) as u32;
    x + quotient * (TOTAL - f) + start
}

// Escribir en una celda provisional permite actualizar los cuatro estados
// sin ramificar en cada renormalización. Sólo se publican las celdas usadas.
// Dos celdas por símbolo bastan, una de magnitud y otra de probabilidad.
const PACKET: usize = 4096;
#[inline(always)]
fn push_symbol(word: u32, state: u32, tables: &[Table], tmp: &mut [[u8; 2]; 2 * PACKET], used: &mut usize) -> u32 {
    let ctx = (word >> 19) as usize;
    let s = (word >> 14) & SYMBOL_MASK;
    let entry = tables[ctx][s as usize];
    let mut x = state;
    if s >= 15 {
        let n = s - 11;
        if (x >> (32 - n)) != 0 {
            tmp[*used] = (x as u16).to_le_bytes();
            *used += 1;
            x >>= 16;
        }
        x = (x << n) | (word & 16383);
    }
    let f = entry >> 16;
    tmp[*used] = (x as u16).to_le_bytes();
    let output = (x >> (32 - LOG)) >= f;
    *used += usize::from(output);
    next_state(x >> (u32::from(output) << 4), f, entry & 65535)
}

fn emit(tokens: &[u32], tables: &[Table], out: &mut Vec<u8>) -> [u32; 4] {
    assert_eq!(tokens.len() % 4, 0);
    let mut state = [BASE; 4];
    let mut tmp = [[0u8; 2]; 2 * PACKET];
    for words in tokens.rchunks(PACKET) {
        let mut used = 0;
        for word in words.as_chunks::<4>().0.iter().rev() {
            for j in (0..4).rev() {
                state[j] = push_symbol(word[j], state[j], tables, &mut tmp, &mut used);
            }
        }
        out.extend_from_slice(tmp[..used].as_flattened());
    }
    state
}

#[cfg(test)]
fn emit_serial(tokens: &[u32], tables: &[Table], out: &mut Vec<u8>) -> [u32; 4] {
    let mut state = [BASE; 4];
    for (i, &word) in tokens.iter().enumerate().rev() {
        let ctx = (word >> 19) as usize;
        let s = (word >> 14) & SYMBOL_MASK;
        let x = &mut state[i & 3];
        if s >= 15 {
            let n = s - 11;
            if (*x >> (32 - n)) != 0 {
                out.extend_from_slice(&(*x as u16).to_le_bytes());
                *x >>= 16;
            }
            *x = (*x << n) | (word & 16383);
        }
        let entry = tables[ctx][s as usize];
        let f = entry >> 16;
        if (*x >> (32 - LOG)) >= f {
            out.extend_from_slice(&(*x as u16).to_le_bytes());
            *x >>= 16;
        }
        *x = next_state(*x, f, entry & 65535);
    }
    state
}

fn encode(g: Gather, out: &mut Vec<u8>) -> Option<()> {
    if !g.ok {
        return None;
    }
    let mut tables = g.hist;
    let mut bytes = Vec::with_capacity(TABLES * N * 2);
    for row in &mut tables {
        let n = row.iter().sum::<u32>();
        if n != 0 {
            let main = (0..N).max_by_key(|&j| row[j])?;
            let mut used = 0;
            for x in row.iter_mut() {
                if *x != 0 {
                    *x = (((*x as u64) * TOTAL as u64 + n as u64 / 2) / n as u64).max(1) as u32;
                    used += *x;
                }
            }
            row[main] = row[main] + TOTAL - used;
        }
        let mut start = 0;
        for x in row {
            let f = *x;
            bytes.extend_from_slice(&(f as u16).to_le_bytes());
            *x = f << 16 | start;
            start += f;
        }
    }
    let h = zstd::bulk::compress(&bytes, 3).ok()?;
    put(out, h.len());
    out.extend(h);
    let at = out.len();
    put(out, 0);
    let state = emit(&g.tokens, &tables, out);
    let len = (out.len() - at - 4) as u32;
    out[at..at + 4].copy_from_slice(&len.to_le_bytes());
    for x in state {
        put(out, x as usize)
    }
    Some(())
}

struct Decoder<'a, const CUT: usize> {
    lut: Vec<u32>,
    tables: Vec<Table>,
    state: [u32; 4],
    src: &'a [u8],
    index: usize,
    ok: bool,
}
impl<'a, const CUT: usize> Decoder<'a, CUT> {
    fn new(input: &mut &'a [u8]) -> Option<Self> {
        let buf = fallback::unzip(take(input)?, TABLES * N * 2).ok()?;
        if buf.len() != TABLES * N * 2 {
            return None;
        }
        let slots = (TOTAL as usize) >> CUT;
        let mut lut = vec![0u32; TABLES * slots];
        let mut tables = vec![[0u32; N]; TABLES];
        for (i, row) in buf.as_chunks::<{ N * 2 }>().0.iter().enumerate() {
            let mut start = 0;
            for (s, pair) in row.as_chunks::<2>().0.iter().enumerate() {
                let f = u16::from_le_bytes([pair[0], pair[1]]) as u32;
                let end = start + f;
                if end > TOTAL {
                    return None;
                }
                // Frecuencia (13 bits), origen (12 bits) y símbolo (5 bits)
                // juntos para decodificar el caso habitual con una sola lectura.
                let entry = (s as u32) << 25 | f << 12 | (start & 4095);
                tables[i][s] = entry;
                let base = i * slots;
                let from = base + (start as usize).div_ceil(1 << CUT);
                let to = base + (end as usize).div_ceil(1 << CUT);
                lut[from..to].fill(entry);
                start = end;
            }
            if start != 0 && start != TOTAL {
                return None;
            }
        }
        let src = take(input)?;
        if src.len() % 2 != 0 {
            return None;
        }
        let mut state = [0; 4];
        for x in &mut state {
            *x = get(input)? as u32;
            if *x < BASE {
                return None;
            }
        }
        Some(Self { lut, tables, state, src, index: 0, ok: true })
    }
    #[inline(always)]
    fn refill(&mut self, x: u32) -> u32 {
        if x >= BASE {
            return x;
        }
        let n = self.src.len();
        if n < 2 {
            self.ok = false;
            return BASE;
        }
        let lo = u16::from_le_bytes([self.src[n - 2], self.src[n - 1]]) as u32;
        self.src = &self.src[..n - 2];
        (x << 16) | lo
    }
}
impl<const CUT: usize> Channel for Decoder<'_, CUT> {
    const DECODE: bool = true;
    #[inline(always)]
    fn value(&mut self, ctx: usize, _: i32) -> i32 {
        let i = self.index & 3;
        self.index += 1;
        let x = self.state[i];
        let target = x & (TOTAL - 1);
        let mut e = self.lut[(ctx << (LOG as usize - CUT)) + ((target >> CUT) as usize)];
        while (e & 4095) + ((e >> 12) & 8191) <= target {
            let next = 1 + (e >> 25) as usize;
            if next >= N {
                self.ok = false;
                return 0;
            }
            e = self.tables[ctx][next];
        }
        let s = (e >> 25) as usize;
        let mut x = self.refill((x >> LOG) * ((e >> 12) & 8191) + target - (e & 4095));
        let out = if s >= 15 {
            let n = s - 11;
            let raw = x & ((1 << n) - 1);
            x = self.refill(x >> n);
            let u = ((raw + (1 << n)) >> 1) as i32;
            if raw & 1 != 0 {
                -u
            } else {
                u
            }
        } else {
            let u = (s as i32 + 1) >> 1;
            if s & 1 == 0 {
                u
            } else {
                -u
            }
        };
        self.state[i] = x;
        out
    }
}

const INV: [usize; 64] = {
    let mut v = [0; 64];
    let mut i = 0;
    while i < 64 {
        v[i] = 32768 / (i + 3);
        i += 1;
    }
    v
};

// Interior, ejes y por último el coeficiente continuo. Los dos bloques
// adyacentes y los AC ya leídos aportan una predicción de ambos bordes.
const FREQ: [usize; 64] = {
    let mut t = [0; 64];
    let (mut center, mut edge, mut i) = (0, 49, 1);
    while i < 64 {
        let k = ZIGZAG[i];
        if k.is_multiple_of(8) || k < 8 {
            t[edge] = k;
            edge += 1
        } else {
            t[center] = k;
            center += 1
        }
        i += 1;
    }
    t
};

#[inline(always)]
fn edge<const STEP: usize>(near: &[i16], b: &[i16], qt: &[u16; 64], base: usize) -> i32 {
    let mut d = 0;
    for j in 1..8 {
        let i = base + j * STEP;
        let x = if j % 2 == 0 { near[i] as i32 } else { -(near[i] as i32) };
        d += (x - b[i] as i32) * qt[i] as i32;
    }
    d
}

// Una marca de dos bits en el primer byte del bloque elige los contextos.
// El lector conserva también la predicción de ASTR 1 para archivos antiguos.
const INITIAL: u8 = 0;
const TEXTURE: u8 = 1;
const COLOR: u8 = 2;
const SPARSE: u8 = 3;
// Estimación de la media por continuidad a través de los ejes DCT. Las
// ventanas son fijas y se ajustaron con training/edgefit.rs. La componente
// de color se cuantiza de forma muy diferente tras la recodificación.
const LIGHT_DC: [i32; 7] = [191, 162, 151, 171, 187, 234, 128];
const COLOR_DC: [i32; 7] = [215, 205, 75, 35, 10, 11, -5];
const SPARSE_DC: [i32; 7] = [221, 269, 165, 108, 76, 30, 27];

#[inline(always)]
fn border<const STEP: usize>(near: &[i16], b: &[i16], qt: &[u16; 64], taps: &[i32; 7]) -> i32 {
    let mut sum = 0;
    for j in 1..8 {
        let i = j * STEP;
        let v = if j % 2 == 0 { near[i] as i32 } else { -(near[i] as i32) };
        sum += (v - b[i] as i32) * qt[i] as i32 * taps[j - 1];
    }
    sum
}
const LINKS: [(usize, usize, usize); 63] = {
    let mut links = [(0, 0, 0); 63];
    let mut k = 0;
    while k < 63 {
        let i = FREQ[k];
        // Las frecuencias de los ejes sólo están disponibles al final.
        // Se utiliza el índice 0 como centinela hasta calcular la continua.
        links[k] = (i, if i % 8 > 1 { i - 1 } else { 0 }, if i / 8 > 1 { i - 8 } else { 0 });
        k += 1;
    }
    links
};

// Durante la codificación están disponibles los 64 coeficientes del bloque.
// Calculamos de una sola vez las referencias causales que usará el lector.
#[cfg(target_arch = "x86_64")]
fn wide_texture() -> bool {
    crate::simd::detect() == crate::simd::Isa::Avx512
        && is_x86_feature_detected!("avx512bw")
        && is_x86_feature_detected!("avx512vbmi")
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vbmi")]
unsafe fn neighbors64(b: &[i16], up: &[i16], left: &[i16]) -> [u8; 64] {
    use std::arch::x86_64::*;
    const LUT: [u8; 128] = {
        let mut table = [0; 128];
        let mut i = 0;
        while i < 128 {
            table[i] = (i + 1).ilog2() as u8;
            i += 1;
        }
        table
    };
    const MAPS: [[u16; 64]; 3] = {
        let mut table = [[0; 64]; 3];
        let mut k = 0;
        while k < 63 {
            let (i, a, z) = LINKS[k];
            table[0][k] = i as u16;
            table[1][k] = a as u16;
            table[2][k] = z as u16;
            k += 1;
        }
        table
    };
    assert!(b.len() == 64 && up.len() == 64 && left.len() == 64);
    // Cargas sin requisito de alineación en dos mitades de 32 elementos.
    // Los valores de entrada están acotados a 2048 en valor absoluto.
    let b0 = _mm512_abs_epi16(_mm512_loadu_si512(b.as_ptr().cast()));
    let b1 = _mm512_abs_epi16(_mm512_loadu_si512(b.as_ptr().add(32).cast()));
    let s0 = _mm512_add_epi16(
        _mm512_abs_epi16(_mm512_loadu_si512(up.as_ptr().cast())),
        _mm512_abs_epi16(_mm512_loadu_si512(left.as_ptr().cast())),
    );
    let s1 = _mm512_add_epi16(
        _mm512_abs_epi16(_mm512_loadu_si512(up.as_ptr().add(32).cast())),
        _mm512_abs_epi16(_mm512_loadu_si512(left.as_ptr().add(32).cast())),
    );
    let mut halves = [_mm256_setzero_si256(); 2];
    for (j, h) in halves.iter_mut().enumerate() {
        let origin = _mm512_loadu_si512(MAPS[0].as_ptr().add(32 * j).cast());
        let a = _mm512_loadu_si512(MAPS[1].as_ptr().add(32 * j).cast());
        let z = _mm512_loadu_si512(MAPS[2].as_ptr().add(32 * j).cast());
        let local = _mm512_add_epi16(_mm512_permutex2var_epi16(b0, a, b1), _mm512_permutex2var_epi16(b0, z, b1));
        *h = _mm512_cvtusepi16_epi8(_mm512_add_epi16(local, _mm512_permutex2var_epi16(s0, origin, s1)));
    }
    let sum = _mm512_loadu_si512(halves.as_ptr().cast());
    let index = _mm512_min_epu8(sum, _mm512_set1_epi8(127));
    let values = _mm512_permutex2var_epi8(
        _mm512_loadu_si512(LUT.as_ptr().cast()),
        index,
        _mm512_loadu_si512(LUT.as_ptr().add(64).cast()),
    );
    let mut out = [0u8; 64];
    _mm512_storeu_si512(out.as_mut_ptr().cast(), values);
    out
}

fn plane<C: Channel>(p: &mut Component, prior: &[Component], qt: &[u16; 64], co: &mut C, mode: u8) -> Option<()> {
    match mode {
        0 => plane_g::<_, INITIAL, false>(p, prior, qt, co),
        1 if prior.len() >= 2 => plane_g::<_, COLOR, false>(p, prior, qt, co),
        2 if !prior.is_empty() => plane_g::<_, SPARSE, false>(p, prior, qt, co),
        #[cfg(target_arch = "x86_64")]
        1 | 2 if !C::DECODE && wide_texture() => plane_g::<_, TEXTURE, true>(p, prior, qt, co),
        1 | 2 => plane_g::<_, TEXTURE, false>(p, prior, qt, co),
        _ => None,
    }
}

/// Para Y se usa el detalle en las mismas frecuencias de los dos bloques
/// adyacentes y en las frecuencias cercanas del propio bloque. Para el
/// color de las copias al 95 % se tiene en cuenta la abundancia de ceros.
fn plane_g<C: Channel, const MODE: u8, const WIDE: bool>(
    p: &mut Component,
    prior: &[Component],
    qt: &[u16; 64],
    co: &mut C,
) -> Option<()> {
    let w = p.bw;
    let peer = prior.get(1).filter(|c| c.bw == w && c.bh == p.bh);
    let luma = prior.first().filter(|c| c.bw == 2 * w && c.bh == p.bh);
    let q0 = qt[0].max(1) as i32;
    let window = if MODE == SPARSE {
        &SPARSE_DC
    } else if prior.is_empty() {
        &LIGHT_DC
    } else {
        &COLOR_DC
    };
    let mut strength = vec![0usize; w];
    let mut previous = 0;
    for block in 0..w * p.bh {
        let c = block % w;
        let (before, b) = p.coefs.split_at_mut(64 * block);
        let b = &mut b[..64];
        let l = if c != 0 {
            before[before.len() - 64] as i32
        } else if block >= w {
            before[before.len() - 64 * w] as i32
        } else {
            0
        };
        let u = if block >= w { before[before.len() - 64 * w] as i32 } else { l };
        let ul = if c != 0 && block >= w { before[before.len() - 64 * (w + 1)] as i32 } else { u };
        let med = (l + u - ul).clamp(l.min(u), l.max(u));
        let y = if let Some(source) = luma { source.coefs[128 * block] as i32 } else { med * q0 };
        let tone = ((y + 1024) >> 8).clamp(0, 7) as usize;
        let cb = peer.map(|p| &p.coefs[64 * block..64 * block + 64]);
        let activity = (strength[c] + previous) >> 1;
        let init = (strength[c] + previous + 16) >> 5;
        let mut sum = init;
        let dc = b[0];
        let zeros = &[0i16; 64][..];
        let north = if block >= w { &before[before.len() - 64 * w..][..64] } else { zeros };
        let west = if c > 0 { &before[before.len() - 64..] } else { north };
        let north = if block >= w { north } else { west };
        if MODE == TEXTURE {
            b[0] = 0;
        }
        #[cfg(target_arch = "x86_64")]
        let references = if WIDE {
            // WIDE sólo se instancia tras verificar las extensiones del procesador.
            unsafe { neighbors64(b, north, west) }
        } else {
            [0u8; 64]
        };
        #[cfg(not(target_arch = "x86_64"))]
        let references = [0u8; 64];
        for k in 0..63 {
            let (i, a, z) = LINKS[k];
            let mut sub = if WIDE {
                references[k] as usize
            } else if MODE == TEXTURE {
                let neighbors = north[i].unsigned_abs() as u32 + west[i].unsigned_abs() as u32;
                let local = b[a].unsigned_abs() as u32 + b[z].unsigned_abs() as u32;
                (neighbors + local + 1).ilog2().min(7) as usize
            } else if let Some(other) = cb {
                (3 + other[i].clamp(-3, 3)) as usize
            } else {
                tone
            };
            let mut offset = 0;
            let estimate_axis = match MODE {
                INITIAL => cb.is_none(),
                SPARSE => true,
                _ => prior.is_empty(),
            };
            if k >= 49 && c > 0 && block >= w && estimate_axis {
                let (d, base) = if i < 8 {
                    (edge::<8>(&before[before.len() - w * 64..], b, qt, i), before[before.len() - w * 64 + i] as i32)
                } else {
                    (edge::<1>(&before[before.len() - 64..], b, qt, i), before[before.len() - 64 + i] as i32)
                };
                let estimate = base + ((d * 181) >> 7) / qt[i].max(1) as i32;
                if prior.is_empty() {
                    offset = ((estimate + 5).div_euclid(10)).clamp(-2048, 2048);
                } else {
                    sub = (estimate + 4).clamp(0, 7) as usize;
                }
            }
            let energy = sum - init;
            let scale = if MODE == SPARSE {
                2 * (energy + activity / 2 + 1).ilog2().min(7) as usize
            } else {
                let avg = 1 + match MODE {
                    INITIAL => (sum * INV[k + 1]) >> 12,
                    COLOR => 4 * energy + 2 * activity,
                    _ => ((2 * energy + activity / 2) * INV[k + 1]) >> 12,
                };
                (((avg as f32).to_bits() >> 22) - 254).min(15) as usize
            };
            let context = (k + 1) * 128 + sub * 16 + scale;
            let v = co.value(context, b[i] as i32 - offset) + offset;
            if C::DECODE {
                if v.unsigned_abs() > 2048 {
                    return None;
                }
                b[i] = v as i16
            }
            sum += (v.unsigned_abs() as usize).min(12);
        }
        let mut estimate = med;
        let mut grad = (l - u).unsigned_abs() + (u - ul).unsigned_abs() + (l - ul).unsigned_abs();
        let mut detail = (sum / 80).min(7);
        if c != 0 && block >= w {
            if MODE == INITIAL {
                let dl = edge::<1>(west, b, qt, 0);
                let du = edge::<8>(north, b, qt, 0);
                let px = l + ((dl * 181) >> 7) / q0;
                let py = u + ((du * 181) >> 7) / q0;
                estimate = (11 * (px + py) + 10 * med + 16) >> 5;
                grad = (px - py).unsigned_abs() + grad / 8;
            } else {
                let dl = border::<1>(west, b, qt, window);
                let du = border::<8>(north, b, qt, window);
                let energy = (sum - init) as u32;
                if MODE == SPARSE {
                    // Mantener la precisión de ambos lados hasta el último
                    // redondeo mejora los planos con pocos AC distintos de cero.
                    let unit = q0 * 128;
                    let px = dl + l * unit;
                    let py = du + u * unit;
                    let v = i64::from(px + py);
                    let q = i64::from(unit);
                    let avg = (v + q).div_euclid(2 * q) as i32;
                    estimate = (15 * v + (2 * med as i64 + 16) * q).div_euclid(32 * q) as i32;
                    grad = (px.abs_diff(py) + unit as u32 / 2) / unit as u32 + energy / 2;
                    detail = (avg.abs_diff(med) + 1).ilog2().min(7) as usize;
                } else {
                    let px = l + (dl >> 7) / q0;
                    let py = u + (du >> 7) / q0;
                    let dev = ((px + py + 1) >> 1).abs_diff(med);
                    estimate = (15 * (px + py) + 2 * med + 16) >> 5;
                    if prior.is_empty() {
                        grad = px.abs_diff(py) + dev / 4;
                        detail = (sum / 4 + 1).ilog2().min(7) as usize;
                    } else {
                        grad = px.abs_diff(py) + energy / 4;
                        detail = (dev / 2 + 1).ilog2().min(7) as usize;
                    }
                }
            }
        }
        let context = (grad + 1).ilog2().min(15) as usize + 16 * detail;
        let y = co.value(context, dc as i32 - estimate) + estimate;
        if C::DECODE || MODE == TEXTURE {
            if y.unsigned_abs() > 2048 {
                return None;
            }
            b[0] = y as i16
        }
        strength[c] = sum - init;
        previous = sum - init;
    }
    Some(())
}

/// Las tablas de cada plano se amortizan en JPEG grandes de alta calidad.
/// Las demás geometrías se derivan a la ruta independiente general.
pub(crate) fn candidate(b: &[u8], px: usize) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    if b.len() < 1 << 20 || !b.starts_with(&[255, 216, 255]) {
        return None;
    }
    {
        let (f, _) = jpeg::parse_header(b)?;
        if f.width * f.height < 6_000_000
            || f.comps.len() != 3
            || (f.comps.iter().any(|c| f.qt[c.tq].iter().any(|&v| v > 5)) && tables(&f) != Tables::Standard95)
            || f.comps.iter().map(|c| c.bw * c.bh).sum::<usize>() > 2_200_000
        {
            return None;
        }
    }
    compress(b, px).filter(|(o, _)| o.len() < b.len())
}

/// Se conserva la cabecera completa, la cola y el bit de relleno. La
/// recomposición Huffman debe coincidir con la entrada antes de comprimir.
pub fn compress(data: &[u8], px: usize) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let j = jpeg::parse(data)?;
    let mode = if tables(&j.frame) != Tables::Other { 2 } else { 1 };
    encode_jpeg(data, px, j, mode)
}

fn encode_jpeg(data: &[u8], px: usize, mut j: jpeg::Jpeg, mode: u8) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    if jpeg::write_scan(&j.frame, j.pad)? != data[j.header_len..j.scan_end] {
        return None;
    }
    if j.frame.qt.iter().flatten().any(|&v| v > 16)
        || j.frame.comps.iter().any(|p| p.coefs.iter().map(|x| x.unsigned_abs()).max().is_some_and(|x| x > 2048))
    {
        return None;
    }
    let mut out = Vec::with_capacity(data.len());
    out.push(j.pad | (mode << 1));
    put(&mut out, j.header_len);
    let mut head = data[..j.header_len].to_vec();
    head.extend_from_slice(&data[j.scan_end..]);
    if head.len() > (8 << 20) {
        return None;
    }
    let header = zstd::bulk::compress(&head, 3).ok()?;
    put(&mut out, header.len());
    out.extend(header);
    for i in 0..j.frame.comps.len() {
        let (prior, cur) = j.frame.comps.split_at_mut(i);
        let p = &mut cur[0];
        let mut g = Gather { hist: vec![[0; N]; TABLES], tokens: Vec::with_capacity(p.coefs.len()), ok: true };
        plane(p, prior, &j.frame.qt[p.tq], &mut g, mode)?;
        encode(g, &mut out)?;
    }
    let preview = if px != 0 {
        let pl = archive::planes(&mut j.frame, true);
        mini::from_planes(&head, &pl, j.frame.width, j.frame.height, mini::orientation(&head), px)
    } else {
        None
    };
    Some((out, preview))
}
pub fn decompress(bytes: &[u8]) -> Option<Vec<u8>> {
    // 32 celdas por contexto y una palabra por celda. La tabla principal
    // ocupa 1 MiB y conserva exactamente la partición de 4096 unidades.
    decode::<7>(bytes)
}

fn decode<const CUT: usize>(bytes: &[u8]) -> Option<Vec<u8>> {
    let (&tag, mut input) = bytes.split_first()?;
    let (mode, pad) = (tag >> 1, tag & 1);
    if mode > 2 {
        return None;
    }
    let headlen = get(&mut input)?;
    let header = fallback::unzip(take(&mut input)?, 8 << 20).ok()?;
    let (mut f, n) = jpeg::parse_header(&header)?;
    if headlen != n || f.qt.iter().flatten().any(|&v| v > 16) {
        return None;
    }
    for i in 0..f.comps.len() {
        let (prior, cur) = f.comps.split_at_mut(i);
        let p = &mut cur[0];
        p.coefs.resize(p.bw * p.bh * 64, 0);
        let mut d = Decoder::<CUT>::new(&mut input)?;
        plane(p, prior, &f.qt[p.tq], &mut d, mode)?;
        if !d.ok || !d.src.is_empty() || d.state != [BASE; 4] {
            return None;
        }
    }
    if !input.is_empty() {
        return None;
    }
    let mut out = header[..n].to_vec();
    out.extend(jpeg::write_scan(&f, pad)?);
    out.extend_from_slice(&header[n..]);
    Some(out)
}

#[cfg(feature = "study")]
pub fn compare_tables(args: &[String]) -> Result<(), String> {
    let order = [6, 7, 8, 9, 9, 8, 7, 6];
    for (i, p) in args.iter().enumerate() {
        let data = std::fs::read(p).map_err(|e| e.to_string())?;
        let (payload, _) = compress(&data, 0).ok_or("Imagen no compatible")?;
        for &bits in &order {
            let t = std::time::Instant::now();
            let recovery = match bits {
                8 => decode::<8>(&payload),
                9 => decode::<9>(&payload),
                6 => decode::<6>(&payload),
                _ => decode::<7>(&payload),
            }
            .ok_or("Fallo al reconstruir")?;
            let dt = t.elapsed().as_secs_f64();
            if recovery != data {
                return Err("Contenido distinto".into());
            }
            println!("{i} {bits} {dt:.5}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(target_arch = "x86_64")]
    fn vector_texture_matches_scalar_neighbors() {
        if !wide_texture() {
            return;
        }
        let mut seed = 0x21832941u32;
        for size in [0, 1, 3, 7, 15, 31, 63, 127, 255, 2048] {
            for _ in 0..100 {
                let mut row = || -> [i16; 64] {
                    std::array::from_fn(|_| {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        ((seed >> 8) % (2 * size + 1)) as i16 - size as i16
                    })
                };
                let mut b = row();
                let (u, l) = (row(), row());
                b[0] = 0;
                let fields = unsafe { neighbors64(&b, &u, &l) };
                for (k, &(i, a, z)) in LINKS.iter().enumerate() {
                    let sum = u[i].unsigned_abs() + l[i].unsigned_abs() + b[a].unsigned_abs() + b[z].unsigned_abs();
                    assert_eq!(fields[k], (sum + 1).ilog2().min(7) as u8);
                }
            }
        }
    }

    #[test]
    fn decode_full_symbol_range_and_empty_context() {
        let mut samples = Vec::new();
        let mut gather = Gather { hist: vec![[0; N]; TABLES], tokens: Vec::new(), ok: true };
        for x in -16383i32..=16383 {
            for (context, value) in [(0, x), (1, 0), (2, if x == 0 { -16383 } else { 5 }), (TABLES - 1, x % 11)] {
                assert_eq!(gather.value(context, value), value);
                samples.push((context, value));
            }
        }
        let mut encoded = Vec::new();
        encode(gather, &mut encoded).unwrap();
        fn checked<const CUT: usize>(encoded: &[u8], samples: &[(usize, i32)]) {
            let mut reader = encoded;
            let mut d = Decoder::<CUT>::new(&mut reader).unwrap();
            assert!(reader.is_empty());
            for &(ctx, value) in samples {
                assert_eq!(d.value(ctx, 0), value);
            }
            assert!(d.ok && d.src.is_empty());
            assert_eq!(d.state, [BASE; 4]);
            d.value(3, 0);
            assert!(!d.ok);
        }
        checked::<6>(&encoded, &samples);
        checked::<7>(&encoded, &samples);
        checked::<8>(&encoded, &samples);
        checked::<9>(&encoded, &samples);
    }
    #[test]
    fn reads_all_three_context_variants() {
        for (width, height) in [(1, 1), (24, 17), (17, 32), (293, 135)] {
            let image = image::RgbImage::from_fn(width, height, |x, y| {
                image::Rgb([(x * 17 + y * 3) as u8, (y * 37 + x * 3) as u8, (x ^ y) as u8])
            });
            let mut data = vec![];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 95).encode_image(&image).unwrap();
            for mode in 0..3 {
                let (payload, _) = encode_jpeg(&data, 0, jpeg::parse(&data).unwrap(), mode).unwrap();
                assert_eq!(payload[0] >> 1, mode);
                assert!(decompress(&payload).unwrap() == data);
            }
        }
        assert!(decompress(&[6; 40]).is_none());
    }
    #[test]
    fn interleaved_packets_match_serial_rans() {
        let mut rows = vec![[0u32; N]; 8];
        for (i, row) in rows.iter_mut().enumerate() {
            let mut start = 0;
            for (j, entry) in row.iter_mut().enumerate() {
                let f = if j + 1 == N { TOTAL - start } else { 1 + ((j * 7 + i * 13) % 155) as u32 };
                *entry = (f << 16) | start;
                start += f;
            }
        }
        let mut seed = 0xaac0_f131u32;
        let mut tokens = Vec::new();
        for _ in 0..3 * PACKET + 64 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let s = (seed >> 16) % (N as u32);
            let raw = if s >= 15 { seed & ((1 << (s - 11)) - 1) } else { 0 };
            tokens.push(((seed >> 29) << 19) | (s << 14) | raw);
        }
        for n in [0, 4, 64, PACKET - 4, PACKET, PACKET + 4, 3 * PACKET, tokens.len()] {
            let (mut a, mut b) = (vec![], vec![]);
            assert_eq!(emit_serial(&tokens[..n], &rows, &mut a), emit(&tokens[..n], &rows, &mut b));
            assert_eq!(a, b);
        }
    }
    #[test]
    fn exact_rans_reciprocals() {
        let mut seed = 0x9e3779b9u32;
        for f in 1..=TOTAL {
            let max = ((u64::from(f) << (32 - LOG)) - 1) as u32;
            for x in [0, 1, f - 1, f, f + 1, max - f, max - f + 1, max - 1, max] {
                for start in [0, TOTAL - f] {
                    assert_eq!(next_state(x, f, start), ((x / f) << LOG) + x % f + start);
                }
            }
            for _ in 0..64 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let x = ((u64::from(seed) * (u64::from(max) + 1)) >> 32) as u32;
                assert_eq!(next_state(x, f, 0), ((x / f) << LOG) + x % f);
            }
        }
    }
}
