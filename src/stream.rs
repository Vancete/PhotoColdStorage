//! Une cada familia de redes con su codificador. Las redes anchas proceden por
//! decisiones binarias calibradas; las de 8 bits, por intervalos directos.
use crate::ac::{Coder, Cost, Decoder, Encoder};
use crate::coef::{self, Link, Plane, Tune};
use crate::direct::{self, Net8};
use crate::nn::Net;
use crate::range::{Meter, Range, Reader, Writer, BITS, TOTAL};
use crate::simd::Isa;

pub enum Nets {
    Wide(Box<[Net; 3]>),
    Narrow(Box<[Net8; 3]>),
}

impl Nets {
    /// Acumuladores de huella por coeficiente de cada componente.
    pub fn prints(&self, i: usize) -> usize {
        match self {
            Nets::Wide(n) => n[i].nf,
            Nets::Narrow(n) => n[i].nf,
        }
    }
}

/// Las decisiones binarias de las miniaturas comparten flujo con la foto.
macro_rules! binary {
    ($($t:ty),*) => {$(
        impl Coder for $t {
            const DECODING: bool = <$t as Range>::DECODING;
            fn full(&self) -> bool {
                Range::full(self)
            }
            fn advance(&mut self, blocks: usize) {
                Range::advance(self, blocks)
            }
            #[inline(always)]
            fn code(&mut self, bit: u32, p1: u32) -> u32 {
                let cut = p1 << (BITS - 16);
                let bit = if <$t as Range>::DECODING { u32::from(self.peek() < cut) } else { bit };
                if bit != 0 {
                    self.put(0, cut)
                } else {
                    self.put(cut, TOTAL)
                }
                bit
            }
        }
    )*};
}
binary!(Writer, Reader<'_>, Meter);

/// Codificador completo de una foto: planos con red y miniaturas sin ella.
pub trait Stream: Coder {
    #[allow(clippy::too_many_arguments)]
    fn plane(
        &mut self,
        isa: Isa,
        nets: &Nets,
        which: usize,
        st: &[i8; 64],
        pl: &mut Plane,
        prev: &[&Plane],
        link: &Link,
        tune: &Tune,
    ) -> bool;
}

macro_rules! paired {
    ($(#[$doc:meta])* $name:ident $(<$l:lifetime>)?, $bits:ty, $direct:ty) => {
        $(#[$doc])*
        pub enum $name $(<$l>)? {
            Bits($bits),
            Direct($direct),
        }
        impl $(<$l>)? Coder for $name $(<$l>)? {
            const DECODING: bool = <$bits as Coder>::DECODING;
            fn full(&self) -> bool {
                match self {
                    Self::Bits(c) => c.full(),
                    Self::Direct(c) => Coder::full(c),
                }
            }
            fn advance(&mut self, blocks: usize) {
                match self {
                    Self::Bits(c) => c.advance(blocks),
                    Self::Direct(c) => Coder::advance(c, blocks),
                }
            }
            fn code(&mut self, bit: u32, p1: u32) -> u32 {
                match self {
                    Self::Bits(c) => c.code(bit, p1),
                    Self::Direct(c) => c.code(bit, p1),
                }
            }
        }
        impl $(<$l>)? Stream for $name $(<$l>)? {
            fn plane(
                &mut self,
                isa: Isa,
                nets: &Nets,
                which: usize,
                st: &[i8; 64],
                pl: &mut Plane,
                prev: &[&Plane],
                link: &Link,
                tune: &Tune,
            ) -> bool {
                match (self, nets) {
                    (Self::Bits(c), Nets::Wide(n)) => coef::code_plane(isa, &n[which], st, pl, prev, link, c, tune),
                    (Self::Direct(c), Nets::Narrow(n)) => direct::code_plane(isa, &n[which], st, pl, prev, link, c),
                    _ => unreachable!("codificador de otra familia de redes"),
                }
            }
        }
    };
}
paired!(
    /// Guarda una foto y se detiene si deja de ahorrar espacio.
    Sink, Encoder, Writer
);
paired!(
    /// Recupera una foto.
    Source<'a>, Decoder<'a>, Reader<'a>
);
paired!(
    /// Mide el coste sin guardar nada.
    Gauge, Cost, Meter
);

impl Sink {
    /// `total` incluye los bytes de cierre.
    pub fn smaller_than(nets: &Nets, total: usize) -> Sink {
        match nets {
            Nets::Wide(_) => Sink::Bits(Encoder::smaller_than(total)),
            Nets::Narrow(_) => Sink::Direct(Writer::smaller_than(total)),
        }
    }
    pub fn blocks(&self) -> u64 {
        match self {
            Sink::Bits(c) => c.blocks,
            Sink::Direct(c) => c.blocks,
        }
    }
    pub fn finish(self) -> Vec<u8> {
        match self {
            Sink::Bits(c) => c.finish(),
            Sink::Direct(c) => c.finish(),
        }
    }
}

impl<'a> Source<'a> {
    pub fn new(nets: &Nets, b: &'a [u8]) -> Source<'a> {
        match nets {
            Nets::Wide(_) => Source::Bits(Decoder::new(b)),
            Nets::Narrow(_) => Source::Direct(Reader::new(b)),
        }
    }
}

impl Gauge {
    pub fn new(nets: &Nets) -> Gauge {
        match nets {
            Nets::Wide(_) => Gauge::Bits(Cost::default()),
            Nets::Narrow(_) => Gauge::Direct(Meter::default()),
        }
    }
    pub fn bits(&self) -> f64 {
        match self {
            Gauge::Bits(c) => c.bits,
            Gauge::Direct(c) => c.bits,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_decisions_share_the_range_coder() {
        let mut seed = 3u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 9
        };
        let v: Vec<_> = (0..50_000)
            .map(|i| match i % 3 {
                0 => (rnd() & 1, 1),
                1 => (rnd() & 1, 65535),
                _ => (rnd() & 1, 1 + rnd() % 65535),
            })
            .collect();
        let mut w = Writer::new();
        v.iter().for_each(|&(b, p)| {
            w.code(b, p);
        });
        let b = w.finish();
        let mut r = Reader::new(&b);
        assert!(v.iter().all(|&(b, p)| r.code(0, p) == b));
    }
}
