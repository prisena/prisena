//! Borrowed strict keytab v2 format only; no credential or native ownership authority.
#![no_std]
#[cfg(test)]
extern crate std;

pub const MAX_RAW_KEYTAB_BYTES: usize = 45 * 1024;
pub const MAX_RECORD_HEADERS: usize = 256;
pub const MAX_LIVE_ENTRIES: usize = 64;
pub const MAX_COMPONENTS: usize = 8;
pub const MAX_TEXT_BYTES: usize = 255;
pub const MAX_KEY_BYTES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeytabErrorKind {
    InputLength,
    Version,
    Truncated,
    RecordLength,
    RecordLimit,
    EntryLimit,
    ComponentCount,
    TextLength,
    TextEncoding,
    TextControl,
    KeyLength,
    Padding,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeytabField {
    Version,
    RecordLength,
    Hole,
    Terminal,
    ComponentCount,
    Realm,
    Component,
    NameType,
    Timestamp,
    Kvno8,
    Kvno32,
    Enctype,
    KeyLength,
    Key,
    Padding,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeytabParseError {
    pub kind: KeytabErrorKind,
    pub field: KeytabField,
    pub offset: usize,
    pub record: Option<usize>,
}
impl core::fmt::Display for KeytabParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "Keytab v2 {:?}: {:?} at byte {} record {:?}",
            self.kind, self.field, self.offset, self.record
        )
    }
}
impl core::error::Error for KeytabParseError {}
#[derive(Clone, Copy)]
struct Span {
    start: u16,
    len: u16,
}
impl Span {
    const EMPTY: Self = Self { start: 0, len: 0 };
}
/// Private borrowed inventory; not an admitted native credential.
/// ```compile_fail
/// use prisena_hdfs_keytab_kernel::*;
/// fn dump(table: KeytabV2<'_>) { std::println!("{:?}",table); }
/// ```
pub struct KeytabV2<'a> {
    input: &'a [u8],
    spans: [Span; 64],
    records: usize,
    entries: usize,
}
impl<'a> KeytabV2<'a> {
    pub fn entry(&self, ordinal: usize) -> Option<KeytabEntryView<'a>> {
        let span = self.spans.get(ordinal).filter(|_| ordinal < self.entries)?;
        let start = usize::from(span.start);
        let end = start + usize::from(span.len);
        parse_entry(self.input.get(start..end)?, start, None).ok()
    }
    pub fn record_count(&self) -> usize {
        self.records
    }
    pub fn entry_count(&self) -> usize {
        self.entries
    }
}
/// Structured raw principal spans; no text formatting or implicit selection.
/// ```compile_fail
/// use prisena_hdfs_keytab_kernel::*;
/// fn dump(principal: KeytabPrincipalView<'_>) { std::println!("{:?}",principal); }
/// ```
pub struct KeytabPrincipalView<'a> {
    realm: &'a str,
    components: [&'a str; 8],
    count: usize,
    name_type: u32,
}
impl<'a> KeytabPrincipalView<'a> {
    pub fn realm(&self) -> &'a str {
        self.realm
    }
    pub fn component_count(&self) -> usize {
        self.count
    }
    pub fn component(&self, ordinal: usize) -> Option<&'a str> {
        self.components
            .get(ordinal)
            .copied()
            .filter(|_| ordinal < self.count)
    }
    pub fn name_type_bits(&self) -> u32 {
        self.name_type
    }
}
/// Secret-bearing borrowed entry with no formatter or serialization contract.
/// ```compile_fail
/// use prisena_hdfs_keytab_kernel::*;
/// fn dump(entry: KeytabEntryView<'_>) { std::println!("{}",entry); }
/// ```
pub struct KeytabEntryView<'a> {
    principal: KeytabPrincipalView<'a>,
    timestamp: u32,
    kvno8: u8,
    kvno32: Option<u32>,
    enctype: u16,
    key: &'a [u8],
    padding: usize,
}
impl<'a> KeytabEntryView<'a> {
    pub fn principal(&self) -> KeytabPrincipalView<'a> {
        KeytabPrincipalView {
            realm: self.principal.realm,
            components: self.principal.components,
            count: self.principal.count,
            name_type: self.principal.name_type,
        }
    }
    pub fn timestamp_bits(&self) -> u32 {
        self.timestamp
    }
    pub fn kvno8(&self) -> u8 {
        self.kvno8
    }
    pub fn kvno32_word(&self) -> Option<u32> {
        self.kvno32
    }
    pub fn effective_kvno(&self) -> u32 {
        self.kvno32
            .filter(|n| *n != 0)
            .unwrap_or(u32::from(self.kvno8))
    }
    pub fn enctype_wire_bits(&self) -> u16 {
        self.enctype
    }
    pub fn enctype_mit(&self) -> i32 {
        i32::from(self.enctype as i16)
    }
    pub fn key_bytes(&self) -> &'a [u8] {
        self.key
    }
    pub fn residual_padding_bytes(&self) -> usize {
        self.padding
    }
}
fn error(
    kind: KeytabErrorKind,
    field: KeytabField,
    offset: usize,
    record: Option<usize>,
) -> KeytabParseError {
    KeytabParseError {
        kind,
        field,
        offset,
        record,
    }
}
struct Cursor<'a> {
    input: &'a [u8],
    pos: usize,
    base: usize,
    record: Option<usize>,
}
impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize, field: KeytabField) -> Result<&'a [u8], KeytabParseError> {
        let end = self
            .pos
            .checked_add(len)
            .filter(|n| *n <= self.input.len())
            .ok_or_else(|| {
                error(
                    KeytabErrorKind::Truncated,
                    field,
                    self.base + self.pos,
                    self.record,
                )
            })?;
        let out = &self.input[self.pos..end];
        self.pos = end;
        Ok(out)
    }
    fn u8(&mut self, field: KeytabField) -> Result<u8, KeytabParseError> {
        Ok(self.take(1, field)?[0])
    }
    fn u16(&mut self, field: KeytabField) -> Result<u16, KeytabParseError> {
        let b = self.take(2, field)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn u32(&mut self, field: KeytabField) -> Result<u32, KeytabParseError> {
        let b = self.take(4, field)?;
        Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn text(&mut self, field: KeytabField) -> Result<&'a str, KeytabParseError> {
        let at = self.pos;
        let len = usize::from(self.u16(field)?);
        if !(1..=MAX_TEXT_BYTES).contains(&len) {
            return Err(error(
                KeytabErrorKind::TextLength,
                field,
                self.base + at,
                self.record,
            ));
        }
        let start = self.pos;
        let b = self.take(len, field)?;
        let text = core::str::from_utf8(b).map_err(|e| {
            error(
                KeytabErrorKind::TextEncoding,
                field,
                self.base + start + e.valid_up_to(),
                self.record,
            )
        })?;
        if let Some((offset, _)) = text.char_indices().find(|(_, c)| c.is_control()) {
            return Err(error(
                KeytabErrorKind::TextControl,
                field,
                self.base + start + offset,
                self.record,
            ));
        }
        Ok(text)
    }
}
fn parse_entry<'a>(
    input: &'a [u8],
    base: usize,
    record: Option<usize>,
) -> Result<KeytabEntryView<'a>, KeytabParseError> {
    let mut c = Cursor {
        input,
        pos: 0,
        base,
        record,
    };
    let count = usize::from(c.u16(KeytabField::ComponentCount)?);
    if !(1..=MAX_COMPONENTS).contains(&count) {
        return Err(error(
            KeytabErrorKind::ComponentCount,
            KeytabField::ComponentCount,
            base,
            record,
        ));
    }
    let realm = c.text(KeytabField::Realm)?;
    let mut components = [""; 8];
    for component in &mut components[..count] {
        *component = c.text(KeytabField::Component)?;
    }
    let name_type = c.u32(KeytabField::NameType)?;
    let timestamp = c.u32(KeytabField::Timestamp)?;
    let kvno8 = c.u8(KeytabField::Kvno8)?;
    let enctype = c.u16(KeytabField::Enctype)?;
    let key_at = c.pos;
    let length = usize::from(c.u16(KeytabField::KeyLength)?);
    if !(1..=MAX_KEY_BYTES).contains(&length) {
        return Err(error(
            KeytabErrorKind::KeyLength,
            KeytabField::KeyLength,
            base + key_at,
            record,
        ));
    }
    let key = c.take(length, KeytabField::Key)?;
    let kvno32 = if input.len() - c.pos >= 4 {
        Some(c.u32(KeytabField::Kvno32)?)
    } else {
        None
    };
    let padding = input.len() - c.pos;
    if let Some(offset) = input[c.pos..].iter().position(|b| *b != 0) {
        return Err(error(
            KeytabErrorKind::Padding,
            KeytabField::Padding,
            base + c.pos + offset,
            record,
        ));
    }
    Ok(KeytabEntryView {
        principal: KeytabPrincipalView {
            realm,
            components,
            count,
            name_type,
        },
        timestamp,
        kvno8,
        kvno32,
        enctype,
        key,
        padding,
    })
}
/// Fully validate the strict v2 byte format before returning any borrowed view.
/// It performs no I/O, native allocation, algorithm admission or principal selection.
/// The result cannot escape its original secret-bearing bytes:
/// ```compile_fail
/// use prisena_hdfs_keytab_kernel::*;
/// fn escape() -> KeytabV2<'static> {
///     let input=[5,2];
///     parse_keytab_v2(&input).unwrap()
/// }
/// ```
/// An entry also remains borrowed even after dropping its table view:
/// ```compile_fail
/// use prisena_hdfs_keytab_kernel::*;
/// fn escape_entry() -> KeytabEntryView<'static> {
///     let mut input=[0u8;59];
///     input[..27].copy_from_slice(&[5,2,0,0,0,53,0,1,0,1,82,0,1,117,0,0,0,1,0,0,0,0,7,0,20,0,32]);
///     parse_keytab_v2(&input).unwrap().entry(0).unwrap()
/// }
/// ```
pub fn parse_keytab_v2(input: &[u8]) -> Result<KeytabV2<'_>, KeytabParseError> {
    if input.len() > MAX_RAW_KEYTAB_BYTES {
        return Err(error(
            KeytabErrorKind::InputLength,
            KeytabField::Version,
            0,
            None,
        ));
    }
    let mut c = Cursor {
        input,
        pos: 0,
        base: 0,
        record: None,
    };
    if c.take(2, KeytabField::Version)? != [5, 2] {
        return Err(error(
            KeytabErrorKind::Version,
            KeytabField::Version,
            0,
            None,
        ));
    }
    let mut out = KeytabV2 {
        input,
        spans: [Span::EMPTY; 64],
        records: 0,
        entries: 0,
    };
    while c.pos < input.len() {
        c.record = Some(out.records);
        let at = c.pos;
        let size = c.u32(KeytabField::RecordLength)? as i32;
        out.records += 1;
        if out.records > MAX_RECORD_HEADERS {
            return Err(error(
                KeytabErrorKind::RecordLimit,
                KeytabField::RecordLength,
                at,
                c.record,
            ));
        }
        if size < 0 {
            let length = size.checked_neg().ok_or_else(|| {
                error(
                    KeytabErrorKind::RecordLength,
                    KeytabField::RecordLength,
                    at,
                    c.record,
                )
            })? as usize;
            let start = c.pos;
            let hole = c.take(length, KeytabField::Hole)?;
            if let Some(offset) = hole.iter().position(|b| *b != 0) {
                return Err(error(
                    KeytabErrorKind::Padding,
                    KeytabField::Hole,
                    start + offset,
                    c.record,
                ));
            }
            continue;
        }
        if size == 0 {
            if let Some(offset) = input[c.pos..].iter().position(|b| *b != 0) {
                return Err(error(
                    KeytabErrorKind::Padding,
                    KeytabField::Terminal,
                    c.pos + offset,
                    c.record,
                ));
            }
            break;
        }
        if out.entries == MAX_LIVE_ENTRIES {
            return Err(error(
                KeytabErrorKind::EntryLimit,
                KeytabField::RecordLength,
                at,
                c.record,
            ));
        }
        let start = c.pos;
        let bytes = c.take(size as usize, KeytabField::RecordLength)?;
        parse_entry(bytes, start, c.record)?;
        out.spans[out.entries] = Span {
            start: u16::try_from(start).map_err(|_| {
                error(
                    KeytabErrorKind::RecordLength,
                    KeytabField::RecordLength,
                    at,
                    c.record,
                )
            })?,
            len: u16::try_from(bytes.len()).map_err(|_| {
                error(
                    KeytabErrorKind::RecordLength,
                    KeytabField::RecordLength,
                    at,
                    c.record,
                )
            })?,
        };
        out.entries += 1;
    }
    Ok(out)
}
#[cfg(test)]
mod tests;
