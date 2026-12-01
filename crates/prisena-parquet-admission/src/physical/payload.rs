//! Checked scalar and hybrid payload walks. No upstream value decoder runs here;
//! hybrid streams use the protocol layer's shared walker.
use parquet::basic::Type;

use super::pages::Level;
use super::scalar::ScalarLayout;
use super::{PhysicalControl, PhysicalError, PhysicalLimits};
use crate::hybrid::{HybridError, walk_dictionary_indices, walk_hybrid};

type Result<T, C> = std::result::Result<T, PhysicalError<<C as PhysicalControl>::Error>>;

pub(super) struct Work {
    steps: usize,
    since_check: usize,
    limit: usize,
}
impl Work {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            steps: 0,
            since_check: 0,
            limit,
        }
    }
    pub(super) fn step<C: PhysicalControl>(&mut self, n: usize, control: &mut C) -> Result<(), C> {
        self.steps = self
            .steps
            .checked_add(n)
            .ok_or(PhysicalError::Limit("work"))?;
        if self.steps > self.limit {
            return Err(PhysicalError::Limit("work"));
        }
        self.since_check = self.since_check.saturating_add(n);
        if self.since_check >= 1024 {
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
            self.since_check = 0;
        }
        Ok(())
    }
    pub(super) fn steps(&self) -> usize {
        self.steps
    }
    pub(super) fn bytes<C: PhysicalControl>(
        &mut self,
        bytes: &[u8],
        control: &mut C,
    ) -> Result<(), C> {
        for chunk in bytes.chunks(64 * 1024) {
            self.step(chunk.len(), control)?;
        }
        Ok(())
    }
}

fn invalid<E>(reason: &'static str) -> PhysicalError<E> {
    PhysicalError::Invalid(reason)
}

/// A refused shared hybrid walk as this reader's error: the walker's fixed
/// reason, or the work/control/emit error it was given, unchanged.
fn hybrid_error<E>(error: HybridError<PhysicalError<E>>) -> PhysicalError<E> {
    match error {
        HybridError::Invalid(reason) => invalid(reason),
        HybridError::Caller(error) => error,
    }
}

/// Exact hybrid stream, allowing at most seven unobserved values in the last
/// bit-packed group. RLE runs may not hide extra values; all bytes are consumed.
/// Each run header and value is charged to `work` before it is read, then one
/// final checkpoint follows the whole stream.
fn hybrid<C: PhysicalControl>(
    bytes: &[u8],
    width: u8,
    expected: usize,
    work: &mut Work,
    control: &mut C,
    emit: impl FnMut(usize, u32) -> std::result::Result<(), PhysicalError<C::Error>>,
) -> Result<(), C> {
    walk_hybrid(bytes, width, expected, |n| work.step(n, control), emit).map_err(hybrid_error)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)
}

pub(super) fn levels<C: PhysicalControl>(
    bytes: &[u8],
    max_level: i16,
    output: &mut [Level],
    repetition: bool,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    if max_level == 0 {
        return if bytes.is_empty() {
            Ok(())
        } else {
            Err(invalid("unused-level-stream"))
        };
    }
    if max_level < 0 {
        return Err(invalid("negative-level-maximum"));
    }
    let width = (16 - (max_level as u16).leading_zeros()) as u8;
    hybrid(bytes, width, output.len(), work, control, |index, value| {
        if value > max_level as u32 {
            return Err(invalid("level-range"));
        }
        if repetition {
            output[index].rep = value as i16;
        } else {
            output[index].def = value as i16;
        }
        Ok(())
    })
}

pub(super) struct Scalar {
    pub count: usize,
    pub kind: Type,
    pub layout: ScalarLayout,
}

pub(super) fn plain<C: PhysicalControl>(
    bytes: &[u8],
    scalar: Scalar,
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
    mut lengths: Option<&mut Vec<usize>>,
) -> Result<usize, C> {
    let Scalar {
        count,
        kind,
        layout,
    } = scalar;
    if layout == ScalarLayout::SignedInt8 && kind != Type::INT32 {
        return Err(invalid("signed-int8-physical-type"));
    }
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let width = match kind {
        Type::BOOLEAN => Some(0),
        Type::INT32 | Type::FLOAT => Some(4),
        Type::INT64 | Type::DOUBLE => Some(8),
        // Only the explicit Hudi profile admits this physical kind, with an
        // exact fixed5 DECIMAL(10,5) schema before this private payload walk.
        Type::FIXED_LEN_BYTE_ARRAY => Some(5),
        Type::BYTE_ARRAY => None,
        _ => return Err(PhysicalError::Unsupported("physical-scalar")),
    };
    if let Some(width) = width {
        let expected = if width == 0 {
            count.div_ceil(8)
        } else {
            count.checked_mul(width).ok_or(invalid("plain-size"))?
        };
        if bytes.len() != expected {
            return Err(invalid("plain-value-extent"));
        }
        if kind == Type::FIXED_LEN_BYTE_ARRAY {
            for value in bytes.as_chunks::<5>().0 {
                work.step(5, control)?;
                let mut signed = [if value[0] & 0x80 == 0 { 0 } else { 255 }; 8];
                signed[3..].copy_from_slice(value);
                let value = i64::from_be_bytes(signed);
                decimal_precision(value)?;
            }
        } else {
            work.bytes(bytes, control)?;
        }
        if layout == ScalarLayout::SignedInt8 {
            // Wire values and dictionary entries remain four-byte signed INT32.
            // Upstream Arrow uses an unchecked `as i8`; admit every value first,
            // including dictionary entries never referenced by a Data Page.
            for value in bytes.as_chunks::<4>().0 {
                work.step(1, control)?;
                let value = i32::from_le_bytes(*value);
                if i8::try_from(value).is_err() {
                    return Err(invalid("signed-int8-range"));
                }
            }
            control.checkpoint().map_err(PhysicalError::Interrupted)?;
        }
        return Ok(0);
    }
    let mut at = 0usize;
    let mut expanded = 0usize;
    let byte_limit = if lengths.is_some() {
        limits.max_dictionary_bytes
    } else {
        limits.max_expanded_binary_bytes
    };
    for _ in 0..count {
        work.step(1, control)?;
        let end = at.checked_add(4).ok_or(invalid("plain-length"))?;
        let prefix: [u8; 4] = bytes
            .get(at..end)
            .ok_or(invalid("plain-length"))?
            .try_into()
            .map_err(|_| invalid("plain-length"))?;
        let n = i32::from_le_bytes(prefix);
        let n = usize::try_from(n).map_err(|_| invalid("plain-negative-length"))?;
        if n > limits.max_scalar_bytes {
            return Err(PhysicalError::Limit("scalar-bytes"));
        }
        at = end;
        let end = at.checked_add(n).ok_or(invalid("plain-value-extent"))?;
        let value = bytes.get(at..end).ok_or(invalid("plain-value-extent"))?;
        work.bytes(value, control)?;
        if layout == ScalarLayout::Utf8 && std::str::from_utf8(value).is_err() {
            return Err(invalid("plain-utf8"));
        }
        control.checkpoint().map_err(PhysicalError::Interrupted)?;
        expanded = expanded
            .checked_add(n)
            .ok_or(PhysicalError::Limit("expanded-binary"))?;
        if expanded > byte_limit {
            return Err(PhysicalError::Limit(if lengths.is_some() {
                "dictionary-bytes"
            } else {
                "expanded-binary"
            }));
        }
        if let Some(lengths) = &mut lengths {
            lengths.push(n);
        }
        at = end;
    }
    if at != bytes.len() {
        return Err(invalid("plain-trailing-values"));
    }
    Ok(expanded)
}

fn decimal_precision<E>(value: i64) -> std::result::Result<(), PhysicalError<E>> {
    if !(-9_999_999_999..=9_999_999_999).contains(&value) {
        return Err(invalid("decimal-precision"));
    }
    Ok(())
}

/// Only the exact original INT64 DECIMAL(10,5) schema selects this walk. PLAIN
/// signed integers are little-endian; dictionaries pass their FULL entry count,
/// including unused entries. No buffer, layout, decoder or cast is constructed.
pub(super) fn decimal_i64<C: PhysicalControl>(
    bytes: &[u8],
    count: usize,
    work: &mut Work,
    control: &mut C,
) -> Result<usize, C> {
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    let expected = count.checked_mul(8).ok_or(invalid("plain-size"))?;
    if bytes.len() != expected {
        return Err(invalid("plain-value-extent"));
    }
    for value in bytes.as_chunks::<8>().0 {
        work.step(8, control)?;
        decimal_precision(i64::from_le_bytes(*value))?;
    }
    Ok(0)
}

/// BOOLEAN RLE value payloads have an exact signed-i32 stream length prefix.
pub(super) fn boolean_rle<C: PhysicalControl>(
    bytes: &[u8],
    count: usize,
    work: &mut Work,
    control: &mut C,
) -> Result<(), C> {
    let prefix: [u8; 4] = bytes
        .get(..4)
        .ok_or(invalid("boolean-rle-length"))?
        .try_into()
        .map_err(|_| invalid("boolean-rle-length"))?;
    let length =
        usize::try_from(i32::from_le_bytes(prefix)).map_err(|_| invalid("boolean-rle-length"))?;
    if length != bytes.len() - 4 {
        return Err(invalid("boolean-rle-extent"));
    }
    hybrid(&bytes[4..], 1, count, work, control, |_, _| Ok(()))
}

pub(super) fn dictionary_indices<C: PhysicalControl>(
    bytes: &[u8],
    count: usize,
    entries: usize,
    lengths: &[usize],
    limits: &PhysicalLimits,
    work: &mut Work,
    control: &mut C,
) -> Result<usize, C> {
    let mut expanded = 0usize;
    walk_dictionary_indices(
        bytes,
        count,
        entries,
        |n| work.step(n, control),
        |_, index| {
            if !lengths.is_empty() {
                expanded = expanded
                    .checked_add(lengths[index as usize])
                    .ok_or(PhysicalError::Limit("expanded-binary"))?;
                if expanded > limits.max_expanded_binary_bytes {
                    return Err(PhysicalError::Limit("expanded-binary"));
                }
            }
            Ok(())
        },
    )
    .map_err(hybrid_error)?;
    control.checkpoint().map_err(PhysicalError::Interrupted)?;
    Ok(expanded)
}

#[cfg(test)]
#[path = "payload_tests.rs"]
mod tests;
