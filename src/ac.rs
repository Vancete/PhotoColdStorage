//! Codificador aritmetico binario (32 bits, probabilidades de 16 bits).

/// Interfaz simetrica: el mismo codigo de modelado sirve para codificar y decodificar.
pub trait Coder {
    const DECODING: bool;
    /// Solo el codificador de fotos compara su coste con el JPEG recuperable.
    fn full(&self) -> bool {
        false
    }
    fn advance(&mut self, _blocks: usize) {}
    /// `p1` = P(bit=1) en (0, 65536). Al codificar devuelve `bit`; al decodificar lo ignora y devuelve el leido.
    fn code(&mut self, bit: u32, p1: u32) -> u32;
}

pub struct Encoder {
    x1: u32,
    x2: u32,
    pub out: Vec<u8>,
    limit: usize,
    pub blocks: u64,
}

impl Default for Encoder {
    fn default() -> Self {
        Self::new()
    }
}

impl Encoder {
    pub fn new() -> Self {
        Encoder { x1: 0, x2: !0, out: vec![], limit: usize::MAX, blocks: 0 }
    }
    /// El cierre siempre consume otros cuatro bytes.
    pub fn smaller_than(total: usize) -> Self {
        Self { limit: total.saturating_sub(4), ..Self::new() }
    }
    pub fn finish(mut self) -> Vec<u8> {
        self.out.extend_from_slice(&self.x1.to_be_bytes());
        self.out
    }
}

#[inline(always)]
fn split(x1: u32, x2: u32, p1: u32) -> u32 {
    debug_assert!(p1 > 0 && p1 < 65536);
    x1 + (((x2 - x1) as u64 * p1 as u64) >> 16) as u32
}

impl Coder for Encoder {
    const DECODING: bool = false;
    fn full(&self) -> bool {
        self.out.len() >= self.limit
    }
    fn advance(&mut self, blocks: usize) {
        self.blocks += blocks as u64;
    }
    #[inline(always)]
    fn code(&mut self, bit: u32, p1: u32) -> u32 {
        let m = split(self.x1, self.x2, p1);
        if bit != 0 {
            self.x2 = m
        } else {
            self.x1 = m + 1
        }
        while (self.x1 ^ self.x2) >> 24 == 0 {
            self.out.push((self.x2 >> 24) as u8);
            self.x1 <<= 8;
            self.x2 = (self.x2 << 8) | 255;
        }
        bit
    }
}

pub struct Decoder<'a> {
    x1: u32,
    x2: u32,
    x: u32,
    b: &'a [u8],
    i: usize,
}

impl<'a> Decoder<'a> {
    pub fn new(b: &'a [u8]) -> Self {
        let mut d = Decoder { x1: 0, x2: !0, x: 0, b, i: 0 };
        for _ in 0..4 {
            d.x = (d.x << 8) | d.next();
        }
        d
    }
    #[inline(always)]
    fn next(&mut self) -> u32 {
        let v = self.b.get(self.i).copied().unwrap_or(0) as u32;
        self.i += 1;
        v
    }
}

impl Coder for Decoder<'_> {
    const DECODING: bool = true;
    #[inline(always)]
    fn code(&mut self, _: u32, p1: u32) -> u32 {
        let m = split(self.x1, self.x2, p1);
        let bit = (self.x <= m) as u32;
        if bit != 0 {
            self.x2 = m
        } else {
            self.x1 = m + 1
        }
        while (self.x1 ^ self.x2) >> 24 == 0 {
            self.x1 <<= 8;
            self.x2 = (self.x2 << 8) | 255;
            self.x = (self.x << 8) | self.next();
        }
        bit
    }
}

/// Contador que no emite nada: acumula el coste en bits (solo para experimentos).
#[derive(Default)]
pub struct Cost {
    pub bits: f64,
}
impl Coder for Cost {
    const DECODING: bool = false;
    #[inline(always)]
    fn code(&mut self, bit: u32, p1: u32) -> u32 {
        let p = p1 as f64 / 65536.0;
        self.bits -= if bit != 0 { p.log2() } else { (1.0 - p).log2() };
        bit
    }
}
