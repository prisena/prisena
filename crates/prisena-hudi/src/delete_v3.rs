//! Narrow borrowed declarations from one already-framed Delete/type1 content.
//! Exact v3 Avro datum grammar: no OCF, schema inference, Kryo, I/O, owned rows,
//! source authority, merge policy or original allocation/payment is supplied.
use crate::log_framing::{BlockType, Frame};
use std::{fmt, mem::size_of, ops::Range};

pub const MAX_CONTENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_DATUM_BYTES: usize = MAX_CONTENT_BYTES - 8;
pub const MAX_RECORDS: usize = 4096;
pub const MAX_ARRAY_BLOCKS: usize = 128;
pub const MAX_KEY_BYTES: usize = 256;
pub const MAX_PARTITION_BYTES: usize = 1024;
pub const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_DEPTH: usize = 5;
pub const MAX_WORK: usize = 64 * 1024 * 1024;

/// Per-call ceilings, all narrow-only, including zero. Caller-wide repeated
/// calls, original input backing, callback work and collected storage are extra.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub content_bytes: usize,
    pub datum_bytes: usize,
    pub records: usize,
    pub array_blocks: usize,
    pub key_bytes: usize,
    pub partition_bytes: usize,
    pub text_bytes: usize,
    pub depth: usize,
    pub work: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            content_bytes: MAX_CONTENT_BYTES,
            datum_bytes: MAX_DATUM_BYTES,
            records: MAX_RECORDS,
            array_blocks: MAX_ARRAY_BLOCKS,
            key_bytes: MAX_KEY_BYTES,
            partition_bytes: MAX_PARTITION_BYTES,
            text_bytes: MAX_TEXT_BYTES,
            depth: MAX_DEPTH,
            work: MAX_WORK,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        let m = Self::default();
        [
            (self.content_bytes, m.content_bytes),
            (self.datum_bytes, m.datum_bytes),
            (self.records, m.records),
            (self.array_blocks, m.array_blocks),
            (self.key_bytes, m.key_bytes),
            (self.partition_bytes, m.partition_bytes),
            (self.text_bytes, m.text_bytes),
            (self.depth, m.depth),
            (self.work, m.work),
        ]
        .into_iter()
        .all(|(n, cap)| n <= cap)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    ContentBytes,
    DatumBytes,
    Records,
    ArrayBlocks,
    KeyBytes,
    PartitionBytes,
    TextBytes,
    Depth,
    Work,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Truncated,
    NegativeDatumLength,
    DatumExtent,
    VarintOverflow,
    UnionIndex,
    IntRange,
    NegativeStringLength,
    Utf8,
    ArrayCount,
    ArrayBlockBytes,
    ArrayBlockExtent,
    TrailingDatum,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unsupported {
    BlockType,
    ContentVersion,
    OrderingWrapper,
    NonDefaultInt,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Policy,
    Limit {
        axis: Axis,
        offset: usize,
    },
    Invalid {
        failure: Failure,
        offset: usize,
    },
    Unsupported {
        field: Unsupported,
        value: i64,
        offset: usize,
    },
    Arithmetic {
        offset: usize,
    },
    Interrupted(E),
    Visitor(E),
}
impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Policy => write!(f, "Hudi Delete3 limits may only narrow"),
            Self::Limit { axis, offset } => {
                write!(f, "Hudi Delete3 {axis:?} limit at byte {offset}")
            }
            Self::Invalid { failure, offset } => {
                write!(f, "Invalid Hudi Delete3 {failure:?} at byte {offset}")
            }
            Self::Unsupported {
                field,
                value,
                offset,
            } => write!(
                f,
                "Unsupported Hudi Delete3 {field:?} {value} at byte {offset}"
            ),
            Self::Arithmetic { offset } => write!(f, "Hudi Delete3 arithmetic at byte {offset}"),
            Self::Interrupted(e) => write!(f, "Hudi Delete3 checkpoint interrupted: {e}"),
            Self::Visitor(e) => write!(f, "Hudi Delete3 visitor refused: {e}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(e) | Self::Visitor(e) => Some(e),
            _ => None,
        }
    }
}

/// Original framed-source offsets; input ranges are private and never rebuilt
/// from decoded text. A zero-length span still borrows the original input.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Span<'a> {
    offset: usize,
    bytes: &'a [u8],
}
impl<'a> Span<'a> {
    pub fn range(self) -> Range<usize> {
        self.offset..self.offset + self.bytes.len()
    }
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Text<'a> {
    value: &'a str,
    span: Span<'a>,
}
impl<'a> Text<'a> {
    pub fn value(self) -> &'a str {
        self.value
    }
    pub fn span(self) -> Span<'a> {
        self.span
    }
}
/// Null and the empty string stay distinct. Nullable identity is a schema
/// declaration; a future keyed merger must separately admit non-null identities.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NullableText<'a> {
    value: Option<Text<'a>>,
    wire: Span<'a>,
}
impl<'a> NullableText<'a> {
    pub fn value(self) -> Option<Text<'a>> {
        self.value
    }
    pub fn wire(self) -> Span<'a> {
        self.wire
    }
}
/// Preserve the encoded tag, especially genuine Long(0) versus Integer(0).
/// Null is NOT silently coerced here. These values select no merge behavior.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Ordering {
    Null,
    DefaultIntZero,
    Long(i64),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Declaration<'a> {
    frame_ordinal: usize,
    ordinal: usize,
    wire: Span<'a>,
    key: NullableText<'a>,
    partition: NullableText<'a>,
    ordering: Ordering,
    ordering_wire: Span<'a>,
}
impl<'a> Declaration<'a> {
    pub fn frame_ordinal(self) -> usize {
        self.frame_ordinal
    }
    pub fn ordinal(self) -> usize {
        self.ordinal
    }
    pub fn wire(self) -> Span<'a> {
        self.wire
    }
    pub fn key(self) -> NullableText<'a> {
        self.key
    }
    pub fn partition(self) -> NullableText<'a> {
        self.partition
    }
    pub fn ordering(self) -> Ordering {
        self.ordering
    }
    pub fn ordering_wire(self) -> Span<'a> {
        self.ordering_wire
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    pub requested_heap_bytes: usize,
    pub borrowed_content_bytes: usize,
    pub inline_declaration_bytes: usize,
    pub work_ceiling: usize,
}
/// Shape admission only, before parser construction. This module constructs no
/// heap storage. Slice length does NOT quote retained capacity/payment or stack.
pub fn storage_quote(
    content_bytes: usize,
    limits: Limits,
) -> Result<StorageQuote, Error<std::convert::Infallible>> {
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    if content_bytes > limits.content_bytes {
        return Err(Error::Limit {
            axis: Axis::ContentBytes,
            offset: 0,
        });
    }
    Ok(StorageQuote {
        requested_heap_bytes: 0,
        borrowed_content_bytes: content_bytes,
        inline_declaration_bytes: size_of::<Declaration<'static>>(),
        work_ceiling: limits.work,
    })
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Measurement {
    pub content_bytes: usize,
    pub datum_bytes: usize,
    pub records: usize,
    pub array_blocks: usize,
    pub text_bytes: usize,
    pub depth: usize,
    pub validation_work: usize,
    /// Exact successful validation + replay + dispatch, excluding caller work.
    pub visit_work: usize,
    pub charged_work: usize,
}
fn bound<E>(n: usize, cap: usize, axis: Axis, offset: usize) -> Result<(), Error<E>> {
    if n > cap {
        Err(Error::Limit { axis, offset })
    } else {
        Ok(())
    }
}
fn add<E>(a: usize, b: usize, offset: usize) -> Result<usize, Error<E>> {
    a.checked_add(b).ok_or(Error::Arithmetic { offset })
}
struct Meter<C> {
    used: usize,
    limit: usize,
    check: C,
}
impl<E, C: FnMut() -> Result<(), E>> Meter<C> {
    fn room(&self, n: usize, offset: usize) -> Result<(), Error<E>> {
        bound(add(self.used, n, offset)?, self.limit, Axis::Work, offset)
    }
    fn charge(&mut self, n: usize, offset: usize) -> Result<(), Error<E>> {
        self.room(n, offset)?;
        self.used += n;
        (self.check)().map_err(Error::Interrupted)
    }
}
struct Cursor<'a, 'm, C> {
    input: &'a [u8],
    base: usize,
    at: usize,
    end: usize,
    block_end: Option<usize>,
    frame: usize,
    limits: Limits,
    meter: &'m mut Meter<C>,
    stats: Measurement,
}
impl<'a, E, C: FnMut() -> Result<(), E>> Cursor<'a, '_, C> {
    fn abs(&self, at: usize) -> usize {
        self.base + at
    }
    fn invalid(&self, failure: Failure, at: usize) -> Error<E> {
        Error::Invalid {
            failure,
            offset: self.abs(at),
        }
    }
    fn span(&self, start: usize, end: usize) -> Span<'a> {
        Span {
            offset: self.abs(start),
            bytes: &self.input[start..end],
        }
    }
    fn depth(&mut self, n: usize) -> Result<(), Error<E>> {
        bound(n, self.limits.depth, Axis::Depth, self.abs(self.at))?;
        self.stats.depth = self.stats.depth.max(n);
        Ok(())
    }
    fn take(&mut self, n: usize) -> Result<Span<'a>, Error<E>> {
        let end = add(self.at, n, self.abs(self.at))?;
        if end > self.end {
            return Err(self.invalid(Failure::Truncated, self.at));
        }
        if self.block_end.is_some_and(|limit| end > limit) {
            return Err(self.invalid(Failure::ArrayBlockExtent, self.at));
        }
        self.meter
            .charge(add(n, 1, self.abs(self.at))?, self.abs(self.at))?;
        let span = self.span(self.at, end);
        self.at = end;
        Ok(span)
    }
    fn int32(&mut self) -> Result<i32, Error<E>> {
        let b = self.take(4)?.bytes();
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn long(&mut self) -> Result<i64, Error<E>> {
        let start = self.at;
        let mut value = 0u64;
        for index in 0..10 {
            let byte = self.take(1)?.bytes()[0];
            if index == 9 && byte > 1 {
                return Err(self.invalid(Failure::VarintOverflow, start));
            }
            value |= u64::from(byte & 0x7f) << (index * 7);
            if byte & 0x80 == 0 {
                return Ok(((value >> 1) as i64) ^ -((value & 1) as i64));
            }
        }
        Err(self.invalid(Failure::VarintOverflow, start))
    }
    fn avro_int(&mut self) -> Result<i32, Error<E>> {
        let start = self.at;
        let mut value = 0u32;
        for index in 0..5 {
            let byte = self.take(1)?.bytes()[0];
            if index == 4 && byte > 0x0f {
                return Err(self.invalid(Failure::IntRange, start));
            }
            value |= u32::from(byte & 0x7f) << (index * 7);
            if byte & 0x80 == 0 {
                return Ok(((value >> 1) as i32) ^ -((value & 1) as i32));
            }
        }
        Err(self.invalid(Failure::IntRange, start))
    }
    fn text(&mut self, cap: usize, axis: Axis) -> Result<NullableText<'a>, Error<E>> {
        self.depth(4)?;
        let start = self.at;
        let tag = self.long()?;
        let value = match tag {
            0 => None,
            1 => {
                let at = self.at;
                let length = self.long()?;
                let length = usize::try_from(length)
                    .map_err(|_| self.invalid(Failure::NegativeStringLength, at))?;
                bound(length, cap, axis, self.abs(at))?;
                let total = add(self.stats.text_bytes, length, self.abs(at))?;
                bound(total, self.limits.text_bytes, Axis::TextBytes, self.abs(at))?;
                let span = self.take(length)?;
                // Charge the full UTF-8 scan before calling it. One call <=1024B.
                self.meter.charge(length, self.abs(at))?;
                let value = std::str::from_utf8(span.bytes()).map_err(|e| {
                    self.invalid(Failure::Utf8, span.offset - self.base + e.valid_up_to())
                })?;
                self.stats.text_bytes = total;
                Some(Text { value, span })
            }
            _ => return Err(self.invalid(Failure::UnionIndex, start)),
        };
        Ok(NullableText {
            value,
            wire: self.span(start, self.at),
        })
    }
    fn ordering(&mut self) -> Result<(Ordering, Span<'a>), Error<E>> {
        self.depth(4)?;
        let start = self.at;
        let tag = self.long()?;
        let value = match tag {
            0 => Ordering::Null,
            2 => {
                self.depth(5)?;
                let at = self.at;
                let value = i64::from(self.avro_int()?);
                if value != 0 {
                    return Err(Error::Unsupported {
                        field: Unsupported::NonDefaultInt,
                        value,
                        offset: self.abs(at),
                    });
                }
                Ordering::DefaultIntZero
            }
            3 => {
                self.depth(5)?;
                Ordering::Long(self.long()?)
            }
            1 | 4..=12 => {
                return Err(Error::Unsupported {
                    field: Unsupported::OrderingWrapper,
                    value: tag,
                    offset: self.abs(start),
                });
            }
            _ => return Err(self.invalid(Failure::UnionIndex, start)),
        };
        Ok((value, self.span(start, self.at)))
    }
    fn walk(
        mut self,
        emit: bool,
        visitor: &mut impl FnMut(Declaration<'a>) -> Result<(), E>,
    ) -> Result<Measurement, Error<E>> {
        self.depth(1)?;
        let version = self.int32()?;
        if version != 3 {
            return Err(Error::Unsupported {
                field: Unsupported::ContentVersion,
                value: i64::from(version),
                offset: self.base,
            });
        }
        let length_at = self.at;
        let length = self.int32()?;
        let length = usize::try_from(length)
            .map_err(|_| self.invalid(Failure::NegativeDatumLength, length_at))?;
        bound(
            length,
            self.limits.datum_bytes,
            Axis::DatumBytes,
            self.abs(length_at),
        )?;
        if length != self.input.len() - self.at {
            return Err(self.invalid(Failure::DatumExtent, length_at));
        }
        self.stats.datum_bytes = length;
        self.depth(2)?;
        loop {
            let count_at = self.at;
            let signed = self.long()?;
            if signed == 0 {
                break;
            }
            let count = signed
                .checked_abs()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| self.invalid(Failure::ArrayCount, count_at))?;
            let records = add(self.stats.records, count, self.abs(count_at))?;
            bound(
                records,
                self.limits.records,
                Axis::Records,
                self.abs(count_at),
            )?;
            let blocks = add(self.stats.array_blocks, 1, self.abs(count_at))?;
            bound(
                blocks,
                self.limits.array_blocks,
                Axis::ArrayBlocks,
                self.abs(count_at),
            )?;
            self.stats.array_blocks = blocks;
            let block_end = if signed < 0 {
                let at = self.at;
                let size = self.long()?;
                let size = usize::try_from(size)
                    .map_err(|_| self.invalid(Failure::ArrayBlockBytes, at))?;
                let end = add(self.at, size, self.abs(at))?;
                if end > self.end {
                    return Err(self.invalid(Failure::ArrayBlockExtent, at));
                }
                Some(end)
            } else {
                None
            };
            self.block_end = block_end;
            for _ in 0..count {
                self.depth(3)?;
                self.meter.charge(1, self.abs(self.at))?;
                let start = self.at;
                let key = self.text(self.limits.key_bytes, Axis::KeyBytes)?;
                let partition = self.text(self.limits.partition_bytes, Axis::PartitionBytes)?;
                let (ordering, ordering_wire) = self.ordering()?;
                let declaration = Declaration {
                    frame_ordinal: self.frame,
                    ordinal: self.stats.records,
                    wire: self.span(start, self.at),
                    key,
                    partition,
                    ordering,
                    ordering_wire,
                };
                self.stats.records += 1;
                if emit {
                    self.meter.charge(1, self.abs(start))?;
                    visitor(declaration).map_err(Error::Visitor)?;
                }
            }
            if block_end.is_some_and(|end| self.at != end) {
                return Err(self.invalid(Failure::ArrayBlockExtent, self.at));
            }
            self.block_end = None;
        }
        if self.at != self.end {
            return Err(self.invalid(Failure::TrailingDatum, self.at));
        }
        Ok(self.stats)
    }
}
fn initial<'a, E, C: FnMut() -> Result<(), E>>(
    frame: Frame<'a>,
    limits: Limits,
    meter: &mut Meter<C>,
    emit: bool,
    visitor: &mut impl FnMut(Declaration<'a>) -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    let input = frame.content();
    let range = input.range();
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    bound(
        input.bytes().len(),
        limits.content_bytes,
        Axis::ContentBytes,
        range.start,
    )?;
    if frame.block_type() != BlockType::Delete {
        return Err(Error::Unsupported {
            field: Unsupported::BlockType,
            value: i64::from(frame.block_type() as u32),
            offset: frame.wire().range().start,
        });
    }
    range
        .start
        .checked_add(input.bytes().len())
        .ok_or(Error::Arithmetic {
            offset: range.start,
        })?;
    let stats = Measurement {
        content_bytes: input.bytes().len(),
        ..Measurement::default()
    };
    Cursor {
        input: input.bytes(),
        base: range.start,
        at: 0,
        end: input.bytes().len(),
        block_end: None,
        frame: frame.ordinal(),
        limits,
        meter,
        stats,
    }
    .walk(emit, visitor)
}
/// Full-content validation with no caller declaration callbacks. Quotes exact
/// successful replay work; no record array, strings, schema or index is built.
pub fn measure<E>(
    frame: Frame<'_>,
    limits: Limits,
    check: impl FnMut() -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    let mut meter = Meter {
        used: 0,
        limit: limits.work,
        check,
    };
    let mut stats = initial(frame, limits, &mut meter, false, &mut |_| Ok(()))?;
    stats.validation_work = meter.used;
    stats.visit_work = add(
        add(meter.used, meter.used, frame.content().range().start)?,
        stats.records,
        frame.content().range().start,
    )?;
    stats.charged_work = meter.used;
    Ok(stats)
}
/// Validate the COMPLETE datum first, then admit all measured replay/dispatch
/// work BEFORE replay and its first callback. Input remains immutable/borrowed.
/// A checkpoint/visitor failure moves original E unchanged; caller must discard
/// any partial collection and must not publish a prefix as a complete deletion.
pub fn visit<'a, E>(
    frame: Frame<'a>,
    limits: Limits,
    check: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(Declaration<'a>) -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    let mut meter = Meter {
        used: 0,
        limit: limits.work,
        check,
    };
    let mut stats = initial(frame, limits, &mut meter, false, &mut |_| Ok(()))?;
    let validation = meter.used;
    let replay = add(validation, stats.records, frame.content().range().start)?;
    meter.room(replay, frame.content().range().start)?;
    initial(frame, limits, &mut meter, true, &mut visitor)?;
    stats.validation_work = validation;
    stats.visit_work = meter.used;
    stats.charged_work = meter.used;
    Ok(stats)
}
#[cfg(test)]
#[path = "delete_v3_tests.rs"]
mod tests;
