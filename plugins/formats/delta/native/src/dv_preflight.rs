//! Borrowed structural preflight only; the actual DV decoder remains the
//! locked official kernel. No source, payment, mask or row authority is minted.
//! Footer/strict row bounds reject allocations; actual decoded EOF is separate.

const PORTABLE_MAGIC: u32 = 1_681_511_377;
const NO_RUN_COOKIE: u32 = 12_346;
const RUN_COOKIE: u16 = 12_347;
const Z85: &[u8; 85] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#";
const CHECK_QUANTUM: u64 = 1024;

pub trait Control {
    type Error;
    fn checkpoint(&mut self) -> Result<(), Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error<E> {
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
    Interrupted(E),
}

/// Candidate ceilings, not an adopted product profile. Callers also need a joint
/// live reservation covering every overlapping decoder/task/scan and its output.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_payload_bytes: u64,
    pub max_external_file_bytes: u64,
    pub max_maps: u64,
    pub max_containers: u64,
    pub max_runs: u64,
    pub max_cardinality: u64,
    pub max_mask_bytes: u64,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_payload_bytes: 32 * 1024,
            max_external_file_bytes: 64 * 1024,
            max_maps: 1,
            max_containers: 1,
            max_runs: 8192,
            max_cardinality: 16384,
            max_mask_bytes: 16384,
            max_work_steps: 64 * 1024 * 1024,
        }
    }
}

/// Evidence counters only: no authority token or guarantee of shared reservation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub source_bytes: u64,
    pub decoded_capacity_bytes: u64,
    pub roaring_bytes: u64,
    pub maps: u64,
    pub containers: u64,
    pub array_values: u64,
    pub bitmap_containers: u64,
    pub run_intervals: u64,
    pub cardinality: u64,
    pub highest: Option<u64>,
    pub work_steps: u64,
}

struct Meter<'a, C: Control> {
    control: &'a mut C,
    max_steps: u64,
    steps: u64,
    since_check: u64,
}
impl<'a, C: Control> Meter<'a, C> {
    fn new(control: &'a mut C, max_steps: u64) -> Result<Self, Error<C::Error>> {
        control.checkpoint().map_err(Error::Interrupted)?;
        Ok(Self {
            control,
            max_steps,
            steps: 0,
            since_check: 0,
        })
    }
    fn charge(&mut self, amount: u64) -> Result<(), Error<C::Error>> {
        self.steps = self.steps.checked_add(amount).ok_or(Error::Limit("work"))?;
        if self.steps > self.max_steps {
            return Err(Error::Limit("work"));
        }
        if self.since_check + amount > CHECK_QUANTUM {
            self.control.checkpoint().map_err(Error::Interrupted)?;
            self.since_check = 0;
        }
        self.since_check += amount;
        Ok(())
    }
    fn finish(&mut self) -> Result<(), Error<C::Error>> {
        self.control.checkpoint().map_err(Error::Interrupted)
    }
}

fn sum<E>(a: u64, b: u64, axis: &'static str) -> Result<u64, Error<E>> {
    a.checked_add(b).ok_or(Error::Limit(axis))
}
fn product<E>(a: u64, b: u64, axis: &'static str) -> Result<u64, Error<E>> {
    a.checked_mul(b).ok_or(Error::Limit(axis))
}
fn cap<E>(value: u64, ceiling: u64, axis: &'static str) -> Result<(), Error<E>> {
    if value > ceiling {
        Err(Error::Limit(axis))
    } else {
        Ok(())
    }
}

/// Exact z85-3.0.7 compatibility, including its custom final '#' padding block.
/// Only stack scalars/[u8;4] are used; decoded Vec construction is deferred.
#[derive(Clone, Copy)]
struct Z85View<'a> {
    encoded: &'a [u8],
    decoded_len: usize,
    tail_skip: usize,
}
fn z85_group<E>(group: &[u8], tail_skip: usize) -> Result<[u8; 4], Error<E>> {
    let mut value = 0u64;
    for &byte in &group[tail_skip..] {
        let digit = Z85
            .iter()
            .position(|&candidate| candidate == byte)
            .ok_or(Error::Invalid("Z85 alphabet"))?;
        value = value * 85 + digit as u64;
    }
    let max = if tail_skip == 0 {
        u32::MAX as u64
    } else {
        (1u64 << (8 * (4 - tail_skip))) - 1
    };
    if value > max {
        return Err(Error::Invalid("Z85 group overflow"));
    }
    Ok((value as u32).to_be_bytes())
}
impl<'a> Z85View<'a> {
    fn new<C: Control>(
        encoded: &'a [u8],
        meter: &mut Meter<'_, C>,
    ) -> Result<Self, Error<C::Error>> {
        if encoded.is_empty() || !encoded.len().is_multiple_of(5) {
            return Err(Error::Invalid("Z85 length"));
        }
        let final_group = &encoded[encoded.len() - 5..];
        let tail_skip = if final_group[0] == b'#' {
            let count = final_group.iter().take_while(|&&byte| byte == b'#').count();
            if count > 3 {
                return Err(Error::Invalid("Z85 padding"));
            }
            count
        } else {
            0
        };
        for (index, group) in encoded.chunks_exact(5).enumerate() {
            // Includes a conservative full-alphabet lookup allowance per octet.
            meter.charge(5 * 86)?;
            let skip = if index + 1 == encoded.len() / 5 {
                tail_skip
            } else {
                0
            };
            z85_group(group, skip)?;
        }
        let decoded_len = encoded.len() / 5 * 4 - tail_skip;
        Ok(Self {
            encoded,
            decoded_len,
            tail_skip,
        })
    }
    fn at<E>(self, index: usize) -> Result<u8, Error<E>> {
        if index >= self.decoded_len {
            return Err(Error::Invalid("truncated payload"));
        }
        let group_index = index / 4;
        let group = &self.encoded[group_index * 5..group_index * 5 + 5];
        let skip = if group_index + 1 == self.encoded.len() / 5 {
            self.tail_skip
        } else {
            0
        };
        let decoded = z85_group(group, skip)?;
        Ok(decoded[index % 4 + skip])
    }
}

#[derive(Clone, Copy)]
enum View<'a> {
    Bytes(&'a [u8]),
    Z85(Z85View<'a>),
}
impl View<'_> {
    fn len(self) -> usize {
        match self {
            Self::Bytes(bytes) => bytes.len(),
            Self::Z85(view) => view.decoded_len,
        }
    }
    fn at<E>(self, index: usize) -> Result<u8, Error<E>> {
        match self {
            Self::Bytes(bytes) => bytes
                .get(index)
                .copied()
                .ok_or(Error::Invalid("truncated payload")),
            Self::Z85(view) => view.at(index),
        }
    }
}

struct Scanner<'s, 'c, C: Control> {
    view: View<'s>,
    start: usize,
    position: usize,
    end: usize,
    allocation_rows_upper_bound: u64,
    limits: Limits,
    summary: Summary,
    meter: Meter<'c, C>,
}
impl<C: Control> Scanner<'_, '_, C> {
    fn at(&mut self, index: usize) -> Result<u8, Error<C::Error>> {
        // A Z85 byte lookup decodes five letters using <=85 comparisons each.
        self.meter.charge(if matches!(self.view, View::Z85(_)) {
            5 * 86
        } else {
            1
        })?;
        if index < self.start || index >= self.end {
            return Err(Error::Invalid("truncated payload"));
        }
        self.view.at(index)
    }
    fn integer_at<const N: usize>(&mut self, index: usize) -> Result<[u8; N], Error<C::Error>> {
        let mut bytes = [0; N];
        for (offset, byte) in bytes.iter_mut().enumerate() {
            *byte = self.at(index
                .checked_add(offset)
                .ok_or(Error::Invalid("offset overflow"))?)?;
        }
        Ok(bytes)
    }
    fn u16_at(&mut self, index: usize) -> Result<u16, Error<C::Error>> {
        Ok(u16::from_le_bytes(self.integer_at(index)?))
    }
    fn u32_at(&mut self, index: usize) -> Result<u32, Error<C::Error>> {
        Ok(u32::from_le_bytes(self.integer_at(index)?))
    }
    fn u64_at(&mut self, index: usize) -> Result<u64, Error<C::Error>> {
        Ok(u64::from_le_bytes(self.integer_at(index)?))
    }
    fn take(&mut self, length: usize) -> Result<usize, Error<C::Error>> {
        let end = self
            .position
            .checked_add(length)
            .filter(|&end| end <= self.end)
            .ok_or(Error::Invalid("truncated payload"))?;
        let start = self.position;
        self.position = end;
        Ok(start)
    }
    fn u16(&mut self) -> Result<u16, Error<C::Error>> {
        let at = self.take(2)?;
        self.u16_at(at)
    }
    fn u32(&mut self) -> Result<u32, Error<C::Error>> {
        let at = self.take(4)?;
        self.u32_at(at)
    }
    fn u64(&mut self) -> Result<u64, Error<C::Error>> {
        let at = self.take(8)?;
        self.u64_at(at)
    }
    fn add_cardinality(&mut self, amount: u64, maximum: u64) -> Result<(), Error<C::Error>> {
        self.summary.cardinality = sum(self.summary.cardinality, amount, "cardinality")?;
        cap(
            self.summary.cardinality,
            self.limits.max_cardinality,
            "cardinality",
        )?;
        if maximum >= self.allocation_rows_upper_bound {
            return Err(Error::Invalid("deleted index outside allocation row bound"));
        }
        let span = maximum.checked_add(1).ok_or(Error::Limit("mask span"))?;
        cap(span, self.limits.max_mask_bytes, "mask span")?;
        if usize::try_from(span).is_err() {
            return Err(Error::Limit("addressable mask"));
        }
        self.summary.highest = Some(self.summary.highest.map_or(maximum, |old| old.max(maximum)));
        Ok(())
    }
    fn bitmap(&mut self, high: u32) -> Result<(), Error<C::Error>> {
        let bitmap_start = self.position;
        let cookie = self.u32()?;
        let (count, has_runs, offsets) = if cookie == NO_RUN_COOKIE {
            (u64::from(self.u32()?), false, true)
        } else if cookie as u16 == RUN_COOKIE {
            let count = u64::from(cookie >> 16) + 1;
            (count, true, count >= 4)
        } else {
            return Err(Error::Invalid("Roaring cookie"));
        };
        cap(count, 65_536, "bitmap container count")?;
        // A zero-container no-run bitmap is valid. It contributes no maximum
        // or cardinality; an empty high bucket must not invent a deleted index.
        self.summary.containers = sum(self.summary.containers, count, "containers")?;
        cap(
            self.summary.containers,
            self.limits.max_containers,
            "containers",
        )?;
        let count = usize::try_from(count).map_err(|_| Error::Limit("containers"))?;
        let flags = self.position;
        if has_runs {
            self.take(count.div_ceil(8))?;
            if !count.is_multiple_of(8) {
                let final_flags = self.at(flags + count / 8)?;
                if final_flags >> (count % 8) != 0 {
                    return Err(Error::Unsupported("nonzero unused run flags profile"));
                }
            }
        }
        let descriptions = self.take(count.checked_mul(4).ok_or(Error::Limit("descriptions"))?)?;
        let offset_table = if offsets {
            Some(self.take(count.checked_mul(4).ok_or(Error::Limit("offset table"))?)?)
        } else {
            None
        };
        let mut previous_key = None;
        for index in 0..count {
            let key = self.u16_at(descriptions + index * 4)?;
            if previous_key.is_some_and(|previous| key <= previous) {
                return Err(Error::Invalid("container key order"));
            }
            previous_key = Some(key);
            let cardinality = u64::from(self.u16_at(descriptions + index * 4 + 2)?) + 1;
            if let Some(offset_table) = offset_table {
                let offset = self.u32_at(offset_table + index * 4)?;
                if u64::from(offset) != (self.position - bitmap_start) as u64 {
                    return Err(Error::Invalid("container offset"));
                }
            }
            let is_run = has_runs && self.at(flags + index / 8)? & (1 << (index % 8)) != 0;
            let maximum = if is_run {
                let runs = u64::from(self.u16()?);
                if runs == 0 {
                    return Err(Error::Invalid("zero run count"));
                }
                self.summary.run_intervals = sum(self.summary.run_intervals, runs, "runs")?;
                cap(self.summary.run_intervals, self.limits.max_runs, "runs")?;
                let mut previous_end = None;
                let mut actual = 0u64;
                let mut maximum = 0;
                for _ in 0..runs {
                    let start = self.u16()?;
                    let length = self.u16()?;
                    let end = start
                        .checked_add(length)
                        .ok_or(Error::Invalid("run overflow"))?;
                    if previous_end
                        .is_some_and(|previous: u16| u32::from(start) <= u32::from(previous) + 1)
                    {
                        return Err(Error::Invalid("overlapping or adjacent runs"));
                    }
                    previous_end = Some(end);
                    maximum = end;
                    actual = sum(actual, u64::from(length) + 1, "run cardinality")?;
                }
                if actual != cardinality {
                    return Err(Error::Invalid("run cardinality"));
                }
                maximum
            } else if cardinality <= 4096 {
                self.summary.array_values =
                    sum(self.summary.array_values, cardinality, "array values")?;
                let mut previous_value = None;
                let mut maximum = 0;
                for _ in 0..cardinality {
                    let value = self.u16()?;
                    if previous_value.is_some_and(|previous| value <= previous) {
                        return Err(Error::Invalid("array value order"));
                    }
                    previous_value = Some(value);
                    maximum = value;
                }
                maximum
            } else {
                self.summary.bitmap_containers += 1;
                let mut actual = 0u64;
                let mut maximum = 0u16;
                for word_index in 0u16..1024 {
                    let word = self.u64()?;
                    actual += u64::from(word.count_ones());
                    if word != 0 {
                        maximum = word_index * 64 + (63 - word.leading_zeros()) as u16;
                    }
                }
                if actual != cardinality {
                    return Err(Error::Invalid("bitmap cardinality"));
                }
                maximum
            };
            let maximum = (u64::from(high) << 32) | (u64::from(key) << 16) | u64::from(maximum);
            self.add_cardinality(cardinality, maximum)?;
        }
        Ok(())
    }
    fn scan(
        mut self,
        expected_cardinality: u64,
        source_bytes: u64,
        decoded_capacity: u64,
    ) -> Result<Summary, Error<C::Error>> {
        let count = self.u64()?;
        cap(count, self.limits.max_maps, "maps")?;
        self.summary.maps = count;
        let mut previous_high = None;
        for _ in 0..count {
            let high = self.u32()?;
            if high > i32::MAX as u32 {
                return Err(Error::Invalid("Delta high-key sign bit"));
            }
            if previous_high.is_some_and(|previous| high <= previous) {
                return Err(Error::Invalid("treemap key order"));
            }
            previous_high = Some(high);
            self.bitmap(high)?;
        }
        if self.position != self.end {
            return Err(Error::Invalid("trailing Roaring bytes"));
        }
        if self.summary.cardinality != expected_cardinality {
            return Err(Error::Invalid("descriptor cardinality"));
        }
        // A summary is borrowed evidence only. It carries no decoder invoice,
        // pool capacity, arbitrary margin or old prototype Envelope. The native
        // caller derives each actual request family and pays original W first.
        self.meter.finish()?;
        self.summary.work_steps = self.meter.steps;
        self.summary.source_bytes = source_bytes;
        self.summary.decoded_capacity_bytes = decoded_capacity;
        Ok(self.summary)
    }
}

fn scan_view<C: Control>(
    view: View<'_>,
    start: usize,
    end: usize,
    expected_cardinality: u64,
    allocation_rows_upper_bound: u64,
    limits: Limits,
    source_bytes: u64,
    decoded_capacity: u64,
    meter: Meter<'_, C>,
) -> Result<Summary, Error<C::Error>> {
    let length = end
        .checked_sub(start)
        .filter(|_| end <= view.len())
        .ok_or(Error::Invalid("payload range"))?;
    cap(length as u64, limits.max_payload_bytes, "payload bytes")?;
    cap(expected_cardinality, limits.max_cardinality, "cardinality")?;
    if expected_cardinality > allocation_rows_upper_bound {
        return Err(Error::Invalid("cardinality exceeds allocation row bound"));
    }
    let summary = Summary {
        roaring_bytes: length as u64,
        ..Summary::default()
    };
    Scanner {
        view,
        start,
        end,
        position: start,
        allocation_rows_upper_bound,
        limits,
        summary,
        meter,
    }
    .scan(expected_cardinality, source_bytes, decoded_capacity)
}

#[cfg(test)]
pub fn preflight_roaring<C: Control>(
    bytes: &[u8],
    expected_cardinality: u64,
    allocation_rows_upper_bound: u64,
    limits: Limits,
    control: &mut C,
) -> Result<Summary, Error<C::Error>> {
    let meter = Meter::new(control, limits.max_work_steps)?;
    scan_view(
        View::Bytes(bytes),
        0,
        bytes.len(),
        expected_cardinality,
        allocation_rows_upper_bound,
        limits,
        bytes.len() as u64,
        0,
        meter,
    )
}

pub fn preflight_inline<C: Control>(
    encoded: &str,
    declared_size: u64,
    cardinality: u64,
    allocation_rows_upper_bound: u64,
    limits: Limits,
    control: &mut C,
) -> Result<Summary, Error<C::Error>> {
    let mut meter = Meter::new(control, limits.max_work_steps)?;
    // Reject encoded size before even the bounded lexical pass.
    let encoded_cap = product(
        sum(limits.max_payload_bytes, 7, "Z85 encoded bytes")? / 4,
        5,
        "Z85 encoded bytes",
    )?;
    cap(encoded.len() as u64, encoded_cap, "Z85 encoded bytes")?;
    if declared_size < 12 || declared_size > i32::MAX as u64 {
        return Err(Error::Invalid("inline declared size"));
    }
    let view = Z85View::new(encoded.as_bytes(), &mut meter)?;
    let declared_end =
        usize::try_from(declared_size).map_err(|_| Error::Invalid("inline declared size"))?;
    let padded_length = declared_end
        .checked_add(3)
        .map(|size| size / 4 * 4)
        .ok_or(Error::Invalid("inline declared size"))?;
    // Spark Base85Codec zero-pads raw input to 4-byte alignment; the declared
    // payload length excludes that padding. Kernel's z85 crate also accepts a
    // custom '#' tail that decodes to the exact unaligned byte length.
    if declared_end > view.decoded_len || view.decoded_len > padded_length {
        return Err(Error::Invalid("inline declared size"));
    }
    for index in declared_end..view.decoded_len {
        meter.charge(5 * 86)?;
        if view.at(index)? != 0 {
            return Err(Error::Unsupported(
                "nonzero inline alignment padding profile",
            ));
        }
    }
    let mut magic = [0; 4];
    for (index, byte) in magic.iter_mut().enumerate() {
        meter.charge(5 * 86)?;
        *byte = view.at(index)?;
    }
    match u32::from_le_bytes(magic) {
        PORTABLE_MAGIC => {}
        1_681_511_376 => return Err(Error::Unsupported("native DV magic")),
        _ => return Err(Error::Invalid("portable magic")),
    }
    let end = declared_end;
    let decoded_capacity = product((encoded.len() / 5) as u64, 4, "Z85 capacity")?;
    scan_view(
        View::Z85(view),
        4,
        end,
        cardinality,
        allocation_rows_upper_bound,
        limits,
        encoded.len() as u64,
        decoded_capacity,
        meter,
    )
}

fn crc32<C: Control>(bytes: &[u8], meter: &mut Meter<'_, C>) -> Result<u32, Error<C::Error>> {
    let mut crc = !0u32;
    for &byte in bytes {
        meter.charge(9)?;
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    Ok(!crc)
}
fn array<const N: usize, E>(bytes: &[u8], at: usize) -> Result<[u8; N], Error<E>> {
    bytes
        .get(at..at.checked_add(N).ok_or(Error::Invalid("frame overflow"))?)
        .ok_or(Error::Invalid("truncated frame"))?
        .try_into()
        .map_err(|_| Error::Invalid("truncated frame"))
}

/// Full external file bytes are required by the unpatched kernel's whole-file read.
/// Other DV records/prefix/suffix may coexist; only the selected payload has exact EOF.
pub fn preflight_external<C: Control>(
    bytes: &[u8],
    offset: Option<u64>,
    declared_size: u64,
    cardinality: u64,
    allocation_rows_upper_bound: u64,
    limits: Limits,
    control: &mut C,
) -> Result<Summary, Error<C::Error>> {
    let mut meter = Meter::new(control, limits.max_work_steps)?;
    cap(
        bytes.len() as u64,
        limits.max_external_file_bytes,
        "external file bytes",
    )?;
    let max_size = sum(limits.max_payload_bytes, 4, "payload bytes")?;
    cap(declared_size, max_size, "payload bytes")?;
    if declared_size < 12 {
        return Err(Error::Invalid("external minimum size"));
    }
    if declared_size > i32::MAX as u64 {
        return Err(Error::Invalid("kernel size range"));
    }
    if bytes.first() != Some(&1) {
        return Err(Error::Invalid("external version"));
    }
    let offset = offset.ok_or(Error::Unsupported("external absent offset semantics"))?;
    if offset == 0 || offset > i32::MAX as u64 {
        return Err(Error::Invalid("external offset"));
    }
    let offset = usize::try_from(offset).map_err(|_| Error::Invalid("external offset"))?;
    let payload_start = offset
        .checked_add(4)
        .ok_or(Error::Invalid("frame overflow"))?;
    let payload_end = payload_start
        .checked_add(usize::try_from(declared_size).map_err(|_| Error::Invalid("size range"))?)
        .ok_or(Error::Invalid("frame overflow"))?;
    let crc_end = payload_end
        .checked_add(4)
        .filter(|&end| end <= bytes.len())
        .ok_or(Error::Invalid("truncated frame"))?;
    let _ = crc_end;
    if u64::from(u32::from_be_bytes(array(bytes, offset)?)) != declared_size {
        return Err(Error::Invalid("external declared size"));
    }
    match u32::from_le_bytes(array(bytes, payload_start)?) {
        PORTABLE_MAGIC => {}
        1_681_511_376 => return Err(Error::Unsupported("native DV magic")),
        _ => return Err(Error::Invalid("portable magic")),
    }
    let expected = u32::from_be_bytes(array(bytes, payload_end)?);
    if crc32(&bytes[payload_start..payload_end], &mut meter)? != expected {
        return Err(Error::Invalid("external CRC"));
    }
    scan_view(
        View::Bytes(bytes),
        payload_start + 4,
        payload_end,
        cardinality,
        allocation_rows_upper_bound,
        limits,
        bytes.len() as u64,
        0,
        meter,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Check {
        calls: usize,
        stop: Option<usize>,
    }
    impl Control for Check {
        type Error = u8;
        fn checkpoint(&mut self) -> Result<(), u8> {
            self.calls += 1;
            if self.stop == Some(self.calls) {
                Err(73)
            } else {
                Ok(())
            }
        }
    }
    fn payload(values: &[u16]) -> Vec<u8> {
        let mut out = PORTABLE_MAGIC.to_le_bytes().to_vec();
        out.extend_from_slice(&u64::from(!values.is_empty()).to_le_bytes());
        if !values.is_empty() {
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&NO_RUN_COOKIE.to_le_bytes());
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&((values.len() - 1) as u16).to_le_bytes());
            out.extend_from_slice(&16u32.to_le_bytes());
            for value in values {
                out.extend_from_slice(&value.to_le_bytes());
            }
        }
        out
    }
    fn frame(payload: &[u8]) -> Vec<u8> {
        let mut out = vec![1];
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(payload);
        let mut check = Check {
            calls: 0,
            stop: None,
        };
        let mut meter = Meter::new(&mut check, u64::MAX).unwrap();
        out.extend_from_slice(&crc32(payload, &mut meter).unwrap().to_be_bytes());
        out
    }
    fn run(bytes: &[u8], count: u64, rows: u64) -> Result<Summary, Error<u8>> {
        preflight_external(
            bytes,
            Some(1),
            (bytes.len() - 9) as u64,
            count,
            rows,
            Limits::default(),
            &mut Check {
                calls: 0,
                stop: None,
            },
        )
    }
    #[test]
    fn original_array_maximum_crc_cardinality_and_omitted_tail() {
        let bytes = frame(&payload(&[0, 255, 8191]));
        let summary = run(&bytes, 3, 16384).unwrap();
        assert_eq!(summary.highest, Some(8191));
        assert_eq!(summary.cardinality, 3);
        // A short mask is not padded with false: official projection retains
        // actual later physical rows; this check admits the bounded original.
        assert!(summary.highest.unwrap() + 1 < 16384);
        assert!(run(&bytes, 3, 8191).is_err());
        assert!(run(&bytes, 4, 16384).is_err());
        let mut crc = bytes.clone();
        *crc.last_mut().unwrap() ^= 1;
        assert_eq!(run(&crc, 3, 16384), Err(Error::Invalid("external CRC")));
        let empty = run(&frame(&payload(&[])), 0, 0).unwrap();
        assert_eq!(empty.highest, None);
    }
    #[test]
    fn absent_offset_and_hostile_high_bucket_never_reach_decoder() {
        let bytes = frame(&payload(&[1]));
        assert_eq!(
            preflight_external(
                &bytes,
                None,
                (bytes.len() - 9) as u64,
                1,
                16384,
                Limits::default(),
                &mut Check {
                    calls: 0,
                    stop: None
                }
            ),
            Err(Error::Unsupported("external absent offset semantics"))
        );
        let mut high = payload(&[1]);
        high[12..16].copy_from_slice(&1u32.to_le_bytes());
        assert_eq!(
            run(&frame(&high), 1, 16384),
            Err(Error::Invalid("deleted index outside allocation row bound"))
        );
        let mut stopped = Check {
            calls: 0,
            stop: Some(2),
        };
        assert_eq!(
            preflight_external(
                &bytes,
                Some(1),
                (bytes.len() - 9) as u64,
                1,
                16384,
                Limits::default(),
                &mut stopped
            ),
            Err(Error::Interrupted(73))
        );
    }
}
