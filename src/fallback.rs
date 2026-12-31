//! Rutas independientes para JPEG progresivos, adjuntos y vídeo.
use crate::archive::{Kind, Res};
use crate::pcm;
use lepton_jpeg::{EnabledFeatures, SingleThreadPool};
use std::io::{Cursor, Read};

/// Un solo hilo y una sola partición, para que el resultado no dependa del equipo.
pub fn features() -> EnabledFeatures {
    let mut f = EnabledFeatures::compat_lepton_vector_write();
    f.max_processor_threads = 1;
    f.max_partitions = 1;
    f
}
pub fn encode(mut b: Vec<u8>, pcm: bool) -> (Kind, Vec<u8>) {
    if pcm {
        if let Some(d) = pcm::compress(&b).filter(|d| d.len() < b.len()) {
            return (Kind::Pcm, d);
        }
    }
    if b.starts_with(&[255, 216, 255]) && b.len() >= 1024 && b.len() <= 128 << 20 {
        let result =
            std::panic::catch_unwind(|| lepton_jpeg::encode_lepton_verify(&b, &features(), &SingleThreadPool {}));
        if let Ok(Ok((d, _))) = result {
            if d.len() < b.len() {
                return (Kind::Lepton, d);
            }
        }
    }
    if let Ok(d) = zstd::bulk::compress(&b, 5) {
        if d.len() < b.len() {
            return (Kind::Zstd, d);
        }
    }
    (Kind::Stored, std::mem::take(&mut b))
}
pub fn unzip(b: &[u8], limit: usize) -> Res<Vec<u8>> {
    let mut stream = zstd::stream::read::Decoder::new(b).map_err(|e| e.to_string())?;
    stream.window_log_max(27).map_err(|e| e.to_string())?;
    let mut out = vec![];
    stream.take(limit as u64 + 1).read_to_end(&mut out).map_err(|e| e.to_string())?;
    if out.len() > limit {
        return Err("Tamaño descomprimido excesivo".into());
    }
    Ok(out)
}

/// `threads` es el número de hilos libres para este bloque.
pub fn decode(kind: &Kind, d: Vec<u8>, n: usize, threads: usize) -> Res<Vec<u8>> {
    match kind {
        Kind::Light => crate::rapid::decompress(&d, threads),
        Kind::Pcm => pcm::decompress(&d).ok_or("Audio PCM dañado".into()),
        Kind::Stored => Ok(d),
        Kind::Zstd => unzip(&d, n),
        Kind::Dct => crate::fast::decompress(&d).ok_or("JPEG de Photo Cold Storage dañado".into()),
        Kind::Lepton => {
            let mut out = Vec::new();
            lepton_jpeg::decode_lepton(&mut Cursor::new(d), &mut out, &features(), &SingleThreadPool {})
                .map_err(|e| e.to_string())?;
            Ok(out)
        }
        _ => Err("Se esperaba un bloque independiente".into()),
    }
}
