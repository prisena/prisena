//! Checked Parquet RLE/bit-packed hybrid streams: the encoding of level
//! streams and of dictionary-encoded value streams. No upstream decoder runs
//! here. The caller's `step` and `emit` callbacks own work accounting,
//! cancellation and what each decoded value means.

/// Why a hybrid stream was refused.
#[derive(Debug, Eq, PartialEq)]
pub enum HybridError<E> {
    /// The bytes are not one exact stream of the expected values. The reason
    /// is a fixed classification, never an excerpt of the source.
    Invalid(&'static str),
    /// The caller's `step` or `emit` callback refused; its error is kept as is.
    Caller(E),
}

/// Walk one exact hybrid stream of `expected` values, each `width` bits wide,
/// with no length prefix.
///
/// Every byte is consumed and no run is empty. An RLE run may not hold more
/// values than remain, and only the final bit-packed run may be padded, by at
/// most seven values. `step(1)` is charged before each run header and before
/// each value; `emit(position, value)` then receives each value in stream
/// order, `position` counting from zero.
pub fn walk_hybrid<E>(
    bytes: &[u8],
    width: u8,
    expected: usize,
    mut step: impl FnMut(usize) -> Result<(), E>,
    mut emit: impl FnMut(usize, u32) -> Result<(), E>,
) -> Result<(), HybridError<E>> {
    walk(
        bytes,
        width,
        expected,
        |n| step(n).map_err(HybridError::Caller),
        |position, value| emit(position, value).map_err(HybridError::Caller),
    )
}

/// Walk a dictionary-encoded values section (`PLAIN_DICTIONARY` or
/// `RLE_DICTIONARY`): a one-byte bit width, then exactly `count` dictionary
/// indices as one hybrid stream, each below the dictionary's `entries`.
/// Returns the bit width. `step` and `emit` are called as by [`walk_hybrid`];
/// `emit` receives only indices already checked against `entries`.
pub fn walk_dictionary_indices<E>(
    bytes: &[u8],
    count: usize,
    entries: usize,
    mut step: impl FnMut(usize) -> Result<(), E>,
    mut emit: impl FnMut(usize, u32) -> Result<(), E>,
) -> Result<u8, HybridError<E>> {
    let (&width, stream) = bytes
        .split_first()
        .ok_or(HybridError::Invalid("dictionary-index-prefix"))?;
    if width > 32 {
        return Err(HybridError::Invalid("dictionary-index-width"));
    }
    walk(
        stream,
        width,
        count,
        |n| step(n).map_err(HybridError::Caller),
        |position, index| {
            if index as usize >= entries {
                return Err(HybridError::Invalid("dictionary-index-range"));
            }
            emit(position, index).map_err(HybridError::Caller)
        },
    )?;
    Ok(width)
}

fn walk<E>(
    bytes: &[u8],
    width: u8,
    expected: usize,
    mut step: impl FnMut(usize) -> Result<(), HybridError<E>>,
    mut emit: impl FnMut(usize, u32) -> Result<(), HybridError<E>>,
) -> Result<(), HybridError<E>> {
    let invalid = HybridError::Invalid;
    if width > 32 {
        return Err(invalid("hybrid-bit-width"));
    }
    let mut at = 0usize;
    let mut out = 0usize;
    while at < bytes.len() {
        step(1)?;
        let begin = at;
        let mut header = 0u32;
        let mut done = false;
        for shift in (0..35).step_by(7) {
            let byte = *bytes.get(at).ok_or(invalid("hybrid-run-header"))?;
            at += 1;
            if shift == 28 && byte & 0xf0 != 0 {
                return Err(invalid("hybrid-run-overflow"));
            }
            header |= u32::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                if at - begin > 1 && byte == 0 {
                    return Err(invalid("hybrid-overlong-run"));
                }
                done = true;
                break;
            }
        }
        if !done {
            return Err(invalid("hybrid-run-overflow"));
        }
        let count = (header >> 1) as usize;
        if count == 0 {
            return Err(invalid("hybrid-empty-run"));
        }
        if out == expected {
            return Err(invalid("hybrid-extra-run"));
        }
        if header & 1 == 0 {
            let count_end = out
                .checked_add(count)
                .ok_or(invalid("hybrid-count-overflow"))?;
            if count_end > expected {
                return Err(invalid("hybrid-extra-values"));
            }
            let size = usize::from(width).div_ceil(8);
            let end = at
                .checked_add(size)
                .ok_or(invalid("hybrid-value-overflow"))?;
            let value = bytes.get(at..end).ok_or(invalid("hybrid-run-value"))?;
            let mut word = [0u8; 4];
            word[..size].copy_from_slice(value);
            let value = u32::from_le_bytes(word);
            if width < 32 && value >= (1u32 << width) {
                return Err(invalid("hybrid-value-width"));
            }
            at = end;
            for position in out..count_end {
                step(1)?;
                emit(position, value)?;
            }
            out = count_end;
        } else {
            let values = count
                .checked_mul(8)
                .ok_or(invalid("hybrid-count-overflow"))?;
            let size = count
                .checked_mul(usize::from(width))
                .ok_or(invalid("hybrid-size-overflow"))?;
            let end = at
                .checked_add(size)
                .ok_or(invalid("hybrid-size-overflow"))?;
            let packed = bytes.get(at..end).ok_or(invalid("hybrid-bitpack-extent"))?;
            let remaining = expected - out;
            let actual = values.min(remaining);
            if values > remaining && (values - remaining > 7 || end != bytes.len()) {
                return Err(invalid("hybrid-padding"));
            }
            for index in 0..actual {
                step(1)?;
                let bit = index
                    .checked_mul(usize::from(width))
                    .ok_or(invalid("hybrid-bit-overflow"))?;
                let mut value = 0u32;
                for b in 0..usize::from(width) {
                    let position = bit + b;
                    value |= u32::from((packed[position / 8] >> (position % 8)) & 1) << b;
                }
                emit(out + index, value)?;
            }
            out += actual;
            at = end;
        }
    }
    if out != expected {
        return Err(invalid("hybrid-value-count"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "hybrid_tests.rs"]
mod tests;
