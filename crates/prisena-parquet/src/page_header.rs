//! Raw Page headers, independent of parquet-rs's private Thrift types.

use std::cell::Cell;
use std::io::Read;

use polars_parquet_format::PageHeader;
use polars_parquet_format::thrift::protocol::{
    TCompactInputProtocol, TFieldIdentifier, TInputProtocol, TListIdentifier, TMapIdentifier,
    TMessageIdentifier, TSetIdentifier, TStructIdentifier, TType,
};
use polars_parquet_format::thrift::{Error, ProtocolError, ProtocolErrorKind, Result};
use prisena_model::document::{MAX_BYTE_FIELD_DEPTH, MAX_BYTE_FIELDS};
use serde::Serialize;

pub(crate) fn decode<R: Read>(reader: R, max_header_bytes: u64) -> Result<PageHeader> {
    let mut protocol = HeaderProtocol(TCompactInputProtocol::new(
        reader,
        allocation_bytes(max_header_bytes)?,
    ));
    PageHeader::read_from_in_protocol(&mut protocol)
}

fn allocation_bytes(max_header_bytes: u64) -> Result<usize> {
    // A forward field may contain a list of empty structs: one wire byte per
    // element, one usize of container accounting and one i16 of struct
    // accounting. This bounds allocations without rejecting such headers
    // inside the existing wire limit. The caller separately limits source I/O.
    usize::try_from(max_header_bytes)
        .ok()
        .and_then(|bytes| bytes.checked_mul(size_of::<usize>() + size_of::<i16>()))
        .and_then(|bytes| bytes.checked_add(size_of::<i16>()))
        .ok_or_else(|| {
            Error::Protocol(ProtocolError {
                kind: ProtocolErrorKind::SizeLimit,
                message: "Parquet Page header allocation limit is not addressable".into(),
            })
        })
}

struct HeaderProtocol<R: Read>(TCompactInputProtocol<R>);

macro_rules! forward_reads {
    ($($name:ident -> $value:ty;)*) => {
        $(fn $name(&mut self) -> Result<$value> {
            self.0.$name()
        })*
    };
}

impl<R: Read> TInputProtocol for HeaderProtocol<R> {
    forward_reads! {
        read_message_begin -> TMessageIdentifier;
        read_message_end -> ();
        read_struct_begin -> Option<TStructIdentifier>;
        read_struct_end -> ();
        read_field_begin -> TFieldIdentifier;
        read_field_end -> ();
        read_bool -> bool;
        read_bytes -> Vec<u8>;
        read_i8 -> i8;
        read_i16 -> i16;
        read_i32 -> i32;
        read_i64 -> i64;
        read_double -> f64;
        read_list_begin -> TListIdentifier;
        read_list_end -> ();
        read_set_begin -> TSetIdentifier;
        read_set_end -> ();
        read_map_begin -> TMapIdentifier;
        read_map_end -> ();
        read_byte -> u8;
    }

    fn read_string(&mut self) -> Result<String> {
        // PageHeader and its known nested structures have no text fields.
        // The default unknown-field skip calls read_string for both Thrift
        // string and binary. Consume arbitrary bytes instead of requiring
        // UTF-8, preserving forward binary fields and the 64-level skip bound.
        self.0.read_bytes().map(|_| String::new())
    }
}

/// One field of a Page header where the decoder read it from the header's
/// own bytes (ADR-0178): its wire bytes, from its field header through its
/// value, and how deep it sits, a field of the header itself being depth 1.
/// A structure field's bytes are its field header alone; its fields follow
/// one level deeper, ended by their stop byte.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageHeaderField {
    pub name: PageHeaderFieldName,
    pub depth: u8,
    /// From the header's first byte.
    pub offset: u64,
    pub length: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<PageHeaderFieldValue>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageHeaderFieldName {
    /// A field the Parquet format defines, by its Thrift name.
    Defined { name: &'static str },
    /// A field the decoder's Parquet format does not define, read past
    /// whole: its id and wire type.
    Undefined { id: i16, wire_type: &'static str },
    /// The byte that ends a structure's fields.
    Stop,
}

/// The value the decoder read for a field the Parquet format defines.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageHeaderFieldValue {
    Integer {
        value: i64,
    },
    /// A Thrift enum: its number, and its name when the format names it.
    Enum {
        value: i32,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<&'static str>,
    },
    Boolean {
        value: bool,
    },
    /// A binary value's length; its bytes end the field.
    Binary {
        length: u64,
    },
}

/// A Page header's fields where the decoder read them from the header bytes
/// the detail read holds (ADR-0178), or why they are not stated.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PageHeaderFields {
    Recorded { fields: Vec<PageHeaderField> },
    Unrecorded { message: String },
}

/// Why a header's bytes yield no fields.
#[derive(Debug, PartialEq)]
pub(crate) enum FieldsGap {
    /// The bytes do not decode into exactly one header.
    NotOneHeader,
    /// The bytes are one header, but its fields cannot be stated: why.
    Unstated(String),
}

/// Decode `header`, one whole Page header's bytes, a second time while
/// recording where the decoder reads each field (ADR-0178): the header the
/// bytes decode to and its fields in order, which tile the bytes exactly.
/// It reads no source. Fields the decoder reads in a way this recorder does
/// not follow are left unstated, never guessed.
pub(crate) fn decode_fields(
    header: &[u8],
) -> std::result::Result<(PageHeader, Vec<PageHeaderField>), FieldsGap> {
    let position = Cell::new(0);
    let reader = Positioned {
        inner: header,
        position: &position,
    };
    let allocation = allocation_bytes(header.len() as u64).map_err(|_| FieldsGap::NotOneHeader)?;
    let mut recorder = FieldRecorder {
        protocol: HeaderProtocol(TCompactInputProtocol::new(reader, allocation)),
        position: &position,
        frames: Vec::new(),
        opening: None,
        reading: None,
        fields: Vec::new(),
        gap: None,
    };
    let decoded =
        PageHeader::read_from_in_protocol(&mut recorder).map_err(|_| FieldsGap::NotOneHeader)?;
    if position.get() != header.len() as u64 {
        return Err(FieldsGap::NotOneHeader);
    }
    recorder
        .finish(position.get())
        .map(|fields| (decoded, fields))
}

/// The name the Parquet format gives encoding `value`.
pub(crate) fn encoding_name(value: i32) -> Option<&'static str> {
    Some(match value {
        0 => "PLAIN",
        2 => "PLAIN_DICTIONARY",
        3 => "RLE",
        4 => "BIT_PACKED",
        5 => "DELTA_BINARY_PACKED",
        6 => "DELTA_LENGTH_BYTE_ARRAY",
        7 => "DELTA_BYTE_ARRAY",
        8 => "RLE_DICTIONARY",
        9 => "BYTE_STREAM_SPLIT",
        _ => return None,
    })
}

fn page_type_name(value: i32) -> Option<&'static str> {
    Some(match value {
        0 => "DATA_PAGE",
        1 => "INDEX_PAGE",
        2 => "DICTIONARY_PAGE",
        3 => "DATA_PAGE_V2",
        _ => return None,
    })
}

/// A reader that counts the bytes read through it into a shared cell, so
/// the protocol reading it can be asked where it is.
struct Positioned<'a, R> {
    inner: R,
    position: &'a Cell<u64>,
}

impl<R: Read> Read for Positioned<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.position.set(self.position.get() + read as u64);
        Ok(read)
    }
}

/// The structures a Page header nests, which name the fields inside them.
#[derive(Clone, Copy, Debug)]
enum HeaderStructure {
    Page,
    DataPage,
    IndexPage,
    DictionaryPage,
    DataPageV2,
    Statistics,
}

/// What the decoder reads for a field the Parquet format defines.
#[derive(Clone, Copy, Debug)]
enum FieldShape {
    I32,
    I64,
    Bool,
    Binary,
    /// Thrift enums, read as an i32.
    PageType,
    Encoding,
    Structure(HeaderStructure),
}

impl FieldShape {
    fn wire_type(self) -> TType {
        match self {
            Self::I32 | Self::PageType | Self::Encoding => TType::I32,
            Self::I64 => TType::I64,
            Self::Bool => TType::Bool,
            Self::Binary => TType::String,
            Self::Structure(_) => TType::Struct,
        }
    }
}

/// Field `id` of `structure` as the pinned decoder's generated readers read
/// it; revalidate this table when the decoder changes (ADR-0161).
fn defined_field(structure: HeaderStructure, id: i16) -> Option<(&'static str, FieldShape)> {
    use FieldShape::*;
    use HeaderStructure::*;
    Some(match (structure, id) {
        (Page, 1) => ("type", PageType),
        (Page, 2) => ("uncompressed_page_size", I32),
        (Page, 3) => ("compressed_page_size", I32),
        (Page, 4) => ("crc", I32),
        (Page, 5) => ("data_page_header", Structure(DataPage)),
        (Page, 6) => ("index_page_header", Structure(IndexPage)),
        (Page, 7) => ("dictionary_page_header", Structure(DictionaryPage)),
        (Page, 8) => ("data_page_header_v2", Structure(DataPageV2)),
        (DataPage, 1) | (DictionaryPage, 1) | (DataPageV2, 1) => ("num_values", I32),
        (DataPage, 2) | (DictionaryPage, 2) | (DataPageV2, 4) => ("encoding", Encoding),
        (DataPage, 3) => ("definition_level_encoding", Encoding),
        (DataPage, 4) => ("repetition_level_encoding", Encoding),
        (DataPage, 5) | (DataPageV2, 8) => ("statistics", Structure(Statistics)),
        (DictionaryPage, 3) => ("is_sorted", Bool),
        (DataPageV2, 2) => ("num_nulls", I32),
        (DataPageV2, 3) => ("num_rows", I32),
        (DataPageV2, 5) => ("definition_levels_byte_length", I32),
        (DataPageV2, 6) => ("repetition_levels_byte_length", I32),
        (DataPageV2, 7) => ("is_compressed", Bool),
        (Statistics, 1) => ("max", Binary),
        (Statistics, 2) => ("min", Binary),
        (Statistics, 3) => ("null_count", I64),
        (Statistics, 4) => ("distinct_count", I64),
        (Statistics, 5) => ("max_value", Binary),
        (Statistics, 6) => ("min_value", Binary),
        (Statistics, 7) => ("is_max_value_exact", Bool),
        (Statistics, 8) => ("is_min_value_exact", Bool),
        _ => return None,
    })
}

fn wire_type_name(wire_type: TType) -> &'static str {
    match wire_type {
        TType::Bool => "bool",
        TType::I08 => "byte",
        TType::I16 => "i16",
        TType::I32 => "i32",
        TType::I64 => "i64",
        TType::Double => "double",
        TType::String | TType::Utf7 | TType::Utf8 | TType::Utf16 => "binary",
        TType::Struct => "struct",
        TType::Map => "map",
        TType::Set => "set",
        TType::List => "list",
        TType::Stop | TType::Void => "void",
    }
}

/// The decoder read inside a field in a way the recorder does not follow.
const UNFOLLOWED: &str = "The decoder's reads were not followed";

/// A structure the decoder is reading, and the depth of its fields.
struct Frame {
    structure: HeaderStructure,
    depth: u8,
}

/// The field the decoder is reading, until its end.
struct Reading {
    field: PageHeaderField,
    /// The shape of a defined field's value; none for a field read past
    /// whole.
    shape: Option<FieldShape>,
    /// Whether the decoder has read its value or read past it.
    read: bool,
}

/// A protocol that records where the decoder reads each field while it
/// reads through [`HeaderProtocol`]. A field the format does not define is
/// skipped by the header protocol alone, so its insides are one field.
struct FieldRecorder<'a, R: Read> {
    protocol: HeaderProtocol<Positioned<'a, R>>,
    position: &'a Cell<u64>,
    frames: Vec<Frame>,
    /// The structure a structure field opens, until it begins.
    opening: Option<HeaderStructure>,
    reading: Option<Reading>,
    fields: Vec<PageHeaderField>,
    /// Why the fields cannot be stated, once known. The decoder still reads
    /// on, so the bytes are still checked as one header.
    gap: Option<String>,
}

impl<R: Read> FieldRecorder<'_, R> {
    fn begin_field(&mut self, offset: u64, identifier: &TFieldIdentifier) {
        let (Some(frame), false, None) = (self.frames.last(), self.reading.is_some(), self.opening)
        else {
            return self.unfollowed();
        };
        let structure = frame.structure;
        // Its field header: its bytes so far.
        let field = PageHeaderField {
            name: PageHeaderFieldName::Stop,
            depth: frame.depth,
            offset,
            length: self.position.get() - offset,
            value: None,
        };
        if identifier.field_type == TType::Stop {
            return self.fields.push(field);
        }
        let Some(id) = identifier.id else {
            return self.unfollowed();
        };
        match defined_field(structure, id) {
            Some((_, shape)) if shape.wire_type() != identifier.field_type => {
                self.gap = Some(format!(
                    "Field {id} has wire type {}, not {}",
                    wire_type_name(identifier.field_type),
                    wire_type_name(shape.wire_type())
                ));
            }
            Some((name, FieldShape::Structure(structure))) => {
                self.fields.push(PageHeaderField {
                    name: PageHeaderFieldName::Defined { name },
                    ..field
                });
                self.opening = Some(structure);
            }
            Some((name, shape)) => {
                self.reading = Some(Reading {
                    field: PageHeaderField {
                        name: PageHeaderFieldName::Defined { name },
                        ..field
                    },
                    shape: Some(shape),
                    read: false,
                });
            }
            None => {
                self.reading = Some(Reading {
                    field: PageHeaderField {
                        name: PageHeaderFieldName::Undefined {
                            id,
                            wire_type: wire_type_name(identifier.field_type),
                        },
                        ..field
                    },
                    shape: None,
                    read: false,
                });
            }
        }
    }

    /// Record the value the decoder read for the field being read, when its
    /// shape reads one value like it.
    fn value(&mut self, value: impl FnOnce(FieldShape) -> Option<PageHeaderFieldValue>) {
        if self.gap.is_some() {
            return;
        }
        match &mut self.reading {
            Some(reading) if !reading.read => match reading.shape.and_then(value) {
                Some(value) => {
                    reading.field.value = Some(value);
                    reading.read = true;
                }
                None => self.gap = Some(UNFOLLOWED.into()),
            },
            _ => self.gap = Some(UNFOLLOWED.into()),
        }
    }

    fn unfollowed(&mut self) {
        self.gap.get_or_insert_with(|| UNFOLLOWED.into());
    }

    /// The fields, when the decoder read every one where the recorder
    /// followed it and they tile the header's `length` bytes.
    fn finish(self, length: u64) -> std::result::Result<Vec<PageHeaderField>, FieldsGap> {
        if let Some(gap) = self.gap {
            return Err(FieldsGap::Unstated(gap));
        }
        if self.fields.len() > MAX_BYTE_FIELDS {
            return Err(FieldsGap::Unstated(format!(
                "More than {MAX_BYTE_FIELDS} fields"
            )));
        }
        let mut next = 0;
        for field in &self.fields {
            if field.offset != next
                || field.length == 0
                || usize::from(field.depth) > MAX_BYTE_FIELD_DEPTH
            {
                return Err(FieldsGap::Unstated(UNFOLLOWED.into()));
            }
            next += field.length;
        }
        if next != length
            || !self.frames.is_empty()
            || self.reading.is_some()
            || self.opening.is_some()
        {
            return Err(FieldsGap::Unstated(UNFOLLOWED.into()));
        }
        Ok(self.fields)
    }
}

/// Reads the generated header readers never make outside a skip: each is
/// one the recorder does not follow.
macro_rules! unfollowed_reads {
    ($($name:ident -> $value:ty;)*) => {
        $(fn $name(&mut self) -> Result<$value> {
            self.unfollowed();
            self.protocol.$name()
        })*
    };
}

impl<R: Read> TInputProtocol for FieldRecorder<'_, R> {
    unfollowed_reads! {
        read_message_begin -> TMessageIdentifier;
        read_message_end -> ();
        read_i8 -> i8;
        read_i16 -> i16;
        read_double -> f64;
        read_string -> String;
        read_list_begin -> TListIdentifier;
        read_list_end -> ();
        read_set_begin -> TSetIdentifier;
        read_set_end -> ();
        read_map_begin -> TMapIdentifier;
        read_map_end -> ();
        read_byte -> u8;
    }

    fn read_struct_begin(&mut self) -> Result<Option<TStructIdentifier>> {
        if self.gap.is_none() {
            // The header itself, or the structure its field opens.
            let structure = if self.frames.is_empty() && self.fields.is_empty() {
                Some(HeaderStructure::Page)
            } else {
                self.opening.take()
            };
            match (structure, self.reading.is_some()) {
                (Some(structure), false) => {
                    let depth = self.frames.last().map_or(1, |frame| frame.depth + 1);
                    self.frames.push(Frame { structure, depth });
                }
                _ => self.unfollowed(),
            }
        }
        self.protocol.read_struct_begin()
    }

    fn read_struct_end(&mut self) -> Result<()> {
        if self.gap.is_none() && self.frames.pop().is_none() {
            self.unfollowed();
        }
        self.protocol.read_struct_end()
    }

    fn read_field_begin(&mut self) -> Result<TFieldIdentifier> {
        let offset = self.position.get();
        let identifier = self.protocol.read_field_begin()?;
        if self.gap.is_none() {
            self.begin_field(offset, &identifier);
        }
        Ok(identifier)
    }

    fn read_field_end(&mut self) -> Result<()> {
        self.protocol.read_field_end()?;
        if self.gap.is_none() {
            match self.reading.take() {
                Some(Reading {
                    mut field,
                    read: true,
                    ..
                }) => {
                    field.length = self.position.get() - field.offset;
                    self.fields.push(field);
                }
                // A structure field ends after its structure's own fields.
                None if self.opening.is_none() => {}
                _ => self.unfollowed(),
            }
        }
        Ok(())
    }

    fn read_bool(&mut self) -> Result<bool> {
        // A bool field's value is in its field header: this reads no byte.
        let value = self.protocol.read_bool()?;
        self.value(|shape| {
            matches!(shape, FieldShape::Bool).then_some(PageHeaderFieldValue::Boolean { value })
        });
        Ok(value)
    }

    fn read_bytes(&mut self) -> Result<Vec<u8>> {
        let value = self.protocol.read_bytes()?;
        let length = value.len() as u64;
        self.value(|shape| {
            matches!(shape, FieldShape::Binary).then_some(PageHeaderFieldValue::Binary { length })
        });
        Ok(value)
    }

    fn read_i32(&mut self) -> Result<i32> {
        let value = self.protocol.read_i32()?;
        self.value(|shape| match shape {
            FieldShape::I32 => Some(PageHeaderFieldValue::Integer {
                value: value.into(),
            }),
            FieldShape::PageType => Some(PageHeaderFieldValue::Enum {
                value,
                name: page_type_name(value),
            }),
            FieldShape::Encoding => Some(PageHeaderFieldValue::Enum {
                value,
                name: encoding_name(value),
            }),
            _ => None,
        });
        Ok(value)
    }

    fn read_i64(&mut self) -> Result<i64> {
        let value = self.protocol.read_i64()?;
        self.value(|shape| {
            matches!(shape, FieldShape::I64).then_some(PageHeaderFieldValue::Integer { value })
        });
        Ok(value)
    }

    fn skip(&mut self, field_type: TType) -> Result<()> {
        if self.gap.is_none() {
            match &mut self.reading {
                Some(reading) if reading.shape.is_none() && !reading.read => reading.read = true,
                _ => self.unfollowed(),
            }
        }
        self.protocol.skip(field_type)
    }
}

#[cfg(test)]
mod tests {
    use polars_parquet_format::thrift::protocol::TCompactOutputProtocol;
    use polars_parquet_format::{
        DataPageHeader, DataPageHeaderV2, DictionaryPageHeader, Encoding, IndexPageHeader,
        PageType, Statistics,
    };

    use super::*;

    fn encoded(header: &PageHeader) -> Vec<u8> {
        let mut bytes = Vec::new();
        header
            .write_to_out_protocol(&mut TCompactOutputProtocol::new(&mut bytes))
            .expect("encode a Page header");
        bytes
    }

    fn statistics() -> Statistics {
        Statistics {
            max: None,
            min: None,
            null_count: Some(2),
            distinct_count: None,
            max_value: Some(b"zeta".to_vec()),
            min_value: None,
            is_max_value_exact: Some(true),
            is_min_value_exact: None,
        }
    }

    fn data_page_v1() -> PageHeader {
        PageHeader::new(
            PageType::DATA_PAGE,
            128,
            64,
            Some(-7),
            DataPageHeader::new(
                3,
                Encoding::PLAIN,
                Encoding::RLE,
                Encoding::RLE,
                statistics(),
            ),
            None,
            None,
            None,
        )
    }

    /// Each field as `(name, depth, length, value)`, after checking that the
    /// fields tile `bytes` and decode to the header [`decode`] reads.
    fn fields_of(bytes: &[u8]) -> Vec<(String, u8, u64, Option<PageHeaderFieldValue>)> {
        let (header, fields) = decode_fields(bytes).expect("record the header's fields");
        assert_eq!(header, decode(bytes, bytes.len() as u64).unwrap());
        let mut next = 0;
        for field in &fields {
            assert_eq!(field.offset, next, "{field:?}");
            next += field.length;
        }
        assert_eq!(next, bytes.len() as u64);
        fields
            .into_iter()
            .map(|field| {
                let name = match field.name {
                    PageHeaderFieldName::Defined { name } => name.to_owned(),
                    PageHeaderFieldName::Undefined { id, wire_type } => {
                        format!("{id}: {wire_type}")
                    }
                    PageHeaderFieldName::Stop => "stop".to_owned(),
                };
                (name, field.depth, field.length, field.value)
            })
            .collect()
    }

    fn integer(value: i64) -> Option<PageHeaderFieldValue> {
        Some(PageHeaderFieldValue::Integer { value })
    }

    fn named(value: i32, name: &'static str) -> Option<PageHeaderFieldValue> {
        Some(PageHeaderFieldValue::Enum {
            value,
            name: Some(name),
        })
    }

    fn boolean(value: bool) -> Option<PageHeaderFieldValue> {
        Some(PageHeaderFieldValue::Boolean { value })
    }

    /// The bytes of `header` with `extension` written before its last stop.
    fn extended(header: &PageHeader, extension: &[u8]) -> Vec<u8> {
        let mut bytes = encoded(header);
        assert_eq!(bytes.pop(), Some(0));
        bytes.extend(extension);
        bytes.push(0);
        bytes
    }

    #[test]
    fn data_page_fields_tile_the_header_with_their_decoded_values() {
        let fields = fields_of(&encoded(&data_page_v1()));
        let expected = [
            ("type", 1, 2, named(0, "DATA_PAGE")),
            ("uncompressed_page_size", 1, 3, integer(128)),
            // 64 zigzags to 128: two varint bytes.
            ("compressed_page_size", 1, 3, integer(64)),
            ("crc", 1, 2, integer(-7)),
            ("data_page_header", 1, 1, None),
            ("num_values", 2, 2, integer(3)),
            ("encoding", 2, 2, named(0, "PLAIN")),
            ("definition_level_encoding", 2, 2, named(3, "RLE")),
            ("repetition_level_encoding", 2, 2, named(3, "RLE")),
            ("statistics", 2, 1, None),
            ("null_count", 3, 2, integer(2)),
            (
                "max_value",
                3,
                6,
                Some(PageHeaderFieldValue::Binary { length: 4 }),
            ),
            // A bool's value is its field header's own byte.
            ("is_max_value_exact", 3, 1, boolean(true)),
            ("stop", 3, 1, None),
            ("stop", 2, 1, None),
            ("stop", 1, 1, None),
        ]
        .map(|(name, depth, length, value)| (name.to_owned(), depth, length, value));
        assert_eq!(fields, expected);
    }

    #[test]
    fn v2_dictionary_and_index_page_fields_are_named_by_their_structure() {
        let v2 = PageHeader::new(
            PageType::DATA_PAGE_V2,
            40,
            40,
            None,
            None,
            None,
            None,
            DataPageHeaderV2::new(5, 1, 5, Encoding::RLE_DICTIONARY, 2, 0, false, statistics()),
        );
        let names: Vec<_> = fields_of(&encoded(&v2))
            .into_iter()
            .map(|(name, depth, _, value)| (name, depth, value))
            .collect();
        assert_eq!(names[3], ("data_page_header_v2".into(), 1, None));
        assert_eq!(names[4], ("num_values".into(), 2, integer(5)));
        assert_eq!(names[5], ("num_nulls".into(), 2, integer(1)));
        assert_eq!(names[6], ("num_rows".into(), 2, integer(5)));
        assert_eq!(names[7], ("encoding".into(), 2, named(8, "RLE_DICTIONARY")));
        assert_eq!(
            names[8],
            ("definition_levels_byte_length".into(), 2, integer(2))
        );
        assert_eq!(
            names[9],
            ("repetition_levels_byte_length".into(), 2, integer(0))
        );
        assert_eq!(names[10], ("is_compressed".into(), 2, boolean(false)));
        assert_eq!(names[11], ("statistics".into(), 2, None));
        assert_eq!(names[12].0, "null_count");
        assert_eq!(names[12].1, 3);

        let dictionary = PageHeader::new(
            PageType::DICTIONARY_PAGE,
            16,
            16,
            None,
            None,
            None,
            DictionaryPageHeader::new(4, Encoding::PLAIN, true),
            None,
        );
        let fields = fields_of(&encoded(&dictionary));
        assert_eq!(fields[0].3, named(2, "DICTIONARY_PAGE"));
        assert_eq!(fields[3].0, "dictionary_page_header");
        assert_eq!(fields[6], ("is_sorted".to_owned(), 2, 1, boolean(true)));

        let index = PageHeader::new(
            PageType::INDEX_PAGE,
            0,
            0,
            None,
            None,
            IndexPageHeader::new(),
            None,
            None,
        );
        let fields = fields_of(&encoded(&index));
        assert_eq!(fields[0].3, named(1, "INDEX_PAGE"));
        assert_eq!(fields[3].0, "index_page_header");
        assert_eq!(
            &fields[4..],
            [
                ("stop".to_owned(), 2, 1, None),
                ("stop".to_owned(), 1, 1, None),
            ]
        );
    }

    #[test]
    fn a_field_the_format_does_not_define_is_one_field_however_it_nests() {
        for (extension, name) in [
            (vec![0x48, 2, 0xff, 0xfe], "9: binary"),
            // A struct holding a binary field.
            (vec![0x4c, 0x18, 2, 0xff, 0xfe, 0], "9: struct"),
            // A list of 100 empty structs.
            ([vec![0x49, 0xfc, 100], vec![0; 100]].concat(), "9: list"),
            // A long-form id: no delta, then the id as a zigzag varint.
            (vec![0x08, 0xc8, 0x01, 1, b'A'], "100: binary"),
        ] {
            let fields = fields_of(&extended(&data_page_v1(), &extension));
            let field = &fields[fields.len() - 2];
            assert_eq!(field.0, name);
            assert_eq!(
                (field.1, field.2, &field.3),
                (1, extension.len() as u64, &None)
            );
        }
    }

    #[test]
    fn a_long_form_id_of_a_defined_field_is_in_its_field() {
        let bytes = [
            0x15, 0x00, // type: DATA_PAGE
            0x15, 0x80, 0x02, // uncompressed_page_size: 128
            0x15, 0x80, 0x02, // compressed_page_size: 128
            0x05, 0x08, 0x01, // crc, its id 4 in long form: -1
            0x1c, // data_page_header
            0x15, 0x02, 0x15, 0x00, 0x15, 0x06, 0x15, 0x06, 0x00, 0x00,
        ];
        let fields = fields_of(&bytes);
        assert_eq!(fields[3], ("crc".to_owned(), 1, 3, integer(-1)));
        assert_eq!(fields[4].0, "data_page_header");
    }

    #[test]
    fn fields_are_unstated_rather_than_guessed() {
        // crc is written as an i64; the decoder reads an i32 regardless.
        let bytes = [
            0x15, 0x00, 0x15, 0x80, 0x02, 0x15, 0x80, 0x02, 0x16, 0x02, 0x1c, 0x15, 0x02, 0x15,
            0x00, 0x15, 0x06, 0x15, 0x06, 0x00, 0x00,
        ];
        assert!(decode(&bytes[..], bytes.len() as u64).is_ok());
        assert_eq!(
            decode_fields(&bytes).unwrap_err(),
            FieldsGap::Unstated("Field 4 has wire type i64, not i32".into())
        );

        // Unknown i32 fields 9 to 78.
        let mut many = vec![0x45, 0];
        for _ in 0..69 {
            many.extend([0x15, 0]);
        }
        let bytes = extended(&data_page_v1(), &many);
        assert!(decode(&bytes[..], bytes.len() as u64).is_ok());
        assert_eq!(
            decode_fields(&bytes).unwrap_err(),
            FieldsGap::Unstated(format!("More than {MAX_BYTE_FIELDS} fields"))
        );
    }

    #[test]
    fn bytes_that_are_not_one_whole_header_have_no_fields() {
        let bytes = encoded(&data_page_v1());
        for not_one in [
            Vec::new(),
            bytes[..bytes.len() - 1].to_vec(),
            [bytes.as_slice(), &[0]].concat(),
        ] {
            assert_eq!(
                decode_fields(&not_one).unwrap_err(),
                FieldsGap::NotOneHeader
            );
        }
    }
}
