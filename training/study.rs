//! Laboratorio opcional. Actualiza candidatos con los mismos datos predichos
//! sin alterar ni la entrada del codificador ni los bytes comprimidos.
//! Al terminar cada plano imprime costes anónimos en bits por decisión.
use super::{Cell, DEPTH, DIM};

#[derive(Clone, Copy)]
struct Variant {
    name: &'static str,
    contexts: &'static [usize],
    learning: f32,
    decay: f32,
    slope: f32,
    min: f32,
}

const FULL: &[usize] = &[0, 1, 2, 3, 6, 7];
const SMALL: &[usize] = &[0, 1, 3, 6];
const BASE: Variant =
    Variant { name: "actual", contexts: FULL, learning: 0.018, decay: 3.125, slope: 0.003, min: 0.00012 };
const TRIALS: &[Variant] = &[
    BASE,
    Variant { name: "directo", contexts: &[], slope: 0., ..BASE },
    Variant { name: "lento", learning: 0.006, slope: 0.001, ..BASE },
    Variant { name: "veloz", learning: 0.04, slope: 0.005, ..BASE },
    Variant { name: "memoria", decay: 1.75, ..BASE },
    Variant { name: "estable", decay: 6., ..BASE },
    Variant { name: "pendiente", slope: 0.0005, ..BASE },
    Variant { name: "sin_pendiente", slope: 0., ..BASE },
    Variant { name: "ocho", contexts: &[0, 1, 2, 3, 4, 5, 6, 7], ..BASE },
    Variant { name: "cuatro", contexts: SMALL, ..BASE },
    Variant { name: "tres", contexts: &[0, 3, 6], ..BASE },
    Variant { name: "cuatro_lento", contexts: SMALL, learning: 0.006, slope: 0.001, ..BASE },
    Variant { name: "alterno", contexts: &[0, 3, 6, 7], ..BASE },
    Variant { name: "probabilidad", contexts: &[0, 1, 3, 6, 7, 8], ..BASE },
    Variant { name: "luminosidad", contexts: &[0, 3, 6, 8, 9], ..BASE },
    Variant { name: "anterior", contexts: &[0, 1, 3, 5, 6, 7], ..BASE },
];
const LIGHT: Variant = Variant { name: "luminosidad", contexts: &[0, 3, 6, 8, 9], ..BASE };
const COLORS: &[Variant] = &[
    BASE,
    LIGHT,
    Variant { name: "mayor_tasa", learning: 0.034, ..LIGHT },
    Variant { name: "menor_tasa", learning: 0.010, ..LIGHT },
    Variant { name: "mas_memoria", decay: 1.75, ..LIGHT },
    Variant { name: "menos_memoria", decay: 5., ..LIGHT },
    Variant { name: "pendiente_baja", slope: 0.0007, ..LIGHT },
    Variant { name: "menos_contextos", contexts: &[0, 3, 6, 8], ..BASE },
    Variant { name: "prob_corta", contexts: &[0, 3, 6, 8, 12], ..BASE },
    Variant { name: "prob_doble", contexts: &[0, 3, 6, 10, 9], ..BASE },
    Variant { name: "tono_y_frecuencia", contexts: &[0, 3, 6, 11, 9], ..BASE },
    Variant { name: "cuatro_niveles", contexts: &[0, 3, 6, 8, 13], ..BASE },
    Variant { name: "frecuencias_vecinas", contexts: &[0, 3, 6, 8, 14], ..BASE },
    Variant { name: "colas", contexts: &[0, 3, 6, 15, 16], ..BASE },
    Variant { name: "media_fraccionaria", contexts: &[0, 3, 6, 8, 9, 17], ..BASE },
    Variant { name: "escala", contexts: &[0, 3, 6, 8, 9, 18], ..BASE },
    Variant { name: "escala_y_frecuencia", contexts: &[0, 3, 6, 8, 9, 14], ..BASE },
    Variant { name: "vecinos", contexts: &[0, 3, 6, 8, 9, 1], ..BASE },
    Variant { name: "vecinos_y_energia", contexts: &[0, 3, 6, 8, 9, 7], ..BASE },
    Variant { name: "reducido", contexts: &[3, 6, 8, 9], ..BASE },
];
const SCALE: Variant = Variant { name: "escala", contexts: &[0, 3, 6, 8, 9, 18], ..BASE };
const COMBO: Variant = Variant { name: "combinado", contexts: &[0, 3, 6, 8, 9, 18, 17], ..BASE };
const SCALES: &[Variant] = &[
    BASE,
    LIGHT,
    SCALE,
    COMBO,
    Variant { name: "colas_dobles", contexts: &[0, 3, 6, 8, 9, 18, 17, 15], ..BASE },
    Variant { name: "colas_y_escala", contexts: &[0, 3, 6, 15, 16, 18], ..BASE },
    Variant { name: "colas_mixtas", contexts: &[0, 3, 6, 15, 9, 18], ..BASE },
    Variant { name: "memoria", decay: 1.75, ..SCALE },
    Variant { name: "memoria_combinado", decay: 1.75, ..COMBO },
    Variant { name: "sin_frecuencia", contexts: &[0, 3, 6, 9, 18, 17], ..BASE },
    Variant { name: "sin_escala", contexts: &[3, 6, 8, 9, 18, 17], ..BASE },
    Variant { name: "alta", learning: 0.03, decay: 2., ..SCALE },
    Variant { name: "baja", learning: 0.008, decay: 3.5, ..SCALE },
    Variant { name: "baja_combinado", learning: 0.011, decay: 2.5, ..COMBO },
    Variant { name: "escala_corta", contexts: &[0, 3, 6, 8, 9, 19], ..BASE },
    Variant { name: "escala_fina", contexts: &[0, 3, 6, 8, 9, 20], ..BASE },
    Variant { name: "media_corta", contexts: &[0, 3, 6, 8, 9, 18, 21], ..BASE },
    Variant { name: "prediccion", contexts: &[0, 3, 6, 8, 9, 18, 22], ..BASE },
    Variant { name: "escala_media", contexts: &[0, 3, 6, 8, 9, 18, 23], ..BASE },
    Variant { name: "media_prob", contexts: &[0, 3, 8, 9, 18, 23], ..BASE },
];
const MEAN: Variant = Variant { name: "media_prob", contexts: &[0, 3, 8, 9, 18, 23], ..BASE };
const FINALS: &[Variant] = &[
    BASE,
    SCALE,
    MEAN,
    Variant { name: "escala_media", contexts: &[0, 3, 6, 8, 9, 18, 23], ..BASE },
    Variant { name: "escala_colas", contexts: &[0, 3, 6, 15, 16, 18, 24], ..BASE },
    Variant { name: "media_lenta", learning: 0.011, decay: 1.75, ..MEAN },
    Variant { name: "media_memoria", decay: 1.75, ..MEAN },
    Variant { name: "media_simple", contexts: &[0, 3, 8, 9, 23], ..BASE },
    Variant { name: "media_doble", contexts: &[0, 3, 8, 9, 18, 25], ..BASE },
    Variant { name: "media_fraccion", contexts: &[0, 3, 8, 9, 18, 26], ..BASE },
    Variant { name: "media_extremos", contexts: &[0, 3, 8, 9, 18, 24], ..BASE },
    Variant { name: "colas_tono", contexts: &[0, 3, 15, 16, 18, 23], ..BASE },
    Variant { name: "escala_log", contexts: &[0, 3, 8, 9, 27, 23], ..BASE },
    Variant { name: "simetria", contexts: &[0, 3, 8, 9, 18, 28], ..BASE },
    Variant { name: "otro_tono", contexts: &[0, 3, 8, 16, 18, 23], ..BASE },
    Variant { name: "media_y_tono", contexts: &[0, 3, 8, 9, 18, 23, 22], ..BASE },
];
struct Predictor {
    config: Variant,
    table: Vec<[Cell; DEPTH]>,
    slope: [[f32; DEPTH]; 64],
    cost: [f64; DEPTH],
}
pub(super) struct Study {
    alternatives: Vec<Predictor>,
    cost: [f64; DEPTH],
    events: [usize; DEPTH],
}
fn bits(q: u32, bit: u32) -> f64 {
    static COST: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    let costs = COST.get_or_init(|| (0..65536).map(|p| 16. - (p as f64).log2()).collect());
    costs[if bit == 0 { 65536 - q } else { q } as usize]
}
impl Study {
    pub(super) fn new() -> Option<Self> {
        let mode = std::env::var("ASTRA_STUDY").ok()?;
        let choices = if mode == "mean" {
            FINALS
        } else if mode == "validation" {
            &FINALS[..5]
        } else if mode == "color" {
            COLORS
        } else if mode == "full" {
            &COLORS[..2]
        } else if mode == "scale" {
            SCALES
        } else if mode == "final" {
            &SCALES[..4]
        } else {
            TRIALS
        };
        let alternatives = choices
            .iter()
            .map(|&config| Predictor {
                table: vec![[Cell { delta: 0., rate: config.learning }; DEPTH]; config.contexts.len() * DIM],
                slope: [[0.; DEPTH]; 64],
                config,
                cost: [0.; DEPTH],
            })
            .collect();
        Some(Self { alternatives, cost: [0.; DEPTH], events: [0; DEPTH] })
    }
    #[inline(never)]
    pub(super) fn observe(&mut self, node: usize, k: usize, ctx: &[usize; 8], p: f32, bit: u32, real: u32) {
        self.events[node] += 1;
        self.cost[node] += bits(real, bit);
        let x = 2. * p - 1.;
        let prob = ((p * 32.) as usize).min(31);
        let lum = ctx[3] & 15;
        let scale = ctx[0] & 15;
        let tail = (125 - (p.min(1. - p).to_bits() >> 23) as i32).clamp(0, 7) as usize + if p > 0.5 { 8 } else { 0 };
        let keys = [
            ctx[0],
            ctx[1],
            ctx[2],
            ctx[3],
            ctx[4],
            ctx[5],
            ctx[6],
            ctx[7],
            k * 16 + ((p * 16.) as usize).min(15),
            (ctx[3] & 15) * 256 + (ctx[0] & 15) * 16 + ((p * 16.) as usize).min(15),
            k * 32 + prob,
            k * 64 + (lum >> 2) * 16 + prob / 2,
            lum * 16 + prob / 2,
            lum * 64 + scale * 4 + prob / 8,
            scale * 256 + (k / 4) * 16 + prob / 2,
            k * 16 + tail,
            lum * 256 + scale * 16 + tail,
            ctx[6] * 8 + prob / 4,
            scale * 32 + prob,
            scale * 16 + prob / 2,
            scale * 64 + ((p * 64.) as usize).min(63),
            (ctx[6] & 7) * 32 + prob,
            (ctx[6] & 7) * 256 + lum * 16 + prob / 2,
            (ctx[6] & 7) * 256 + scale * 16 + prob / 2,
            (ctx[6] & 7) * 256 + scale * 16 + tail,
            (ctx[6] & 7) * 512 + scale * 32 + prob,
            ((ctx[6] & 7) >> 1) * 256 + scale * 16 + prob / 2,
            scale * 16 + tail,
            (ctx[6] & 7).min(7 - (ctx[6] & 7)) * 256 + scale * 16 + prob / 2,
        ];
        for state in &mut self.alternatives {
            let rule = state.config;
            let mut deltas = [0.; 8];
            let mut position = [0; 8];
            for (i, &which) in rule.contexts.iter().enumerate() {
                let key = i * DIM + (keys[which] & (DIM - 1));
                position[i] = key;
                deltas[i] = state.table[key][node].delta;
            }
            let d = deltas;
            let slope = &mut state.slope[k][node];
            let l = ((*slope * x + (d[0] + d[1])) + ((d[2] + d[3]) + (d[4] + d[5]))) + (d[6] + d[7]);
            let a = 1. + l.clamp(-6., 6.) * (1. / 16.);
            let b = a * a;
            let c = b * b;
            let g = c * c;
            let w = g * g;
            let prob = p * w / ((1. - p) + p * w);
            let q = ((prob * 65536.) as u32).clamp(1, 65535);
            state.cost[node] += bits(q, bit);
            let residual = bit as f32 - prob;
            *slope += residual * x * rule.slope;
            let info = prob * (1. - prob) * rule.decay;
            for &key in &position[..rule.contexts.len()] {
                let cell = &mut state.table[key][node];
                cell.delta += residual * cell.rate;
                cell.rate = (cell.rate * (1. - cell.rate * info)).max(rule.min);
            }
        }
    }
}
impl Drop for Study {
    fn drop(&mut self) {
        let changes: std::collections::BTreeMap<_, _> = self
            .alternatives
            .iter()
            .map(|s| {
                let d = std::array::from_fn::<_, DEPTH, _>(|i| s.cost[i] - self.cost[i]);
                (s.config.name, d)
            })
            .collect();
        eprintln!("STUDY {}", serde_json::json!({"bits":self.cost,"decisions":self.events,"change":changes}));
    }
}
