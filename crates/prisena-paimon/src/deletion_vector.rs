//! Checked, borrowing Paimon Bitmap32 selected frames.
//!
//! This protocol does not select an index, associate a DV with a data file,
//! measure physical rows, read a source, or grant native/Query authority. The
//! caller supplies the complete selected span and measured physical row count,
//! keeps its original byte owner alive, and pays for that owner and callbacks.

use std::fmt;

const MAX_STORED_BYTES: usize = 1024 * 1024;
const MAX_CONTAINERS: usize = 32768;
const MAX_CARDINALITY: u64 = 1024 * 1024;
const MAX_ROWS: u64 = i32::MAX as u64;
const MAX_WORK: u64 = 32 * 1024 * 1024;
const MAGIC: u32 = 0x5e43_f2d0;
const NO_RUN: u32 = 12346;
const RUN: u32 = 12347;

/// Caller-selected Bitmap32 frame, excluding the index file's version byte.
#[derive(Clone, Copy, Debug)]
pub struct SelectedFrame<'a> {
    pub stored: &'a [u8],
    /// Magic plus portable bitmap; excludes the four-byte length and CRC.
    pub declared_body_bytes: u64,
    pub declared_cardinality: u64,
    pub index_version: u8,
    /// Actual measured rows in the associated physical file, not table rows.
    pub physical_rows: u64,
}

/// Every axis may narrow, but cannot widen, this component's finite profile.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_stored_bytes: usize,
    pub max_containers: usize,
    pub max_cardinality: u64,
    pub max_physical_rows: u64,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_stored_bytes: MAX_STORED_BYTES,
            max_containers: MAX_CONTAINERS,
            max_cardinality: MAX_CARDINALITY,
            max_physical_rows: MAX_ROWS,
            max_work_steps: MAX_WORK,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
}
impl<E> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon deletion vector interrupted"),
            Self::Invalid(reason) => write!(f, "Invalid Paimon deletion vector: {reason}"),
            Self::Unsupported(reason) => write!(f, "Unadmitted Paimon deletion vector: {reason}"),
            Self::Limit(axis) => write!(f, "Paimon deletion vector limit exceeded: {axis}"),
        }
    }
}
impl<E: fmt::Debug> std::error::Error for Error<E> {}

/// A real non-deleted row is `Ok(false)`, never an out-of-range request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MembershipError {
    OutOfRange,
    /// Defensive refusal; private fields and immutable borrowed bytes make
    /// this unreachable for a view returned by `admit` in safe Rust.
    InvalidView,
}
impl fmt::Display for MembershipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::OutOfRange => "Physical row ordinal outside admitted file",
            Self::InvalidView => "Invalid checked deletion-vector view",
        })
    }
}
impl std::error::Error for MembershipError {}

/// No owned bitmap, lookup table, ordinal vector or dynamic allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Bitmap32<'a> {
    bytes: &'a [u8],
    descriptors: usize,
    offsets: Option<usize>,
    run_flags: Option<usize>,
    payload: usize,
    containers: usize,
    cardinality: u64,
    physical_rows: u64,
    work_steps: u64,
}
impl Bitmap32<'_> {
    pub fn cardinality(&self) -> u64 {
        self.cardinality
    }
    pub fn physical_rows(&self) -> u64 {
        self.physical_rows
    }
    pub fn container_count(&self) -> usize {
        self.containers
    }
    /// Deterministic admission work, not CPU time, I/O bytes, or native P/W.
    pub fn work_steps(&self) -> u64 {
        self.work_steps
    }

    /// At most 32 binary-search probes (64 scalar order/equality comparisons)
    /// and 128 source bytes examined.
    /// No population iteration, allocation or unbounded scan. The caller still
    /// checkpoints before processing each physical row; this fixed lookup has
    /// no callback capture or independent work allowance to reset per row.
    pub fn contains(&self, ordinal: u64) -> Result<bool, MembershipError> {
        if ordinal >= self.physical_rows {
            return Err(MembershipError::OutOfRange);
        }
        let invalid = MembershipError::InvalidView;
        let key = (ordinal >> 16) as u16;
        let low = ordinal as u16;
        let mut first = 0;
        let mut end = self.containers;
        while first < end {
            let middle = first + (end - first) / 2;
            let descriptor = self.descriptor(middle).ok_or(invalid)?;
            let candidate = le16(self.bytes, descriptor).ok_or(invalid)?;
            if candidate < key {
                first = middle + 1;
            } else if candidate > key {
                end = middle;
            } else {
                let cardinality = usize::from(le16(self.bytes, descriptor + 2).ok_or(invalid)?) + 1;
                let run = self.is_run(middle).ok_or(invalid)?;
                let start = if let Some(offsets) = self.offsets {
                    usize::try_from(le32(self.bytes, offsets + middle * 4).ok_or(invalid)?)
                        .map_err(|_| invalid)?
                } else {
                    // A run-capable bitmap without offsets has at most three
                    // containers: only two preceding scalar extents can occur.
                    let mut start = self.payload;
                    for index in 0..middle {
                        let desc = self.descriptor(index).ok_or(invalid)?;
                        let count = usize::from(le16(self.bytes, desc + 2).ok_or(invalid)?) + 1;
                        start = container_end(
                            self.bytes,
                            start,
                            count,
                            self.is_run(index).ok_or(invalid)?,
                        )
                        .ok_or(invalid)?;
                    }
                    start
                };
                if run {
                    let count = usize::from(le16(self.bytes, start).ok_or(invalid)?);
                    let mut left = 0;
                    let mut right = count;
                    while left < right {
                        let mid = left + (right - left) / 2;
                        let at = start + 2 + mid * 4;
                        let from = u32::from(le16(self.bytes, at).ok_or(invalid)?);
                        let to = from + u32::from(le16(self.bytes, at + 2).ok_or(invalid)?);
                        if u32::from(low) < from {
                            right = mid;
                        } else if u32::from(low) > to {
                            left = mid + 1;
                        } else {
                            return Ok(true);
                        }
                    }
                    return Ok(false);
                }
                if cardinality > 4096 {
                    let word =
                        le64(self.bytes, start + usize::from(low / 64) * 8).ok_or(invalid)?;
                    return Ok(word & (1_u64 << (low % 64)) != 0);
                }
                let mut left = 0;
                let mut right = cardinality;
                while left < right {
                    let mid = left + (right - left) / 2;
                    match le16(self.bytes, start + mid * 2).ok_or(invalid)?.cmp(&low) {
                        std::cmp::Ordering::Less => left = mid + 1,
                        std::cmp::Ordering::Greater => right = mid,
                        std::cmp::Ordering::Equal => return Ok(true),
                    }
                }
                return Ok(false);
            }
        }
        Ok(false)
    }

    fn descriptor(&self, index: usize) -> Option<usize> {
        self.descriptors.checked_add(index.checked_mul(4)?)
    }
    fn is_run(&self, index: usize) -> Option<bool> {
        self.run_flags.map_or(Some(false), |start| {
            Some(self.bytes.get(start.checked_add(index / 8)?)? & (1 << (index % 8)) != 0)
        })
    }
}

struct Budget<F> {
    left: u64,
    checkpoint: F,
}
impl<F> Budget<F> {
    fn charge<E>(&mut self, steps: u64) -> Result<(), Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        (self.checkpoint)().map_err(Error::Interrupted)?;
        self.left = self.left.checked_sub(steps).ok_or(Error::Limit("work"))?;
        Ok(())
    }
}
fn le16(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(offset..offset.checked_add(2)?)?.try_into().ok()?,
    ))
}
fn le32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn be32(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..offset.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn le64(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        bytes.get(offset..offset.checked_add(8)?)?.try_into().ok()?,
    ))
}
fn container_end(bytes: &[u8], start: usize, cardinality: usize, run: bool) -> Option<usize> {
    let size = if run {
        usize::from(le16(bytes, start)?)
            .checked_mul(4)?
            .checked_add(2)?
    } else if cardinality <= 4096 {
        cardinality.checked_mul(2)?
    } else {
        8192
    };
    start.checked_add(size)
}

/// Inspect exactly the length and magic of a caller-held eight-byte prefix.
/// The returned size is the complete Bitmap32 frame (body plus length and CRC),
/// calculated only after the Bitmap32 magic is confirmed. No source I/O or heap
/// allocation occurs here. The caller pays this fixed scalar check and must apply its
/// own source/range/storage limits before reading that span.
///
/// Success supplies only geometry: it verifies no index version, checksum,
/// portable bitmap, cardinality or physical row count and returns no view.
/// Other encodings refuse without interpreting their stored-span convention.
pub fn inspect_bitmap32_prefix(
    prefix: &[u8; 8],
    declared_body_bytes: u64,
) -> Result<usize, Error<std::convert::Infallible>> {
    prefix_stored_bytes(prefix, declared_body_bytes)
}

fn prefix_stored_bytes<E>(prefix: &[u8; 8], declared_body_bytes: u64) -> Result<usize, Error<E>> {
    let length = u32::from_be_bytes([prefix[0], prefix[1], prefix[2], prefix[3]]);
    if length > i32::MAX as u32 || length < 4 || u64::from(length) != declared_body_bytes {
        return Err(Error::Invalid("body length"));
    }
    if u32::from_be_bytes([prefix[4], prefix[5], prefix[6], prefix[7]]) != MAGIC {
        return Err(Error::Unsupported("Bitmap32 magic"));
    }
    usize::try_from(length)
        .ok()
        .and_then(|length| length.checked_add(8))
        .ok_or(Error::Limit("body length"))
}

/// The only admission constructor. CRC32 IEEE and the entire portable bitmap
/// are validated before any borrowing view is returned. A malformed member,
/// exhausted budget or original interruption returns no partially checked view.
///
/// Work: one initial/header/final step each, eight steps per CRC body byte,
/// one per container descriptor, offset, array value, bitset word or run pair.
/// Checkpoints precede each such unit; CRC checkpoints cover at most 256 bytes.
/// Source byte examinations are at most `2 * stored.len() + 3 * containers +
/// 32`: CRC reads the body once; the structural pass also repeats each run
/// count and reads a flag per container. This is not distinct input bytes,
/// measured I/O, CPU/RSS, native stack, or an original P/W quote.
pub fn admit<E>(
    frame: SelectedFrame<'_>,
    limits: Limits,
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<Bitmap32<'_>, Error<E>> {
    let hard = Limits::default();
    if limits.max_stored_bytes > hard.max_stored_bytes
        || limits.max_containers > hard.max_containers
        || limits.max_cardinality > hard.max_cardinality
        || limits.max_physical_rows > hard.max_physical_rows
        || limits.max_work_steps > hard.max_work_steps
    {
        return Err(Error::Limit("limits widen profile"));
    }
    let mut budget = Budget {
        left: limits.max_work_steps,
        checkpoint,
    };
    budget.charge(1)?;
    if frame.index_version != 1 {
        return Err(Error::Unsupported("index version"));
    }
    if frame.physical_rows > MAX_ROWS {
        return Err(Error::Unsupported("signed-positive Bitmap32 row profile"));
    }
    if frame.physical_rows > limits.max_physical_rows {
        return Err(Error::Limit("physical rows"));
    }
    if frame.stored.len() > limits.max_stored_bytes {
        return Err(Error::Limit("stored bytes"));
    }
    if frame.declared_cardinality > limits.max_cardinality {
        return Err(Error::Limit("cardinality"));
    }
    if frame.declared_cardinality > frame.physical_rows {
        return Err(Error::Invalid("cardinality exceeds physical rows"));
    }
    let prefix: &[u8; 8] = frame
        .stored
        .get(..8)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Error::Invalid("truncated frame"))?;
    let stored_bytes = prefix_stored_bytes(prefix, frame.declared_body_bytes)?;
    if stored_bytes != frame.stored.len() {
        return Err(Error::Invalid("exact stored span"));
    }
    let body_end = stored_bytes - 4;
    let body = frame
        .stored
        .get(4..body_end)
        .ok_or(Error::Invalid("body extent"))?;
    let mut crc = u32::MAX;
    for chunk in body.chunks(256) {
        budget.charge((chunk.len() as u64) * 8)?;
        for byte in chunk {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = (crc >> 1) ^ (0xedb8_8320 & 0_u32.wrapping_sub(crc & 1));
            }
        }
    }
    if be32(frame.stored, body_end) != Some(!crc) {
        return Err(Error::Invalid("checksum"));
    }
    budget.charge(1)?;
    let bytes = body.get(4..).ok_or(Error::Invalid("portable bitmap"))?;
    let cookie = le32(bytes, 0).ok_or(Error::Invalid("cookie"))?;
    let (containers, run_flags, descriptors) = if cookie == NO_RUN {
        (
            usize::try_from(le32(bytes, 4).ok_or(Error::Invalid("container count"))?)
                .map_err(|_| Error::Limit("containers"))?,
            None,
            8_usize,
        )
    } else if cookie & 0xffff == RUN {
        let count = (cookie >> 16) as usize + 1;
        let flag_bytes = count.div_ceil(8);
        let descriptors = 4_usize
            .checked_add(flag_bytes)
            .ok_or(Error::Limit("headers"))?;
        if !count.is_multiple_of(8) {
            let flags = *bytes
                .get(descriptors - 1)
                .ok_or(Error::Invalid("run flags"))?;
            if flags >> (count % 8) != 0 {
                return Err(Error::Invalid("unused run flags"));
            }
        }
        (count, Some(4), descriptors)
    } else {
        return Err(Error::Invalid("cookie"));
    };
    if containers > limits.max_containers {
        return Err(Error::Limit("containers"));
    }
    let table_bytes = containers.checked_mul(4).ok_or(Error::Limit("headers"))?;
    let table_end = descriptors
        .checked_add(table_bytes)
        .ok_or(Error::Limit("headers"))?;
    let offsets = (run_flags.is_none() || containers >= 4).then_some(table_end);
    let payload = table_end
        .checked_add(if offsets.is_some() { table_bytes } else { 0 })
        .ok_or(Error::Limit("headers"))?;
    if payload > bytes.len() {
        return Err(Error::Invalid("headers extent"));
    }
    let mut view = Bitmap32 {
        bytes,
        descriptors,
        offsets,
        run_flags,
        payload,
        containers,
        cardinality: frame.declared_cardinality,
        physical_rows: frame.physical_rows,
        work_steps: 0,
    };
    let mut at = payload;
    let mut previous_key = None;
    let mut total = 0_u64;
    for index in 0..containers {
        budget.charge(1)?;
        let descriptor = view.descriptor(index).ok_or(Error::Limit("descriptor"))?;
        let key = le16(bytes, descriptor).ok_or(Error::Invalid("descriptor"))?;
        let cardinality =
            usize::from(le16(bytes, descriptor + 2).ok_or(Error::Invalid("descriptor"))?) + 1;
        if previous_key.is_some_and(|previous| key <= previous) {
            return Err(Error::Invalid("container ordering"));
        }
        previous_key = Some(key);
        if let Some(offsets) = offsets {
            budget.charge(1)?;
            if usize::try_from(le32(bytes, offsets + index * 4).ok_or(Error::Invalid("offset"))?)
                .ok()
                != Some(at)
            {
                return Err(Error::Invalid("contiguous offset"));
            }
        }
        let run = view.is_run(index).ok_or(Error::Invalid("run flags"))?;
        let end =
            container_end(bytes, at, cardinality, run).ok_or(Error::Invalid("container extent"))?;
        if end > bytes.len() {
            return Err(Error::Invalid("container extent"));
        }
        let high = u64::from(key) << 16;
        let mut population = 0_usize;
        if run {
            let count = usize::from(le16(bytes, at).ok_or(Error::Invalid("run count"))?);
            let mut previous_end = None;
            for run_index in 0..count {
                budget.charge(1)?;
                let offset = at + 2 + run_index * 4;
                let start = u32::from(le16(bytes, offset).ok_or(Error::Invalid("run"))?);
                let length = u32::from(le16(bytes, offset + 2).ok_or(Error::Invalid("run"))?);
                let end = start + length;
                if end > u32::from(u16::MAX)
                    || previous_end.is_some_and(|previous| start <= previous)
                {
                    return Err(Error::Invalid("run ordering or endpoint"));
                }
                if high + u64::from(end) >= frame.physical_rows {
                    return Err(Error::Invalid("physical ordinal"));
                }
                previous_end = Some(end);
                population += length as usize + 1;
            }
        } else if cardinality <= 4096 {
            let mut previous = None;
            for value_index in 0..cardinality {
                budget.charge(1)?;
                let value = le16(bytes, at + value_index * 2).ok_or(Error::Invalid("array"))?;
                if previous.is_some_and(|previous| value <= previous) {
                    return Err(Error::Invalid("array ordering"));
                }
                if high + u64::from(value) >= frame.physical_rows {
                    return Err(Error::Invalid("physical ordinal"));
                }
                previous = Some(value);
            }
            population = cardinality;
        } else {
            for word_index in 0..1024 {
                budget.charge(1)?;
                let word = le64(bytes, at + word_index * 8).ok_or(Error::Invalid("bitset"))?;
                population += word.count_ones() as usize;
                if word != 0
                    && high + (word_index as u64) * 64 + u64::from(63 - word.leading_zeros())
                        >= frame.physical_rows
                {
                    return Err(Error::Invalid("physical ordinal"));
                }
            }
        }
        if population != cardinality {
            return Err(Error::Invalid("container cardinality"));
        }
        total = total
            .checked_add(cardinality as u64)
            .ok_or(Error::Limit("cardinality"))?;
        if total > frame.declared_cardinality {
            return Err(Error::Invalid("declared cardinality"));
        }
        at = end;
    }
    if at != bytes.len() || total != frame.declared_cardinality {
        return Err(Error::Invalid("complete bitmap extent or cardinality"));
    }
    budget.charge(1)?;
    view.work_steps = limits.max_work_steps - budget.left;
    Ok(view)
}

#[cfg(test)]
#[path = "deletion_vector_tests.rs"]
mod tests;
