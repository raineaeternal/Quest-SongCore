//! Small helpers with no better home.

/// Uppercase hex, as level IDs spell hashes.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}
