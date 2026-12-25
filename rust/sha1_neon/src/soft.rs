//! The SHA-1 block function in plain Rust (FIPS 180-4, section 6.1.2).
//!
//! FIPS names the working variables a to e, the message schedule W, the round
//! function f and the round constant K.

pub(crate) fn compress(state: &mut [u32; 5], blocks: &[[u8; 64]]) {
    for block in blocks {
        let mut schedule = [0u32; 80];
        for (word, bytes) in schedule.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for round in 16..80 {
            schedule[round] = (schedule[round - 3]
                ^ schedule[round - 8]
                ^ schedule[round - 14]
                ^ schedule[round - 16])
                .rotate_left(1);
        }

        let [mut working_a, mut working_b, mut working_c, mut working_d, mut working_e] = *state;
        for (round, word) in schedule.into_iter().enumerate() {
            let (round_function, round_constant) = match round {
                0..20 => ((working_b & working_c) | (!working_b & working_d), 0x5A827999),
                20..40 => (working_b ^ working_c ^ working_d, 0x6ED9EBA1),
                40..60 => (
                    (working_b & working_c) | (working_b & working_d) | (working_c & working_d),
                    0x8F1BBCDC,
                ),
                _ => (working_b ^ working_c ^ working_d, 0xCA62C1D6),
            };
            let next_a = working_a
                .rotate_left(5)
                .wrapping_add(round_function)
                .wrapping_add(working_e)
                .wrapping_add(round_constant)
                .wrapping_add(word);
            working_e = working_d;
            working_d = working_c;
            working_c = working_b.rotate_left(30);
            working_b = working_a;
            working_a = next_a;
        }

        let working = [working_a, working_b, working_c, working_d, working_e];
        for (word, added) in state.iter_mut().zip(working) {
            *word = word.wrapping_add(added);
        }
    }
}
