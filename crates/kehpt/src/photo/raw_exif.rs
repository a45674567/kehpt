//! Read metadata without decoding sensor pixels. Each wrapper is identified
//! by its header, and offsets and lengths are checked against its parent.
use exif::{Exif, Reader};
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};

const LIMIT: u64 = 8 * 1024 * 1024;

fn tiff(bytes: Vec<u8>) -> Option<Exif> {
    Reader::new()
        .continue_on_error(true)
        .read_raw(bytes)
        .or_else(|e| e.distill_partial_result(|_| {}))
        .ok()
}

pub(super) fn read<R: Read + Seek>(mut file: R, ext: &str, places: bool) -> Option<Vec<Exif>> {
    let info = match ext {
        "cr3" => return canon(&mut file, places),
        "raf" => {
            let mut header = [0; 92];
            file.read_exact(&mut header).ok()?;
            if !header.starts_with(b"FUJIFILMCCD-RAW ") {
                return None;
            }
            let offset = u32::from_be_bytes(header[84..88].try_into().ok()?) as u64;
            let length = u32::from_be_bytes(header[88..92].try_into().ok()?) as u64;
            if offset < 92 || length < 4 || offset + length > file.seek(SeekFrom::End(0)).ok()? {
                return None;
            }
            file.seek(SeekFrom::Start(offset)).ok()?;
            let mut jpeg = Vec::new();
            file.take(length.min(LIMIT)).read_to_end(&mut jpeg).ok()?;
            if !jpeg.starts_with(&[255, 216, 255]) {
                return None;
            }
            Reader::new()
                .read_from_container(&mut Cursor::new(jpeg))
                .ok()?
        }
        "orf" | "rw2" => {
            let mut bytes = Vec::new();
            file.take(LIMIT).read_to_end(&mut bytes).ok()?;
            let header = bytes.get_mut(..4)?;
            match (&*header, ext) {
                (b"IIRO" | b"IIRS", "orf") | (b"IIU\0", "rw2") => header.copy_from_slice(b"II*\0"),
                (b"MMOR", "orf") => header.copy_from_slice(b"MM\0*"),
                (b"II*\0" | b"MM\0*", _) => {}
                _ => return None,
            }
            tiff(bytes)?
        }
        _ => Reader::new()
            .read_from_container(&mut BufReader::new(file))
            .ok()?,
    };
    Some(vec![info])
}

// Canon CR3 stores TIFF directories inside a vendor UUID box in moov.
// Skip unrelated boxes (including mdat) by size, never by searching for
// marker strings inside arbitrary image data.
const CANON: [u8; 16] = [
    0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a, 0x48,
];

fn find<R: Read + Seek>(
    f: &mut R,
    mut offset: u64,
    end: u64,
    kind: &[u8; 4],
    prefix: &[u8],
) -> Option<(u64, u64)> {
    for _ in 0..256 {
        if end.checked_sub(offset)? < 8 {
            return None;
        }
        f.seek(SeekFrom::Start(offset)).ok()?;
        let mut head = [0; 8];
        f.read_exact(&mut head).ok()?;
        let mut start = offset + 8;
        let size = match u32::from_be_bytes(head[..4].try_into().ok()?) {
            0 => end - offset,
            1 => {
                if end - start < 8 {
                    return None;
                }
                let mut large = [0; 8];
                f.read_exact(&mut large).ok()?;
                start += 8;
                u64::from_be_bytes(large)
            }
            n => u64::from(n),
        };
        offset = offset.checked_add(size)?;
        if offset < start || offset > end {
            return None;
        }
        if &head[4..] == kind && offset - start >= prefix.len() as u64 {
            let mut bytes = vec![0; prefix.len()];
            f.read_exact(&mut bytes).ok()?;
            if bytes == prefix {
                return Some((start + prefix.len() as u64, offset));
            }
        }
    }
    None
}

fn canon<R: Read + Seek>(f: &mut R, places: bool) -> Option<Vec<Exif>> {
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let (_, after) = find(f, 0, end, b"ftyp", b"crx ")?;
    let (a, b) = find(f, after, end, b"moov", &[])?;
    let (a, b) = find(f, a, b, b"uuid", &CANON)?;
    let mut parts = Vec::new();
    for (kind, tag) in [(b"CMT1", 0u16), (b"CMT2", 0x8769), (b"CMT4", 0x8825)] {
        if tag == 0x8825 && !places {
            continue;
        }
        let Some((start, stop)) = find(f, a, b, kind, &[]) else {
            continue;
        };
        let n = stop - start;
        if !(8..=LIMIT).contains(&n) {
            continue;
        }
        let mut block = vec![0; n as usize];
        f.read_exact(&mut block).ok()?;
        if tag != 0 {
            // CMT2 and CMT4 store the Exif and GPS subdirectories as
            // independent TIFF roots. Point a new IFD0 at the original root
            // to interpret their tag namespaces without moving any offsets.
            let little = match &block[..4] {
                b"II*\0" => true,
                b"MM\0*" => false,
                _ => continue,
            };
            let word = |v: u16| {
                if little {
                    v.to_le_bytes()
                } else {
                    v.to_be_bytes()
                }
            };
            let root: [u8; 4] = block[4..8].try_into().ok()?;
            let offset = n as u32;
            let pointer = if little {
                offset.to_le_bytes()
            } else {
                offset.to_be_bytes()
            };
            block[4..8].copy_from_slice(&pointer);
            block.extend(word(1));
            block.extend(word(tag));
            block.extend(word(4));
            block.extend(if little {
                1u32.to_le_bytes()
            } else {
                1u32.to_be_bytes()
            });
            block.extend(root);
            block.extend([0; 4]);
        }
        if let Some(meta) = tiff(block) {
            parts.push(meta)
        }
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use exif::{In, Tag};

    fn entry(tag: u16, kind: u16, count: u32, value: u32) -> Vec<u8> {
        let mut buf = tag.to_le_bytes().to_vec();
        buf.extend(kind.to_le_bytes());
        buf.extend(count.to_le_bytes());
        buf.extend(value.to_le_bytes());
        buf
    }
    fn directory(entries: &[Vec<u8>]) -> Vec<u8> {
        let mut data = b"II*\0\x08\0\0\0".to_vec();
        data.extend((entries.len() as u16).to_le_bytes());
        data.extend(entries.concat());
        data.extend([0; 4]);
        data
    }
    fn model() -> Vec<u8> {
        directory(&[entry(0x110, 2, 4, u32::from_le_bytes(*b"Cam\0"))])
    }
    fn atom(kind: &[u8; 4], contents: &[u8]) -> Vec<u8> {
        let mut data = ((contents.len() + 8) as u32).to_be_bytes().to_vec();
        data.extend(kind);
        data.extend(contents);
        data
    }
    #[test]
    fn canon_walks_only_camera_boxes_and_requires_location_opt_in() {
        let mut vendor = CANON.to_vec();
        vendor.extend(atom(b"CMT1", &model()));
        vendor.extend(atom(b"CMT2", &directory(&[entry(0x8827, 3, 1, 1250)])));
        vendor.extend(atom(
            b"CMT4",
            &directory(&[entry(1, 2, 2, u32::from(b'N'))]),
        ));
        let mut raw = atom(b"ftyp", b"crx ");
        raw.extend(atom(b"mdat", &atom(b"CMT1", &model())));
        raw.extend(atom(b"moov", &atom(b"uuid", &vendor)));
        let parts = read(Cursor::new(&raw), "cr3", false).unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts[0].get_field(Tag::Model, In::PRIMARY).is_some());
        assert_eq!(
            parts[1]
                .get_field(Tag::PhotographicSensitivity, In::PRIMARY)
                .unwrap()
                .value
                .get_uint(0),
            Some(1250)
        );
        let gps = read(Cursor::new(&raw), "cr3", true).unwrap();
        assert!(gps[2].get_field(Tag::GPSLatitudeRef, In::PRIMARY).is_some());
        for length in 0..raw.len() {
            assert!(read(Cursor::new(&raw[..length]), "cr3", true).is_none());
        }
        raw[0..4].copy_from_slice(&1u32.to_be_bytes());
        raw[8..16].fill(255);
        assert!(read(Cursor::new(raw), "cr3", true).is_none());
    }

    #[test]
    fn fuji_uses_only_the_declared_jpeg_range() {
        let mut header = b"FUJIFILMCCD-RAW ".to_vec();
        header.resize(84, 0);
        let mut jpeg = vec![255, 216, 255, 225];
        jpeg.extend(((model().len() + 8) as u16).to_be_bytes());
        jpeg.extend(b"Exif\0\0");
        jpeg.extend(model());
        jpeg.extend([255, 217]);
        header.extend(92u32.to_be_bytes());
        header.extend((jpeg.len() as u32).to_be_bytes());
        header.extend(jpeg);
        let parts = read(Cursor::new(&header), "raf", false).unwrap();
        assert!(parts[0].get_field(Tag::Model, In::PRIMARY).is_some());
        for n in [u32::MAX, 1, 0] {
            header[88..92].copy_from_slice(&n.to_be_bytes());
            assert!(read(Cursor::new(&header), "raf", false).is_none());
        }
    }

    #[test]
    fn raw_headers_are_normalised_in_memory_and_panasonic_iso_is_read() {
        let tmp = tempfile::tempdir().unwrap();
        for (ext, magic) in [("orf", b"IIRO"), ("orf", b"IIRS"), ("rw2", b"IIU\0")] {
            let mut raw = directory(&[
                entry(23, 3, 1, 80),
                entry(0x110, 2, 4, u32::from_le_bytes(*b"Cam\0")),
            ]);
            raw[..4].copy_from_slice(magic);
            let file = tmp.path().join(format!("test.{ext}"));
            std::fs::write(&file, &raw).unwrap();
            let info = super::super::read_exif(&file, false);
            assert_eq!(info["camera"], "Cam");
            assert_eq!(info["iso"].as_u64(), (ext == "rw2").then_some(80));
            assert_eq!(std::fs::read(file).unwrap(), raw);
        }
    }
}
