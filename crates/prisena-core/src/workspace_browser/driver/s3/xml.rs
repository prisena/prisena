//! Incremental ListObjectsV2 decoding. Only one bounded lexical unit is
//! presented to quick-xml at a time; neither the body nor an unbounded XML
//! event is collected. The bounded stack checks document structure across
//! those units. DTDs/extension entities and non-UTF-8 XML are not admitted.

use super::*;
use quick_xml::{Reader, events::Event};

#[derive(Clone, Copy, Debug)]
pub(super) struct XmlLimits {
    pub body: usize,
    pub element: usize,
    pub text: usize,
    pub items: usize,
    pub name: usize,
    pub metadata: usize,
    pub token: usize,
    pub depth: usize,
    pub retained: usize,
}

impl XmlLimits {
    /// Conservative reservation, including working item, output and parser
    /// buffers. Transport/TLS and allocator bookkeeping are not measured here.
    pub fn reservation(self) -> Option<usize> {
        let item = size_of::<NativeEntry>()
            .checked_add(self.name)?
            .checked_add(self.metadata)?;
        item.checked_mul(self.items.checked_add(1)?)?
            .checked_add(self.element.checked_mul(3)?)?
            .checked_add(self.text)?
            .checked_add(self.depth.checked_mul(size_of::<Tag>())?)?
            .checked_add(self.token.checked_mul(2)?)?
            .checked_add(MAX_KEY_BYTES * 3)
    }
}

#[derive(Clone, Copy)]
struct Tag {
    bytes: [u8; 64],
    length: usize,
}

impl Tag {
    fn new(name: &[u8]) -> Result<Self, BrowserFailure> {
        if name.is_empty()
            || name.len() > 64
            || !name[0].is_ascii_alphabetic()
            || !name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        let mut tag = Self {
            bytes: [0; 64],
            length: name.len(),
        };
        tag.bytes[..name.len()].copy_from_slice(name);
        Ok(tag)
    }

    fn name(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

#[derive(Default)]
struct Item {
    key: Option<Vec<u8>>,
    key_seen: bool,
    invalid_key: bool,
    size: Option<u64>,
    modified: Option<BrowserModifiedTime>,
    etag: Option<String>,
}

pub(super) struct Page {
    pub entries: Vec<NativeEntry>,
    pub token: Option<String>,
    pub truncated: bool,
    pub omissions: OmissionCounts,
    pub items: u64,
    pub peak_capacity: usize,
}

pub(super) struct RejectedPage {
    pub failure: BrowserFailure,
    pub omissions: OmissionCounts,
    pub peak_capacity: usize,
}

pub(super) struct ListParser {
    limits: XmlLimits,
    prefix: Vec<u8>,
    unit: Vec<u8>,
    text: Vec<u8>,
    stack: Vec<Tag>,
    quote: Option<u8>,
    markup: bool,
    root_seen: bool,
    root_closed: bool,
    declaration_seen: bool,
    document_started: bool,
    encoding_seen: bool,
    truncated: Option<bool>,
    token: Option<String>,
    token_seen: bool,
    item: Item,
    entries: Vec<NativeEntry>,
    entry_payload_capacity: usize,
    items: usize,
    pub omissions: OmissionCounts,
    pub body_bytes: u64,
    pub peak_capacity: usize,
}

impl ListParser {
    pub fn new(limits: XmlLimits, prefix: &[u8]) -> Result<Self, BrowserFailure> {
        if limits.items == 0
            || limits.items > 1000
            || limits.depth < 3
            || limits.depth > 32
            || limits.element == 0
            || limits.text == 0
            || prefix.len() > MAX_KEY_BYTES
            || limits.name == 0
            || limits.name > MAX_KEY_BYTES
            || limits.token > MAX_TOKEN_BYTES
            || limits
                .reservation()
                .is_none_or(|bytes| bytes > limits.retained)
        {
            return Err(limited(BrowserLimitReason::ProtocolInput));
        }
        let mut parser = Self {
            limits,
            prefix: prefix.to_vec(),
            unit: Vec::with_capacity(limits.element),
            text: Vec::with_capacity(limits.text),
            stack: Vec::with_capacity(limits.depth),
            quote: None,
            markup: false,
            root_seen: false,
            root_closed: false,
            declaration_seen: false,
            document_started: false,
            encoding_seen: false,
            truncated: None,
            token: None,
            token_seen: false,
            item: Item::default(),
            entries: Vec::with_capacity(limits.items),
            entry_payload_capacity: 0,
            items: 0,
            omissions: OmissionCounts::default(),
            body_bytes: 0,
            peak_capacity: 0,
        };
        parser.measure();
        Ok(parser)
    }

    pub fn feed(&mut self, chunk: &[u8]) -> Result<(), BrowserFailure> {
        self.body_bytes = self.body_bytes.saturating_add(chunk.len() as u64);
        if self.body_bytes > self.limits.body as u64 {
            return Err(limited(BrowserLimitReason::ProtocolInput));
        }
        for &byte in chunk {
            if !self.markup && byte == b'<' {
                self.flush()?;
                self.markup = true;
            }
            if self.unit.len() == self.limits.element {
                return Err(limited(BrowserLimitReason::ProtocolInput));
            }
            self.unit.push(byte);
            if self.markup {
                let complete = if self.unit.starts_with(b"<!--") {
                    self.unit.ends_with(b"-->")
                } else if self.unit.starts_with(b"<![CDATA[") {
                    self.unit.ends_with(b"]]>")
                } else if self.unit.starts_with(b"<?") {
                    self.unit.ends_with(b"?>")
                } else if self.unit.starts_with(b"<!") {
                    if !b"<!--".starts_with(&self.unit) && !b"<![CDATA[".starts_with(&self.unit) {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    false
                } else {
                    if matches!(byte, b'\'' | b'"') {
                        if self.quote == Some(byte) {
                            self.quote = None;
                        } else if self.quote.is_none() {
                            self.quote = Some(byte);
                        }
                    }
                    byte == b'>' && self.quote.is_none()
                };
                if complete {
                    self.flush()?;
                    self.markup = false;
                }
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BrowserFailure> {
        if self.unit.is_empty() {
            return Ok(());
        }
        let unit = std::mem::take(&mut self.unit);
        let result = self.events(&unit);
        self.unit = unit;
        self.unit.clear();
        self.measure();
        result
    }

    fn events(&mut self, mut unit: &[u8]) -> Result<(), BrowserFailure> {
        if !self.document_started
            && let Some(rest) = unit.strip_prefix(b"\xef\xbb\xbf")
        {
            unit = rest;
            if unit.is_empty() {
                return Ok(());
            }
        }
        let document_started = self.document_started;
        self.document_started = true;
        let valid = std::str::from_utf8(unit)
            .ok()
            .is_some_and(|s| s.chars().all(xml_character));
        if !valid {
            if self.in_key() {
                self.omissions.unrepresentable += 1;
            }
            return Err(failure(BrowserErrorCode::Protocol));
        }
        // A fresh quick-xml reader removes a leading BOM. Only the document
        // BOM has that meaning; U+FEFF in a key/token is ordinary exact text.
        while let Some(rest) = unit.strip_prefix(b"\xef\xbb\xbf") {
            self.append(b"\xef\xbb\xbf")?;
            unit = rest;
        }
        let mut reader = Reader::from_reader(unit);
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        reader.config_mut().check_comments = true;
        loop {
            match reader
                .read_event()
                .map_err(|_| failure(BrowserErrorCode::Protocol))?
            {
                Event::Start(tag) | Event::Empty(tag) => {
                    let empty = unit.ends_with(b"/>");
                    let name = tag.name();
                    let name = name.as_ref();
                    for (count, attribute) in tag.attributes().enumerate() {
                        if count >= 16 {
                            return Err(limited(BrowserLimitReason::ProtocolInput));
                        }
                        let attribute =
                            attribute.map_err(|_| failure(BrowserErrorCode::Protocol))?;
                        // S3 uses an optional default namespace; no namespaced
                        // extension can redefine the meaning of these fields.
                        if !self.stack.is_empty()
                            || attribute.key.as_ref() != b"xmlns"
                            || attribute.value.as_ref()
                                != b"http://s3.amazonaws.com/doc/2006-03-01/"
                        {
                            return Err(failure(BrowserErrorCode::Protocol));
                        }
                    }
                    self.start(name)?;
                    if empty {
                        self.end(name)?;
                    }
                }
                Event::End(tag) => self.end(tag.name().as_ref())?,
                Event::Text(value) => {
                    if value.as_ref().windows(3).any(|w| w == b"]]>") {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    self.append(value.as_ref())?;
                }
                Event::CData(value) => {
                    if self.stack.is_empty() {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    self.append(value.as_ref())?;
                }
                Event::GeneralRef(reference) => {
                    let character = reference
                        .resolve_char_ref()
                        .ok()
                        .flatten()
                        .or_else(|| match reference.as_ref() {
                            b"amp" => Some('&'),
                            b"lt" => Some('<'),
                            b"gt" => Some('>'),
                            b"quot" => Some('"'),
                            b"apos" => Some('\''),
                            _ => None,
                        })
                        .filter(|c| xml_character(*c));
                    let Some(character) = character else {
                        if self.in_key() {
                            self.omissions.unrepresentable += 1;
                        }
                        return Err(failure(BrowserErrorCode::Protocol));
                    };
                    self.append(character.encode_utf8(&mut [0; 4]).as_bytes())?;
                }
                Event::Decl(declaration) => {
                    if self.root_seen || self.declaration_seen || document_started {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    validate_declaration(&declaration)?;
                    self.declaration_seen = true;
                }
                Event::Comment(_) => {}
                Event::Eof => break,
                _ => return Err(failure(BrowserErrorCode::Protocol)),
            }
        }
        Ok(())
    }

    fn in_key(&self) -> bool {
        self.stack.len() == 3 && matches!(self.stack[2].name(), b"Key" | b"Prefix")
    }

    fn append(&mut self, value: &[u8]) -> Result<(), BrowserFailure> {
        if self.stack.is_empty() {
            if value.iter().all(u8::is_ascii_whitespace) {
                return Ok(());
            }
            return Err(failure(BrowserErrorCode::Protocol));
        }
        if self.text.len().saturating_add(value.len()) > self.limits.text {
            return Err(limited(BrowserLimitReason::ProtocolInput));
        }
        self.text.extend_from_slice(value);
        Ok(())
    }

    fn start(&mut self, name: &[u8]) -> Result<(), BrowserFailure> {
        if self.stack.len() == self.limits.depth {
            return Err(limited(BrowserLimitReason::ProtocolInput));
        }
        if !self.text.iter().all(u8::is_ascii_whitespace) {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.text.clear();
        if self.stack.is_empty() {
            if self.root_seen || self.root_closed || name != b"ListBucketResult" {
                return Err(failure(BrowserErrorCode::Protocol));
            }
            self.root_seen = true;
        } else if self.stack.len() == 1 && matches!(name, b"Contents" | b"CommonPrefixes") {
            if self.items == self.limits.items {
                return Err(limited(BrowserLimitReason::Entries));
            }
            self.items += 1;
            self.item = Item::default();
        } else if matches!(name, b"ListBucketResult" | b"Contents" | b"CommonPrefixes")
            || self.stack.last().is_some_and(|t| {
                matches!(
                    t.name(),
                    b"Key"
                        | b"Prefix"
                        | b"ETag"
                        | b"Size"
                        | b"LastModified"
                        | b"IsTruncated"
                        | b"NextContinuationToken"
                        | b"EncodingType"
                )
            })
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.stack.push(Tag::new(name)?);
        Ok(())
    }

    fn end(&mut self, name: &[u8]) -> Result<(), BrowserFailure> {
        if self.stack.last().is_none_or(|tag| tag.name() != name) {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        let depth = self.stack.len();
        if depth == 2 {
            match name {
                b"EncodingType" => {
                    if self.encoding_seen || self.text != b"url" {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    self.encoding_seen = true;
                }
                b"IsTruncated" => {
                    if self.truncated.is_some() {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    self.truncated = Some(match self.text.as_slice() {
                        b"true" => true,
                        b"false" => false,
                        _ => return Err(failure(BrowserErrorCode::Protocol)),
                    });
                }
                b"NextContinuationToken" => {
                    if self.token_seen || self.text.is_empty() {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    if self.text.len() > self.limits.token {
                        return Err(limited(BrowserLimitReason::ProtocolInput));
                    }
                    self.token_seen = true;
                    self.token = Some(text_string(&self.text)?);
                }
                b"Contents" | b"CommonPrefixes" => self.finish_item(name == b"CommonPrefixes")?,
                _ => {}
            }
        } else if depth == 3 && matches!(self.stack[1].name(), b"Contents" | b"CommonPrefixes") {
            match name {
                b"Key" if self.stack[1].name() == b"Contents" => self.key()?,
                b"Prefix" if self.stack[1].name() == b"CommonPrefixes" => self.key()?,
                b"Size" if self.stack[1].name() == b"Contents" => {
                    if self.item.size.is_some()
                        || self.text.is_empty()
                        || !self.text.iter().all(u8::is_ascii_digit)
                    {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    self.item.size = Some(
                        std::str::from_utf8(&self.text)
                            .ok()
                            .and_then(|text| text.parse().ok())
                            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?,
                    );
                }
                b"LastModified" if self.stack[1].name() == b"Contents" => {
                    if self.item.modified.is_some() || self.text.len() > self.limits.metadata {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    let text = std::str::from_utf8(&self.text)
                        .map_err(|_| failure(BrowserErrorCode::Protocol))?;
                    let date = chrono::DateTime::parse_from_rfc3339(text)
                        .map_err(|_| failure(BrowserErrorCode::Protocol))?;
                    // chrono represents leap seconds with nanoseconds >= 1e9;
                    // the frozen BrowserModifiedTime cannot carry that value.
                    if date.timestamp_subsec_nanos() >= 1_000_000_000 {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    let digits = text.split_once('.').map_or(0, |(_, tail)| {
                        tail.bytes().take_while(u8::is_ascii_digit).count()
                    });
                    if digits > 9 {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    self.item.modified = Some(BrowserModifiedTime {
                        unix_seconds: date.timestamp(),
                        nanoseconds: date.timestamp_subsec_nanos(),
                        precision: match digits {
                            0 => BrowserTimePrecision::Seconds,
                            1..=3 => BrowserTimePrecision::Milliseconds,
                            _ => BrowserTimePrecision::Nanoseconds,
                        },
                    });
                }
                b"ETag" if self.stack[1].name() == b"Contents" => {
                    if self.item.etag.is_some() {
                        return Err(failure(BrowserErrorCode::Protocol));
                    }
                    if self.text.len() > self.limits.metadata {
                        return Err(limited(BrowserLimitReason::ProtocolInput));
                    }
                    self.item.etag = Some(text_string(&self.text)?);
                }
                _ => {}
            }
        }
        self.text.clear();
        self.stack.pop();
        if depth == 1 {
            self.root_closed = true;
        }
        Ok(())
    }

    fn key(&mut self) -> Result<(), BrowserFailure> {
        if self.item.key_seen {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.item.key_seen = true;
        self.item.key = decode_key(&self.text, MAX_KEY_BYTES);
        self.item.invalid_key = self.item.key.is_none();
        Ok(())
    }

    fn finish_item(&mut self, prefix: bool) -> Result<(), BrowserFailure> {
        if !self.item.key_seen {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        if self.item.invalid_key {
            self.omissions.unrepresentable += 1;
            return Ok(());
        }
        let key = self
            .item
            .key
            .take()
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        let name = key
            .strip_prefix(self.prefix.as_slice())
            .ok_or_else(|| failure(BrowserErrorCode::Protocol))?;
        if !prefix && name.is_empty() {
            // The directory's own placeholder is not a child and contributes
            // no omission to the child namespace.
            return Ok(());
        }
        let component = if prefix {
            name.strip_suffix(b"/")
                .ok_or_else(|| failure(BrowserErrorCode::Protocol))?
        } else {
            name
        };
        if (!prefix && component.is_empty()) || component.contains(&b'/') {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        if name.len() > self.limits.name {
            self.omissions.unrepresentable += 1;
            return Ok(());
        }
        if self.entries.len() == self.limits.items {
            return Err(limited(BrowserLimitReason::Entries));
        }
        self.entry_payload_capacity +=
            name.len() + self.item.etag.as_ref().map_or(0, String::capacity);
        self.entries.push(NativeEntry {
            key: RawKey {
                name: RawName::new(name.to_vec(), self.limits.name).map_err(failure)?,
                comparator: BrowserComparator::Utf8UnsignedBytes,
                facet: if prefix {
                    BrowserFacet::Prefix
                } else {
                    BrowserFacet::Object
                },
            },
            kind: if prefix {
                BrowserEntryKind::Prefix
            } else {
                BrowserEntryKind::File
            },
            identity: None,
            size: self.item.size.take(),
            modified: self.item.modified.take(),
            etag: self.item.etag.take(),
        });
        Ok(())
    }

    fn measure(&mut self) {
        let bytes = self.unit.capacity()
            + self.text.capacity()
            + self.prefix.capacity()
            + self.stack.capacity() * size_of::<Tag>()
            + self.entries.capacity() * size_of::<NativeEntry>()
            + self.entry_payload_capacity
            + self.item.key.as_ref().map_or(0, Vec::capacity)
            + self.item.etag.as_ref().map_or(0, String::capacity)
            + self.token.as_ref().map_or(0, String::capacity);
        self.peak_capacity = self.peak_capacity.max(bytes);
    }

    fn end_document(&mut self) -> Result<(), BrowserFailure> {
        if self.markup {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        self.flush()?;
        if !self.root_closed
            || !self.stack.is_empty()
            || !self.encoding_seen
            || self.truncated.is_none()
            || (self.truncated == Some(true)) != self.token.is_some()
        {
            return Err(failure(BrowserErrorCode::Protocol));
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Page, RejectedPage> {
        if let Err(failure) = self.end_document() {
            return Err(RejectedPage {
                failure,
                omissions: self.omissions,
                peak_capacity: self.peak_capacity,
            });
        }
        Ok(Page {
            entries: self.entries,
            token: self.token,
            truncated: self.truncated == Some(true),
            omissions: self.omissions,
            items: self.items as u64,
            peak_capacity: self.peak_capacity,
        })
    }

    pub fn items_seen(&self) -> u64 {
        self.items as u64
    }
}

fn text_string(bytes: &[u8]) -> Result<String, BrowserFailure> {
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| failure(BrowserErrorCode::Protocol))
}

fn xml_character(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn validate_declaration(
    declaration: &quick_xml::events::BytesDecl<'_>,
) -> Result<(), BrowserFailure> {
    let content = std::str::from_utf8(declaration.as_ref())
        .map_err(|_| failure(BrowserErrorCode::Protocol))?;
    let mut quote = None;
    for (index, &byte) in content.as_bytes().iter().enumerate() {
        if quote == Some(byte) {
            quote = None;
            if content
                .as_bytes()
                .get(index + 1)
                .is_some_and(|byte| !byte.is_ascii_whitespace())
            {
                return Err(failure(BrowserErrorCode::Protocol));
            }
        } else if quote.is_none() && matches!(byte, b'\'' | b'"') {
            quote = Some(byte);
        }
    }
    let start = quick_xml::events::BytesStart::from_content(content, 3);
    let mut fields = 0;
    for attribute in start.attributes() {
        let attribute = attribute.map_err(|_| failure(BrowserErrorCode::Protocol))?;
        match attribute.key.as_ref() {
            b"version" if fields == 0 && attribute.value.as_ref() == b"1.0" => fields = 1,
            b"encoding" if fields == 1 && attribute.value.eq_ignore_ascii_case(b"utf-8") => {
                fields = 2
            }
            b"standalone"
                if (fields == 1 || fields == 2)
                    && matches!(attribute.value.as_ref(), b"yes" | b"no") =>
            {
                fields = 3
            }
            _ => return Err(failure(BrowserErrorCode::Protocol)),
        }
    }
    if fields == 0 {
        return Err(failure(BrowserErrorCode::Protocol));
    }
    Ok(())
}

/// S3 encoding-type=url follows the SDK's form-style decoding: '+' is a
/// space, while '%2B' is a literal plus. Both passes use the same byte decoder;
/// preflight computes the exact length before allocating without UTF-8 loss.
fn decode_key(text: &[u8], maximum: usize) -> Option<Vec<u8>> {
    fn byte(text: &[u8], i: &mut usize) -> Option<u8> {
        let value = *text.get(*i)?;
        *i += 1;
        if value != b'%' {
            return Some(if value == b'+' { b' ' } else { value });
        }
        let high = char::from(*text.get(*i)?).to_digit(16)?;
        let low = char::from(*text.get(*i + 1)?).to_digit(16)?;
        *i += 2;
        Some((high * 16 + low) as u8)
    }
    let (mut i, mut length) = (0, 0);
    while i < text.len() {
        byte(text, &mut i)?;
        length += 1;
        if length > maximum {
            return None;
        }
    }
    if length == 0 {
        return None;
    }
    let mut decoded = Vec::with_capacity(length);
    i = 0;
    while i < text.len() {
        decoded.push(byte(text, &mut i)?);
    }
    Some(decoded)
}
