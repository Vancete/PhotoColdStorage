//! Corrección adaptativa de Astra. Ajusta sólo las decisiones frecuentes.
//! En lugar de ir de probabilidad a logit y volver para cada bit, estima
//! directamente un multiplicador de las odds. La tasa sigue la información
//! acumulada por contexto con una actualización recíproca de primer orden.
use crate::ac::Coder;
#[cfg(feature = "study")]
#[path = "../training/study.rs"]
mod study;

/// Se fija al crear el archivo. Cambiar una sola probabilidad requiere
/// un lector específico puesto que los bits siguientes dependen de ella.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adapt {
    Legacy,  // PCS, regresión logística de referencia
    Initial, // ASTR 1
    Tone,    // ASTR 2
}

const DEPTH: usize = 5;
const DIM: usize = 4096;
const TABLES: usize = 6;
// ASTR 2 usa 1024, 1024, 512, 1024, 4096, 512 y 2048 celdas.
// Se almacenan contiguas para que quepan en 400 KiB por plano.
const TONE_CELLS: usize = 10240;
#[derive(Clone, Copy)]
struct Cell {
    delta: f32,
    rate: f32,
}

pub(crate) struct Calibration {
    table: Vec<[Cell; DEPTH]>,
    slope: [[f32; DEPTH]; 64],
    tone: bool,
    #[cfg(feature = "study")]
    study: Option<study::Study>,
}

impl Calibration {
    pub fn new(mix: Adapt) -> Self {
        let tone = mix == Adapt::Tone;
        Self {
            table: vec![[Cell { delta: 0., rate: 0.018 }; DEPTH]; if tone { TONE_CELLS } else { DIM * TABLES }],
            slope: [[0.; DEPTH]; 64],
            tone,
            #[cfg(feature = "study")]
            study: if tone { None } else { study::Study::new() },
        }
    }

    #[inline(always)]
    pub fn encode<C: Coder>(&mut self, co: &mut C, node: usize, k: usize, ctx: &[usize; 8], p: f32, bit: u32) -> u32 {
        let q = |p: f32| ((p * 65536.) as u32).clamp(1, 65535);
        if node >= DEPTH {
            return co.code(bit, q(p));
        }
        let p = p.clamp(1.0e-6, 1.0 - 1.0e-6);
        let (actual, _prob) = if self.tone {
            let bin32 = (p * 32.) as usize;
            // Más resolución cuando un bit está muy cerca de ser seguro.
            let distance = p.min(1. - p);
            let tail = (125 - (distance.to_bits() >> 23) as i32).clamp(0, 7) as usize + 8 * usize::from(p > 0.5);
            let scale = ctx[0] & 15;
            let lum = ctx[3] & 15;
            let fraction = ctx[6] & 7;
            let keys = [
                ctx[0],
                1024 + ctx[3],
                2048 + ctx[6],
                2560 + k * 16 + tail,
                3584 + lum * 256 + scale * 16 + tail,
                7680 + scale * 32 + bin32,
                8192 + fraction * 256 + scale * 16 + tail,
            ];
            self.apply(co, node, k, p, bit, keys)
        } else {
            let keys = [ctx[0], ctx[1], ctx[2], ctx[3], ctx[6], ctx[7]];
            self.apply(co, node, k, p, bit, std::array::from_fn::<_, TABLES, _>(|i| i * DIM + (keys[i] & (DIM - 1))))
        };
        #[cfg(feature = "study")]
        if let Some(s) = &mut self.study {
            s.observe(node, k, ctx, p, actual, _prob);
        }
        actual
    }
    #[inline(always)]
    fn apply<C: Coder, const N: usize>(
        &mut self,
        co: &mut C,
        node: usize,
        k: usize,
        p: f32,
        bit: u32,
        cells: [usize; N],
    ) -> (u32, u32) {
        let x = 2. * p - 1.;
        let slope = &mut self.slope[k][node];
        let v = cells.map(|i| self.table[i][node]);
        let l = (*slope * x + (v[0].delta + v[1].delta)) + ((v[2].delta + v[3].delta) + (v[4].delta + v[5].delta));
        let l = if N == 7 { l + v[6].delta } else { l };
        // e^l aproximada por (1+l/16)^16. Acotar evita odds negativas.
        let a = 1. + l.clamp(-6., 6.) * (1. / 16.);
        let b = a * a;
        let c = b * b;
        let d = c * c;
        let w = d * d;
        let pf = p * w / ((1. - p) + p * w);
        let prob = ((pf * 65536.) as u32).clamp(1, 65535);
        let actual = co.code(bit, prob);
        let residual = actual as f32 - pf;
        *slope += residual * x * 0.003;
        let info = pf * (1. - pf) * 3.125;
        for i in 0..N {
            let prev = v[i];
            self.table[cells[i]][node] = Cell {
                delta: prev.delta + residual * prev.rate,
                rate: (prev.rate * (1. - prev.rate * info)).max(0.00012),
            };
        }
        (actual, prob)
    }
}
