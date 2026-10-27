//! Bounded Hudi format-1 framing declarations over immutable caller bytes.
//!
//! No payload decoding, instant visibility, I/O, owned index, source/payment
//! authority or snapshot validity is supplied. `visit` validates the entire
//! source through exact EOF before its first caller frame, then replays the SAME
//! grammar under the SAME work meter. All returned spans/text borrow input.
use std::{fmt, mem::size_of, ops::Range};

pub const MAX_INPUT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_BLOCKS: usize = 128;
pub const MAX_HEADER_ENTRIES: usize = 9;
pub const MAX_TOTAL_HEADER_ENTRIES: usize = 1024;
pub const MAX_HEADER_BYTES: usize = 64 * 1024;
pub const MAX_TOTAL_HEADER_BYTES: usize = 128 * 1024;
pub const MAX_VALUE_BYTES: usize = 32 * 1024;
pub const MAX_CONTENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_DEPTH: usize = 3;
pub const MAX_WORK_STEPS: usize = 4 * 1024 * 1024;
const MAGIC: &[u8; 6] = b"#HUDI#";
const QUANTUM: usize = 1024;

/// Each axis may only narrow, including to zero. These are PER CALL bounds;
/// caller-wide attempted-file work, input storage and callback work are separate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub input_bytes: usize,
    pub blocks: usize,
    pub header_entries: usize,
    pub total_header_entries: usize,
    /// Original serialized header bytes, including count/ordinals/lengths.
    pub header_bytes: usize,
    pub total_header_bytes: usize,
    pub value_bytes: usize,
    /// Sum of disjoint opaque content spans. No record spans are decoded here.
    pub content_bytes: usize,
    /// Frame=1, metadata map=2, header entry=3. There is no recursion.
    pub depth: usize,
    pub work_steps: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            input_bytes: MAX_INPUT_BYTES,
            blocks: MAX_BLOCKS,
            header_entries: MAX_HEADER_ENTRIES,
            total_header_entries: MAX_TOTAL_HEADER_ENTRIES,
            header_bytes: MAX_HEADER_BYTES,
            total_header_bytes: MAX_TOTAL_HEADER_BYTES,
            value_bytes: MAX_VALUE_BYTES,
            content_bytes: MAX_CONTENT_BYTES,
            depth: MAX_DEPTH,
            work_steps: MAX_WORK_STEPS,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        let cap = Self::default();
        [
            (self.input_bytes, cap.input_bytes),
            (self.blocks, cap.blocks),
            (self.header_entries, cap.header_entries),
            (self.total_header_entries, cap.total_header_entries),
            (self.header_bytes, cap.header_bytes),
            (self.total_header_bytes, cap.total_header_bytes),
            (self.value_bytes, cap.value_bytes),
            (self.content_bytes, cap.content_bytes),
            (self.depth, cap.depth),
            (self.work_steps, cap.work_steps),
        ]
        .into_iter()
        .all(|(value, maximum)| value <= maximum)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuoteError {
    Policy,
    InputBytes,
}
/// No heap constructor exists in this module. Inline sizes are informative
/// Rust type extents, NOT allocator, original-payment, stack/RSS or source proofs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    pub requested_heap_bytes: usize,
    /// Logical slice length only; a slice may retain a larger caller allocation.
    /// This neither quotes that backing capacity nor pays for it.
    pub borrowed_input_bytes: usize,
    pub inline_frame_bytes: usize,
    pub per_call_work_ceiling: usize,
}
pub fn storage_quote(input_bytes: usize, limits: &Limits) -> Result<StorageQuote, QuoteError> {
    if !limits.narrow() {
        return Err(QuoteError::Policy);
    }
    if input_bytes > limits.input_bytes {
        return Err(QuoteError::InputBytes);
    }
    Ok(StorageQuote {
        requested_heap_bytes: 0,
        borrowed_input_bytes: input_bytes,
        inline_frame_bytes: size_of::<Frame<'static>>(),
        per_call_work_ceiling: limits.work_steps,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    Blocks,
    HeaderEntries,
    TotalHeaderEntries,
    HeaderBytes,
    TotalHeaderBytes,
    ValueBytes,
    ContentBytes,
    Depth,
    Work,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Truncated,
    Magic,
    BlockLength,
    ContentExtent,
    HeaderUtf8,
    DuplicateHeader,
    ReverseLength,
    BlockEnd,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unsupported {
    Format,
    BlockType,
    HeaderKey,
    FooterEntries,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Quote(QuoteError),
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
        value: u64,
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
            Self::Quote(e) => write!(f, "Hudi log framing quote refused: {e:?}"),
            Self::Limit { axis, offset } => write!(f, "Hudi log {axis:?} limit at byte {offset}"),
            Self::Invalid { failure, offset } => {
                write!(f, "Invalid Hudi framing {failure:?} at byte {offset}")
            }
            Self::Unsupported {
                field,
                value,
                offset,
            } => write!(
                f,
                "Unsupported Hudi framing {field:?} {value} at byte {offset}"
            ),
            Self::Arithmetic { offset } => write!(f, "Hudi framing arithmetic at byte {offset}"),
            Self::Interrupted(e) => write!(f, "Hudi framing checkpoint interrupted: {e}"),
            Self::Visitor(e) => write!(f, "Hudi framing visitor refused: {e}"),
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

/// Known ordinals are DECLARATIONS, including Corrupted. None is row admission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum BlockType {
    Command = 0,
    Delete = 1,
    Corrupted = 2,
    AvroData = 3,
    HFileData = 4,
    ParquetData = 5,
    CdcData = 6,
}
impl BlockType {
    fn parse(value: u32) -> Option<Self> {
        Some(match value {
            0 => Self::Command,
            1 => Self::Delete,
            2 => Self::Corrupted,
            3 => Self::AvroData,
            4 => Self::HFileData,
            5 => Self::ParquetData,
            6 => Self::CdcData,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum HeaderKey {
    InstantTime = 0,
    TargetInstantTime = 1,
    Schema = 2,
    CommandType = 3,
    CompactedBlockTimes = 4,
    RecordPositions = 5,
    BlockIdentifier = 6,
    IsPartial = 7,
    BaseInstantForPositions = 8,
}
impl HeaderKey {
    fn parse(value: u32) -> Option<Self> {
        Some(match value {
            0 => Self::InstantTime,
            1 => Self::TargetInstantTime,
            2 => Self::Schema,
            3 => Self::CommandType,
            4 => Self::CompactedBlockTimes,
            5 => Self::RecordPositions,
            6 => Self::BlockIdentifier,
            7 => Self::IsPartial,
            8 => Self::BaseInstantForPositions,
            _ => return None,
        })
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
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
impl fmt::Debug for Span<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Span")
            .field("range", &self.range())
            .finish()
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header<'a> {
    key: HeaderKey,
    wire: Span<'a>,
    value: Span<'a>,
    text: &'a str,
}
impl<'a> Header<'a> {
    const EMPTY: Self = Self {
        key: HeaderKey::InstantTime,
        wire: Span {
            offset: 0,
            bytes: &[],
        },
        value: Span {
            offset: 0,
            bytes: &[],
        },
        text: "",
    };
    pub fn key(self) -> HeaderKey {
        self.key
    }
    pub fn wire(self) -> Span<'a> {
        self.wire
    }
    pub fn value(self) -> Span<'a> {
        self.value
    }
    pub fn text(self) -> &'a str {
        self.text
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame<'a> {
    ordinal: usize,
    kind: BlockType,
    wire: Span<'a>,
    header_wire: Span<'a>,
    content: Span<'a>,
    footer_wire: Span<'a>,
    headers: [Header<'a>; MAX_HEADER_ENTRIES],
    header_count: usize,
}
impl<'a> Frame<'a> {
    pub fn ordinal(self) -> usize {
        self.ordinal
    }
    pub fn block_type(self) -> BlockType {
        self.kind
    }
    pub fn wire(self) -> Span<'a> {
        self.wire
    }
    pub fn header_wire(self) -> Span<'a> {
        self.header_wire
    }
    pub fn content(self) -> Span<'a> {
        self.content
    }
    pub fn footer_wire(self) -> Span<'a> {
        self.footer_wire
    }
    pub fn headers(&self) -> impl ExactSizeIterator<Item = Header<'a>> + '_ {
        self.headers[..self.header_count].iter().copied()
    }
    pub fn header(&self, key: HeaderKey) -> Option<Header<'a>> {
        self.headers().find(|entry| entry.key == key)
    }
}
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
pub struct Measurement {
    pub input_bytes: usize,
    pub blocks: usize,
    pub header_entries: usize,
    pub header_bytes: usize,
    pub content_bytes: usize,
    pub depth: usize,
    pub validation_work_steps: usize,
    /// Exact successful two-pass parser/dispatch work, excluding caller visitor.
    pub visit_work_steps: usize,
    /// Actually charged work for this successful measure OR visit call.
    pub work_steps: usize,
}

fn bound<E>(value: usize, cap: usize, axis: Axis, offset: usize) -> Result<(), Error<E>> {
    if value > cap {
        Err(Error::Limit { axis, offset })
    } else {
        Ok(())
    }
}
fn add<E>(a: usize, b: usize, offset: usize) -> Result<usize, Error<E>> {
    a.checked_add(b).ok_or(Error::Arithmetic { offset })
}
fn count32<E>(value: u32, offset: usize) -> Result<usize, Error<E>> {
    usize::try_from(value).map_err(|_| Error::Arithmetic { offset })
}
struct Meter<'u, C> {
    used: usize,
    limit: usize,
    check: C,
    report: Option<&'u std::cell::Cell<usize>>,
}
impl<E, C: FnMut() -> Result<(), E>> Meter<'_, C> {
    fn checkpoint(&mut self) -> Result<(), Error<E>> {
        (self.check)().map_err(Error::Interrupted)
    }
    fn admit(&self, more: usize, offset: usize) -> Result<(), Error<E>> {
        bound(
            add(self.used, more, offset)?,
            self.limit,
            Axis::Work,
            offset,
        )
    }
    fn step(&mut self, mut units: usize, offset: usize) -> Result<(), Error<E>> {
        self.admit(units, offset)?;
        while units != 0 {
            let next = units.min(QUANTUM);
            self.checkpoint()?;
            self.used += next;
            if let Some(report) = self.report {
                report.set(self.used);
            }
            units -= next;
        }
        Ok(())
    }
}
// One wire grammar, two closed transports. Neither trait is a public source
// constructor or grant; whole bytes and metadata ranges never share Frame types.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct WireSpan {
    start: usize,
    end: usize,
}
impl WireSpan {
    fn range(self) -> Range<usize> {
        self.start..self.end
    }
}
#[derive(Clone, Copy)]
struct FrameLayout {
    ordinal: usize,
    kind: BlockType,
    wire: WireSpan,
    header_wire: WireSpan,
    content: WireSpan,
    footer_wire: WireSpan,
    header_count: usize,
}
trait WireInput<E> {
    type Header: Copy;
    type Frame: Copy;
    fn length(&self) -> usize;
    fn empty_header() -> Self::Header;
    fn fixed<const N: usize>(&mut self, span: WireSpan) -> Result<[u8; N], Error<E>>;
    fn header(
        &mut self,
        key: HeaderKey,
        wire: WireSpan,
        value: WireSpan,
    ) -> Result<Self::Header, Error<E>>;
    fn frame(
        &self,
        layout: FrameLayout,
        headers: [Self::Header; MAX_HEADER_ENTRIES],
    ) -> Result<Self::Frame, Error<E>>;
    fn begin_frame(&mut self, _: usize) -> Result<(), Error<E>> {
        Ok(())
    }
    fn header_count(&mut self, _: usize, _: usize) -> Result<(), Error<E>> {
        Ok(())
    }
    fn header_bytes(&mut self, _: usize, _: usize) -> Result<(), Error<E>> {
        Ok(())
    }
    fn content_bytes(&mut self, _: usize, _: usize) -> Result<(), Error<E>> {
        Ok(())
    }
}
fn header_text<E>(bytes: &[u8], offset: usize) -> Result<&str, Error<E>> {
    // Same precharged <=32KiB atomic UTF-8 validation in both transports.
    std::str::from_utf8(bytes).map_err(|e| Error::Invalid {
        failure: Failure::HeaderUtf8,
        offset: offset + e.valid_up_to(),
    })
}
struct Whole<'a>(&'a [u8]);
impl<'a> Whole<'a> {
    fn span<E>(&self, span: WireSpan) -> Result<Span<'a>, Error<E>> {
        let bytes = self.0.get(span.range()).ok_or(Error::Invalid {
            failure: Failure::Truncated,
            offset: span.start,
        })?;
        Ok(Span {
            offset: span.start,
            bytes,
        })
    }
}
impl<'a, E> WireInput<E> for Whole<'a> {
    type Header = Header<'a>;
    type Frame = Frame<'a>;
    fn length(&self) -> usize {
        self.0.len()
    }
    fn empty_header() -> Self::Header {
        Header::EMPTY
    }
    fn fixed<const N: usize>(&mut self, span: WireSpan) -> Result<[u8; N], Error<E>> {
        let mut value = [0; N];
        value.copy_from_slice(self.span(span)?.bytes());
        Ok(value)
    }
    fn header(
        &mut self,
        key: HeaderKey,
        wire: WireSpan,
        value: WireSpan,
    ) -> Result<Self::Header, Error<E>> {
        let value = self.span(value)?;
        let text = header_text(value.bytes(), value.offset)?;
        Ok(Header {
            key,
            wire: self.span(wire)?,
            value,
            text,
        })
    }
    fn frame(
        &self,
        layout: FrameLayout,
        headers: [Self::Header; MAX_HEADER_ENTRIES],
    ) -> Result<Self::Frame, Error<E>> {
        Ok(Frame {
            ordinal: layout.ordinal,
            kind: layout.kind,
            wire: self.span(layout.wire)?,
            header_wire: self.span(layout.header_wire)?,
            content: self.span(layout.content)?,
            footer_wire: self.span(layout.footer_wire)?,
            headers,
            header_count: layout.header_count,
        })
    }
}
struct Parser<'u, 'l, 'm, C, I> {
    input: I,
    limits: &'l Limits,
    meter: &'m mut Meter<'u, C>,
    at: usize,
    end: usize,
    stats: Measurement,
}
impl<E, C: FnMut() -> Result<(), E>, I: WireInput<E>> Parser<'_, '_, '_, C, I> {
    fn depth(&mut self, depth: usize) -> Result<(), Error<E>> {
        bound(depth, self.limits.depth, Axis::Depth, self.at)?;
        self.stats.depth = self.stats.depth.max(depth);
        Ok(())
    }
    fn take(&mut self, count: usize) -> Result<WireSpan, Error<E>> {
        let start = self.at;
        let end = add(start, count, start)?;
        if end > self.end {
            return Err(Error::Invalid {
                failure: Failure::Truncated,
                offset: start,
            });
        }
        self.meter.step(add(count, 1, start)?, start)?;
        self.at = end;
        Ok(WireSpan { start, end })
    }
    fn number<const N: usize>(&mut self) -> Result<[u8; N], Error<E>> {
        let span = self.take(N)?;
        self.input.fixed(span)
    }
    fn u32(&mut self) -> Result<u32, Error<E>> {
        Ok(u32::from_be_bytes(self.number()?))
    }
    fn u64(&mut self) -> Result<u64, Error<E>> {
        Ok(u64::from_be_bytes(self.number()?))
    }
    fn header_take(&mut self, start: usize, count: usize) -> Result<WireSpan, Error<E>> {
        let size = add(self.at - start, count, self.at)?;
        let total = add(self.stats.header_bytes, count, self.at)?;
        bound(size, self.limits.header_bytes, Axis::HeaderBytes, self.at)?;
        bound(
            total,
            self.limits.total_header_bytes,
            Axis::TotalHeaderBytes,
            self.at,
        )?;
        self.input.header_bytes(count, self.at)?;
        let value = self.take(count)?;
        self.stats.header_bytes = total;
        Ok(value)
    }
    fn header_u32(&mut self, start: usize) -> Result<u32, Error<E>> {
        let span = self.header_take(start, 4)?;
        Ok(u32::from_be_bytes(self.input.fixed(span)?))
    }
    fn frame(&mut self) -> Result<I::Frame, Error<E>> {
        let start = self.at;
        self.depth(1)?;
        bound(
            add(self.stats.blocks, 1, start)?,
            self.limits.blocks,
            Axis::Blocks,
            start,
        )?;
        self.input.begin_frame(start)?;
        if &self.number::<6>()? != MAGIC {
            return Err(Error::Invalid {
                failure: Failure::Magic,
                offset: start,
            });
        }
        let length_offset = self.at;
        let length = self.u64()?;
        if length < 32 {
            return Err(Error::Invalid {
                failure: Failure::BlockLength,
                offset: length_offset,
            });
        }
        let length_usize = usize::try_from(length).map_err(|_| Error::Arithmetic {
            offset: length_offset,
        })?;
        let end = add(self.at, length_usize, length_offset)?;
        if end > self.input.length() {
            return Err(Error::Invalid {
                failure: Failure::BlockLength,
                offset: length_offset,
            });
        }
        self.end = end;
        let format_offset = self.at;
        let format = self.u32()?;
        if format != 1 {
            return Err(Error::Unsupported {
                field: Unsupported::Format,
                value: u64::from(format),
                offset: format_offset,
            });
        }
        let type_offset = self.at;
        let raw_kind = self.u32()?;
        let kind = BlockType::parse(raw_kind).ok_or(Error::Unsupported {
            field: Unsupported::BlockType,
            value: u64::from(raw_kind),
            offset: type_offset,
        })?;
        self.depth(2)?;
        let header_start = self.at;
        let count = count32(self.header_u32(header_start)?, header_start)?;
        bound(
            count,
            self.limits.header_entries,
            Axis::HeaderEntries,
            header_start,
        )?;
        let total = add(self.stats.header_entries, count, header_start)?;
        bound(
            total,
            self.limits.total_header_entries,
            Axis::TotalHeaderEntries,
            header_start,
        )?;
        self.input.header_count(count, header_start)?;
        let mut headers = [I::empty_header(); MAX_HEADER_ENTRIES];
        let mut seen = 0u16;
        for slot in headers.iter_mut().take(count) {
            self.depth(3)?;
            let entry_start = self.at;
            let raw_key = self.header_u32(header_start)?;
            let key = HeaderKey::parse(raw_key).ok_or(Error::Unsupported {
                field: Unsupported::HeaderKey,
                value: u64::from(raw_key),
                offset: entry_start,
            })?;
            let bit = 1u16 << raw_key;
            if seen & bit != 0 {
                return Err(Error::Invalid {
                    failure: Failure::DuplicateHeader,
                    offset: entry_start,
                });
            }
            seen |= bit;
            let size_offset = self.at;
            let size = count32(self.header_u32(header_start)?, size_offset)?;
            bound(size, self.limits.value_bytes, Axis::ValueBytes, size_offset)?;
            let value = self.header_take(header_start, size)?;
            *slot = self.input.header(
                key,
                WireSpan {
                    start: entry_start,
                    end: self.at,
                },
                value,
            )?;
        }
        self.stats.header_entries = total;
        let header_wire = WireSpan {
            start: header_start,
            end: self.at,
        };
        let content_length_offset = self.at;
        let content_length = self.u64()?;
        let content_length = usize::try_from(content_length).map_err(|_| Error::Arithmetic {
            offset: content_length_offset,
        })?;
        let total = add(
            self.stats.content_bytes,
            content_length,
            content_length_offset,
        )?;
        bound(
            total,
            self.limits.content_bytes,
            Axis::ContentBytes,
            content_length_offset,
        )?;
        let content_end = add(self.at, content_length, content_length_offset)?;
        // Footer count plus reverse pointer must fit AFTER opaque content.
        if content_end > end - 12 {
            return Err(Error::Invalid {
                failure: Failure::ContentExtent,
                offset: content_length_offset,
            });
        }
        self.meter.step(1, content_length_offset)?;
        self.input
            .content_bytes(content_length, content_length_offset)?;
        let content = WireSpan {
            start: self.at,
            end: content_end,
        };
        self.at = content_end;
        self.depth(2)?;
        let footer_start = self.at;
        let footer_entries = self.u32()?;
        if footer_entries != 0 {
            return Err(Error::Unsupported {
                field: Unsupported::FooterEntries,
                value: u64::from(footer_entries),
                offset: footer_start,
            });
        }
        let footer_wire = WireSpan {
            start: footer_start,
            end: self.at,
        };
        let reverse_offset = self.at;
        let reverse = self.u64()?;
        let expected = length.checked_add(6).ok_or(Error::Arithmetic {
            offset: reverse_offset,
        })?;
        if reverse != expected {
            return Err(Error::Invalid {
                failure: Failure::ReverseLength,
                offset: reverse_offset,
            });
        }
        if self.at != end {
            return Err(Error::Invalid {
                failure: Failure::BlockEnd,
                offset: self.at,
            });
        }
        let ordinal = self.stats.blocks;
        self.stats.blocks += 1;
        self.stats.content_bytes = total;
        self.end = self.input.length();
        self.input.frame(
            FrameLayout {
                ordinal,
                kind,
                wire: WireSpan { start, end },
                header_wire,
                content,
                footer_wire,
                header_count: count,
            },
            headers,
        )
    }
    fn walk(
        &mut self,
        emit: bool,
        visitor: &mut impl FnMut(I::Frame) -> Result<(), E>,
    ) -> Result<Measurement, Error<E>> {
        while self.at < self.input.length() {
            let start = self.at;
            let frame = self.frame()?;
            if emit {
                self.meter.step(1, start)?;
                visitor(frame).map_err(Error::Visitor)?;
            }
        }
        self.meter.checkpoint()?;
        Ok(self.stats)
    }
}
fn walk_input<E, C: FnMut() -> Result<(), E>, I: WireInput<E>>(
    input: I,
    limits: &Limits,
    meter: &mut Meter<'_, C>,
    emit: bool,
    visitor: &mut impl FnMut(I::Frame) -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    let len = input.length();
    let mut parser = Parser {
        input,
        limits,
        meter,
        at: 0,
        end: len,
        stats: Measurement {
            input_bytes: len,
            ..Measurement::default()
        },
    };
    parser.walk(emit, visitor)
}
fn walk<'a, E, C: FnMut() -> Result<(), E>>(
    source: &'a [u8],
    limits: &Limits,
    meter: &mut Meter<'_, C>,
    emit: bool,
    visitor: &mut impl FnMut(Frame<'a>) -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    walk_input(Whole(source), limits, meter, emit, visitor)
}
fn measured<'a, E, C: FnMut() -> Result<(), E>>(
    source: &'a [u8],
    limits: &Limits,
    meter: &mut Meter<'_, C>,
) -> Result<Measurement, Error<E>> {
    meter.checkpoint()?;
    let mut ignore = |_: Frame<'a>| Ok(());
    let mut result = walk(source, limits, meter, false, &mut ignore)?;
    result.validation_work_steps = meter.used;
    result.visit_work_steps = add(
        add(meter.used, meter.used, source.len())?,
        result.blocks,
        source.len(),
    )?;
    result.work_steps = meter.used;
    Ok(result)
}
/// Allocation-free full source/EOF validation. A result is a measurement of
/// framing declarations only, not a reusable proof/token or a constructor input.
pub fn measure<E>(
    source: &[u8],
    limits: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    storage_quote(source.len(), limits).map_err(Error::Quote)?;
    let mut meter = Meter {
        used: 0,
        limit: limits.work_steps,
        check: checkpoint,
        report: None,
    };
    measured(source, limits, &mut meter)
}
/// Validate every framing extent and exact source EOF first; content is opaque.
/// Preadmit full replay work
/// before any visitor, then replay the SAME grammar and cumulative meter. Caller
/// callback work/storage and cross-file totals are outside these PER CALL caps.
/// Callback errors retain their original E and terminate without another visit.
/// A caller must discard/unpublish any collected prefix when this returns Err.
pub fn visit<'a, E>(
    source: &'a [u8],
    limits: &Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
    mut visitor: impl FnMut(Frame<'a>) -> Result<(), E>,
) -> Result<Measurement, Error<E>> {
    storage_quote(source.len(), limits).map_err(Error::Quote)?;
    let mut meter = Meter {
        used: 0,
        limit: limits.work_steps,
        check: checkpoint,
        report: None,
    };
    let mut result = measured(source, limits, &mut meter)?;
    let remaining = result
        .visit_work_steps
        .checked_sub(meter.used)
        .ok_or(Error::Arithmetic {
            offset: source.len(),
        })?;
    meter.admit(remaining, source.len())?;
    walk(source, limits, &mut meter, true, &mut visitor)?;
    result.work_steps = meter.used;
    Ok(result)
}

#[cfg(test)]
#[path = "log_framing_tests.rs"]
mod tests;

/// Owned framing metadata over exact read-at callbacks; no content bytes.
#[path = "log_framing_ranges.rs"]
pub mod ranges;
