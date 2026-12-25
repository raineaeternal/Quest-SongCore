//! SHA-1 with the interface and output of `SongCore::Utils::SHA1_NEON`, in
//! `src/Utils/Sha1Neon.cpp` on `main`.
//!
//! On AArch64 CPUs with the SHA-1 instructions, blocks go through the same
//! NEON rounds as the C++. Other CPUs, such as a PC that runs the tests, use a
//! portable version with the same output.

#[cfg(target_arch = "aarch64")]
mod neon;
mod soft;

use std::fs::File;
use std::io::{self, ErrorKind, Read};
use std::path::Path;
use std::slice;

const INITIAL_STATE: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
const CHUNK_SIZE: usize = 64 * 1024;

#[derive(Clone)]
pub struct Sha1Neon {
    state: [u32; 5],
    buffer: [u8; 64],
    buffer_len: usize,
    total_bytes: u64,
}

impl Default for Sha1Neon {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha1Neon {
    pub const fn new() -> Self {
        Self {
            state: INITIAL_STATE,
            buffer: [0; 64],
            buffer_len: 0,
            total_bytes: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);

        if self.buffer_len > 0 {
            let space_left = 64 - self.buffer_len;
            if data.len() < space_left {
                self.buffer[self.buffer_len..][..data.len()].copy_from_slice(data);
                self.buffer_len += data.len();
                return;
            }
            let (buffer_filler, after_filler) = data.split_at(space_left);
            self.buffer[self.buffer_len..].copy_from_slice(buffer_filler);
            compress(&mut self.state, slice::from_ref(&self.buffer));
            self.buffer_len = 0;
            data = after_filler;
        }

        let (full_blocks, partial_block) = data.as_chunks::<64>();
        compress(&mut self.state, full_blocks);
        self.buffer[..partial_block.len()].copy_from_slice(partial_block);
        self.buffer_len = partial_block.len();
    }

    /// `updateFile` for any reader, in 64 KiB chunks. The bytes read before an
    /// error stay in the hash.
    pub fn update_reader(&mut self, mut reader: impl Read) -> io::Result<()> {
        let mut chunk = vec![0; CHUNK_SIZE];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) => return Ok(()),
                Ok(read) => self.update(&chunk[..read]),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// `updateFile`: returns false if the file cannot be opened or read.
    pub fn update_file(&mut self, path: impl AsRef<Path>) -> bool {
        File::open(path).is_ok_and(|file| self.update_reader(file).is_ok())
    }

    /// The 20-byte digest.
    pub fn digest(mut self) -> [u8; 20] {
        let total_bits = self.total_bytes.wrapping_mul(8);

        self.buffer[self.buffer_len] = 0x80;
        self.buffer[self.buffer_len + 1..].fill(0);
        if self.buffer_len >= 56 {
            compress(&mut self.state, slice::from_ref(&self.buffer));
            self.buffer.fill(0);
        }
        self.buffer[56..].copy_from_slice(&total_bits.to_be_bytes());
        compress(&mut self.state, slice::from_ref(&self.buffer));

        let mut digest = [0; 20];
        for (digest_bytes, state_word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(self.state) {
            *digest_bytes = state_word.to_be_bytes();
        }
        digest
    }

    /// `finalize`: the digest in uppercase hex, as level IDs spell it.
    pub fn finalize(self) -> String {
        const HEX_DIGITS: &[u8; 16] = b"0123456789ABCDEF";
        let mut hex = String::with_capacity(40);
        for byte in self.digest() {
            hex.push(HEX_DIGITS[usize::from(byte >> 4)].into());
            hex.push(HEX_DIGITS[usize::from(byte & 0xF)].into());
        }
        hex
    }
}

fn compress(state: &mut [u32; 5], blocks: &[[u8; 64]]) {
    if blocks.is_empty() {
        return;
    }
    #[cfg(target_arch = "aarch64")]
    if let Some(neon) = fearless_simd::Level::new().as_neon()
        && std::arch::is_aarch64_feature_detected!("sha2")
    {
        // SAFETY: the CPU has the SHA-1 instructions, which Rust's `sha2`
        // feature includes.
        return unsafe { neon::compress(neon, state, blocks) };
    }
    soft::compress(state, blocks);
}

#[cfg(test)]
mod tests {
    use std::io;

    use sha1::{Digest, Sha1};

    use super::*;

    fn hash(data: &[u8]) -> String {
        let mut hasher =Sha1Neon::new();
        hasher.update(data);
        hasher.finalize()
    }

    fn reference(data: &[u8]) -> [u8; 20] {
        Sha1::digest(data).into()
    }

    /// Bytes that do not repeat with a period of 64.
    fn noise(length: usize) -> Vec<u8> {
        let mut seed = 0x2545F491u32;
        (0..length)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect()
    }

    #[test]
    fn known_vectors() {
        assert_eq!(hash(b""), "DA39A3EE5E6B4B0D3255BFEF95601890AFD80709");
        assert_eq!(hash(b"abc"), "A9993E364706816ABA3E25717850C26C9CD0D89D");
        assert_eq!(
            hash(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "84983E441C3BD26EBAAE4AA1F95129E5E54670F1"
        );
        assert_eq!(
            hash(&vec![b'a'; 1_000_000]),
            "34AA973CD4C4DAA4F61EEB2BDBAD27316534016F"
        );
    }

    #[test]
    fn every_padding_length() {
        let data = noise(300);
        for length in 0..=data.len() {
            let mut hasher =Sha1Neon::new();
            hasher.update(&data[..length]);
            assert_eq!(hasher.digest(), reference(&data[..length]), "length {length}");
        }
    }

    #[test]
    fn split_updates() {
        let data = noise(1000);
        let expected = reference(&data);
        for step in [1, 3, 63, 64, 65, 127, 200] {
            let mut hasher =Sha1Neon::new();
            for chunk in data.chunks(step) {
                hasher.update(chunk);
            }
            hasher.update(&[]);
            assert_eq!(hasher.digest(), expected, "step {step}");
        }
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn neon_matches_soft() {
        let neon = fearless_simd::Level::new().as_neon().unwrap();
        assert!(std::arch::is_aarch64_feature_detected!("sha2"));
        let data = noise(64 * 40);
        let blocks = data.as_chunks::<64>().0;
        for block_count in 0..=blocks.len() {
            let mut neon_state = INITIAL_STATE;
            let mut soft_state = INITIAL_STATE;
            // SAFETY: checked above.
            unsafe { neon::compress(neon, &mut neon_state, &blocks[..block_count]) };
            soft::compress(&mut soft_state, &blocks[..block_count]);
            assert_eq!(neon_state, soft_state, "{block_count} blocks");
        }
    }

    #[test]
    fn reset_starts_over() {
        let mut hasher =Sha1Neon::new();
        hasher.update(b"something else");
        hasher.reset();
        hasher.update(b"abc");
        assert_eq!(hasher.finalize(), hash(b"abc"));
    }

    /// Gives its bytes, then fails.
    struct Failing<'a> {
        unread: &'a [u8],
    }

    impl Read for Failing<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            if self.unread.is_empty() {
                return Err(ErrorKind::Other.into());
            }
            self.unread.read(buffer)
        }
    }

    #[test]
    fn reader_keeps_bytes_before_an_error() {
        let data = noise(CHUNK_SIZE + 100);
        let mut hasher =Sha1Neon::new();
        assert!(hasher.update_reader(Failing { unread: &data }).is_err());
        assert_eq!(hasher.digest(), reference(&data));

        let mut hasher =Sha1Neon::new();
        assert!(hasher.update_reader(&data[..]).is_ok());
        assert_eq!(hasher.digest(), reference(&data));
    }

    #[test]
    fn files() {
        let directory = std::env::temp_dir().join(format!("sha1_neon-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let path = directory.join("file");
        let data = noise(3 * CHUNK_SIZE + 17);
        std::fs::write(&path, &data).unwrap();

        let mut hasher =Sha1Neon::new();
        assert!(hasher.update_file(&path));
        assert!(!hasher.update_file(directory.join("missing")));
        assert!(!hasher.update_file(&directory));
        assert_eq!(hasher.digest(), reference(&data));

        std::fs::remove_dir_all(&directory).unwrap();
    }
}
