//! Capa de E/S opcional. Los desplazamientos de PCS siguen siendo lógicos.
//! Cada bloque autentica la cabecera, su posición y si es el último.
//! La sal aleatoria genera una clave distinta para cada archivo, también en lotes.
use super::*;
use ring::{
    aead, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use std::{io, num::NonZeroU32};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"PCS\x01GCM\0";
const HEADER: usize = 40;
const CHUNK: u64 = 256 * 1024;
const TAG: u64 = 16;
pub const REQUIRED: &str = "Este archivo requiere una contraseña";
pub const INVALID: &str = "Contraseña incorrecta o archivo dañado";

struct Cipher {
    header: [u8; HEADER],
    key: aead::LessSafeKey,
}
impl Cipher {
    fn new(header: [u8; HEADER], password: &str) -> Res<Self> {
        let mut bytes = Zeroizing::new([0u8; 32]);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            NonZeroU32::new(600_000).unwrap(),
            &header[8..],
            password.as_bytes(),
            bytes.as_mut(),
        );
        let key =
            aead::UnboundKey::new(&aead::AES_256_GCM, bytes.as_ref()).map_err(|_| "No se pudo iniciar el cifrado")?;
        Ok(Self { header, key: aead::LessSafeKey::new(key) })
    }
}
fn nonce(index: u64, last: bool) -> aead::Nonce {
    let mut value = [0u8; 12];
    value[3] = u8::from(last);
    value[4..].copy_from_slice(&index.to_be_bytes());
    aead::Nonce::assume_unique_for_key(value)
}

pub(super) struct Sealer {
    cipher: Cipher,
    buffer: Vec<u8>,
    index: u64,
}
impl Sealer {
    pub fn new(file: &mut File, password: &str) -> Res<Self> {
        let mut header = [0u8; HEADER];
        header[..8].copy_from_slice(MAGIC);
        SystemRandom::new().fill(&mut header[8..]).map_err(|_| "No se pudo generar la sal")?;
        let cipher = Cipher::new(header, password)?;
        file.write_all(&header).map_err(|e| e.to_string())?;
        Ok(Self { cipher, buffer: Vec::with_capacity(CHUNK as usize), index: 0 })
    }
    fn seal(&mut self, file: &mut File, last: bool) -> io::Result<()> {
        let tag = self
            .cipher
            .key
            .seal_in_place_separate_tag(nonce(self.index, last), aead::Aad::from(&self.cipher.header), &mut self.buffer)
            .map_err(|_| io::Error::other("Error al cifrar el archivo"))?;
        file.write_all(&self.buffer)?;
        file.write_all(tag.as_ref())?;
        self.buffer.clear();
        self.index += 1;
        Ok(())
    }
    pub fn push(&mut self, file: &mut File, mut data: &[u8]) -> io::Result<()> {
        while !data.is_empty() {
            // Conservar el último bloque hasta conocer su marca de fin, incluso cuando esté lleno.
            if self.buffer.len() == CHUNK as usize {
                self.seal(file, false)?;
            }
            let n = data.len().min(CHUNK as usize - self.buffer.len());
            self.buffer.extend_from_slice(&data[..n]);
            data = &data[n..];
        }
        Ok(())
    }
    pub fn finish(mut self, file: &mut File) -> Res<u64> {
        self.seal(file, true).map_err(|e| e.to_string())?;
        Ok(HEADER as u64 + self.index * TAG)
    }
}

pub(super) struct Source {
    path: PathBuf,
    cipher: Option<Cipher>,
    pub logical: u64,
    pub physical: u64,
}
impl Source {
    pub fn open(path: &Path, password: Option<&str>) -> Res<Self> {
        let mut file = File::open(path).map_err(|e| format!("{} · {e}", path.display()))?;
        let physical = file.metadata().map_err(|e| e.to_string())?.len();
        let mut header = [0u8; HEADER];
        file.read_exact(&mut header[..8]).map_err(|_| "Firma PCS no válida")?;
        let (cipher, logical) = if &header[..8] == MAGIC {
            let password = password.ok_or(REQUIRED)?;
            file.read_exact(&mut header[8..]).map_err(|_| "Cabecera cifrada incompleta")?;
            let payload = physical - HEADER as u64;
            let blocks = payload.div_ceil(CHUNK + TAG);
            if blocks == 0 || payload - (blocks - 1) * (CHUNK + TAG) <= TAG {
                return Err("Archivo cifrado truncado".into());
            }
            (Some(Cipher::new(header, password)?), payload - blocks * TAG)
        } else {
            if password.is_some() {
                return Err("El archivo existente no está protegido con contraseña".into());
            }
            (None, physical)
        };
        Ok(Self { path: path.to_owned(), cipher, logical, physical })
    }
    pub fn reader(&self) -> Res<Reader<'_>> {
        let file = File::open(&self.path).map_err(|e| e.to_string())?;
        Ok(Reader { file, source: self, pos: 0, cached: None, buffer: Vec::new() })
    }
}

pub(super) struct Reader<'a> {
    file: File,
    source: &'a Source,
    pos: u64,
    cached: Option<u64>,
    buffer: Vec<u8>,
}
impl Reader<'_> {
    pub fn len(&self) -> u64 {
        self.source.logical
    }
    pub fn at(&mut self, pos: u64) -> Res<()> {
        if self.source.cipher.is_none() {
            self.file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        }
        self.pos = pos;
        Ok(())
    }
}
impl Read for Reader<'_> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let Some(cipher) = &self.source.cipher else {
            return self.file.read(dst);
        };
        if self.pos >= self.len() || dst.is_empty() {
            return Ok(0);
        }
        let index = self.pos / CHUNK;
        if self.cached != Some(index) {
            self.cached = None;
            let left = self.len() - index * CHUNK;
            let n = left.min(CHUNK);
            self.file.seek(SeekFrom::Start(HEADER as u64 + index * (CHUNK + TAG)))?;
            self.buffer.resize((n + TAG) as usize, 0);
            self.file.read_exact(&mut self.buffer)?;
            cipher
                .key
                .open_in_place(nonce(index, left <= CHUNK), aead::Aad::from(&cipher.header), &mut self.buffer)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, INVALID))?;
            self.buffer.truncate(n as usize);
            self.cached = Some(index);
        }
        let offset = (self.pos % CHUNK) as usize;
        let n = dst.len().min(self.buffer.len() - offset);
        dst[..n].copy_from_slice(&self.buffer[offset..offset + n]);
        self.pos += n as u64;
        Ok(n)
    }
}
