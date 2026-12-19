//! Ogg and WAV length, ported literally from the original C++.
// TODO: Consider using an audio crate, such as `symphonia`. First check that it
// gives the same lengths: a more correct parser reports different ones for some
// songs.

use std::io::{Read, Seek, SeekFrom};

const PAGE_HEADER: usize = 27;

struct Page {
    flags: u8,
    granule: i64,
    serial: u32,
    header_size: usize,
    body_size: usize,
}

impl Page {
    fn parse(buffer: &[u8]) -> Option<Page> {
        if buffer.len() < PAGE_HEADER || !buffer.starts_with(b"OggS") {
            return None;
        }
        let header_size = PAGE_HEADER + buffer[26] as usize;
        let segments = buffer.get(PAGE_HEADER..header_size)?;
        Some(Page {
            flags: buffer[5],
            granule: i64::from_le_bytes(buffer[6..14].try_into().ok()?),
            serial: u32::from_le_bytes(buffer[14..18].try_into().ok()?),
            header_size,
            body_size: segments.iter().map(|&size| size as usize).sum(),
        })
    }
}

/// The length of an Ogg Vorbis or WAV file in seconds. `file` must be at its
/// start.
pub fn length(file: &mut (impl Read + Seek + ?Sized)) -> Option<f32> {
    let mut magic = [0u8; 4];
    // assert file is starting at 0
    assert_eq!(file.seek(SeekFrom::Current(0)).ok()?, 0);

    file.read_exact(&mut magic).ok()?;
    match &magic {
        b"OggS" => ogg_vorbis_length(file),
        b"RIFF" => wav_riff_length(file),
        _ => None,
    }
}

fn ogg_vorbis_length(file: &mut (impl Read + Seek + ?Sized)) -> Option<f32> {
    const BOS: u8 = 0x02;
    const EOS: u8 = 0x04;
    const HEAD: usize = 4096;
    const TAIL: u64 = 65536 * 2;

    let size = file.seek(SeekFrom::End(0)).ok()?;
    file.rewind().ok()?;

    // The bytes past a short file stay zero.
    let mut head = [0u8; HEAD];
    file.read_exact(&mut head[..size.min(HEAD as u64) as usize])
        .ok()?;

    // The first pages each start a stream. Find the Vorbis one.
    let mut offset = 0;
    while offset < HEAD - PAGE_HEADER {
        let page = Page::parse(&head[offset..]).filter(|page| page.flags & BOS != 0)?;
        let payload = &head[offset + page.header_size..];
        if payload.len() < 30 || !payload.starts_with(b"\x01vorbis") {
            offset += page.header_size + page.body_size;
            continue;
        }
        let rate = u32::from_le_bytes(payload[12..16].try_into().ok()?);

        let tail_size = size.min(TAIL);
        file.seek(SeekFrom::Start(size - tail_size)).ok()?;
        let mut tail = vec![0u8; tail_size as usize];
        file.read_exact(&mut tail).ok()?;

        // Offset 0 is never examined, as in the original.
        let last = (1..tail.len())
            .rev()
            .filter_map(|start| Page::parse(&tail[start..]))
            .find(|p| p.serial == page.serial && (p.granule != -1 || p.flags & EOS != 0))
            .filter(|page| page.granule != -1)?;
        return Some((last.granule as f64 / rate as f64) as f32);
    }
    None
}

/// `file` must be just past the `RIFF`.
fn wav_riff_length(file: &mut (impl Read + ?Sized)) -> Option<f32> {
    const HEADER: usize = 44;

    let mut header = b"RIFF".to_vec();
    // A partial read still counts, as with std::ifstream, and a short file's
    // missing fields are zero.
    let _ = file.take(HEADER as u64 - 4).read_to_end(&mut header);
    header.resize(HEADER, 0);
    if &header[8..12] != b"WAVE" {
        return None;
    }

    let channels = i16::from_le_bytes(header[22..24].try_into().ok()?) as i32;
    let sample_rate = i32::from_le_bytes(header[24..28].try_into().ok()?);
    let bits_per_sample = i16::from_le_bytes(header[34..36].try_into().ok()?) as i32;
    let data_size = i32::from_le_bytes(header[40..44].try_into().ok()?);

    let block = (bits_per_sample / 8).wrapping_mul(channels);
    // AArch64 `sdiv` yields 0 for a zero divisor, which is what the device does.
    let samples = if block == 0 {
        0
    } else {
        data_size.wrapping_div(block)
    };
    let length = (samples as f64 / sample_rate as f64) as f32;
    // The comparison also rejects NaN.
    (length >= 0.0).then_some(length)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn zero_block_size_divides_like_aarch64() {
        let mut header = [0u8; 44];
        header[..4].copy_from_slice(b"RIFF");
        header[8..12].copy_from_slice(b"WAVE");
        header[24..28].copy_from_slice(&44100i32.to_le_bytes());
        header[40..44].copy_from_slice(&1000i32.to_le_bytes());
        assert_eq!(length(&mut Cursor::new(header)), Some(0.0));
    }

    fn page(flags: u8, granule: i64, serial: u32, body: &[u8]) -> Vec<u8> {
        let mut page = b"OggS\0".to_vec();
        page.push(flags);
        page.extend(granule.to_le_bytes());
        page.extend(serial.to_le_bytes());
        page.extend([0; 8]);
        page.extend([1, body.len() as u8]);
        page.extend(body);
        page
    }

    fn vorbis_id(rate: u32) -> Vec<u8> {
        let mut id = b"\x01vorbis\0\0\0\0\x02".to_vec();
        id.extend(rate.to_le_bytes());
        id.resize(30, 0);
        id
    }

    #[test]
    fn ogg_length_uses_last_page_of_the_vorbis_stream() {
        let mut file = page(2, 0, 9, &[0; 40]); // another stream comes first
        file.extend(page(2, 0, 7, &vorbis_id(44100)));
        file.extend(page(0, 44100, 7, &[0; 50]));
        file.extend(page(4, 88200, 7, &[0; 50]));
        file.extend(page(0, -1, 7, &[0; 50])); // no granule, so skipped
        file.extend(page(4, 99999, 9, &[0; 50]));
        assert_eq!(length(&mut Cursor::new(file)), Some(2.0));
    }

    #[test]
    fn rejects_other_files() {
        assert_eq!(length(&mut Cursor::new([b'x'; 100])), None);
        assert_eq!(length(&mut Cursor::new([])), None);
    }
}
