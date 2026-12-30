//! CIPA DC-007, §5.2.3.3. Se admite un índice básico con una o dos
//! miniaturas JPEG dependientes. Otros usos de MPF se dejan intactos.
//! Los únicos campos que cambian son el tamaño de la imagen principal y
//! los desplazamientos relativos a MP Endian de las imágenes siguientes.

pub(super) struct Directory {
    little: bool,
    base: usize,
    primary: usize,
    count: usize,
}

// TIFF + número de etiquetas + tres etiquetas + puntero a la IFD siguiente.
const TABLE: usize = 8 + 2 + 3 * 12 + 4;

impl Directory {
    pub(super) fn read(b: &[u8], base: usize, end: usize, primary: usize) -> Option<Self> {
        let data = b.get(base..end)?;
        let little = match data.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        let short = |at| {
            let bytes = data.get(at..at + 2)?.try_into().ok()?;
            Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
        };
        let long = |at| {
            let bytes = data.get(at..at + 4)?.try_into().ok()?;
            Some(if little { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) } as usize)
        };
        let tag = |at| Some((short(at)?, short(at + 2)?, long(at + 4)?));
        if long(4)? != 8
            || short(8)? != 3
            || tag(10)? != (0xb000, 7, 4)
            || data.get(18..22)? != b"0100"
            || tag(22)? != (0xb001, 4, 1)
        {
            return None;
        }
        let count = long(30)?;
        if !(2..=3).contains(&count)
            || tag(34)? != (0xb002, 7, 16 * count)
            || long(42)? != TABLE
            || long(46)? != 0
            || long(TABLE)? != 0xa0030000
            || long(TABLE + 4)? != primary
            || long(TABLE + 8)? != 0
            || short(TABLE + 12)? != 2
            || short(TABLE + 14)? != if count == 3 { 3 } else { 0 }
        {
            return None;
        }
        // Algunas cámaras alinean cada imagen o el propio archivo al
        // siguiente bloque del dispositivo. No reinterpretar datos ajenos.
        let padding = |bytes: &[u8]| bytes.len() < 65536 && bytes.iter().all(|&x| x == 0);
        let mut last = primary;
        for i in 1..count {
            let at = TABLE + 16 * i;
            // Solo Large Thumbnail (VGA/Full HD). Se excluyen otros tipos,
            // por ejemplo panorámicas, mapas de ganancia e imágenes 3D.
            if !matches!(long(at)?, 0x40010001 | 0x40010002) || long(at + 12)? != 0 {
                return None;
            }
            let start = base.checked_add(long(at + 8)?)?;
            let next = start.checked_add(long(at + 4)?)?;
            let jpeg = b.get(start..next)?;
            if !padding(b.get(last..start)?) || !jpeg.starts_with(b"\xff\xd8\xff") || !jpeg.ends_with(b"\xff\xd9") {
                return None;
            }
            last = next;
        }
        if !padding(b.get(last..)?) {
            return None;
        }
        Some(Self { little, base, primary, count })
    }

    pub(super) fn relocate(&self, out: &mut [u8]) -> Option<()> {
        // La cola aún no se ha copiado. Sus primeros dos bytes son el EOI.
        let primary = u32::try_from(out.len().checked_add(2)?).ok()?;
        let encode = |v: u32| if self.little { v.to_le_bytes() } else { v.to_be_bytes() };
        let start = self.base + TABLE;
        let entries = out.get_mut(start..start + 16 * self.count)?;
        entries[4..8].copy_from_slice(&encode(primary));
        for e in entries.as_chunks_mut::<16>().0.iter_mut().skip(1) {
            let p = e[8..12].try_into().ok()?;
            let old = if self.little { u32::from_le_bytes(p) } else { u32::from_be_bytes(p) };
            let new = u32::try_from(i64::from(old) + i64::from(primary) - self.primary as i64).ok()?;
            e[8..12].copy_from_slice(&encode(new));
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Vec<u8> {
        // MP Endian en la posición 10. Dos entradas y un JPEG mínimo
        // artificial para comprobar únicamente los límites del índice.
        let mut b = b"\xff\xd8\xff\xe2\x00\x58MPF\0II*\0\x08\0\0\0\x03\0".to_vec();
        for row in [[0xb000u16, 7, 4, 0, 0x3130, 0x3030], [0xb001, 4, 1, 0, 2, 0], [0xb002, 7, 32, 0, 50, 0]] {
            for n in row {
                b.extend(n.to_le_bytes());
            }
        }
        for word in [0u32, 0xa0030000, 94, 0, 2, 0x40010001, 4, 88, 0] {
            b.extend(word.to_le_bytes());
        }
        b.extend(b"\xff\xd9\0\0\0\0\xff\xd8\xff\xd9");
        b
    }

    #[test]
    fn zero_padding_in_and_after_previews() {
        let mut b = example();
        b.resize(b.len() + 32642, 0);
        let dir = Directory::read(&b, 10, 92, 94).unwrap();
        let mut output = b[..92].to_vec();
        output.extend([42; 321]);
        dir.relocate(&mut output).unwrap();
        output.extend(&b[92..]);
        Directory::read(&output, 10, 92, 415).unwrap();
        assert_eq!(&output[415..], &b[94..]);
        for at in [95, 97, 102, b.len() - 1] {
            b[at] = 1;
            assert!(Directory::read(&b, 10, 92, 94).is_none());
            b[at] = 0;
        }
    }

    #[test]
    fn move_preview_only_after_complete_directory() {
        let b = example();
        for n in 0..92 {
            assert!(Directory::read(&b, 10, n, 94).is_none());
        }
        let directory = Directory::read(&b, 10, 92, 94).unwrap();
        assert!(Directory::read(&b[..b.len() - 1], 10, 92, 94).is_none());
        for extra in [0, 1, 63, 511, 65536] {
            let mut out = b[..92].to_vec();
            out.resize(92 + extra, 5);
            directory.relocate(&mut out).unwrap();
            out.extend(&b[92..]);
            Directory::read(&out, 10, 92, 94 + extra).unwrap();
            let at = 10 + u32::from_le_bytes(out[84..88].try_into().unwrap()) as usize;
            assert_eq!(at, 98 + extra);
            assert_eq!(out[at..], b[98..]);
        }
    }
}
