//! Directorio PCS. Las posiciones son absolutas, los bloques son contiguos
//! sin huecos. La suma del directorio se comprueba antes de interpretar el JSON.
use super::*;

pub(super) const MAGIC: &[u8; 8] = b"PCS\r\n\x1a\n\0";
const FOOTER: u64 = 48;
const INDEX_LIMIT: usize = 256 << 20;
pub(super) const META_LIMIT: usize = 512 << 20;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Blob {
    pub off: u64,
    pub len: u64,
    pub digest: [u8; 32],
}
impl Blob {
    pub fn read(self, f: &mut protected::Reader<'_>) -> Res<Vec<u8>> {
        let v = read_at(f, self.off, self.len)?;
        if hash(&v) != self.digest {
            return Err(format!("Bloque dañado en el byte {}", self.off));
        }
        Ok(v)
    }
}
#[derive(Serialize, Deserialize)]
pub(super) struct Index {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<Batch>,
    pub profile: Profile,
    pub files: Vec<Entry>,
    pub groups: Vec<(Geometry, usize)>,
    pub models: Vec<Blob>,
    pub metadata: Blob,
    pub lengths: Vec<usize>,
    pub previews: Option<Blob>,
}

/// Sin fichero se codifican la misma carga y el mismo índice. Solo se
/// conservan contadores y huellas, sin publicar nada ni crear temporales.
pub(super) struct Output {
    file: Option<NamedTempFile>,
    sealer: Option<protected::Sealer>,
    pub pos: u64,
}
impl Write for Output {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = match &mut self.file {
            Some(f) => {
                if let Some(s) = &mut self.sealer {
                    s.push(f.as_file_mut(), data)?;
                    data.len()
                } else {
                    f.write(data)?
                }
            }
            None => data.len(),
        };
        self.pos += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.as_mut().map_or(Ok(()), Write::flush)
    }
}

impl Output {
    pub fn new(path: Option<&Path>, password: Option<&str>) -> Res<Self> {
        let mut file = path.map(paths::temp).transpose()?;
        let sealer = match (file.as_mut(), password) {
            (Some(f), Some(p)) => Some(protected::Sealer::new(f.as_file_mut(), p)?),
            _ => None,
        };
        let mut out = Self { file, sealer, pos: 0 };
        out.write_all(MAGIC).map_err(|e| e.to_string())?;
        Ok(out)
    }
    pub fn put(&mut self, bytes: &[u8]) -> Res<Blob> {
        let b = Blob { off: self.pos, len: bytes.len() as u64, digest: hash(bytes) };
        self.write_all(bytes).map_err(|e| e.to_string())?;
        Ok(b)
    }
    pub fn finish(mut self, path: Option<&Path>, index: Index, force: bool, job: &Job) -> Res<(u64, u64)> {
        let raw = serde_json::to_vec(&index).map_err(|e| e.to_string())?;
        if raw.len() > INDEX_LIMIT {
            return Err("Demasiadas entradas. Divide la colección en dos archivos".into());
        }
        let data = zstd::bulk::compress(&raw, 9).map_err(|e| e.to_string())?;
        let ix = self.put(&data)?;
        let mut end = ix.len.to_le_bytes().to_vec();
        end.extend(ix.digest);
        end.extend(MAGIC);
        self.put(&end)?;
        if let Some(sealer) = self.sealer {
            self.pos += sealer.finish(self.file.as_mut().unwrap().as_file_mut())?;
        }
        if job.checkpoint() {
            return Err(CANCELED.into());
        }
        match (self.file, path) {
            (Some(f), Some(p)) => paths::commit(f, p, None, force)?,
            (None, None) => {}
            _ => return Err("Se ha perdido el destino del archivo".into()),
        }
        Ok((self.pos, ix.len))
    }
}
fn validate_geo(g: &Geometry, m: usize, nets: usize, n: usize) -> Res<()> {
    if n == 0
        || m >= nets
        || g.is_empty()
        || g.len() > 4
        || g.iter().any(|&(w, h, x, y)| {
            !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || !(1..=4).contains(&x) || !(1..=4).contains(&y)
        })
        || g.iter().map(|t| t.0 * t.1).sum::<usize>() > 4_000_000
    {
        return Err("Geometría JPEG no válida".into());
    }
    Ok(())
}
pub fn open(arc: &Path, metas: bool) -> Res<Opened> {
    open_with_password(arc, metas, None)
}
pub fn open_with_password(arc: &Path, metas: bool, password: Option<&str>) -> Res<Opened> {
    guard(|| open_checked(arc, metas, password))
}
fn open_checked(arc: &Path, metas: bool, password: Option<&str>) -> Res<Opened> {
    let source = protected::Source::open(arc, password)?;
    let total = source.logical;
    let mut f = source.reader()?;
    let magic = read_at(&mut f, 0, 8)?;
    if magic != MAGIC || total < 8 + FOOTER {
        return Err("Firma PCS no válida".into());
    }
    let end = read_at(&mut f, total - FOOTER, FOOTER)?;
    if end[40..] != magic[..] {
        return Err("Archivo truncado o versión incompatible".into());
    }
    let len = u64::from_le_bytes(end[..8].try_into().unwrap());
    if len > INDEX_LIMIT as u64 || len > total - 8 - FOOTER {
        return Err("Longitud del índice no válida".into());
    }
    let io = total - FOOTER - len;
    let b = Blob { off: io, len, digest: end[8..40].try_into().unwrap() }.read(&mut f)?;
    let raw = fallback::unzip(&b, INDEX_LIMIT)?;
    let mut ix: Index = serde_json::from_slice(&raw).map_err(|e| {
        let e = e.to_string();
        if e.contains("unknown variant") {
            // Un tipo de bloque o un perfil posterior a esta versión.
            "El archivo requiere un modelo que no incluye esta versión de Photo Cold Storage".into()
        } else {
            format!("Índice incorrecto · {e}")
        }
    })?;
    if ix.files.is_empty() || ix.models.len() > 16 {
        return Err("Directorio no válido".into());
    }
    if let Some(batch) = ix.batch {
        if batch.part == 0
            || batch.part > batch.total
            || batch.capacity < ix.files.len()
            || (batch.part < batch.total && batch.capacity != ix.files.len())
            || batch.mini > 4096
            || (!batch.recode95 && ix.files.iter().any(|e| e.source.is_some()))
        {
            return Err("Lote no válido".into());
        }
    }
    let mut blocks = vec![ix.metadata];
    blocks.extend(ix.previews);
    blocks.extend(ix.models.iter().filter(|x| x.len > 0));
    let mut spans: Vec<_> = blocks.iter().map(|b| (b.off, b.len)).collect();
    let mut counts = vec![0usize; ix.groups.len()];
    let mut names = HashSet::new();
    let mut sum = 0u64;
    let mut originals = 0u64;
    let mut ml = 0usize;
    for (i, e) in ix.files.iter().enumerate() {
        if !valid_name(&e.path) || !names.insert(e.path.to_lowercase()) {
            return Err(format!("Ruta no válida o repetida · {}", e.path));
        }
        sum = sum.checked_add(e.size).ok_or("Tamaños no válidos")?;
        originals = originals.checked_add(e.source.map_or(e.size, |s| s.0)).ok_or("Tamaños de origen no válidos")?;
        if e.source.is_some_and(|s| s.0 <= e.size || s.0 > HUGE) {
            return Err("Origen JPG incorrecto".into());
        }
        match &e.kind {
            Kind::Duplicate(j) => {
                if *j >= i
                    || matches!(ix.files[*j].kind, Kind::Duplicate(_))
                    || ix.files[*j].hash != e.hash
                    || ix.files[*j].size != e.size
                    || e.len != 0
                    || e.off != 0
                    || e.digest.is_some()
                {
                    return Err("Referencia de duplicado no válida".into());
                }
                continue;
            }
            Kind::Jpeg { chain, meta } => {
                *counts.get_mut(*chain).ok_or("Grupo no válido")? += 1;
                if meta.embeds.len() > 8
                    || meta.header_len > e.size as usize
                    || meta.pad > 1
                    || meta.embeds.iter().any(|v| v.2 > HUGE as usize)
                {
                    return Err("Cabecera no válida".into());
                }
                ml += 1;
            }
            Kind::Stored if e.len != e.size || e.digest != Some(e.hash) => return Err("Tamaño incoherente".into()),
            _ => {}
        }
        if e.digest.is_none() || (!matches!(e.kind, Kind::Stored) && (e.len > 1 << 30 || e.size > HUGE)) {
            return Err("Bloque incoherente".into());
        }
        spans.push((e.off, e.len));
    }
    paths::tree(&names)?;
    if ml != ix.lengths.len() {
        return Err("Faltan metadatos de fotos".into());
    }
    spans.sort_unstable();
    let mut pos = 8;
    for (off, len) in spans {
        if pos != off {
            return Err("Hueco o solapamiento entre bloques".into());
        }
        pos = off.checked_add(len).ok_or("Posición incorrecta")?;
    }
    if pos != io {
        return Err("Límite de datos incorrecto".into());
    }
    let mut chains = vec![];
    for ((g, m), n) in ix.groups.into_iter().zip(counts) {
        validate_geo(&g, m, ix.models.len(), n)?;
        chains.push(Chain::new(g, m, n));
    }
    if metas {
        let data = fallback::unzip(&ix.metadata.read(&mut f)?, META_LIMIT)?;
        let mut src = data.as_slice();
        let mut lens = ix.lengths.into_iter();
        for e in &mut ix.files {
            if let Kind::Jpeg { meta, .. } = &mut e.kind {
                let n = lens.next().ok_or("Faltan metadatos")?;
                let (s, r) = src.split_at_checked(n).ok_or("Metadatos incompletos")?;
                meta.buf = s.to_vec();
                src = r;
            }
        }
        if !src.is_empty() {
            return Err("Exceso de metadatos".into());
        }
    }
    let models = ix.models.iter().map(|v| (v.digest, v.off, v.len)).collect();
    Ok(Opened {
        total: source.physical,
        source,
        ent: ix.files,
        profile: ix.profile,
        batch: ix.batch,
        parts: [ix.metadata.len, ix.previews.map_or(0, |t| t.len), ix.models.iter().map(|m| m.len).sum(), len],
        blocks,
        chains,
        models,
        minis: ix.previews,
    })
}
