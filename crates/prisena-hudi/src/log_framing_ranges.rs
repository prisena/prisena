//! Owned METADATA ranges only; no read/capture/check of opaque content bytes.
//! The callback must target the same immutable held member for this attempt.
//! Its source/account/Task/Job identity and actual delivered counters stay outside
//! this source-neutral leaf. Returned extents/evidence grant no P/W or rows.
use super::{BlockType, FrameLayout, HeaderKey, MAX_HEADER_ENTRIES, WireInput, WireSpan};
use std::{alloc::Layout, cell::Cell, convert::Infallible, ops::Range};

pub const MAX_FILES: usize = 64;
pub const MAX_TOTAL_EXTENT: usize = 16 * 1024 * 1024;
// Source-bound fixed<N> calls: magic, L, format, type, Hcount, contentLen,
// Fcount, reverse. Their sum is46B and length8 is callback count, NOT syscalls.
const FIXED_FIELD_BYTES: [usize; 8] = [super::MAGIC.len(), 8, 4, 4, 4, 8, 4, 8];
const fn fixed_wire_bytes() -> usize {
    let mut total = 0;
    let mut at = 0;
    while at < FIXED_FIELD_BYTES.len() {
        total += FIXED_FIELD_BYTES[at];
        at += 1;
    }
    total
}
// Original header_bytes ALREADY includes Hcount4. Count it once, not twice.
const OUTSIDE_HEADER_MAP_BYTES: usize = fixed_wire_bytes() - 4;
pub const MAX_REQUESTS: usize =
    FIXED_FIELD_BYTES.len() * super::MAX_BLOCKS + 3 * super::MAX_TOTAL_HEADER_ENTRIES;
pub const MAX_METADATA_BYTES: usize =
    super::MAX_TOTAL_HEADER_BYTES + OUTSIDE_HEADER_MAP_BYTES * super::MAX_BLOCKS;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub framing: super::Limits,
    pub files: usize,
    pub total_extent: usize,
    pub total_frames: usize,
    pub total_header_entries: usize,
    pub total_header_bytes: usize,
    pub total_content_extent: usize,
    pub requests: usize,
    pub requested_bytes: usize,
    pub work_steps: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            framing: super::Limits::default(),
            files: MAX_FILES,
            total_extent: MAX_TOTAL_EXTENT,
            total_frames: super::MAX_BLOCKS,
            total_header_entries: super::MAX_TOTAL_HEADER_ENTRIES,
            total_header_bytes: super::MAX_TOTAL_HEADER_BYTES,
            total_content_extent: MAX_TOTAL_EXTENT,
            requests: MAX_REQUESTS,
            requested_bytes: MAX_METADATA_BYTES,
            work_steps: super::MAX_WORK_STEPS,
        }
    }
}
impl Limits {
    fn narrow(self) -> bool {
        let max = Self::default();
        self.framing.narrow()
            && self.files <= max.files
            && self.total_extent <= max.total_extent
            && self.total_frames <= max.total_frames
            && self.total_header_entries <= max.total_header_entries
            && self.total_header_bytes <= max.total_header_bytes
            && self.total_content_extent <= max.total_content_extent
            && self.requests <= max.requests
            && self.requested_bytes <= max.requested_bytes
            && self.work_steps <= max.work_steps
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    Files,
    Extent,
    Frames,
    HeaderEntries,
    HeaderBytes,
    ContentExtent,
    Requests,
    RequestedBytes,
    Work,
    Storage,
}
#[derive(Debug, Eq, PartialEq)]
pub enum Error<E> {
    Policy,
    Busy,
    Limit(Axis),
    Allocation,
    Framing(super::Error<Infallible>),
    Interrupted(E),
    Source(E),
}
impl<E: std::fmt::Display> std::fmt::Display for Error<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Policy => f.write_str("Hudi metadata-range limits widen a fixed ceiling"),
            Self::Busy => f.write_str("Hudi metadata-range usage is already active"),
            Self::Limit(axis) => write!(f, "Hudi metadata-range {axis:?} limit"),
            Self::Allocation => f.write_str("Cannot allocate bounded Hudi metadata-range storage"),
            Self::Framing(e) => std::fmt::Display::fmt(e, f),
            Self::Interrupted(e) => write!(f, "Hudi metadata-range checkpoint: {e}"),
            Self::Source(e) => write!(f, "Hudi metadata-range source: {e}"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for Error<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Interrupted(e) | Self::Source(e) => Some(e),
            Self::Framing(e) => Some(e),
            _ => None,
        }
    }
}
// Private routing through the ONE core. Public errors restore exact alternatives
// and move original E; a source error is never labelled checkpoint/cancellation.
enum Stop<E> {
    Checkpoint(E),
    Source(E),
    Limit(Axis),
    Allocation,
}
fn finish<E>(error: super::Error<Stop<E>>) -> Error<E> {
    use super::Error as F;
    match error {
        F::Interrupted(Stop::Checkpoint(e)) => Error::Interrupted(e),
        F::Interrupted(Stop::Source(e)) => Error::Source(e),
        F::Interrupted(Stop::Limit(a)) | F::Visitor(Stop::Limit(a)) => Error::Limit(a),
        F::Interrupted(Stop::Allocation) => Error::Allocation,
        F::Visitor(Stop::Checkpoint(e)) => Error::Interrupted(e),
        F::Visitor(Stop::Source(e)) => Error::Source(e),
        F::Visitor(Stop::Allocation) => Error::Allocation,
        F::Quote(q) => Error::Framing(F::Quote(q)),
        F::Limit { axis, offset } => Error::Framing(F::Limit { axis, offset }),
        F::Invalid { failure, offset } => Error::Framing(F::Invalid { failure, offset }),
        F::Unsupported {
            field,
            value,
            offset,
        } => Error::Framing(F::Unsupported {
            field,
            value,
            offset,
        }),
        F::Arithmetic { offset } => Error::Framing(F::Arithmetic { offset }),
    }
}
fn stopped<E>(axis: Axis) -> super::Error<Stop<E>> {
    super::Error::Interrupted(Stop::Limit(axis))
}
/// Ordinary caller-owned cumulative observations, not account/permission tokens.
/// Reuse this SAME instance for every attempted member in a bounded operation;
/// replacing it cannot be called table-wide accounting. Fields do not reset on Err.
#[derive(Default)]
pub struct Usage {
    busy: Cell<bool>,
    files: Cell<usize>,
    extent: Cell<usize>,
    frames: Cell<usize>,
    headers: Cell<usize>,
    header_bytes: Cell<usize>,
    content: Cell<usize>,
    requests: Cell<usize>,
    requested: Cell<usize>,
    successful: Cell<usize>,
    failed_reads: Cell<usize>,
    work: Cell<usize>,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Snapshot {
    pub attempted_files: usize,
    pub declared_extent_bytes: usize,
    pub attempted_frames: usize,
    pub charged_header_entries: usize,
    pub charged_header_bytes: usize,
    pub declared_content_bytes: usize,
    pub exact_read_calls: usize,
    pub requested_bytes: usize,
    /// Bytes returned by SUCCESSFUL exact callbacks only. An Err may have
    /// delivered an unknown prefix; original SDK source counters own that fact.
    pub successful_metadata_bytes: usize,
    pub failed_reads_with_unknown_partial_delivery: usize,
    pub charged_work_steps: usize,
}
impl Usage {
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            attempted_files: self.files.get(),
            declared_extent_bytes: self.extent.get(),
            attempted_frames: self.frames.get(),
            charged_header_entries: self.headers.get(),
            charged_header_bytes: self.header_bytes.get(),
            declared_content_bytes: self.content.get(),
            exact_read_calls: self.requests.get(),
            requested_bytes: self.requested.get(),
            successful_metadata_bytes: self.successful.get(),
            failed_reads_with_unknown_partial_delivery: self.failed_reads.get(),
            charged_work_steps: self.work.get(),
        }
    }
}
fn debit<E>(
    slot: &Cell<usize>,
    n: usize,
    max: usize,
    axis: Axis,
) -> Result<(), super::Error<Stop<E>>> {
    let value = slot
        .get()
        .checked_add(n)
        .filter(|v| *v <= max)
        .ok_or_else(|| stopped(axis))?;
    slot.set(value);
    Ok(())
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StorageQuote {
    pub metadata_slots_bytes: usize,
    pub frame_slots_bytes: usize,
    pub peak_requested_bytes: usize,
    pub metadata_capacity: usize,
    pub frame_capacity: usize,
}
/// Independent prior requested-Layout quote for the two own Vecs, each allocated
/// once. Includes all actual read prefix/trailer bytes and owned header values;
/// excludes caller input, SDK read Bytes/control/scratch, E, stack and accounts.
/// Pay the original caller account before capture. This function reserves none.
pub fn storage_quote(extent: usize, limits: &Limits) -> Result<StorageQuote, Error<Infallible>> {
    if !limits.narrow() {
        return Err(Error::Policy);
    }
    super::storage_quote(extent, &limits.framing)
        .map_err(|e| Error::Framing(super::Error::Quote(e)))?;
    let frames = limits
        .framing
        .blocks
        .min(limits.total_frames)
        .min(extent / 46);
    let metadata = limits
        .total_header_bytes
        .min(limits.framing.total_header_bytes)
        .checked_add(
            OUTSIDE_HEADER_MAP_BYTES
                .checked_mul(limits.framing.blocks.min(limits.total_frames))
                .ok_or(Error::Limit(Axis::Storage))?,
        )
        .ok_or(Error::Limit(Axis::Storage))?
        .min(extent)
        .min(limits.requested_bytes);
    let metadata_slots_bytes = Layout::array::<u8>(metadata)
        .map_err(|_| Error::Limit(Axis::Storage))?
        .size();
    let frame_slots_bytes = Layout::array::<MetadataFrame>(frames)
        .map_err(|_| Error::Limit(Axis::Storage))?
        .size();
    let peak_requested_bytes = metadata_slots_bytes
        .checked_add(frame_slots_bytes)
        .ok_or(Error::Limit(Axis::Storage))?;
    Ok(StorageQuote {
        metadata_slots_bytes,
        frame_slots_bytes,
        peak_requested_bytes,
        metadata_capacity: metadata,
        frame_capacity: frames,
    })
}
fn reserve<T, E>(n: usize) -> Result<Vec<T>, Error<E>> {
    let mut value = Vec::new();
    value.try_reserve_exact(n).map_err(|_| Error::Allocation)?;
    if value.capacity() != n {
        return Err(Error::Allocation);
    }
    Ok(value)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MetadataHeader {
    key: HeaderKey,
    wire: WireSpan,
    value: WireSpan,
    stored: WireSpan,
}
impl MetadataHeader {
    const EMPTY: Self = Self {
        key: HeaderKey::InstantTime,
        wire: WireSpan { start: 0, end: 0 },
        value: WireSpan { start: 0, end: 0 },
        stored: WireSpan { start: 0, end: 0 },
    };
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MetadataFrame {
    ordinal: usize,
    kind: BlockType,
    wire: WireSpan,
    header: WireSpan,
    content: WireSpan,
    footer: WireSpan,
    stored_prefix: WireSpan,
    stored_trailer: WireSpan,
    headers: [MetadataHeader; MAX_HEADER_ENTRIES],
    count: usize,
}
/// Owns ONLY actually read metadata bytes, concatenated without content holes.
/// No method returns Frame/Span over missing content, whole-file bytes, schema,
/// Complete/Required source proof or a reusable W-row admission token.
#[derive(Debug)]
pub struct OwnedMetadata {
    extent: usize,
    bytes: Vec<u8>,
    frames: Vec<MetadataFrame>,
    measurement: super::Measurement,
}
impl OwnedMetadata {
    pub fn file_extent(&self) -> usize {
        self.extent
    }
    pub fn frames(&self) -> usize {
        self.frames.len()
    }
    pub fn measurement(&self) -> super::Measurement {
        self.measurement
    }
    pub fn retained_heap_bytes(&self) -> Option<usize> {
        self.frames
            .capacity()
            .checked_mul(std::mem::size_of::<MetadataFrame>())?
            .checked_add(self.bytes.capacity())
    }
    pub fn frame(&self, index: usize) -> Option<FrameView<'_>> {
        Some(FrameView {
            owner: self,
            frame: self.frames.get(index)?,
        })
    }
}
#[derive(Clone, Copy)]
pub struct FrameView<'a> {
    owner: &'a OwnedMetadata,
    frame: &'a MetadataFrame,
}
impl<'a> FrameView<'a> {
    pub fn ordinal(self) -> usize {
        self.frame.ordinal
    }
    pub fn block_type(self) -> BlockType {
        self.frame.kind
    }
    pub fn wire_range(self) -> Range<usize> {
        self.frame.wire.range()
    }
    pub fn header_range(self) -> Range<usize> {
        self.frame.header.range()
    }
    pub fn content_range(self) -> Range<usize> {
        self.frame.content.range()
    }
    pub fn footer_range(self) -> Range<usize> {
        self.frame.footer.range()
    }
    /// Original contiguous prefix and trailer, each paired with its original
    /// file extent. Concatenation omits content whenever it is nonempty.
    pub fn captured_prefix(self) -> (Range<usize>, &'a [u8]) {
        (
            self.frame.wire.start..self.frame.content.start,
            &self.owner.bytes[self.frame.stored_prefix.range()],
        )
    }
    pub fn captured_trailer(self) -> (Range<usize>, &'a [u8]) {
        (
            self.frame.content.end..self.frame.wire.end,
            &self.owner.bytes[self.frame.stored_trailer.range()],
        )
    }
    pub fn headers(self) -> impl ExactSizeIterator<Item = HeaderView<'a>> {
        self.frame.headers[..self.frame.count]
            .iter()
            .map(move |h| HeaderView {
                key: h.key,
                wire: h.wire,
                value: h.value,
                bytes: &self.owner.bytes[h.stored.range()],
            })
    }
}
#[derive(Clone, Copy, Debug)]
pub struct HeaderView<'a> {
    key: HeaderKey,
    wire: WireSpan,
    value: WireSpan,
    bytes: &'a [u8],
}
impl<'a> HeaderView<'a> {
    pub fn key(self) -> HeaderKey {
        self.key
    }
    pub fn wire_range(self) -> Range<usize> {
        self.wire.range()
    }
    pub fn value_range(self) -> Range<usize> {
        self.value.range()
    }
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }
}
// Prevent nested callbacks from overwriting the same cumulative work cell.
// Producer quiescence is distinct from still-live owned metadata allocations.
struct CaptureAttempt<'a> {
    usage: &'a Usage,
}
impl Drop for CaptureAttempt<'_> {
    fn drop(&mut self) {
        self.usage.busy.set(false);
    }
}
struct ReadAttempt<'a> {
    usage: &'a Usage,
    complete: bool,
}
impl Drop for ReadAttempt<'_> {
    fn drop(&mut self) {
        if !self.complete {
            self.usage
                .failed_reads
                .set(self.usage.failed_reads.get() + 1);
        }
    }
}
struct Ranges<'a, R> {
    extent: usize,
    bytes: &'a mut Vec<u8>,
    usage: &'a Usage,
    limits: &'a Limits,
    read: R,
}
impl<E, R: FnMut(usize, &mut [u8]) -> Result<(), E>> Ranges<'_, R> {
    fn read(&mut self, span: WireSpan) -> Result<WireSpan, super::Error<Stop<E>>> {
        let n = span.end - span.start;
        let start = self.bytes.len();
        if n == 0 {
            return Ok(WireSpan { start, end: start });
        }
        let requests = self
            .usage
            .requests
            .get()
            .checked_add(1)
            .filter(|n| *n <= self.limits.requests)
            .ok_or_else(|| stopped(Axis::Requests))?;
        let requested = self
            .usage
            .requested
            .get()
            .checked_add(n)
            .filter(|n| *n <= self.limits.requested_bytes)
            .ok_or_else(|| stopped(Axis::RequestedBytes))?;
        let end = start
            .checked_add(n)
            .filter(|end| *end <= self.bytes.capacity())
            .ok_or_else(|| stopped(Axis::Storage))?;
        // Both caps and storage pass before a callback is counted/dispatched.
        self.usage.requests.set(requests);
        self.usage.requested.set(requested);
        self.bytes.resize(end, 0);
        let mut attempt = ReadAttempt {
            usage: self.usage,
            complete: false,
        };
        if let Err(original) = (self.read)(span.start, &mut self.bytes[start..end]) {
            return Err(super::Error::Interrupted(Stop::Source(original)));
        }
        attempt.complete = true;
        self.usage.successful.set(self.usage.successful.get() + n);
        Ok(WireSpan { start, end })
    }
}
impl<E, R: FnMut(usize, &mut [u8]) -> Result<(), E>> WireInput<Stop<E>> for Ranges<'_, R> {
    type Header = MetadataHeader;
    type Frame = MetadataFrame;
    fn length(&self) -> usize {
        self.extent
    }
    fn empty_header() -> Self::Header {
        MetadataHeader::EMPTY
    }
    fn fixed<const N: usize>(&mut self, span: WireSpan) -> Result<[u8; N], super::Error<Stop<E>>> {
        let stored = self.read(span)?;
        let mut value = [0; N];
        value.copy_from_slice(&self.bytes[stored.range()]);
        Ok(value)
    }
    fn header(
        &mut self,
        key: HeaderKey,
        wire: WireSpan,
        value: WireSpan,
    ) -> Result<Self::Header, super::Error<Stop<E>>> {
        let stored = self.read(value)?;
        super::header_text(&self.bytes[stored.range()], value.start)?;
        Ok(MetadataHeader {
            key,
            wire,
            value,
            stored,
        })
    }
    fn frame(
        &self,
        f: FrameLayout,
        headers: [Self::Header; MAX_HEADER_ENTRIES],
    ) -> Result<Self::Frame, super::Error<Stop<E>>> {
        let prefix = f.content.start - f.wire.start;
        let trailer = f.wire.end - f.content.end;
        let start = self
            .bytes
            .len()
            .checked_sub(prefix + trailer)
            .ok_or_else(|| stopped(Axis::Storage))?;
        Ok(MetadataFrame {
            ordinal: f.ordinal,
            kind: f.kind,
            wire: f.wire,
            header: f.header_wire,
            content: f.content,
            footer: f.footer_wire,
            stored_prefix: WireSpan {
                start,
                end: start + prefix,
            },
            stored_trailer: WireSpan {
                start: start + prefix,
                end: self.bytes.len(),
            },
            headers,
            count: f.header_count,
        })
    }
    fn begin_frame(&mut self, _: usize) -> Result<(), super::Error<Stop<E>>> {
        debit(
            &self.usage.frames,
            1,
            self.limits.total_frames,
            Axis::Frames,
        )
    }
    fn header_count(&mut self, n: usize, _: usize) -> Result<(), super::Error<Stop<E>>> {
        debit(
            &self.usage.headers,
            n,
            self.limits.total_header_entries,
            Axis::HeaderEntries,
        )
    }
    fn header_bytes(&mut self, n: usize, _: usize) -> Result<(), super::Error<Stop<E>>> {
        debit(
            &self.usage.header_bytes,
            n,
            self.limits.total_header_bytes,
            Axis::HeaderBytes,
        )
    }
    fn content_bytes(&mut self, n: usize, _: usize) -> Result<(), super::Error<Stop<E>>> {
        debit(
            &self.usage.content,
            n,
            self.limits.total_content_extent,
            Axis::ContentExtent,
        )
    }
}
/// Exact callback copies ONLY requested bytes or returns its ORIGINAL E.
/// No callback result count/getter or new SDK API is required. On Err this leaf
/// records unknown partial delivery, never zero actual I/O; original SDK source
/// accounting remains authoritative for actual syscall/delivered-byte facts.
/// Read only original immutable held metadata ranges, using original planning P
/// and current Job/activity controls. Pay this prior quote plus SDK callback /
/// error overlap before constructors. This routine cannot enforce that binding.
/// On every Err discard the entire attempt; output is published only after EOF.
pub fn capture<E>(
    extent: usize,
    limits: &Limits,
    usage: &Usage,
    read_exact_at: impl FnMut(usize, &mut [u8]) -> Result<(), E>,
    mut checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<OwnedMetadata, Error<E>> {
    let q = storage_quote(extent, limits).map_err(|e| match e {
        Error::Policy => Error::Policy,
        Error::Busy => Error::Busy,
        Error::Limit(a) => Error::Limit(a),
        Error::Allocation => Error::Allocation,
        Error::Framing(f) => Error::Framing(f),
        Error::Interrupted(v) | Error::Source(v) => match v {},
    })?;
    if usage.busy.get() {
        return Err(Error::Busy);
    }
    usage.busy.set(true);
    let _attempt = CaptureAttempt { usage };
    debit::<E>(&usage.files, 1, limits.files, Axis::Files).map_err(finish)?;
    debit::<E>(&usage.extent, extent, limits.total_extent, Axis::Extent).map_err(finish)?;
    let start_work = usage.work.get();
    let limit = start_work
        .checked_add(limits.framing.work_steps)
        .ok_or(Error::Limit(Axis::Work))?
        .min(limits.work_steps);
    if start_work > limit {
        return Err(Error::Limit(Axis::Work));
    }
    let mut meter = super::Meter {
        used: start_work,
        limit,
        check: || checkpoint().map_err(Stop::Checkpoint),
        report: Some(&usage.work),
    };
    meter.checkpoint().map_err(finish)?;
    meter.step(2, 0).map_err(finish)?;
    let mut bytes = reserve(q.metadata_capacity)?;
    let mut frames = reserve(q.frame_capacity)?;
    let source = Ranges {
        extent,
        bytes: &mut bytes,
        usage,
        limits,
        read: read_exact_at,
    };
    let mut collect = |frame| {
        if frames.len() == frames.capacity() {
            return Err(Stop::Limit(Axis::Storage));
        }
        frames.push(frame);
        Ok(())
    };
    let mut measurement =
        super::walk_input(source, &limits.framing, &mut meter, true, &mut collect)
            .map_err(finish)?;
    measurement.work_steps = meter.used - start_work;
    // This is a one-pass owned collection, not the whole-byte two-pass visitor.
    measurement.validation_work_steps = measurement.work_steps;
    measurement.visit_work_steps = 0;
    Ok(OwnedMetadata {
        extent,
        bytes,
        frames,
        measurement,
    })
}

#[cfg(test)]
#[path = "log_framing_ranges_tests.rs"]
mod tests;
