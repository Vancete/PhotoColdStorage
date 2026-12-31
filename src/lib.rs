// Fuera de x86-64 solo se usan las rutas escalares.
#![cfg_attr(not(target_arch = "x86_64"), allow(dead_code, unused_mut, unused_variables))]
//! Astra · archivo fotográfico reversible.
mod ac;
pub mod archive;
pub mod bench;
pub mod bytes;
pub mod cli;
mod coef;
pub mod job;
pub mod jpeg;
pub mod lang;
mod messages;
pub mod mini;
pub mod nn;
mod pcm;

mod calibration;
mod direct;
pub mod exif;
mod fallback;
pub mod fast;
mod fixed;
#[cfg(test)]
mod golden;
mod int8;
pub mod light;
mod mixture;
mod mpf;
mod range;
pub mod rapid;
pub mod requant;
mod simd;
mod stream;
