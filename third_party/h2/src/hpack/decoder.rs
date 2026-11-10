use super::{Header, header::BytesStr, huffman};
use crate::frame;

use bytes::{Buf, Bytes, BytesMut};
use http::header;
use http::method::{self, Method};
use http::status::{self, StatusCode};

use std::cmp;
use std::collections::VecDeque;
use std::io::Cursor;
use std::ops::ControlFlow;
use std::str::Utf8Error;

/// Decodes headers using HPACK
#[derive(Debug)]
pub struct Decoder {
    // Protocol indicated that the max table size will update
    max_size_update: Option<usize>,
    last_max_update: usize,
    table: Table,
    buffer: BytesMut,
}

/// Represents all errors that can be encountered while performing the decoding
/// of an HPACK header set.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum DecoderError {
    InvalidRepresentation,
    /// A native constructor refused original payment or source ownership.
    NativeFunding,
    /// A native private stream attempted dynamic-table access or ownership.
    NativeIndexing,
    /// Persistent compression input/table origin is not demonstrably ordinary.
    NativeOrigin,
    InvalidIntegerPrefix,
    InvalidTableIndex,
    InvalidHuffmanCode,
    InvalidUtf8,
    InvalidStatusCode,
    InvalidPseudoheader,
    InvalidMaxDynamicSize,
    IntegerOverflow,
    NeedMore(NeedMore),
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum NeedMore {
    UnexpectedEndOfStream,
    IntegerUnderflow,
    StringUnderflow,
}

enum Representation {
    /// Indexed header field representation
    ///
    /// An indexed header field representation identifies an entry in either the
    /// static table or the dynamic table (see Section 2.3).
    ///
    /// # Header encoding
    ///
    /// ```text
    ///   0   1   2   3   4   5   6   7
    /// +---+---+---+---+---+---+---+---+
    /// | 1 |        Index (7+)         |
    /// +---+---------------------------+
    /// ```
    Indexed,

    /// Literal Header Field with Incremental Indexing
    ///
    /// A literal header field with incremental indexing representation results
    /// in appending a header field to the decoded header list and inserting it
    /// as a new entry into the dynamic table.
    ///
    /// # Header encoding
    ///
    /// ```text
    ///   0   1   2   3   4   5   6   7
    /// +---+---+---+---+---+---+---+---+
    /// | 0 | 1 |      Index (6+)       |
    /// +---+---+-----------------------+
    /// | H |     Value Length (7+)     |
    /// +---+---------------------------+
    /// | Value String (Length octets)  |
    /// +-------------------------------+
    /// ```
    LiteralWithIndexing,

    /// Literal Header Field without Indexing
    ///
    /// A literal header field without indexing representation results in
    /// appending a header field to the decoded header list without altering the
    /// dynamic table.
    ///
    /// # Header encoding
    ///
    /// ```text
    ///   0   1   2   3   4   5   6   7
    /// +---+---+---+---+---+---+---+---+
    /// | 0 | 0 | 0 | 0 |  Index (4+)   |
    /// +---+---+-----------------------+
    /// | H |     Value Length (7+)     |
    /// +---+---------------------------+
    /// | Value String (Length octets)  |
    /// +-------------------------------+
    /// ```
    LiteralWithoutIndexing,

    /// Literal Header Field Never Indexed
    ///
    /// A literal header field never-indexed representation results in appending
    /// a header field to the decoded header list without altering the dynamic
    /// table. Intermediaries MUST use the same representation for encoding this
    /// header field.
    ///
    /// ```text
    ///   0   1   2   3   4   5   6   7
    /// +---+---+---+---+---+---+---+---+
    /// | 0 | 0 | 0 | 1 |  Index (4+)   |
    /// +---+---+-----------------------+
    /// | H |     Value Length (7+)     |
    /// +---+---------------------------+
    /// | Value String (Length octets)  |
    /// +-------------------------------+
    /// ```
    LiteralNeverIndexed,

    /// Dynamic Table Size Update
    ///
    /// A dynamic table size update signals a change to the size of the dynamic
    /// table.
    ///
    /// # Header encoding
    ///
    /// ```text
    ///   0   1   2   3   4   5   6   7
    /// +---+---+---+---+---+---+---+---+
    /// | 0 | 0 | 1 |   Max size (5+)   |
    /// +---+---------------------------+
    /// ```
    SizeUpdate,
}

#[derive(Debug)]
struct Table {
    entries: VecDeque<Header>,
    size: usize,
    max_size: usize,
}

struct StringMarker {
    offset: usize,
    len: usize,
    string: Option<Bytes>,
}

// ===== impl Decoder =====

impl Decoder {
    /// Creates a new `Decoder` with all settings set to default values.
    pub fn new(size: usize) -> Decoder {
        Decoder {
            max_size_update: None,
            last_max_update: size,
            table: Table::new(size),
            buffer: BytesMut::with_capacity(4096),
        }
    }

    /// Queues a potential size update
    #[allow(dead_code)]
    pub fn queue_size_update(&mut self, size: usize) {
        let size = match self.max_size_update {
            Some(v) => cmp::max(v, size),
            None => size,
        };

        self.max_size_update = Some(size);
    }

    /// Decodes the headers found in the given buffer.
    pub fn decode<F>(
        &mut self,
        src: &mut Cursor<&mut BytesMut>,
        mut f: F,
    ) -> Result<(), DecoderError>
    where
        F: FnMut(Header) -> ControlFlow<()>,
    {
        use self::Representation::*;

        // This ordinary decoder is the only dynamic-table producer. A real
        // native frame must use the selected native path before constructors.
        if src.get_ref().is_native_funded() {
            return Err(DecoderError::NativeOrigin);
        }
        let mut can_resize = true;

        if let Some(size) = self.max_size_update.take() {
            self.last_max_update = size;
        }

        let span = tracing::trace_span!("hpack::decode");
        let _e = span.enter();

        tracing::trace!("decode");

        while let Some(ty) = peek_u8(src) {
            // At this point we are always at the beginning of the next block
            // within the HPACK data. The type of the block can always be
            // determined from the first byte.
            match Representation::load(ty)? {
                Indexed => {
                    tracing::trace!(rem = src.remaining(), kind = %"Indexed");
                    can_resize = false;
                    let entry = self.decode_indexed(src)?;
                    consume(src);
                    if f(entry).is_break() {
                        break;
                    }
                }
                LiteralWithIndexing => {
                    tracing::trace!(rem = src.remaining(), kind = %"LiteralWithIndexing");
                    can_resize = false;
                    let entry = self.decode_literal(src, true)?;

                    // Insert the header into the table
                    self.table.insert(entry.clone());
                    consume(src);

                    if f(entry).is_break() {
                        break;
                    }
                }
                LiteralWithoutIndexing => {
                    tracing::trace!(rem = src.remaining(), kind = %"LiteralWithoutIndexing");
                    can_resize = false;
                    let entry = self.decode_literal(src, false)?;
                    consume(src);
                    if f(entry).is_break() {
                        break;
                    }
                }
                LiteralNeverIndexed => {
                    tracing::trace!(rem = src.remaining(), kind = %"LiteralNeverIndexed");
                    can_resize = false;
                    let entry = self.decode_literal(src, false)?;
                    consume(src);

                    // TODO: Track that this should never be indexed

                    if f(entry).is_break() {
                        break;
                    }
                }
                SizeUpdate => {
                    tracing::trace!(rem = src.remaining(), kind = %"SizeUpdate");
                    if !can_resize {
                        return Err(DecoderError::InvalidMaxDynamicSize);
                    }

                    // Handle the dynamic table size update
                    self.process_size_update(src)?;
                    consume(src);
                }
            }
        }

        Ok(())
    }

    /// Decode one selected private native block without creating persistent
    /// dynamic-table aliases. Ordinary decoder/table behavior remains separate.
    pub(crate) fn decode_native<F>(
        &mut self,
        src: &mut Cursor<&mut BytesMut>,
        scope: &bytes::native_funding::ScopeRef,
        mut f: F,
    ) -> Result<(), DecoderError>
    where F: FnMut(Header) -> ControlFlow<()>,
    {
        use self::Representation::*;
        let mut can_resize = true;
        if let Some(size) = self.max_size_update.take() {
            self.last_max_update = size;
        }
        while let Some(ty) = peek_u8(src) {
            let entry = match Representation::load(ty)? {
                LiteralWithIndexing => {
                    // Reject before decoding strings, allocating a field or
                    // inserting into the connection's ordinary dynamic table.
                    return Err(DecoderError::NativeIndexing);
                }
                Indexed => {
                    can_resize = false;
                    let index = decode_int(src, 7)?;
                    self.table.get_native(index, scope)?
                }
                LiteralWithoutIndexing | LiteralNeverIndexed => {
                    can_resize = false;
                    self.decode_literal_native(src, scope)?
                }
                SizeUpdate => {
                    if !can_resize { return Err(DecoderError::InvalidMaxDynamicSize); }
                    self.process_size_update(src)?;
                    consume(src);
                    continue;
                }
            };
            consume(src);
            if f(entry).is_break() { break; }
        }
        Ok(())
    }
    fn decode_literal_native(
        &mut self,
        src: &mut Cursor<&mut BytesMut>,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<Header, DecoderError> {
        let table_idx = decode_int(src, 4)?;
        if table_idx == 0 {
            let old_pos = src.position();
            let name_marker = self.try_decode_string_native(src, scope)?;
            let value_marker = self.try_decode_string_native(src, scope)?;
            src.set_position(old_pos);
            let name = name_marker.consume(src);
            let value = value_marker.consume(src);
            Header::new_native(&name, &value, scope)
        } else {
            // This selected private native profile uses static names only.
            // Reject dynamic references BEFORE reading an ordinary table entry
            // or constructing/allocating its value. Its real paired encoder
            // emits literal-never-index/name0, so ordinary table payloads need
            // not be silently adopted by a native current to decode headers.
            if table_idx>61{return Err(DecoderError::NativeIndexing);}
            let value=self.decode_string_native(src,scope)?;let entry=get_static(table_idx);
            Header::new_native(entry.name().as_slice(),&value,scope)
        }
    }
    fn try_decode_string_native(
        &mut self,
        src: &mut Cursor<&mut BytesMut>,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<StringMarker, DecoderError> {
        let old_pos = src.position();
        let huff = peek_u8(src).ok_or(DecoderError::NeedMore(NeedMore::UnexpectedEndOfStream))? & 0x80 != 0;
        let len = decode_int(src, 7)?;
        if len > src.remaining() { return Err(DecoderError::NeedMore(NeedMore::StringUnderflow)); }
        let offset = (src.position() - old_pos) as usize;
        if !huff {
            src.advance(len);
            return Ok(StringMarker { offset, len, string: None,
            });
        }
        // The existing Huffman implementation requests exactly twice the
        // encoded extent. This source scratch is new IPC storage, paid before
        // construction, and never uses the ordinary persistent decode buffer.
        let capacity = len.checked_mul(2).ok_or(DecoderError::NativeFunding)?;
        let share = [bytes::native_funding::IpcSubshare { layout_index: 0, bytes: capacity,
        }];
        let mut scratch = BytesMut::try_with_native_capacity_request(
            capacity, scope, bytes::native_funding::IpcCharge::Subshares(&share),
        ).map_err(|_| DecoderError::NativeFunding)?;
        let decoded = huffman::decode(&src.chunk()[..len], &mut scratch)?;
        src.advance(len);
        Ok(StringMarker { offset, len, string: Some(decoded.freeze()),
        })
    }
    fn decode_string_native(
        &mut self,
        src: &mut Cursor<&mut BytesMut>,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<Bytes, DecoderError> {
        let old_pos = src.position();
        let marker = self.try_decode_string_native(src, scope)?;
        src.set_position(old_pos);
        Ok(marker.consume(src))
    }

    /// Only the allocation-free semantic metadata scan supplies this leading
    /// prefix. Reuse the existing pending size/range/eviction machinery; no
    /// field decoding, Huffman work or metadata constructor can occur here.
    pub(crate) fn decode_native_metadata_size_updates(
        &mut self,
        mut prefix: &[u8],
    ) -> Result<(), DecoderError> {
        if let Some(size) = self.max_size_update.take() {
            self.last_max_update = size;
        }
        let mut count = 0;
        while !prefix.is_empty() {
            if count == 2 || prefix[0] & 0xe0 != 0x20 {
                return Err(DecoderError::InvalidMaxDynamicSize);
            }
            self.process_size_update(&mut prefix)?;
            count += 1;
        }
        Ok(())
    }
    fn process_size_update<B: Buf>(&mut self, buf: &mut B) -> Result<(), DecoderError> {
        let new_size = decode_int(buf, 5)?;

        if new_size > self.last_max_update {
            return Err(DecoderError::InvalidMaxDynamicSize);
        }

        tracing::debug!(
            from = self.table.size(),
            to = new_size,
            "Decoder changed max table size"
        );

        self.table.set_max_size(new_size);

        Ok(())
    }

    fn decode_indexed(&self, buf: &mut Cursor<&mut BytesMut>) -> Result<Header, DecoderError> {
        let index = decode_int(buf, 7)?;
        self.table.get(index)
    }

    fn decode_literal(
        &mut self,
        buf: &mut Cursor<&mut BytesMut>,
        index: bool,
    ) -> Result<Header, DecoderError> {
        let prefix = if index { 6 } else { 4 };

        // Extract the table index for the name, or 0 if not indexed
        let table_idx = decode_int(buf, prefix)?;

        // First, read the header name
        if table_idx == 0 {
            let old_pos = buf.position();
            let name_marker = self.try_decode_string(buf)?;
            let value_marker = self.try_decode_string(buf)?;
            buf.set_position(old_pos);
            // Read the name as a literal
            let name = name_marker.consume(buf);
            let value = value_marker.consume(buf);
            Header::new(name, value)
        } else {
            let e = self.table.get(table_idx)?;
            let value = self.decode_string(buf)?;

            e.name().into_entry(value)
        }
    }

    fn try_decode_string(
        &mut self,
        buf: &mut Cursor<&mut BytesMut>,
    ) -> Result<StringMarker, DecoderError> {
        let old_pos = buf.position();
        const HUFF_FLAG: u8 = 0b1000_0000;

        // The first bit in the first byte contains the huffman encoded flag.
        let huff = match peek_u8(buf) {
            Some(hdr) => (hdr & HUFF_FLAG) == HUFF_FLAG,
            None => return Err(DecoderError::NeedMore(NeedMore::UnexpectedEndOfStream)),
        };

        // Decode the string length using 7 bit prefix
        let len = decode_int(buf, 7)?;

        if len > buf.remaining() {
            tracing::trace!(len, remaining = buf.remaining(), "decode_string underflow",);
            return Err(DecoderError::NeedMore(NeedMore::StringUnderflow));
        }

        let offset = (buf.position() - old_pos) as usize;
        if huff {
            let ret = {
                let raw = &buf.chunk()[..len];
                huffman::decode(raw, &mut self.buffer).map(|buf| StringMarker {
                    offset,
                    len,
                    string: Some(BytesMut::freeze(buf)),
                })
            };

            buf.advance(len);
            ret
        } else {
            buf.advance(len);
            Ok(StringMarker {
                offset,
                len,
                string: None,
            })
        }
    }

    fn decode_string(&mut self, buf: &mut Cursor<&mut BytesMut>) -> Result<Bytes, DecoderError> {
        let old_pos = buf.position();
        let marker = self.try_decode_string(buf)?;
        buf.set_position(old_pos);
        Ok(marker.consume(buf))
    }
}

impl Default for Decoder {
    fn default() -> Decoder {
        Decoder::new(4096)
    }
}

// ===== impl Representation =====

impl Representation {
    pub fn load(byte: u8) -> Result<Representation, DecoderError> {
        const INDEXED: u8 = 0b1000_0000;
        const LITERAL_WITH_INDEXING: u8 = 0b0100_0000;
        const LITERAL_WITHOUT_INDEXING: u8 = 0b1111_0000;
        const LITERAL_NEVER_INDEXED: u8 = 0b0001_0000;
        const SIZE_UPDATE_MASK: u8 = 0b1110_0000;
        const SIZE_UPDATE: u8 = 0b0010_0000;

        // TODO: What did I even write here?

        if byte & INDEXED == INDEXED {
            Ok(Representation::Indexed)
        } else if byte & LITERAL_WITH_INDEXING == LITERAL_WITH_INDEXING {
            Ok(Representation::LiteralWithIndexing)
        } else if byte & LITERAL_WITHOUT_INDEXING == 0 {
            Ok(Representation::LiteralWithoutIndexing)
        } else if byte & LITERAL_WITHOUT_INDEXING == LITERAL_NEVER_INDEXED {
            Ok(Representation::LiteralNeverIndexed)
        } else if byte & SIZE_UPDATE_MASK == SIZE_UPDATE {
            Ok(Representation::SizeUpdate)
        } else {
            Err(DecoderError::InvalidRepresentation)
        }
    }
}

fn decode_int<B: Buf>(buf: &mut B, prefix_size: u8) -> Result<usize, DecoderError> {
    // The octet limit is chosen such that the maximum allowed *value* can
    // never overflow an unsigned 32-bit integer. The maximum value of any
    // integer that can be encoded with 5 octets is ~2^28
    const MAX_BYTES: usize = 5;
    const VARINT_MASK: u8 = 0b0111_1111;
    const VARINT_FLAG: u8 = 0b1000_0000;

    if prefix_size < 1 || prefix_size > 8 {
        return Err(DecoderError::InvalidIntegerPrefix);
    }

    if !buf.has_remaining() {
        return Err(DecoderError::NeedMore(NeedMore::IntegerUnderflow));
    }

    let mask = if prefix_size == 8 {
        0xFF
    } else {
        (1u8 << prefix_size).wrapping_sub(1)
    };

    let mut ret = (buf.get_u8() & mask) as usize;

    if ret < mask as usize {
        // Value fits in the prefix bits
        return Ok(ret);
    }

    // The int did not fit in the prefix bits, so continue reading.
    //
    // The total number of bytes used to represent the int. The first byte was
    // the prefix, so start at 1.
    let mut bytes = 1;

    // The rest of the int is stored as a varint -- 7 bits for the value and 1
    // bit to indicate if it is the last byte.
    let mut shift = 0;

    while buf.has_remaining() {
        let b = buf.get_u8();

        bytes += 1;
        ret += ((b & VARINT_MASK) as usize) << shift;
        shift += 7;

        if b & VARINT_FLAG == 0 {
            return Ok(ret);
        }

        if bytes == MAX_BYTES {
            // The spec requires that this situation is an error
            return Err(DecoderError::IntegerOverflow);
        }
    }

    Err(DecoderError::NeedMore(NeedMore::IntegerUnderflow))
}

fn peek_u8<B: Buf>(buf: &B) -> Option<u8> {
    if buf.has_remaining() {
        Some(buf.chunk()[0])
    } else {
        None
    }
}

fn take(buf: &mut Cursor<&mut BytesMut>, n: usize) -> Bytes {
    let pos = buf.position() as usize;
    let mut head = buf.get_mut().split_to(pos + n);
    buf.set_position(0);
    head.advance(pos);
    head.freeze()
}

impl StringMarker {
    fn consume(self, buf: &mut Cursor<&mut BytesMut>) -> Bytes {
        buf.advance(self.offset);
        match self.string {
            Some(string) => {
                buf.advance(self.len);
                string
            }
            None => take(buf, self.len),
        }
    }
}

fn consume(buf: &mut Cursor<&mut BytesMut>) {
    // remove bytes from the internal BytesMut when they have been successfully
    // decoded. This is a more permanent cursor position, which will be
    // used to resume if decoding was only partial.
    take(buf, 0);
}

// ===== impl Table =====

impl Table {
    fn new(max_size: usize) -> Table {
        Table {
            entries: VecDeque::new(),
            size: 0,
            max_size,
        }
    }

    fn size(&self) -> usize {
        self.size
    }

    /// Returns the entry located at the given index.
    ///
    /// The table is 1-indexed and constructed in such a way that the first
    /// entries belong to the static table, followed by entries in the dynamic
    /// table. They are merged into a single index address space, though.
    ///
    /// This is according to the [HPACK spec, section 2.3.3.]
    /// (http://http2.github.io/http2-spec/compression.html#index.address.space)
    pub fn get(&self, index: usize) -> Result<Header, DecoderError> {
        if index == 0 {
            return Err(DecoderError::InvalidTableIndex);
        }

        if index <= 61 {
            return Ok(get_static(index));
        }

        // Convert the index for lookup in the entries structure.
        match self.entries.get(index - 62) {
            Some(e) => Ok(e.clone()),
            None => Err(DecoderError::InvalidTableIndex),
        }
    }

    fn get_native(
        &self,
        index: usize,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<Header, DecoderError> {
        if index == 0 { return Err(DecoderError::InvalidTableIndex); }
        if index <= 61 { return get_static(index).try_copy_native(scope); }
        // Source-native profile does not access ordinary dynamic payloads,
        // including an invalid/malicious pre-existing native table entry.
        Err(DecoderError::NativeIndexing)
    }

    fn insert(&mut self, entry: Header) {
        let len = entry.len();

        self.reserve(len);

        if self.size + len <= self.max_size {
            self.size += len;

            // Track the entry
            self.entries.push_front(entry);
        }
    }

    fn set_max_size(&mut self, size: usize) {
        self.max_size = size;
        // Make the table size fit within the new constraints.
        self.consolidate();
    }

    fn reserve(&mut self, size: usize) {
        while self.size + size > self.max_size {
            match self.entries.pop_back() {
                Some(last) => {
                    self.size -= last.len();
                }
                None => return,
            }
        }
    }

    fn consolidate(&mut self) {
        while self.size > self.max_size {
            {
                let last = match self.entries.back() {
                    Some(x) => x,
                    None => {
                        // Can never happen as the size of the table must reach
                        // 0 by the time we've exhausted all elements.
                        panic!("Size of table != 0, but no headers left!");
                    }
                };

                self.size -= last.len();
            }

            self.entries.pop_back();
        }
    }
}

// ===== impl DecoderError =====

impl From<Utf8Error> for DecoderError {
    fn from(_: Utf8Error) -> DecoderError {
        // TODO: Better error?
        DecoderError::InvalidUtf8
    }
}

impl From<header::InvalidHeaderValue> for DecoderError {
    fn from(_: header::InvalidHeaderValue) -> DecoderError {
        // TODO: Better error?
        DecoderError::InvalidUtf8
    }
}

impl From<header::InvalidHeaderName> for DecoderError {
    fn from(_: header::InvalidHeaderName) -> DecoderError {
        // TODO: Better error
        DecoderError::InvalidUtf8
    }
}

impl From<method::InvalidMethod> for DecoderError {
    fn from(_: method::InvalidMethod) -> DecoderError {
        // TODO: Better error
        DecoderError::InvalidUtf8
    }
}

impl From<status::InvalidStatusCode> for DecoderError {
    fn from(_: status::InvalidStatusCode) -> DecoderError {
        // TODO: Better error
        DecoderError::InvalidUtf8
    }
}

impl From<DecoderError> for frame::Error {
    fn from(src: DecoderError) -> Self {
        frame::Error::Hpack(src)
    }
}

/// Get an entry from the static table
pub fn get_static(idx: usize) -> Header {
    use http::header::HeaderValue;

    match idx {
        1 => Header::Authority(BytesStr::from_static("")),
        2 => Header::Method(Method::GET),
        3 => Header::Method(Method::POST),
        4 => Header::Path(BytesStr::from_static("/")),
        5 => Header::Path(BytesStr::from_static("/index.html")),
        6 => Header::Scheme(BytesStr::from_static("http")),
        7 => Header::Scheme(BytesStr::from_static("https")),
        8 => Header::Status(StatusCode::OK),
        9 => Header::Status(StatusCode::NO_CONTENT),
        10 => Header::Status(StatusCode::PARTIAL_CONTENT),
        11 => Header::Status(StatusCode::NOT_MODIFIED),
        12 => Header::Status(StatusCode::BAD_REQUEST),
        13 => Header::Status(StatusCode::NOT_FOUND),
        14 => Header::Status(StatusCode::INTERNAL_SERVER_ERROR),
        15 => Header::Field {
            name: header::ACCEPT_CHARSET,
            value: HeaderValue::from_static(""),
        },
        16 => Header::Field {
            name: header::ACCEPT_ENCODING,
            value: HeaderValue::from_static("gzip, deflate"),
        },
        17 => Header::Field {
            name: header::ACCEPT_LANGUAGE,
            value: HeaderValue::from_static(""),
        },
        18 => Header::Field {
            name: header::ACCEPT_RANGES,
            value: HeaderValue::from_static(""),
        },
        19 => Header::Field {
            name: header::ACCEPT,
            value: HeaderValue::from_static(""),
        },
        20 => Header::Field {
            name: header::ACCESS_CONTROL_ALLOW_ORIGIN,
            value: HeaderValue::from_static(""),
        },
        21 => Header::Field {
            name: header::AGE,
            value: HeaderValue::from_static(""),
        },
        22 => Header::Field {
            name: header::ALLOW,
            value: HeaderValue::from_static(""),
        },
        23 => Header::Field {
            name: header::AUTHORIZATION,
            value: HeaderValue::from_static(""),
        },
        24 => Header::Field {
            name: header::CACHE_CONTROL,
            value: HeaderValue::from_static(""),
        },
        25 => Header::Field {
            name: header::CONTENT_DISPOSITION,
            value: HeaderValue::from_static(""),
        },
        26 => Header::Field {
            name: header::CONTENT_ENCODING,
            value: HeaderValue::from_static(""),
        },
        27 => Header::Field {
            name: header::CONTENT_LANGUAGE,
            value: HeaderValue::from_static(""),
        },
        28 => Header::Field {
            name: header::CONTENT_LENGTH,
            value: HeaderValue::from_static(""),
        },
        29 => Header::Field {
            name: header::CONTENT_LOCATION,
            value: HeaderValue::from_static(""),
        },
        30 => Header::Field {
            name: header::CONTENT_RANGE,
            value: HeaderValue::from_static(""),
        },
        31 => Header::Field {
            name: header::CONTENT_TYPE,
            value: HeaderValue::from_static(""),
        },
        32 => Header::Field {
            name: header::COOKIE,
            value: HeaderValue::from_static(""),
        },
        33 => Header::Field {
            name: header::DATE,
            value: HeaderValue::from_static(""),
        },
        34 => Header::Field {
            name: header::ETAG,
            value: HeaderValue::from_static(""),
        },
        35 => Header::Field {
            name: header::EXPECT,
            value: HeaderValue::from_static(""),
        },
        36 => Header::Field {
            name: header::EXPIRES,
            value: HeaderValue::from_static(""),
        },
        37 => Header::Field {
            name: header::FROM,
            value: HeaderValue::from_static(""),
        },
        38 => Header::Field {
            name: header::HOST,
            value: HeaderValue::from_static(""),
        },
        39 => Header::Field {
            name: header::IF_MATCH,
            value: HeaderValue::from_static(""),
        },
        40 => Header::Field {
            name: header::IF_MODIFIED_SINCE,
            value: HeaderValue::from_static(""),
        },
        41 => Header::Field {
            name: header::IF_NONE_MATCH,
            value: HeaderValue::from_static(""),
        },
        42 => Header::Field {
            name: header::IF_RANGE,
            value: HeaderValue::from_static(""),
        },
        43 => Header::Field {
            name: header::IF_UNMODIFIED_SINCE,
            value: HeaderValue::from_static(""),
        },
        44 => Header::Field {
            name: header::LAST_MODIFIED,
            value: HeaderValue::from_static(""),
        },
        45 => Header::Field {
            name: header::LINK,
            value: HeaderValue::from_static(""),
        },
        46 => Header::Field {
            name: header::LOCATION,
            value: HeaderValue::from_static(""),
        },
        47 => Header::Field {
            name: header::MAX_FORWARDS,
            value: HeaderValue::from_static(""),
        },
        48 => Header::Field {
            name: header::PROXY_AUTHENTICATE,
            value: HeaderValue::from_static(""),
        },
        49 => Header::Field {
            name: header::PROXY_AUTHORIZATION,
            value: HeaderValue::from_static(""),
        },
        50 => Header::Field {
            name: header::RANGE,
            value: HeaderValue::from_static(""),
        },
        51 => Header::Field {
            name: header::REFERER,
            value: HeaderValue::from_static(""),
        },
        52 => Header::Field {
            name: header::REFRESH,
            value: HeaderValue::from_static(""),
        },
        53 => Header::Field {
            name: header::RETRY_AFTER,
            value: HeaderValue::from_static(""),
        },
        54 => Header::Field {
            name: header::SERVER,
            value: HeaderValue::from_static(""),
        },
        55 => Header::Field {
            name: header::SET_COOKIE,
            value: HeaderValue::from_static(""),
        },
        56 => Header::Field {
            name: header::STRICT_TRANSPORT_SECURITY,
            value: HeaderValue::from_static(""),
        },
        57 => Header::Field {
            name: header::TRANSFER_ENCODING,
            value: HeaderValue::from_static(""),
        },
        58 => Header::Field {
            name: header::USER_AGENT,
            value: HeaderValue::from_static(""),
        },
        59 => Header::Field {
            name: header::VARY,
            value: HeaderValue::from_static(""),
        },
        60 => Header::Field {
            name: header::VIA,
            value: HeaderValue::from_static(""),
        },
        61 => Header::Field {
            name: header::WWW_AUTHENTICATE,
            value: HeaderValue::from_static(""),
        },
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_peek_u8() {
        let b = 0xff;
        let mut buf = Cursor::new(vec![b]);
        assert_eq!(peek_u8(&buf), Some(b));
        assert_eq!(buf.get_u8(), b);
        assert_eq!(peek_u8(&buf), None);
    }

    #[test]
    fn test_decode_string_empty() {
        let mut de = Decoder::new(0);
        let mut buf = BytesMut::new();
        let err = de.decode_string(&mut Cursor::new(&mut buf)).unwrap_err();
        assert_eq!(err, DecoderError::NeedMore(NeedMore::UnexpectedEndOfStream));
    }

    #[test]
    fn test_decode_empty() {
        let mut de = Decoder::new(0);
        let mut buf = BytesMut::new();
        de.decode(&mut Cursor::new(&mut buf), |_| ControlFlow::Continue(()))
            .unwrap();
    }

    #[test]
    fn test_decode_indexed_larger_than_table() {
        let mut de = Decoder::new(0);

        let mut buf = BytesMut::new();
        buf.extend([0b01000000, 0x80 | 2]);
        buf.extend(huff_encode(b"foo"));
        buf.extend([0x80 | 3]);
        buf.extend(huff_encode(b"bar"));

        let mut res = vec![];
        de.decode(&mut Cursor::new(&mut buf), |h| {
            res.push(h);
            ControlFlow::Continue(())
        })
        .unwrap();

        assert_eq!(res.len(), 1);
        assert_eq!(de.table.size(), 0);

        match res[0] {
            Header::Field {
                ref name,
                ref value,
            } => {
                assert_eq!(name, "foo");
                assert_eq!(value, "bar");
            }
            _ => panic!(),
        }
    }

    fn huff_encode(src: &[u8]) -> BytesMut {
        let mut buf = BytesMut::new();
        huffman::encode(src, &mut buf);
        buf
    }

    #[test]
    fn test_decode_continuation_header_with_non_huff_encoded_name() {
        let mut de = Decoder::new(0);
        let value = huff_encode(b"bar");
        let mut buf = BytesMut::new();
        // header name is non_huff encoded
        buf.extend([0b01000000, 3]);
        buf.extend(b"foo");
        // header value is partial
        buf.extend([0x80 | 3]);
        buf.extend(&value[0..1]);

        let mut res = vec![];
        let e = de
            .decode(&mut Cursor::new(&mut buf), |h| {
                res.push(h);
                ControlFlow::Continue(())
            })
            .unwrap_err();
        // decode error because the header value is partial
        assert_eq!(e, DecoderError::NeedMore(NeedMore::StringUnderflow));

        // extend buf with the remaining header value
        buf.extend(&value[1..]);
        de.decode(&mut Cursor::new(&mut buf), |h| {
            res.push(h);
            ControlFlow::Continue(())
        })
        .unwrap();

        assert_eq!(res.len(), 1);
        assert_eq!(de.table.size(), 0);

        match res[0] {
            Header::Field {
                ref name,
                ref value,
            } => {
                assert_eq!(name, "foo");
                assert_eq!(value, "bar");
            }
            _ => panic!(),
        }
    }
}

#[cfg(test)]
mod native_current_tests {
    use super::*;
    use bytes::native_funding::{AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, IpcSubshare, RequestedLayout, ScopeRef,
    };
    use std::{alloc::Layout, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering},
        },
    };
    #[derive(Default)]
    struct Current { live: AtomicUsize, calls: AtomicUsize, refuse: AtomicBool,
    }
    struct Owner { current: Arc<Current>, live: usize,
    }
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox<T>(owner: Box<T>) -> T { *owner }
    // SAFETY: these fixture charges cover the complete selected source layouts
    // and this real Owner Box; consuming unbox physically frees that shell
    // before the modeled original debit returns. Source owners invoke it only
    // after their actual backing/control release; no producer/profile is minted.
    unsafe impl AllocationOwner for Owner {
        fn destroy(self: Box<Self>) {
            let owner = unbox(self);
            owner.current.live.fetch_sub(owner.live, Ordering::SeqCst);
        }
    }
    // SAFETY: fixture admission validates the exact selected source family and
    // accounts all actual layouts plus the real Owner Box before construction.
    // It retains the received canonical Arc and creates no production currency.
    unsafe impl AllocationScope for Current {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> { Err(Error::ScopeMismatch) }
        fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            request.total_ipc_bytes()?;
            assert!(bytes::native_funding::matches_bytes_layouts(request.actual)
                || http::native_funding::matches_header_map_layouts(request.actual));
            if self.refuse.load(Ordering::SeqCst) { return Err(Error::Refused); }
            let live = request.actual.iter().try_fold(Layout::new::<Owner>().size(), |sum, part| {
                sum.checked_add(part.layout.size()).ok_or(Error::Capacity)
            })?;
            self.live.fetch_add(live, Ordering::SeqCst);
            // SAFETY: the exact complete layouts and real Owner Box were
            // accounted above, and Owner unboxes before returning that debit.
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(Owner { current: self, live,
                })) })
        }
    }
    fn scope(current: &Arc<Current>) -> ScopeRef {
        // SAFETY: the concrete fixture Arc already exists; only its exact
        // selected-layout fixture payer is imported, never native authority.
        unsafe { ScopeRef::from_prepaid_scope(current.clone()) }
    }

    #[test]
    fn native_incremental_indexing_refuses_before_field_constructor_or_table_mutation() {
        let mut bytes = BytesMut::from(&b"\x40\x05x-old\x03old"[..]);
        let current = Arc::new(Current::default());
        let scope = scope(&current);
        let mut decoder = Decoder::default();
        assert_eq!(decoder.decode_native(&mut Cursor::new(&mut bytes), &scope, |_| {
                ControlFlow::Continue(())
            }), Err(DecoderError::NativeIndexing));
        assert_eq!(decoder.table.size, 0);
        assert_eq!(decoder.table.entries.len(), 0);
        assert_eq!(current.calls.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn native_dynamic_index_refuses_before_table_payload_or_any_current_constructor(){
        let mut ordinary=BytesMut::from(&b"\x40\x05x-old\x03old"[..]);let mut decoder=Decoder::default();decoder.decode(&mut Cursor::new(&mut ordinary),|_| {
                ControlFlow::Continue(())
            }).unwrap();assert_eq!(decoder.table.entries.len(),1);
        let current=Arc::new(Current::default());let scope=scope(&current);
        for bytes in [&b"\xbe"[..],&b"\x0f\x2f\x03new"[..]]{
            let mut input=BytesMut::from(bytes);assert_eq!(decoder.decode_native(&mut Cursor::new(&mut input),&scope,|_|panic!("dynamic native field escaped")),Err(DecoderError::NativeIndexing));assert_eq!(current.calls.load(Ordering::SeqCst),0);assert_eq!(current.live.load(Ordering::SeqCst),0);
            match decoder.table.entries.front().unwrap(){Header::Field{name,value}=>{assert_eq!(name.as_str(),"x-old");assert_eq!(value,"old");}
                _=>panic!("actual ordinary table field"),
            };
        }
        // The same actual ordinary dictionary is unchanged and still decodes
        // its indexed original after both native rejections.
        let mut index=BytesMut::from(&b"\xbe"[..]);let mut seen=None;decoder.decode(&mut Cursor::new(&mut index),|field|{seen=Some(field);ControlFlow::Continue(())}).unwrap();assert!(seen.is_some());assert_eq!(decoder.table.entries.len(),1);
    }
    #[test]
    fn native_uppercase_and_huffman_refusal_precede_field_or_scratch_constructors() {
        let current = Arc::new(Current::default()); let scope = scope(&current);
        assert!(Header::new_native(b"X-Bad", b"value", &scope).is_err());
        assert_eq!(current.calls.load(Ordering::SeqCst), 0);
        current.refuse.store(true, Ordering::SeqCst);
        let mut input = BytesMut::from(&b"\x10\x81\xff\x00"[..]);
        let mut decoder = Decoder::default();
        assert_eq!(decoder.decode_native(&mut Cursor::new(&mut input), &scope, |_| {
                ControlFlow::Continue(())
            }), Err(DecoderError::NativeFunding));
        assert_eq!(current.calls.load(Ordering::SeqCst), 1);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
        assert_eq!(decoder.table.entries.len(), 0);
    }
    #[test]
    fn native_static_only_refuses_even_foreign_native_dynamic_entry_before_new_constructors() {
        let first = Arc::new(Current::default()); let first_scope = scope(&first);
        let mut decoder = Decoder::default();
        // Deliberately violate the private ordinary-only table invariant to
        // exercise the source guard. This is never an admitted table producer.
        decoder.table.insert(Header::new_native(b"x-foreign", b"old native", &first_scope).unwrap());
        let second = Arc::new(Current::default()); let second_scope = scope(&second);
        let mut index = BytesMut::from(&b"\xbe"[..]);
        assert_eq!(decoder.decode_native(&mut Cursor::new(&mut index), &second_scope, |_| {
                ControlFlow::Continue(())
            }), Err(DecoderError::NativeIndexing));
        assert_eq!(second.calls.load(Ordering::SeqCst), 0);
        assert!(first.live.load(Ordering::SeqCst) > 0);
        drop(decoder);
        assert_eq!(first.live.load(Ordering::SeqCst), 0);
    }
    #[test]fn native_static_index_copies_original_and_global_size_updates_keep_ordinary_protocol(){
        let mut decoder=Decoder::default();let mut old=BytesMut::from(&b"\x40\x05x-old\x03old"[..]);decoder.decode(&mut Cursor::new(&mut old),|_|ControlFlow::Continue(())).unwrap();let current=Arc::new(Current::default());let scope=scope(&current);let mut static_status=BytesMut::from(&b"\x88"[..]);let mut field=None;decoder.decode_native(&mut Cursor::new(&mut static_status),&scope,|value|{field=Some(value);ControlFlow::Continue(())}).unwrap();assert!(matches!(field,Some(Header::Status(_))));drop(field);assert_eq!(decoder.table.entries.len(),1);
        let mut resize=BytesMut::from(&b"\x20"[..]);decoder.decode_native(&mut Cursor::new(&mut resize),&scope,|_| {
                ControlFlow::Continue(())
            }).unwrap();assert_eq!(decoder.table.max_size,0);assert_eq!(decoder.table.entries.len(),0,"global RFC size update evicts ordinary entries without new native payload");assert_eq!(current.live.load(Ordering::SeqCst),0);
    }
    #[test]
    fn ordinary_decoder_refuses_actual_native_input_before_table_or_field_constructors() {
        let current = Arc::new(Current::default()); let scope = scope(&current);
        let raw = b"\x40\x05x-old\x03old";
        let share = [IpcSubshare { layout_index: 0, bytes: raw.len(),
        }];
        let mut input = BytesMut::try_copy_native_request(raw, &scope, IpcCharge::Subshares(&share)).unwrap();
        let calls = current.calls.load(Ordering::SeqCst);
        let mut decoder = Decoder::default();
        assert_eq!(decoder.decode(&mut Cursor::new(&mut input), |_| ControlFlow::Continue(())), Err(DecoderError::NativeOrigin));
        assert_eq!(decoder.table.entries.len(), 0);
        assert_eq!(current.calls.load(Ordering::SeqCst), calls);
        drop(input);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn native_encoder_never_indexes_and_ordinary_dynamic_table_coexists() {
        fn ordinary() -> Header<Option<header::HeaderName>> {
            Header::Field { name: Some(header::HeaderName::from_static("x-ordinary")), value: header::HeaderValue::from_static("ordinary"),
            }
        }
        let mut expected = super::super::Encoder::default();
        let mut actual = super::super::Encoder::default();
        let mut warm = BytesMut::new(); let mut warm_expected = BytesMut::new();
        expected.encode([ordinary()], &mut warm_expected); actual.encode([ordinary()], &mut warm);
        assert_eq!(warm, warm_expected);
        let current = Arc::new(Current::default()); let scope = scope(&current);
        let field = Header::new_native(b"x-native", b"actual native value", &scope).unwrap();
        let field: Header<Option<header::HeaderName>> = field.into();
        let shares = [IpcSubshare { layout_index: 0, bytes: 256,
        }];
        let mut wire = BytesMut::try_with_native_capacity_request(256, &scope, IpcCharge::Subshares(&shares)).unwrap();
        actual.encode_native([field], &mut wire, &scope).unwrap();
        assert_eq!(wire[0], 0x10, "native encoder inserted/indexed instead of literal never-index");
        let mut receiver = Decoder::default(); let mut received = None;
        receiver.decode_native(&mut Cursor::new(&mut wire), &scope, |header| { received = Some(header); ControlFlow::Continue(()) }).unwrap();
        assert_eq!(receiver.table.entries.len(), 0);
        let mut after = BytesMut::new(); let mut expected_after = BytesMut::new();
        actual.encode([ordinary()], &mut after); expected.encode([ordinary()], &mut expected_after);
        assert_eq!(after, expected_after, "native output mutated the ordinary compression table");
        drop(received); drop(wire);
        assert_eq!(current.live.load(Ordering::SeqCst), 0, "persistent encoder retained a native backing alias");
    }
}

#[cfg(test)]
mod native_frame_current_tests {
    use crate::{frame::{Head, Headers, Kind, Pseudo, StreamId}, hpack,
    };
    use bytes::native_funding::{AllocationOwner, AllocationRequest, AllocationScope, Charge, IpcCharge, IpcSubshare, RequestedLayout, ScopeRef,
    };
    use bytes::{BufMut, BytesMut};
    use http::{HeaderMap, HeaderValue, header};
    use std::alloc::{GlobalAlloc, System};
    use std::sync::atomic::AtomicBool;
    use std::{
        alloc::Layout,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };
    static TRACK_BEFORE_PAYMENT: AtomicBool = AtomicBool::new(false);
    static PAYMENTS: AtomicUsize = AtomicUsize::new(0);
    static BEFORE_PAYMENT_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
    struct Observed;
    // SAFETY: every request delegates unchanged to System. Atomic observation
    // records completed allocation events only and changes no allocator choice.
    unsafe impl GlobalAlloc for Observed {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: preserve the exact layout and System allocator contract.
            let result = unsafe { System.alloc(layout) };
            crate::native_inner::probe::allocated(result,layout);
            crate::native_current::stream_box_probe::allocated(result, layout);
            crate::proto::streams_store_allocated(result, layout);
            if !result.is_null() && TRACK_BEFORE_PAYMENT.load(Ordering::SeqCst)
                && PAYMENTS.load(Ordering::SeqCst) == 0
            {
                BEFORE_PAYMENT_ALLOCATIONS.fetch_add(1, Ordering::SeqCst);
            }
            result
        }
        unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
            let inner_snapshot=crate::native_inner::probe::before(pointer,layout);
            let recv_snapshot=crate::proto::recv_buffer_before_free(pointer,layout);
            // SAFETY: preserve System's exact original pointer/layout pair.
            unsafe { System.dealloc(pointer, layout) };
            crate::native_inner::probe::after(inner_snapshot);
            crate::proto::recv_buffer_after_free(recv_snapshot);
            crate::native_current::stream_box_probe::deallocated(pointer);
            crate::proto::streams_store_deallocated(pointer);
        }
    }
    #[global_allocator]
    static ALLOCATOR: Observed = Observed;
    struct TrackGuard;
    impl Drop for TrackGuard {
        fn drop(&mut self) { TRACK_BEFORE_PAYMENT.store(false, Ordering::SeqCst); }
    }
    #[derive(Default)]
    struct Current(AtomicUsize);
    struct Owner(Arc<Current>, usize);
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox<T>(value: Box<T>) -> T { *value }
    // SAFETY: these fixture charges cover the complete selected source layouts
    // and this real Owner Box; consuming unbox physically frees that shell
    // before the modeled original debit returns. Source owners invoke it only
    // after their actual backing/control release; no producer/profile is minted.
    unsafe impl AllocationOwner for Owner {
        fn destroy(self: Box<Self>) { let owner = unbox(self); owner.0.0.fetch_sub(owner.1, Ordering::SeqCst); }
    }
    // SAFETY: this component fixture validates and accounts the selected exact
    // source layouts plus its real Owner Box before construction; outer queues,
    // frames/IO and the real original remain separate source/caller gates.
    unsafe impl AllocationScope for Current {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, bytes::native_funding::Error> { Err(bytes::native_funding::Error::ScopeMismatch) }
        fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>,
        ) -> Result<Charge, bytes::native_funding::Error> {
            if TRACK_BEFORE_PAYMENT.load(Ordering::SeqCst) {
                assert_eq!(BEFORE_PAYMENT_ALLOCATIONS.load(Ordering::SeqCst), 0,
                    "actual native pseudo constructor ran before its first original payment");
                PAYMENTS.fetch_add(1, Ordering::SeqCst);
            }
            request.total_ipc_bytes()?;
            assert!(bytes::native_funding::matches_bytes_layouts(request.actual) || http::native_funding::matches_header_map_layouts(request.actual));
            let bytes = request.actual.iter().try_fold(Layout::new::<Owner>().size(), |sum, value| {
                        sum.checked_add(value.layout.size()).ok_or(bytes::native_funding::Error::Capacity)
                    })?;
            self.0.fetch_add(bytes, Ordering::SeqCst);
            // SAFETY: the complete source layouts and real Owner Box were
            // accounted above; its consuming finalizer frees the Box first.
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(Owner(self, bytes))) })
        }
    }
    fn scope(current: &Arc<Current>) -> ScopeRef {
        // SAFETY: the concrete fixture Arc already exists; only its exact
        // selected-layout fixture payer is imported, never native authority.
        unsafe { ScopeRef::from_prepaid_scope(current.clone()) }
    }
    #[test]
    fn native_pseudo_constructs_without_ordinary_uri_allocators_before_first_payment() {
        let method = http::Method::from_bytes(b"CUSTOM-LONG-ACTUAL-METHOD").unwrap();
        let uri: http::Uri = "custom://actual.example/real/path?x=y".parse().unwrap();
        let expected = Pseudo::request(method.clone(), uri.clone(), None);
        let current = Arc::new(Current::default()); let source = scope(&current);
        PAYMENTS.store(0, Ordering::SeqCst);
        BEFORE_PAYMENT_ALLOCATIONS.store(0, Ordering::SeqCst);
        TRACK_BEFORE_PAYMENT.store(true, Ordering::SeqCst);
        let guard = TrackGuard;
        let native = Pseudo::request_native(method, uri, None, &source).unwrap();
        drop(guard);
        assert_eq!(BEFORE_PAYMENT_ALLOCATIONS.load(Ordering::SeqCst), 0);
        assert!(PAYMENTS.load(Ordering::SeqCst) >= 4);
        assert_eq!(native, expected);
        drop(native);
        assert_eq!(current.0.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn native_pseudo_preserves_connect_options_and_extended_protocol_semantics() {
        for (method, uri, protocol) in [
            (http::Method::CONNECT, "actual.example:443".parse::<http::Uri>().unwrap(), None,
            ),
            (http::Method::OPTIONS, "*".parse::<http::Uri>().unwrap(), None,
            ),
            (http::Method::CONNECT, "https://actual.example/extended".parse::<http::Uri>().unwrap(), Some(crate::ext::Protocol::from_static("websocket")),
            ),
        ] {
            let expected = Pseudo::request(method.clone(), uri.clone(), protocol.clone());
            let current = Arc::new(Current::default()); let source = scope(&current);
            let native = Pseudo::request_native(method, uri, protocol, &source).unwrap();
            assert_eq!(native, expected);
            drop(native);
            assert_eq!(current.0.load(Ordering::SeqCst), 0);
        }
    }
    #[test]
    fn native_load_pays_actual_http_map_and_preserves_the_exact_scope() {
        let input = BytesMut::from(&b"\x10\x08x-native\x05value"[..]);
        let current = Arc::new(Current::default()); let source = scope(&current);
        let (mut headers, mut hpack) = Headers::load_native(Head::new(Kind::Headers, 4, StreamId::from(1)), input, &source,
        ).unwrap();
        assert!(headers.physical_scope().unwrap().is_same_scope(&source));
        let mut decoder = hpack::Decoder::default();
        headers.load_hpack_native(&mut hpack, 4096, &mut decoder, &source).unwrap();
        assert_eq!(headers.fields()["x-native"], "value");
        headers.fields().validate_native_scope(&source).unwrap();
        let other = Arc::new(Current::default()); let wrong = scope(&other);
        assert!(headers.load_hpack_native(&mut hpack, 4096, &mut decoder, &wrong).is_err());
        assert_eq!(other.0.load(Ordering::SeqCst), 0);
        drop(headers); drop(hpack);
        assert_eq!(current.0.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn native_continuation_keeps_the_actual_paid_hpack_backing() {
        let mut wire = BytesMut::with_capacity(64);
        let current = Arc::new(Current::default()); let source = scope(&current);
        let mut fields = HeaderMap::try_with_native_capacity(1, 0, &source).unwrap();
        let share = [IpcSubshare { layout_index: 0, bytes: 128,
        }];
        let value = HeaderValue::try_from_native_bytes_request(&[b'x'; 128], &source, IpcCharge::Subshares(&share),
        ).unwrap();
        fields.try_insert_native(header::CONTENT_TYPE, value, &source).unwrap();
        let mut headers = Headers::new(StreamId::from(1), Pseudo::default(), fields).try_attach_native_scope(&source).unwrap();
        headers.set_end_headers();
        let mut encoder = hpack::Encoder::default();
        let continuation = headers.try_encode_native(&mut encoder, &mut (&mut wire).limit(17)).unwrap().unwrap();
        assert!(continuation.physical_scope().unwrap().is_same_scope(&source));
        assert!(current.0.load(Ordering::SeqCst) > 0);
        drop(continuation);
        assert_eq!(current.0.load(Ordering::SeqCst), 0);
    }
}
