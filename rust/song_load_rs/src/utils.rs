//! Small helpers with no better home.

/// Uppercase hex, as level IDs spell hashes.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

#[cfg(test)]
mod tests {
    use sha1::{Digest, Sha1};

    use super::*;

    #[test]
    fn hex_is_uppercase() {
        assert_eq!(hex(&[0x00, 0x0a, 0xff]), "000AFF");
        assert_eq!(
            hex(&Sha1::digest("abc")),
            "A9993E364706816ABA3E25717850C26C9CD0D89D"
        );
    }
}
