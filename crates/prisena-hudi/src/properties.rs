use std::mem::size_of;
use std::ops::Range;

use crate::{
    LimitAxis, PropertiesError, PropertiesInspection, PropertiesLimits, PropertiesStats,
    PropertiesStorageQuote, PropertyOccurrence,
};

const CHECKPOINT_STEPS: u64 = 256;

#[derive(Clone, Copy)]
pub(super) struct SourceByte {
    byte: u8,
    offset: usize,
}

pub(super) fn storage_quote<E>(
    input_bytes: usize,
    limits: &PropertiesLimits,
) -> Result<PropertiesStorageQuote, PropertiesError<E>> {
    if !limits.valid() {
        return Err(PropertiesError::InvalidLimits);
    }
    if input_bytes > limits.max_input_bytes {
        return Err(PropertiesError::Limit(LimitAxis::InputBytes));
    }
    let logical_scratch_bytes = input_bytes
        .checked_mul(size_of::<SourceByte>())
        .ok_or(PropertiesError::Allocation)?;
    let occurrence_slots_bytes = limits
        .max_occurrences
        .min(input_bytes)
        .checked_mul(size_of::<PropertyOccurrence>())
        .ok_or(PropertiesError::Allocation)?;
    // A Latin-1 byte expands to at most two UTF-8 bytes. A six-source-byte
    // Unicode escape emits at most three, or a twelve-byte surrogate pair
    // emits four. Other escapes and continuation removal cannot increase that
    // two-per-source-byte bound. Occurrences never reuse source token bytes.
    let decoded_strings_bytes = input_bytes
        .checked_mul(2)
        .ok_or(PropertiesError::Allocation)?
        .min(limits.max_decoded_bytes);
    let inspection_shell_bytes = size_of::<PropertiesInspection>();
    let peak_requested_bytes = logical_scratch_bytes
        .checked_add(occurrence_slots_bytes)
        .and_then(|sum| sum.checked_add(decoded_strings_bytes))
        .and_then(|sum| sum.checked_add(inspection_shell_bytes))
        .ok_or(PropertiesError::Allocation)?;
    Ok(PropertiesStorageQuote {
        logical_scratch_bytes,
        occurrence_slots_bytes,
        decoded_strings_bytes,
        inspection_shell_bytes,
        peak_requested_bytes,
    })
}

struct Meter<F> {
    checkpoint: F,
    steps: u64,
    maximum: u64,
}

impl<E, F: FnMut() -> Result<(), E>> Meter<F> {
    fn check(&mut self) -> Result<(), PropertiesError<E>> {
        (self.checkpoint)().map_err(PropertiesError::Interrupted)
    }

    fn step(&mut self) -> Result<(), PropertiesError<E>> {
        if self.steps == self.maximum {
            return Err(PropertiesError::Limit(LimitAxis::WorkSteps));
        }
        self.steps += 1;
        if self.steps.is_multiple_of(CHECKPOINT_STEPS) {
            self.check()?;
        }
        Ok(())
    }
}

fn whitespace(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t' | b'\x0c')
}

struct Lines<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl Lines<'_> {
    fn consume<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        meter: &mut Meter<F>,
    ) -> Result<SourceByte, PropertiesError<E>> {
        // Every caller first checks that this offset is in bounds.
        meter.step()?;
        let byte = self
            .bytes
            .get(self.offset)
            .copied()
            .ok_or(PropertiesError::Allocation)?;
        let value = SourceByte {
            byte,
            offset: self.offset,
        };
        self.offset += 1;
        Ok(value)
    }

    fn terminator<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        meter: &mut Meter<F>,
    ) -> Result<(), PropertiesError<E>> {
        let first = self.consume(meter)?.byte;
        if first == b'\r' && self.bytes.get(self.offset) == Some(&b'\n') {
            self.consume(meter)?;
        }
        Ok(())
    }

    fn next<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        logical: &mut Vec<SourceByte>,
        meter: &mut Meter<F>,
    ) -> Result<Option<Range<usize>>, PropertiesError<E>> {
        logical.clear();
        let mut start = self.offset;
        loop {
            while self
                .bytes
                .get(self.offset)
                .is_some_and(|byte| whitespace(*byte))
            {
                self.consume(meter)?;
            }
            if self.offset == self.bytes.len() {
                return Ok((!logical.is_empty()).then_some(start..self.offset));
            }
            // A marker on a continuation is data when a prior segment already
            // contributed content. Empty continued segments still allow comments.
            if logical.is_empty()
                && self
                    .bytes
                    .get(self.offset)
                    .is_some_and(|byte| matches!(byte, b'#' | b'!'))
            {
                while self
                    .bytes
                    .get(self.offset)
                    .is_some_and(|byte| !matches!(byte, b'\r' | b'\n'))
                {
                    self.consume(meter)?;
                }
                if self.offset < self.bytes.len() {
                    self.terminator(meter)?;
                }
                start = self.offset;
                continue;
            }
            let mut odd_slashes = false;
            while self
                .bytes
                .get(self.offset)
                .is_some_and(|byte| !matches!(byte, b'\r' | b'\n'))
            {
                let source = self.consume(meter)?;
                odd_slashes = source.byte == b'\\' && !odd_slashes;
                if logical.len() == logical.capacity() {
                    return Err(PropertiesError::Allocation);
                }
                logical.push(source);
            }
            let end = self.offset;
            if self.offset == self.bytes.len() {
                if odd_slashes {
                    logical.pop();
                }
                return Ok(Some(start..end));
            }
            let final_crlf = self.bytes.get(self.offset) == Some(&b'\r')
                && self.bytes.get(self.offset + 1) == Some(&b'\n');
            self.terminator(meter)?;
            if logical.is_empty() {
                start = self.offset;
                continue;
            }
            if odd_slashes {
                logical.pop();
                // Java drops an odd final backslash even when EOL reaches EOF;
                // this can produce the empty-key/empty-value occurrence.
                if self.offset == self.bytes.len() {
                    // With CRLF, Java consumes the LF as continuation before
                    // discovering EOF; a now-empty logical line is omitted.
                    if logical.is_empty() && final_crlf {
                        return Ok(None);
                    }
                    return Ok(Some(start..end));
                }
                continue;
            }
            return Ok(Some(start..end));
        }
    }
}

fn split<E, F: FnMut() -> Result<(), E>>(
    logical: &[SourceByte],
    meter: &mut Meter<F>,
) -> Result<(usize, usize), PropertiesError<E>> {
    let mut key_end = 0;
    let mut value_start = logical.len();
    let mut escaped = false;
    let mut separated = false;
    while let Some(source) = logical.get(key_end) {
        meter.step()?;
        if !escaped && (whitespace(source.byte) || matches!(source.byte, b'=' | b':')) {
            value_start = key_end + 1;
            separated = matches!(source.byte, b'=' | b':');
            break;
        }
        escaped = source.byte == b'\\' && !escaped;
        key_end += 1;
    }
    while let Some(source) = logical.get(value_start) {
        meter.step()?;
        if !whitespace(source.byte) {
            if separated || !matches!(source.byte, b'=' | b':') {
                break;
            }
            separated = true;
        }
        value_start += 1;
    }
    Ok((key_end, value_start))
}

struct Decoder<'a> {
    token: &'a [SourceByte],
    offset: usize,
}

impl Decoder<'_> {
    fn unit<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        meter: &mut Meter<F>,
    ) -> Result<Option<(u16, usize)>, PropertiesError<E>> {
        let Some(source) = self.token.get(self.offset).copied() else {
            return Ok(None);
        };
        meter.step()?;
        self.offset += 1;
        if source.byte != b'\\' {
            return Ok(Some((u16::from(source.byte), source.offset)));
        }
        let escaped = self
            .token
            .get(self.offset)
            .ok_or(PropertiesError::MalformedUnicode {
                offset: source.offset,
            })?;
        meter.step()?;
        self.offset += 1;
        let unit = match escaped.byte {
            b't' => u16::from(b'\t'),
            b'r' => u16::from(b'\r'),
            b'n' => u16::from(b'\n'),
            b'f' => u16::from(b'\x0c'),
            b'u' => {
                let mut value = 0_u16;
                for _ in 0..4 {
                    let digit =
                        self.token
                            .get(self.offset)
                            .ok_or(PropertiesError::MalformedUnicode {
                                offset: source.offset,
                            })?;
                    meter.step()?;
                    self.offset += 1;
                    let nibble = match digit.byte {
                        b'0'..=b'9' => digit.byte - b'0',
                        b'a'..=b'f' => digit.byte - b'a' + 10,
                        b'A'..=b'F' => digit.byte - b'A' + 10,
                        _ => {
                            return Err(PropertiesError::MalformedUnicode {
                                offset: source.offset,
                            });
                        }
                    };
                    value = (value << 4) | u16::from(nibble);
                }
                value
            }
            byte => u16::from(byte),
        };
        Ok(Some((unit, source.offset)))
    }

    fn scalar<E, F: FnMut() -> Result<(), E>>(
        &mut self,
        meter: &mut Meter<F>,
    ) -> Result<Option<char>, PropertiesError<E>> {
        let Some((first, offset)) = self.unit(meter)? else {
            return Ok(None);
        };
        let scalar = match first {
            0xd800..=0xdbff => {
                let Some((second @ 0xdc00..=0xdfff, _)) = self.unit(meter)? else {
                    return Err(PropertiesError::UnpairedSurrogate { offset });
                };
                0x1_0000 + ((u32::from(first) - 0xd800) << 10) + u32::from(second) - 0xdc00
            }
            0xdc00..=0xdfff => return Err(PropertiesError::UnpairedSurrogate { offset }),
            _ => u32::from(first),
        };
        char::from_u32(scalar)
            .map(Some)
            .ok_or(PropertiesError::UnpairedSurrogate { offset })
    }
}

fn measured<E, F: FnMut() -> Result<(), E>>(
    token: &[SourceByte],
    maximum: usize,
    axis: LimitAxis,
    meter: &mut Meter<F>,
) -> Result<(usize, Option<usize>), PropertiesError<E>> {
    let mut decoder = Decoder { token, offset: 0 };
    let mut length = 0_usize;
    let mut unpaired = None;
    loop {
        let scalar = match decoder.scalar(meter) {
            Ok(Some(scalar)) => scalar,
            Ok(None) => break,
            Err(PropertiesError::UnpairedSurrogate { offset }) => {
                // Complete escape-syntax validation before the scalar-only
                // policy refuses this occurrence. A malformed Unicode escape
                // in the same key/value pair remains a syntax error.
                unpaired.get_or_insert(offset);
                continue;
            }
            Err(error) => return Err(error),
        };
        length = length
            .checked_add(scalar.len_utf8())
            .ok_or(PropertiesError::Limit(axis))?;
        if length > maximum {
            return Err(PropertiesError::Limit(axis));
        }
    }
    Ok((length, unpaired))
}

fn decoded<E, F: FnMut() -> Result<(), E>>(
    token: &[SourceByte],
    length: usize,
    meter: &mut Meter<F>,
) -> Result<String, PropertiesError<E>> {
    let mut result = String::new();
    result
        .try_reserve_exact(length)
        .map_err(|_| PropertiesError::Allocation)?;
    let mut decoder = Decoder { token, offset: 0 };
    while let Some(scalar) = decoder.scalar(meter)? {
        if scalar.len_utf8() > length.saturating_sub(result.len()) {
            return Err(PropertiesError::Allocation);
        }
        result.push(scalar);
    }
    Ok(result)
}

pub(super) fn inspect<E>(
    bytes: &[u8],
    limits: &PropertiesLimits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<PropertiesInspection, PropertiesError<E>> {
    let mut meter = Meter {
        checkpoint,
        steps: 0,
        maximum: limits.max_work_steps,
    };
    meter.check()?;
    let _prior_requested_storage = storage_quote::<E>(bytes.len(), limits)?;
    // The reusable source-offset scratch reserves at most one slot per input
    // byte. Output slots reserve at most the smaller input/count allowance.
    // These are finite Rust buffer requests, not an allocator/RSS/C guarantee.
    let mut logical = Vec::new();
    logical
        .try_reserve_exact(bytes.len())
        .map_err(|_| PropertiesError::Allocation)?;
    let mut occurrences = Vec::new();
    occurrences
        .try_reserve_exact(limits.max_occurrences.min(bytes.len()))
        .map_err(|_| PropertiesError::Allocation)?;
    let mut lines = Lines { bytes, offset: 0 };
    let mut decoded_bytes = 0_usize;
    while let Some(source_range) = lines.next(&mut logical, &mut meter)? {
        if occurrences.len() == limits.max_occurrences {
            return Err(PropertiesError::Limit(LimitAxis::Occurrences));
        }
        let (key_end, value_start) = split(&logical, &mut meter)?;
        let key_token = &logical[..key_end];
        let value_token = &logical[value_start..];
        let (key_bytes, key_unpaired) = measured(
            key_token,
            limits.max_key_bytes,
            LimitAxis::KeyBytes,
            &mut meter,
        )?;
        let (value_bytes, value_unpaired) = measured(
            value_token,
            limits.max_value_bytes,
            LimitAxis::ValueBytes,
            &mut meter,
        )?;
        if let Some(offset) = key_unpaired.or(value_unpaired) {
            return Err(PropertiesError::UnpairedSurrogate { offset });
        }
        decoded_bytes = decoded_bytes
            .checked_add(key_bytes)
            .and_then(|sum| sum.checked_add(value_bytes))
            .filter(|sum| *sum <= limits.max_decoded_bytes)
            .ok_or(PropertiesError::Limit(LimitAxis::DecodedBytes))?;
        let key = decoded(key_token, key_bytes, &mut meter)?;
        let value = decoded(value_token, value_bytes, &mut meter)?;
        if occurrences.len() == occurrences.capacity() {
            return Err(PropertiesError::Allocation);
        }
        occurrences.push(PropertyOccurrence {
            key,
            value,
            source_range,
        });
    }
    meter.check()?;
    let stats = PropertiesStats {
        input_bytes: bytes.len(),
        occurrences: occurrences.len(),
        decoded_bytes,
        work_steps: meter.steps,
    };
    Ok(PropertiesInspection { occurrences, stats })
}
