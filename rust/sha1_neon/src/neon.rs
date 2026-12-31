//! `SHA1_NEON::process_block`, round for round.
//!
//! The C++ names map to these: `state0` is `hash_abcd`, `state1` is `hash_e`,
//! `magic0` to `magic3` are the `constant_*` vectors and `w0` to `w3` are
//! `message0` to `message3`.
//!
//! `fearless_simd` does the vector work. It has no SHA-1 operations, so the
//! wrappers below call those instructions from `core::arch`.

use core::arch::aarch64::{
    vsha1cq_u32, vsha1h_u32, vsha1mq_u32, vsha1pq_u32, vsha1su0q_u32, vsha1su1q_u32,
};

use fearless_simd::aarch64::Neon;
use fearless_simd::prelude::*;
use fearless_simd::{u8x16, u32x4};

/// `SHA1_ROUND`: four rounds of `round_function`.
macro_rules! four_rounds {
    ($hash_abcd:ident, $hash_e:ident, $round_function:ident, $message:expr, $round_constant:expr) => {{
        let next_e = next_hash_e($hash_abcd[0]);
        $hash_abcd = $round_function($hash_abcd, $hash_e, $message + $round_constant);
        $hash_e = next_e;
    }};
}

/// Replaces `oldest` with the next four words of the message schedule.
macro_rules! advance {
    ($oldest:ident, $second:ident, $third:ident, $newest:ident) => {
        $oldest = next_message($oldest, $second, $third, $newest)
    };
}

type Words = u32x4<Neon>;

/// `vsha1cq_u32`: four rounds with the choose function, rounds 0 to 19.
#[inline]
#[target_feature(enable = "sha2")]
fn choose_rounds(hash_abcd: Words, hash_e: u32, message_plus_constant: Words) -> Words {
    let result = vsha1cq_u32(hash_abcd.into(), hash_e, message_plus_constant.into());
    result.simd_into(hash_abcd.simd)
}

/// `vsha1pq_u32`: four rounds with the parity function, rounds 20 to 39 and 60 to 79.
#[inline]
#[target_feature(enable = "sha2")]
fn parity_rounds(hash_abcd: Words, hash_e: u32, message_plus_constant: Words) -> Words {
    let result = vsha1pq_u32(hash_abcd.into(), hash_e, message_plus_constant.into());
    result.simd_into(hash_abcd.simd)
}

/// `vsha1mq_u32`: four rounds with the majority function, rounds 40 to 59.
#[inline]
#[target_feature(enable = "sha2")]
fn majority_rounds(hash_abcd: Words, hash_e: u32, message_plus_constant: Words) -> Words {
    let result = vsha1mq_u32(hash_abcd.into(), hash_e, message_plus_constant.into());
    result.simd_into(hash_abcd.simd)
}

/// `vsha1h_u32`: the next value of e, `a` rotated left by 30.
#[inline]
#[target_feature(enable = "sha2")]
fn next_hash_e(hash_a: u32) -> u32 {
    vsha1h_u32(hash_a)
}

/// `vsha1su0q_u32` then `vsha1su1q_u32`: the four schedule words after `newest`.
#[inline]
#[target_feature(enable = "sha2")]
fn next_message(oldest: Words, second: Words, third: Words, newest: Words) -> Words {
    let partial = vsha1su0q_u32(oldest.into(), second.into(), third.into());
    vsha1su1q_u32(partial, newest.into()).simd_into(oldest.simd)
}

/// Bytes `16 * quarter` to `16 * quarter + 15` of `block`, as four big-endian words.
#[inline]
fn load_quarter(neon: Neon, block: &[u8; 64], quarter: usize) -> Words {
    let bytes = u8x16::from_slice(neon, &block[quarter * 16..][..16]);
    Words::from_bytes(bytes).swap_bytes()
}

/// # Safety
///
/// The CPU must have the SHA-1 instructions. `neon` only proves it has NEON.
#[target_feature(enable = "sha2")]
pub(crate) unsafe fn compress(neon: Neon, state: &mut [u32; 5], blocks: &[[u8; 64]]) {
    let constant_rounds_0_19 = Words::splat(neon, 0x5A827999);
    let constant_rounds_20_39 = Words::splat(neon, 0x6ED9EBA1);
    let constant_rounds_40_59 = Words::splat(neon, 0x8F1BBCDC);
    let constant_rounds_60_79 = Words::splat(neon, 0xCA62C1D6);

    let mut hash_abcd = Words::from_slice(neon, &state[..4]);
    let mut hash_e = state[4];

    for block in blocks {
        let previous_hash_abcd = hash_abcd;
        let previous_hash_e = hash_e;

        let mut message0 = load_quarter(neon, block, 0);
        let mut message1 = load_quarter(neon, block, 1);
        let mut message2 = load_quarter(neon, block, 2);
        let mut message3 = load_quarter(neon, block, 3);

        // Rounds 0-15
        four_rounds!(hash_abcd, hash_e, choose_rounds, message0, constant_rounds_0_19);
        four_rounds!(hash_abcd, hash_e, choose_rounds, message1, constant_rounds_0_19);
        four_rounds!(hash_abcd, hash_e, choose_rounds, message2, constant_rounds_0_19);
        four_rounds!(hash_abcd, hash_e, choose_rounds, message3, constant_rounds_0_19);

        // Rounds 16-19
        advance!(message0, message1, message2, message3);
        four_rounds!(hash_abcd, hash_e, choose_rounds, message0, constant_rounds_0_19);

        // Rounds 20-35
        advance!(message1, message2, message3, message0);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message1, constant_rounds_20_39);
        advance!(message2, message3, message0, message1);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message2, constant_rounds_20_39);
        advance!(message3, message0, message1, message2);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message3, constant_rounds_20_39);
        advance!(message0, message1, message2, message3);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message0, constant_rounds_20_39);

        // Rounds 36-39
        advance!(message1, message2, message3, message0);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message1, constant_rounds_20_39);

        // Rounds 40-55
        advance!(message2, message3, message0, message1);
        four_rounds!(hash_abcd, hash_e, majority_rounds, message2, constant_rounds_40_59);
        advance!(message3, message0, message1, message2);
        four_rounds!(hash_abcd, hash_e, majority_rounds, message3, constant_rounds_40_59);
        advance!(message0, message1, message2, message3);
        four_rounds!(hash_abcd, hash_e, majority_rounds, message0, constant_rounds_40_59);
        advance!(message1, message2, message3, message0);
        four_rounds!(hash_abcd, hash_e, majority_rounds, message1, constant_rounds_40_59);

        // Rounds 56-59
        advance!(message2, message3, message0, message1);
        four_rounds!(hash_abcd, hash_e, majority_rounds, message2, constant_rounds_40_59);

        // Rounds 60-75
        advance!(message3, message0, message1, message2);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message3, constant_rounds_60_79);
        advance!(message0, message1, message2, message3);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message0, constant_rounds_60_79);
        advance!(message1, message2, message3, message0);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message1, constant_rounds_60_79);
        advance!(message2, message3, message0, message1);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message2, constant_rounds_60_79);

        // Rounds 76-79
        advance!(message3, message0, message1, message2);
        four_rounds!(hash_abcd, hash_e, parity_rounds, message3, constant_rounds_60_79);

        hash_abcd += previous_hash_abcd;
        hash_e = hash_e.wrapping_add(previous_hash_e);
    }

    hash_abcd.store_slice(&mut state[..4]);
    state[4] = hash_e;
}
