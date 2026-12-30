//! Codificación directa de coeficientes. Cada valor consume un único intervalo
//! de la distribución que predice la red, en lugar de una serie de decisiones
//! binarias. Rango de 64 bits, renormalización por palabras de 32.

/// Resolución de las probabilidades acumuladas.
pub const BITS: u32 = 24;
pub const TOTAL: u32 = 1 << BITS;

/// Mismo recorrido para guardar, leer o medir. `lo` y `hi` acotan el símbolo.
pub trait Range {
    const DECODING: bool;
    /// La foto ya ocupa más que el JPEG que debe recuperar.
    fn full(&self) -> bool {
        false
    }
    fn advance(&mut self, _blocks: usize) {}
    fn put(&mut self, lo: u32, hi: u32);
    /// Posición acumulada del próximo símbolo. Solo al leer.
    fn peek(&mut self) -> u32 {
        0
    }
    /// Bits equiprobables, como mucho 16.
    fn raw(&mut self, value: u32, bits: u32) -> u32;
}

pub struct Writer {
    low: u64,
    range: u64,
    pub out: Vec<u8>,
    limit: usize,
    pub blocks: u64,
}

impl Writer {
    pub fn new() -> Self {
        Writer { low: 0, range: u64::MAX, out: vec![], limit: usize::MAX, blocks: 0 }
    }
    /// El cierre consume otros ocho bytes.
    pub fn smaller_than(total: usize) -> Self {
        Self { limit: total.saturating_sub(8), ..Self::new() }
    }
    #[cold]
    fn carry(&mut self) {
        for b in self.out.iter_mut().rev() {
            *b = b.wrapping_add(1);
            if *b != 0 {
                break;
            }
        }
    }
    #[inline(always)]
    fn add(&mut self, step: u64, lo: u32, size: u32) {
        let (low, over) = self.low.overflowing_add(step * u64::from(lo));
        self.low = low;
        if over {
            self.carry()
        }
        self.range = step * u64::from(size);
        if self.range >> 32 == 0 {
            self.out.extend_from_slice(&((self.low >> 32) as u32).to_be_bytes());
            self.low <<= 32;
            self.range <<= 32;
        }
    }
    pub fn finish(mut self) -> Vec<u8> {
        self.out.extend_from_slice(&self.low.to_be_bytes());
        self.out
    }
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Range for Writer {
    const DECODING: bool = false;
    fn full(&self) -> bool {
        self.out.len() >= self.limit
    }
    fn advance(&mut self, blocks: usize) {
        self.blocks += blocks as u64
    }
    #[inline(always)]
    fn put(&mut self, lo: u32, hi: u32) {
        debug_assert!(lo < hi && hi <= TOTAL);
        self.add(self.range >> BITS, lo, hi - lo)
    }
    #[inline(always)]
    fn raw(&mut self, value: u32, bits: u32) -> u32 {
        self.add(self.range >> bits, value, 1);
        value
    }
}

pub struct Reader<'a> {
    /// Distancia del código al principio del intervalo.
    code: u64,
    range: u64,
    step: u64,
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        let mut r = Reader { code: 0, range: u64::MAX, step: 0, b, i: 0 };
        r.code = u64::from(r.word()) << 32;
        r.code |= u64::from(r.word());
        r
    }
    #[inline(always)]
    fn word(&mut self) -> u32 {
        let v = match self.b.get(self.i..self.i + 4) {
            Some(x) => u32::from_be_bytes(x.try_into().unwrap()),
            // Un bloque truncado se lee como ceros. La huella final lo descarta.
            None => (0..4).fold(0, |v, j| v << 8 | u32::from(self.b.get(self.i + j).copied().unwrap_or(0))),
        };
        self.i += 4;
        v
    }
    #[inline(always)]
    fn take(&mut self, lo: u32, size: u32) {
        self.code = self.code.wrapping_sub(self.step * u64::from(lo));
        self.range = self.step * u64::from(size);
        if self.range >> 32 == 0 {
            self.code = self.code << 32 | u64::from(self.word());
            self.range <<= 32;
        }
    }
}

impl Range for Reader<'_> {
    const DECODING: bool = true;
    #[inline(always)]
    fn peek(&mut self) -> u32 {
        self.step = self.range >> BITS;
        (self.code / self.step).min(u64::from(TOTAL - 1)) as u32
    }
    #[inline(always)]
    fn put(&mut self, lo: u32, hi: u32) {
        self.take(lo, hi - lo)
    }
    #[inline(always)]
    fn raw(&mut self, _: u32, bits: u32) -> u32 {
        self.step = self.range >> bits;
        let v = (self.code / self.step).min((1 << bits) - 1) as u32;
        self.take(v, 1);
        v
    }
}

/// Mide el coste sin emitir nada.
#[derive(Default)]
pub struct Meter {
    pub bits: f64,
}
impl Range for Meter {
    const DECODING: bool = false;
    #[inline(always)]
    fn put(&mut self, lo: u32, hi: u32) {
        self.bits += f64::from(BITS) - f64::from(hi - lo).log2()
    }
    fn raw(&mut self, value: u32, bits: u32) -> u32 {
        self.bits += f64::from(bits);
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn intervals_and_carries() {
        let mut s = 7u32;
        let mut rnd = || {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            s >> 8
        };
        // Intervalos mínimos, máximos y pegados al borde superior para forzar acarreos.
        let v: Vec<(u32, u32)> = (0..200_000)
            .map(|i| match i % 5 {
                0 => (TOTAL - 1, TOTAL),
                1 => (0, 1),
                2 => (1, TOTAL),
                _ => {
                    let a = rnd() % (TOTAL - 1);
                    (a, a + 1 + rnd() % (TOTAL - a - 1).max(1)).min((a, TOTAL))
                }
            })
            .collect();
        let mut w = Writer::new();
        for (i, &(a, b)) in v.iter().enumerate() {
            w.put(a, b);
            if i % 7 == 0 {
                w.raw(i as u32 & 0xffff, 16);
            }
        }
        let b = w.finish();
        let mut r = Reader::new(&b);
        for (i, &(lo, hi)) in v.iter().enumerate() {
            let p = r.peek();
            assert!(lo <= p && p < hi, "{i}");
            r.put(lo, hi);
            if i % 7 == 0 {
                assert_eq!(r.raw(0, 16), i as u32 & 0xffff);
            }
        }
    }
}
