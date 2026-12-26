//! Ogg and WAV length, literal ports of `src/Utils/OggVorbis.cpp` and
//! `src/Utils/WavRiff.cpp` on `main`.
//!
//! These are deliberately not replaced with an audio crate: a more correct
//! parser reports different lengths for some songs.

use std::io::{Read, Seek, SeekFrom};

const PAGE_HEADER: usize = 27;
const HEAD: usize = 4096;
const TAIL: u64 = 65536 * 2;

/// Discriminants are offset by one from the C++ `ScanError`, leaving 0 for success.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    FileNotFound = 1,
    InvalidOggPageMagic = 2,
    NotVorbisStream = 3,
    InvalidIdentificationHeader = 4,
    StreamNotFoundAtEnd = 5,
    SeekFailed = 6,
}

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
        let segments = buffer[26] as usize;
        let table = buffer.get(PAGE_HEADER..PAGE_HEADER + segments)?;
        Some(Page {
            flags: buffer[5],
            granule: i64::from_le_bytes(bytes(buffer, 6)),
            serial: u32::from_le_bytes(bytes(buffer, 14)),
            header_size: PAGE_HEADER + segments,
            body_size: table.iter().map(|&size| size as usize).sum(),
        })
    }
}

fn bytes<const N: usize>(buffer: &[u8], offset: usize) -> [u8; N] {
    std::array::from_fn(|i| buffer[offset + i])
}

fn vorbis_sample_rate(payload: &[u8]) -> Result<u32, ScanError> {
    if payload.len() < 30 {
        return Err(ScanError::InvalidIdentificationHeader);
    }
    if !payload.starts_with(b"\x01vorbis") {
        return Err(ScanError::NotVorbisStream);
    }
    Ok(u32::from_le_bytes(bytes(payload, 12)))
}

/// The length of an Ogg Vorbis or WAV file in seconds, `None` if it is
/// neither. As `GetLengthForLevel`, this tries Ogg first. `file` must be at
/// its start.
pub fn length(file: &mut (impl Read + Seek + ?Sized)) -> Option<f32> {
    if let Ok(length) = ogg_vorbis_length(file) {
        return Some(length);
    }
    file.rewind().ok()?;
    let length = wav_riff_length(file);
    // The comparison also rejects NaN.
    (length >= 0.0).then_some(length)
}

/// `file` must be at its start.
pub fn ogg_vorbis_length(file: &mut (impl Read + Seek + ?Sized)) -> Result<f32, ScanError> {
    const BOS: u8 = 0x02;
    const EOS: u8 = 0x04;

    let size = file.seek(SeekFrom::End(0)).map_err(|_| ScanError::FileNotFound)?;
    file.rewind().map_err(|_| ScanError::SeekFailed)?;
    if size < PAGE_HEADER as u64 {
        return Err(ScanError::InvalidOggPageMagic);
    }

    // The C++ leaves the bytes past a short file uninitialized; they are zero here.
    let mut head = [0u8; HEAD];
    file.read_exact(&mut head[..size.min(HEAD as u64) as usize])
        .map_err(|_| ScanError::SeekFailed)?;

    // The file starts with the first page of each stream. Find the Vorbis one.
    let mut offset = 0;
    while offset < HEAD - PAGE_HEADER {
        let page = Page::parse(&head[offset..]).ok_or(ScanError::InvalidOggPageMagic)?;
        if page.flags & BOS == 0 {
            return Err(ScanError::InvalidOggPageMagic);
        }

        let rate = match vorbis_sample_rate(&head[offset + page.header_size..]) {
            Ok(rate) => rate,
            Err(error) if offset == HEAD - 1 - PAGE_HEADER => return Err(error),
            Err(_) => {
                offset += page.header_size + page.body_size;
                continue;
            }
        };

        // Then find the last page of that stream, whose granule is the number of samples.
        let tail_size = size.min(TAIL);
        file.seek(SeekFrom::Start(size - tail_size))
            .map_err(|_| ScanError::SeekFailed)?;
        let mut tail = vec![0u8; tail_size as usize];
        file.read_exact(&mut tail).map_err(|_| ScanError::SeekFailed)?;

        // The file is at least that long, see above.
        assert!(tail.len() >= PAGE_HEADER);
        // Offset 0 is never examined, as in the C++ loop bound.
        let granule = (1..=tail.len() - PAGE_HEADER)
            .rev()
            .filter_map(|start| Page::parse(&tail[start..]))
            .find(|last| last.serial == page.serial && (last.granule != -1 || last.flags & EOS != 0))
            .map(|last| last.granule)
            .filter(|&granule| granule != -1)
            .ok_or(ScanError::StreamNotFoundAtEnd)?;

        return Ok((granule as f64 / rate as f64) as f32);
    }
    Err(ScanError::SeekFailed)
}

/// -1 when the header is not RIFF/WAVE. `file` must be at its start.
pub fn wav_riff_length(file: &mut (impl Read + ?Sized)) -> f32 {
    // Zero where the C++ would leave a short file's fields uninitialized.
    let mut header = [0u8; 44];
    let mut data = Vec::with_capacity(header.len());
    // A partial read still counts, as with std::ifstream.
    let _ = file.take(header.len() as u64).read_to_end(&mut data);
    header[..data.len()].copy_from_slice(&data);

    if !header.starts_with(b"RIFF") || &header[8..12] != b"WAVE" {
        return -1.0;
    }

    let channels = i16::from_le_bytes(bytes(&header, 22)) as i32;
    let sample_rate = i32::from_le_bytes(bytes(&header, 24));
    let bits_per_sample = i16::from_le_bytes(bytes(&header, 34)) as i32;
    let data_size = i32::from_le_bytes(bytes(&header, 40));

    let block = (bits_per_sample / 8).wrapping_mul(channels);
    // AArch64 `sdiv` gives 0 for a zero divisor, which is what the device does.
    let samples = if block == 0 {
        0
    } else {
        data_size.wrapping_div(block)
    };

    (samples as f64 / sample_rate as f64) as f32
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    // The C++ divided by zero here, which traps on x86.
    #[test]
    fn zero_block_size_divides_like_aarch64() {
        let mut header = [0u8; 44];
        header[..4].copy_from_slice(b"RIFF");
        header[8..12].copy_from_slice(b"WAVE");
        header[24..28].copy_from_slice(&44100i32.to_le_bytes());
        header[40..44].copy_from_slice(&1000i32.to_le_bytes());
        assert_eq!(wav_riff_length(&mut Cursor::new(header)), 0.0);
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
