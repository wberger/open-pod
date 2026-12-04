// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu lists' shared layout: a plain `int32` count, then fixed-size records, every byte
//! XOR one key.

use crate::{FormatError, Result};

const COUNT_SIZE: usize = 4;

/// The plain records, at most `most` of them.
///
/// # Errors
/// No count, or fewer bytes than the count says.
pub(crate) fn read<const SIZE: usize>(
    bytes: &[u8],
    key: u8,
    what: &'static str,
    most: usize,
) -> Result<Vec<[u8; SIZE]>> {
    let count = bytes
        .first_chunk::<COUNT_SIZE>()
        .map(|c| u32::from_le_bytes(*c) as usize)
        .ok_or_else(|| FormatError::invalid(what, "no count"))?
        .min(most);
    let records = &bytes[COUNT_SIZE..];
    if records.len() < count * SIZE {
        return Err(FormatError::invalid(
            what,
            format!("{count} records in {} bytes", records.len()),
        ));
    }
    Ok(records.as_chunks::<SIZE>().0[..count]
        .iter()
        .map(|record| record.map(|b| b ^ key))
        .collect())
}

/// The count, then the records scrambled with `key`.
pub(crate) fn write<'a, const SIZE: usize>(
    records: impl ExactSizeIterator<Item = &'a [u8; SIZE]>,
    key: u8,
) -> Vec<u8> {
    let count = u32::try_from(records.len()).expect("a short list");
    let mut bytes = count.to_le_bytes().to_vec();
    for record in records {
        bytes.extend(record.map(|b| b ^ key));
    }
    bytes
}
