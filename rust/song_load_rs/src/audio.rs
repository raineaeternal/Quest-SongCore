//! Ogg and WAV length, ported literally from the original C++.
//!
//! These are deliberately not replaced with an audio crate: a more correct
//! parser would report different durations for some songs.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PAGE_HEADER: usize = 27;
const HEAD: usize = 4096;
const TAIL: u64 = 65536 * 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    FileNotFound,
    InvalidOggPageMagic,
    NotVorbisStream,
    InvalidIdentificationHeader,
    StreamNotFoundAtEnd,
    SeekFailed,
}

fn bytes<const N: usize>(buffer: &[u8], offset: usize) -> [u8; N] {
    std::array::from_fn(|i| buffer[offset + i])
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
        if buffer.len() < PAGE_HEADER || &buffer[..4] != b"OggS" {
            return None;
        }
        let segments = buffer[26] as usize;
        let table = buffer.get(PAGE_HEADER..PAGE_HEADER + segments)?;
        Some(Page {
            flags: buffer[5],
            granule: i64::from_le_bytes(bytes(buffer, 6)),
            serial: u32::from_le_bytes(bytes(buffer, 14)),
            header_size: PAGE_HEADER + segments,
            body_size: table.iter().map(|&b| b as usize).sum(),
        })
    }
}

fn vorbis_sample_rate(payload: &[u8]) -> Result<u32, ScanError> {
    if payload.len() < 30 {
        return Err(ScanError::InvalidIdentificationHeader);
    }
    if &payload[..7] != b"\x01vorbis" {
        return Err(ScanError::NotVorbisStream);
    }
    Ok(u32::from_le_bytes(bytes(payload, 12)))
}

/// The length of an Ogg Vorbis or WAV file in seconds.
pub fn length(path: &Path) -> Option<f32> {
    ogg_vorbis_length(path)
        .ok()
        // The comparison also rejects NaN.
        .or_else(|| Some(wav_riff_length(path)).filter(|&length| length >= 0.0))
}

pub fn ogg_vorbis_length(path: &Path) -> Result<f32, ScanError> {
    const BOS: u8 = 0x02;
    const EOS: u8 = 0x04;

    let mut file = File::open(path).map_err(|_| ScanError::FileNotFound)?;
    let size = file.metadata().map_err(|_| ScanError::FileNotFound)?.len();
    if size < PAGE_HEADER as u64 {
        return Err(ScanError::InvalidOggPageMagic);
    }

    // The bytes past a short file stay zero.
    let mut head = [0u8; HEAD];
    file.read_exact(&mut head[..size.min(HEAD as u64) as usize])
        .map_err(|_| ScanError::SeekFailed)?;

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

        let tail_size = size.min(TAIL);
        file.seek(SeekFrom::Start(size - tail_size))
            .map_err(|_| ScanError::SeekFailed)?;
        let mut tail = vec![0u8; tail_size as usize];
        file.read_exact(&mut tail)
            .map_err(|_| ScanError::SeekFailed)?;

        // Offset 0 is never examined, as in the original.
        let granule = (1..=tail.len() - PAGE_HEADER)
            .rev()
            .filter_map(|i| Page::parse(&tail[i..]))
            .find(|p| p.serial == page.serial && (p.granule != -1 || p.flags & EOS != 0))
            .map(|p| p.granule)
            .filter(|&granule| granule != -1)
            .ok_or(ScanError::StreamNotFoundAtEnd)?;

        return Ok((granule as f64 / rate as f64) as f32);
    }
    Err(ScanError::SeekFailed)
}

/// Returns -1 when the header is not RIFF/WAVE.
pub fn wav_riff_length(path: &Path) -> f32 {
    // A short file's missing fields stay zero.
    let mut header = [0u8; 44];
    if let Ok(file) = File::open(path) {
        let mut data = Vec::with_capacity(header.len());
        // A partial read still counts, as with std::ifstream.
        let _ = file.take(header.len() as u64).read_to_end(&mut data);
        header[..data.len()].copy_from_slice(&data);
    }

    if &header[..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return -1.0;
    }

    let channels = i16::from_le_bytes(bytes(&header, 22)) as i32;
    let sample_rate = i32::from_le_bytes(bytes(&header, 24));
    let bits_per_sample = i16::from_le_bytes(bytes(&header, 34)) as i32;
    let data_size = i32::from_le_bytes(bytes(&header, 40));

    let block = (bits_per_sample / 8).wrapping_mul(channels);
    // AArch64 `sdiv` yields 0 for a zero divisor, which is what the device does.
    let samples = if block == 0 {
        0
    } else {
        data_size.wrapping_div(block)
    };

    (samples as f64 / sample_rate as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_block_size_divides_like_aarch64() {
        let path = std::env::temp_dir().join(format!("songcore-wav-{}", std::process::id()));
        let mut header = [0u8; 44];
        header[..4].copy_from_slice(b"RIFF");
        header[8..12].copy_from_slice(b"WAVE");
        header[24..28].copy_from_slice(&44100i32.to_le_bytes());
        header[40..44].copy_from_slice(&1000i32.to_le_bytes());
        std::fs::write(&path, header).unwrap();
        assert_eq!(wav_riff_length(&path), 0.0);
        std::fs::remove_file(path).unwrap();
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

    fn ogg_length(name: &str, file: &[u8]) -> Result<f32, ScanError> {
        let path = std::env::temp_dir().join(format!("songcore-{name}-{}", std::process::id()));
        std::fs::write(&path, file).unwrap();
        let length = ogg_vorbis_length(&path);
        std::fs::remove_file(path).unwrap();
        length
    }

    #[test]
    fn ogg_length_uses_last_page_of_the_vorbis_stream() {
        let mut file = page(2, 0, 9, &[0; 40]); // another stream comes first
        file.extend(page(2, 0, 7, &vorbis_id(44100)));
        file.extend(page(0, 44100, 7, &[0; 50]));
        file.extend(page(4, 88200, 7, &[0; 50]));
        file.extend(page(0, -1, 7, &[0; 50])); // no granule, so skipped
        file.extend(page(4, 99999, 9, &[0; 50]));
        assert_eq!(ogg_length("ogg", &file), Ok(2.0));
    }

    #[test]
    fn ogg_rejects_other_files() {
        assert_eq!(
            ogg_length("not-ogg", &[b'x'; 100]),
            Err(ScanError::InvalidOggPageMagic)
        );
        assert_eq!(
            ogg_vorbis_length(Path::new("/nonexistent")),
            Err(ScanError::FileNotFound)
        );
    }
}
