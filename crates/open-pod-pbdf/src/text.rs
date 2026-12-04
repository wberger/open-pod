// SPDX-License-Identifier: GPL-3.0-or-later
//! NUL-terminated Latin-1 strings, as the game's files store names and texts.

/// The text before the first NUL (or all of `bytes`), each byte a Latin-1 character.
#[must_use]
pub fn c_string(bytes: &[u8]) -> String {
    bytes
        .iter()
        .take_while(|&&b| b != 0)
        .map(|&b| char::from(b))
        .collect()
}

/// `text` into a NUL-padded field: Latin-1, `?` for what it cannot hold, cut to leave the
/// final NUL.
pub fn put_c_string(field: &mut [u8], text: &str) {
    /// Stands for a character Latin-1 has not.
    const UNKNOWN: u8 = b'?';
    field.fill(0);
    let room = field.len().saturating_sub(1);
    for (slot, c) in field[..room].iter_mut().zip(text.chars()) {
        *slot = u8::try_from(c).unwrap_or(UNKNOWN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_ends_at_its_nul_and_reads_latin_1() {
        assert_eq!(c_string(b"Caf\xE9\0junk"), "Café");
        assert_eq!(c_string(b"no end"), "no end");
    }

    #[test]
    fn a_field_keeps_its_nul() {
        let mut field = [0xFF; 6];
        put_c_string(&mut field, "Café€ long");
        assert_eq!(&field, b"Caf\xE9?\0");
    }
}
