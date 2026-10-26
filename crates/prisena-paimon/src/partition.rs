//! Bounded schema-bound partition BinaryRows and key=value path spelling.
//!
//! The wire is the Java2.1 byte-array SerializationUtils representation: a
//! big-endian i32 arity followed by little-endian BinaryRow memory. It is not
//! the DataOutputView overload, which adds a separate length prefix. This
//! module opens no path and grants no source, native row or containment proof.
//! Callers prepay output and working storage before entry and keep borrowed
//! original row bytes alive. Limits are requested-storage/work bounds, not RSS.

use crate::json::{LogicalType, Schema};
use std::fmt::{self, Write as _};
use std::mem::size_of;

const MAX_FIELDS: usize = 64;
const MAX_WORKING_STORAGE_BYTES: usize = 4096;
const DEFAULT_NAME: &str = "__DEFAULT_PARTITION__";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Options<'a> {
    /// The exact effective table option, not a filename discovered on disk.
    pub default_name: &'a str,
    /// Java's legacy toString mode. DATE then spells its epoch-day integer.
    pub legacy_name: bool,
}
impl Default for Options<'static> {
    fn default() -> Self {
        Self {
            default_name: DEFAULT_NAME,
            legacy_name: true,
        }
    }
}

/// Every axis can only narrow this finite profile. The native caller still
/// chooses its own smaller path/member/FD policy and original total payment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub max_schema_fields: usize,
    pub max_fields: usize,
    pub max_row_bytes: usize,
    pub max_string_bytes: usize,
    pub max_name_bytes: usize,
    pub max_component_bytes: usize,
    pub max_path_bytes: usize,
    pub max_output_bytes: usize,
    pub max_work_steps: u64,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_schema_fields: 512,
            max_fields: MAX_FIELDS,
            max_row_bytes: 64 * 1024,
            max_string_bytes: 8 * 1024,
            max_name_bytes: 255,
            max_component_bytes: 255,
            max_path_bytes: 4096,
            max_output_bytes: 16 * 1024,
            max_work_steps: 16 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Value<'a> {
    Null,
    Boolean(bool),
    Int(i32),
    BigInt(i64),
    /// Original epoch days; legacy formatting never changes this evidence.
    Date(i32),
    /// Exact valid UTF-8 borrowed from the original BinaryRow, before folding.
    String(&'a str),
}

#[derive(Debug, Eq, PartialEq)]
pub struct Partition<'a> {
    relative_path: String,
    values: Vec<Value<'a>>,
    requested_storage_bytes: usize,
}
impl<'a> Partition<'a> {
    /// Empty for no partition keys; otherwise escaped key=value/ components.
    /// Percent escapes are literal filename bytes, never a URI to decode.
    pub fn relative_path(&self) -> &str {
        &self.relative_path
    }
    pub fn values(&self) -> &[Value<'a>] {
        &self.values
    }
    /// Inline result plus exact String/Vec requested capacities. Excludes the
    /// borrowed schema/row/options and allocator metadata/native controls.
    pub fn requested_storage_bytes(&self) -> usize {
        self.requested_storage_bytes
    }
    pub fn into_relative_path(self) -> String {
        self.relative_path
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Error<E> {
    Interrupted(E),
    Invalid(&'static str),
    Unsupported(&'static str),
    Limit(&'static str),
    Allocation,
}
impl<E> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Interrupted(_) => f.write_str("Paimon partition interrupted"),
            Self::Invalid(reason) => write!(f, "Invalid Paimon partition: {reason}"),
            Self::Unsupported(reason) => write!(f, "Unadmitted Paimon partition: {reason}"),
            Self::Limit(axis) => write!(f, "Paimon partition limit exceeded: {axis}"),
            Self::Allocation => f.write_str("Cannot allocate admitted Paimon partition output"),
        }
    }
}
impl<E: fmt::Debug> std::error::Error for Error<E> {}

struct Budget<F> {
    limits: Limits,
    remaining: u64,
    checkpoint: F,
}
impl<F> Budget<F> {
    fn charge<E>(&mut self, steps: usize) -> Result<(), Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        (self.checkpoint)().map_err(Error::Interrupted)?;
        let steps = u64::try_from(steps).map_err(|_| Error::Limit("work"))?;
        self.remaining = self
            .remaining
            .checked_sub(steps)
            .ok_or(Error::Limit("work"))?;
        Ok(())
    }
}

struct Plan<'schema, 'row> {
    names: [&'schema str; MAX_FIELDS],
    values: [Value<'row>; MAX_FIELDS],
    len: usize,
    path_bytes: usize,
}
/// Fixed preflight workspace plus one bounded scalar-rendering buffer. This
/// source-level Layout quote is not a machine-stack, allocator or native P/W
/// qualification; caller captures and error storage remain separate payment.
pub fn working_storage_bytes() -> usize {
    size_of::<Plan<'static, 'static>>() + size_of::<Text<'static>>()
}

#[derive(Clone, Copy)]
enum Kind {
    Boolean,
    Int,
    BigInt,
    Date,
    String,
}
fn kind<E>(logical: &LogicalType) -> Result<(Kind, bool), Error<E>> {
    let LogicalType::Scalar(text) = logical else {
        return Err(Error::Unsupported("constructed partition type"));
    };
    let (text, nullable) = text
        .strip_suffix(" NOT NULL")
        .map_or((text.as_str(), true), |text| (text, false));
    let kind = match text {
        "BOOLEAN" => Kind::Boolean,
        "INT" => Kind::Int,
        "BIGINT" => Kind::BigInt,
        "DATE" => Kind::Date,
        "STRING" => Kind::String,
        _ => return Err(Error::Unsupported("partition type")),
    };
    Ok((kind, nullable))
}

fn policy<E>(limits: Limits) -> Result<(), Error<E>> {
    let hard = Limits::default();
    macro_rules! ceiling {
        ($($axis:ident),+ $(,)?) => { $(
            if limits.$axis > hard.$axis {
                return Err(Error::Limit("policy"));
            }
        )+ };
    }
    ceiling!(
        max_schema_fields,
        max_fields,
        max_row_bytes,
        max_string_bytes,
        max_name_bytes,
        max_component_bytes,
        max_path_bytes,
        max_output_bytes,
        max_work_steps,
    );
    Ok(())
}
fn name<E>(text: &str, limits: Limits) -> Result<(), Error<E>> {
    if text.len() > limits.max_name_bytes {
        return Err(Error::Limit("name bytes"));
    }
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err(Error::Invalid("partition key name"));
    }
    Ok(())
}
fn word<E>(body: &[u8], offset: usize) -> Result<[u8; 8], Error<E>> {
    body.get(offset..offset + 8)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Error::Invalid("field slot"))
}
struct Row<'a> {
    body: &'a [u8],
    fixed: usize,
    bitmap: usize,
    used_end: usize,
}
impl<'a> Row<'a> {
    fn value<E, F>(
        &mut self,
        index: usize,
        kind: Kind,
        nullable: bool,
        budget: &mut Budget<F>,
    ) -> Result<Value<'a>, Error<E>>
    where
        F: FnMut() -> Result<(), E>,
    {
        let body = self.body;
        let fixed = self.fixed;
        let bitmap = self.bitmap;
        let used_end = &mut self.used_end;
        budget.charge(1)?;
        let null = body[(index + 8) / 8] & (1 << ((index + 8) % 8)) != 0;
        if null {
            return if nullable {
                Ok(Value::Null)
            } else {
                Err(Error::Invalid("null in NOT NULL partition field"))
            };
        }
        let offset = bitmap + index * 8;
        let slot = word(body, offset)?;
        Ok(match kind {
            Kind::Boolean => match slot[0] {
                0 => Value::Boolean(false),
                1 => Value::Boolean(true),
                _ => return Err(Error::Unsupported("noncanonical boolean")),
            },
            Kind::Int | Kind::Date => {
                let number = i32::from_le_bytes([slot[0], slot[1], slot[2], slot[3]]);
                if matches!(kind, Kind::Date) {
                    Value::Date(number)
                } else {
                    Value::Int(number)
                }
            }
            Kind::BigInt => Value::BigInt(i64::from_le_bytes(slot)),
            Kind::String => {
                let (start, len) = if slot[7] & 0x80 != 0 {
                    let len = usize::from(slot[7] & 0x7f);
                    if len > 7 {
                        return Err(Error::Invalid("inline string length"));
                    }
                    (offset, len)
                } else {
                    let raw = u64::from_le_bytes(slot);
                    let start = (raw >> 32) as usize;
                    let len = (raw & 0xffff_ffff) as usize;
                    if start < fixed || !start.is_multiple_of(8) {
                        return Err(Error::Unsupported("string offset outside variable layout"));
                    }
                    (start, len)
                };
                if len > budget.limits.max_string_bytes {
                    return Err(Error::Limit("string bytes"));
                }
                let end = start
                    .checked_add(len)
                    .ok_or(Error::Invalid("string range"))?;
                let bytes = body.get(start..end).ok_or(Error::Invalid("string range"))?;
                if slot[7] & 0x80 == 0 {
                    let padded = end
                        .checked_add(7)
                        .map(|end| end & !7)
                        .ok_or(Error::Invalid("string padding"))?;
                    if padded > body.len() {
                        return Err(Error::Invalid("string padding"));
                    }
                    *used_end = (*used_end).max(padded);
                }
                budget.charge(len)?;
                let text = std::str::from_utf8(bytes)
                    .map_err(|_| Error::Unsupported("partition string UTF-8"))?;
                budget.charge(1)?;
                Value::String(text)
            }
        })
    }
}

struct Scalar {
    bytes: [u8; 32],
    len: usize,
}
impl Scalar {
    fn new() -> Self {
        Self {
            bytes: [0; 32],
            len: 0,
        }
    }
}
impl fmt::Write for Scalar {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.len.checked_add(text.len()).ok_or(fmt::Error)?;
        let target = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
        target.copy_from_slice(text.as_bytes());
        self.len = end;
        Ok(())
    }
}
enum Text<'a> {
    Borrowed(&'a str),
    Scalar(Scalar),
}
impl Text<'_> {
    fn as_str<E>(&self) -> Result<&str, Error<E>> {
        match self {
            Self::Borrowed(text) => Ok(text),
            Self::Scalar(value) => std::str::from_utf8(&value.bytes[..value.len])
                .map_err(|_| Error::Invalid("scalar rendering")),
        }
    }
}
fn java_blank<E, F>(text: &str, budget: &mut Budget<F>) -> Result<bool, Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    for ch in text.chars() {
        budget.charge(ch.len_utf8())?;
        if !matches!(ch, '\u{0009}'..='\u{000d}' | '\u{001c}'..='\u{0020}'
            | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}'
            | '\u{2028}'..='\u{2029}' | '\u{205f}' | '\u{3000}')
        {
            return Ok(false);
        }
    }
    Ok(true)
}
fn text<'a, E, F>(
    value: Value<'a>,
    options: Options<'a>,
    budget: &mut Budget<F>,
) -> Result<Text<'a>, Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    budget.charge(1)?;
    let mut scalar = Scalar::new();
    let write = match value {
        Value::Null => return Ok(Text::Borrowed(options.default_name)),
        Value::Boolean(value) => return Ok(Text::Borrowed(if value { "true" } else { "false" })),
        Value::String(value) => {
            return Ok(Text::Borrowed(if java_blank(value, budget)? {
                options.default_name
            } else {
                value
            }));
        }
        Value::Int(value) => write!(scalar, "{value}"),
        Value::BigInt(value) => write!(scalar, "{value}"),
        Value::Date(value) if options.legacy_name => write!(scalar, "{value}"),
        Value::Date(value) => {
            // A finite Gregorian range avoids guessing Java's expanded-year
            // spelling. Days outside year0001..9999 explicitly refuse.
            if !(-719_162..=2_932_896).contains(&value) {
                return Err(Error::Unsupported("DATE outside year 0001..9999"));
            }
            let z = i64::from(value) + 719_468;
            let era = z.div_euclid(146_097);
            let day_of_era = z - era * 146_097;
            let year_of_era =
                (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
            let mut year = year_of_era + era * 400;
            let day_of_year =
                day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
            let month_index = (5 * day_of_year + 2) / 153;
            let day = day_of_year - (153 * month_index + 2) / 5 + 1;
            let month = month_index + if month_index < 10 { 3 } else { -9 };
            year += if month <= 2 { 1 } else { 0 };
            write!(scalar, "{year:04}-{month:02}-{day:02}")
        }
    };
    write.map_err(|_| Error::Limit("scalar rendering"))?;
    budget.charge(scalar.len)?;
    Ok(Text::Scalar(scalar))
}
fn escape(byte: u8) -> bool {
    matches!(
        byte,
        0x00..=0x1f
            | 0x7f
            | b'"'
            | b'#'
            | b'%'
            | b'\''
            | b'*'
            | b'/'
            | b':'
            | b'='
            | b'?'
            | b'\\'
            | b'{'
            | b'}'
            | b'['
            | b']'
            | b'^'
    )
}
fn escaped_len<E, F>(text: &str, budget: &mut Budget<F>) -> Result<usize, Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    let mut length = 0usize;
    for byte in text.bytes() {
        budget.charge(1)?;
        length = length
            .checked_add(if escape(byte) { 3 } else { 1 })
            .ok_or(Error::Limit("escaped bytes"))?;
    }
    Ok(length)
}
fn append<E, F>(output: &mut String, text: &str, budget: &mut Budget<F>) -> Result<(), Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    // Append UTF-8 runs intact; only the finite ASCII Hive set is escaped.
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut start = 0;
    for (at, byte) in text.bytes().enumerate() {
        budget.charge(1)?;
        if escape(byte) {
            output.push_str(&text[start..at]);
            output.push('%');
            output.push(HEX[(byte >> 4) as usize] as char);
            output.push(HEX[(byte & 15) as usize] as char);
            start = at + 1;
        }
    }
    output.push_str(&text[start..]);
    Ok(())
}

/// Decode the partition-only row in the exact `schema.partition_keys` order.
/// The full selected Schema resolves names/types, never a directory listing.
/// Options must be the caller's exact effective table options. This finite
/// entrance supports key=value layout only; it does not decide whether other
/// table options, data files, buckets, PK, evolution or a native row profile are
/// admissible. Repeated/aliased resulting paths need the caller's source policy.
///
/// All geometry, UTF-8, schema/type/null checks and the complete path/output
/// quote precede either heap constructor. No partial output escapes failures.
fn plan<'s, 'r, E, F>(
    schema: &'s Schema,
    serialized: &'r [u8],
    options: Options<'_>,
    budget: &mut Budget<F>,
) -> Result<(Plan<'s, 'r>, usize), Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    let limits = budget.limits;
    policy(limits)?;
    if working_storage_bytes() > MAX_WORKING_STORAGE_BYTES {
        return Err(Error::Unsupported("partition workspace Layout"));
    }
    budget.charge(1)?;
    if schema.fields.len() > limits.max_schema_fields
        || schema.partition_keys.len() > limits.max_fields
    {
        return Err(Error::Limit("schema/partition fields"));
    }
    if serialized.len() > limits.max_row_bytes {
        return Err(Error::Limit("row bytes"));
    }
    if options.default_name.len() > limits.max_string_bytes {
        return Err(Error::Limit("default name bytes"));
    }
    if options.default_name.is_empty() {
        return Err(Error::Unsupported("empty default partition name"));
    }
    let prefix: [u8; 4] = serialized
        .get(..4)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(Error::Invalid("arity prefix"))?;
    let arity = i32::from_be_bytes(prefix);
    if arity < 0 || arity as usize != schema.partition_keys.len() {
        return Err(Error::Invalid("partition row arity"));
    }
    let arity = arity as usize;
    let bitmap = (arity + 8).div_ceil(64) * 8;
    let fixed = bitmap + arity * 8;
    let body = &serialized[4..];
    if body.len() < fixed || !body.len().is_multiple_of(8) {
        return Err(Error::Invalid("fixed row extent/alignment"));
    }
    if body[0] > 3 {
        return Err(Error::Unsupported("row kind"));
    }
    for bit in arity + 8..bitmap * 8 {
        budget.charge(1)?;
        if body[bit / 8] & (1 << (bit % 8)) != 0 {
            return Err(Error::Unsupported("nonzero unused null bits"));
        }
    }
    let mut plan = Plan {
        names: [""; MAX_FIELDS],
        values: [Value::Null; MAX_FIELDS],
        len: arity,
        path_bytes: 0,
    };
    let mut row = Row {
        body,
        fixed,
        bitmap,
        used_end: fixed,
    };
    for (index, key) in schema.partition_keys.iter().enumerate() {
        name(key, limits)?;
        for previous in &schema.partition_keys[..index] {
            budget.charge(key.len().max(previous.len()))?;
            if previous == key {
                return Err(Error::Invalid("duplicate partition key"));
            }
        }
        let mut selected = None;
        for field in &schema.fields {
            name(&field.name, limits)?;
            budget.charge(key.len().max(field.name.len()))?;
            if field.name == *key {
                if selected.is_some() {
                    return Err(Error::Invalid("ambiguous partition field"));
                }
                selected = Some(field);
            }
        }
        let field = selected.ok_or(Error::Invalid("missing partition field"))?;
        let (kind, nullable) = kind(&field.logical_type)?;
        let decoded = row.value(index, kind, nullable, budget)?;
        let rendered = text(decoded, options, budget)?;
        let value_bytes = escaped_len(rendered.as_str()?, budget)?;
        let key_bytes = escaped_len(key, budget)?;
        let component = key_bytes
            .checked_add(1)
            .and_then(|length| length.checked_add(value_bytes))
            .ok_or(Error::Limit("component bytes"))?;
        if component > limits.max_component_bytes {
            return Err(Error::Limit("component bytes"));
        }
        plan.path_bytes = plan
            .path_bytes
            .checked_add(component + 1)
            .ok_or(Error::Limit("path bytes"))?;
        if plan.path_bytes > limits.max_path_bytes {
            return Err(Error::Limit("path bytes"));
        }
        plan.names[index] = key;
        plan.values[index] = decoded;
    }
    if row.used_end != body.len() {
        return Err(Error::Unsupported("unreferenced variable row bytes"));
    }
    let requested = arity
        .checked_mul(size_of::<Value<'_>>())
        .and_then(|bytes| bytes.checked_add(plan.path_bytes))
        .and_then(|bytes| bytes.checked_add(size_of::<Partition<'_>>()))
        .ok_or(Error::Limit("output bytes"))?;
    if requested > limits.max_output_bytes {
        return Err(Error::Limit("output bytes"));
    }
    budget.charge(1)?;
    Ok((plan, requested))
}

/// Allocation-free geometry, value and complete path/output measurement.
/// It validates through the same preflight as `decode`; this quote grants no
/// source authority or native allocation payment. Rendering has its own work.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Measurement {
    path_bytes: usize,
    requested_storage_bytes: usize,
    work_steps: u64,
}
impl Measurement {
    pub fn path_bytes(&self) -> usize {
        self.path_bytes
    }
    pub fn requested_storage_bytes(&self) -> usize {
        self.requested_storage_bytes
    }
    /// Charged preflight policy steps, not a measured CPU instruction count.
    /// The shared preflight plus rendering costs at most twice this quote plus
    /// two steps; callers composing a global policy can reserve that before
    /// constructing destination storage.
    pub fn work_steps(&self) -> u64 {
        self.work_steps
    }
}
pub fn measure<E, F>(
    schema: &Schema,
    serialized: &[u8],
    options: Options<'_>,
    limits: Limits,
    checkpoint: F,
) -> Result<Measurement, Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    let mut budget = Budget {
        limits,
        remaining: limits.max_work_steps,
        checkpoint,
    };
    let (plan, requested) = plan(schema, serialized, options, &mut budget)?;
    Ok(Measurement {
        path_bytes: plan.path_bytes,
        requested_storage_bytes: requested,
        work_steps: limits.max_work_steps - budget.remaining,
    })
}

fn render<E, F>(
    plan: &Plan<'_, '_>,
    options: Options<'_>,
    relative_path: &mut String,
    budget: &mut Budget<F>,
) -> Result<(), Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    if relative_path.capacity() - relative_path.len() < plan.path_bytes {
        return Err(Error::Limit("destination capacity"));
    }
    let start = relative_path.len();
    for index in 0..plan.len {
        let rendered = text(plan.values[index], options, budget)?;
        append(relative_path, plan.names[index], budget)?;
        relative_path.push('=');
        append(relative_path, rendered.as_str()?, budget)?;
        relative_path.push('/');
    }
    budget.charge(1)?;
    if relative_path.len() - start != plan.path_bytes {
        return Err(Error::Invalid("path quote disagreement"));
    }
    Ok(())
}

/// Internal composition seam: render into already paid, sufficient capacity,
/// using exactly the same allocation-free preflight and renderer as `decode`.
/// It never grows the destination. On interruption the caller owns and drops
/// its possibly partial destination; no standalone Partition is constructed.
pub(crate) fn render_path_into<E, F>(
    schema: &Schema,
    serialized: &[u8],
    options: Options<'_>,
    limits: Limits,
    destination: &mut String,
    checkpoint: F,
) -> Result<(), Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    let mut budget = Budget {
        limits,
        remaining: limits.max_work_steps,
        checkpoint,
    };
    let (plan, _) = plan(schema, serialized, options, &mut budget)?;
    render(&plan, options, destination, &mut budget)
}

pub fn decode<'a, E, F>(
    schema: &Schema,
    serialized: &'a [u8],
    options: Options<'_>,
    limits: Limits,
    checkpoint: F,
) -> Result<Partition<'a>, Error<E>>
where
    F: FnMut() -> Result<(), E>,
{
    let mut budget = Budget {
        limits,
        remaining: limits.max_work_steps,
        checkpoint,
    };
    let (plan, requested) = plan(schema, serialized, options, &mut budget)?;
    let mut relative_path = String::new();
    relative_path
        .try_reserve_exact(plan.path_bytes)
        .map_err(|_| Error::Allocation)?;
    let mut values = Vec::new();
    values
        .try_reserve_exact(plan.len)
        .map_err(|_| Error::Allocation)?;
    if relative_path.capacity() != plan.path_bytes || values.capacity() != plan.len {
        return Err(Error::Allocation);
    }
    render(&plan, options, &mut relative_path, &mut budget)?;
    values.extend_from_slice(&plan.values[..plan.len]);
    Ok(Partition {
        relative_path,
        values,
        requested_storage_bytes: requested,
    })
}

#[cfg(test)]
#[path = "partition_tests.rs"]
pub(crate) mod tests;
