//! Bounded Page-header protocol over the published Parquet format decoder.
//!
//! The allowance bounds the decoder's cumulative allocation accounting. It is
//! separate from source I/O: callers must bound the reader and account every
//! delivered byte, including read-ahead, independently of decoder consumption.

use std::io::Read;

use polars_parquet_format::PageHeader;
use polars_parquet_format::thrift::protocol::{
    TCompactInputProtocol, TFieldIdentifier, TInputProtocol, TListIdentifier, TMapIdentifier,
    TMessageIdentifier, TSetIdentifier, TStructIdentifier,
};
use polars_parquet_format::thrift::{Error, ProtocolError, ProtocolErrorKind, Result};

/// Decode one header, leaving trailing bytes to the caller's reader.
/// `max_header_bytes` derives the allocation allowance; it does not limit reads.
pub fn decode_page_header<R: Read>(reader: R, max_header_bytes: u64) -> Result<PageHeader> {
    PageHeader::read_from_in_protocol(&mut PageHeaderProtocol::new(reader, max_header_bytes)?)
}

/// The existing Page-header cumulative allocation allowance, with addressable
/// checked arithmetic. This is not a process RSS or source-read bound.
pub fn page_header_allocation_bytes(max_header_bytes: u64) -> Result<usize> {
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

/// A Page-header-only compact protocol. Unknown binary fields need not be UTF-8;
/// the published protocol's allocation checks and default 64-level skip bound remain.
/// Known Page-header structures have no textual fields. This adapter therefore
/// must not be used to decode structures whose known string values are needed.
pub struct PageHeaderProtocol<R: Read>(TCompactInputProtocol<R>);

impl<R: Read> PageHeaderProtocol<R> {
    pub fn new(reader: R, max_header_bytes: u64) -> Result<Self> {
        Ok(Self(TCompactInputProtocol::new(
            reader,
            page_header_allocation_bytes(max_header_bytes)?,
        )))
    }
}

macro_rules! forward_reads {
    ($($name:ident -> $value:ty;)*) => {
        $(fn $name(&mut self) -> Result<$value> {
            self.0.$name()
        })*
    };
}

impl<R: Read> TInputProtocol for PageHeaderProtocol<R> {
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

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use polars_parquet_format::PageType;
    use polars_parquet_format::thrift::protocol::TCompactOutputProtocol;

    use super::*;

    fn header() -> PageHeader {
        PageHeader::new(PageType::INDEX_PAGE, 0, 0, None, None, None, None, None)
    }

    fn encoded() -> Vec<u8> {
        let mut bytes = Vec::new();
        header()
            .write_to_out_protocol(&mut TCompactOutputProtocol::new(&mut bytes))
            .unwrap();
        bytes
    }

    fn extended(extension: &[u8]) -> Vec<u8> {
        let mut bytes = encoded();
        assert_eq!(bytes.pop(), Some(0));
        bytes.extend_from_slice(extension);
        bytes.push(0);
        bytes
    }

    fn size_limit(error: Error) {
        assert!(matches!(
            error,
            Error::Protocol(ProtocolError {
                kind: ProtocolErrorKind::SizeLimit,
                ..
            })
        ));
    }

    #[test]
    fn allocation_formula_preserves_zero_default_and_addressability_boundaries() {
        let unit = size_of::<usize>() + size_of::<i16>();
        let base = size_of::<i16>();
        assert_eq!(page_header_allocation_bytes(0).unwrap(), base);
        assert_eq!(
            page_header_allocation_bytes(65_536).unwrap(),
            65_536 * unit + base
        );
        let largest = (usize::MAX - base) / unit;
        assert_eq!(
            page_header_allocation_bytes(largest as u64).unwrap(),
            largest * unit + base
        );
        size_limit(page_header_allocation_bytes(largest as u64 + 1).unwrap_err());
        size_limit(page_header_allocation_bytes(u64::MAX).unwrap_err());
    }

    #[test]
    fn decoding_consumes_one_header_and_the_caller_limits_source_reads() {
        let bytes = encoded();
        let mut input = Cursor::new([bytes.as_slice(), b"payload"].concat());
        // The header has no containers or binaries beyond its structure. Its
        // allocation allowance therefore fits even at zero; that argument is
        // deliberately not an I/O limit or an exact header-extent validator.
        assert_eq!(decode_page_header(&mut input, 0).unwrap(), header());
        assert_eq!(input.position(), bytes.len() as u64);
        let mut limited = Cursor::new(&bytes).take(bytes.len() as u64 - 1);
        assert!(decode_page_header(&mut limited, bytes.len() as u64).is_err());
        assert_eq!(limited.limit(), 0);
    }

    #[test]
    fn the_public_protocol_preserves_unknown_binary_without_utf8_conversion() {
        // Field 9 follows required field 3: delta 6, binary type 8.
        let bytes = extended(&[0x68, 3, 0xff, 0xfe, 0x80]);
        assert_eq!(
            decode_page_header(&bytes[..], bytes.len() as u64).unwrap(),
            header()
        );
        let mut protocol = PageHeaderProtocol::new(&bytes[..], bytes.len() as u64).unwrap();
        assert_eq!(
            PageHeader::read_from_in_protocol(&mut protocol).unwrap(),
            header()
        );
    }

    #[test]
    fn unknown_binary_allocation_is_refused_before_reading_its_payload() {
        let bytes = extended(&[&[0x68, 100][..], &[0xff; 100]].concat());
        let mut input = Cursor::new(bytes);
        size_limit(decode_page_header(&mut input, 0).unwrap_err());
        // Required scalar fields, the forward field header and length; none
        // of the 100 binary payload bytes has reached the decoder.
        assert_eq!(input.position(), 8);
    }

    #[test]
    fn default_unknown_field_skip_accepts_64_structs_and_refuses_65() {
        for depth in [64, 65] {
            let mut extension = vec![0x6c]; // unknown field 9: struct
            extension.extend(std::iter::repeat_n(0x1c, depth - 1));
            extension.extend(std::iter::repeat_n(0, depth));
            let bytes = extended(&extension);
            let decoded = decode_page_header(&bytes[..], bytes.len() as u64);
            if depth == 64 {
                assert_eq!(decoded.unwrap(), header());
            } else {
                assert!(matches!(
                    decoded.unwrap_err(),
                    Error::Protocol(ProtocolError {
                        kind: ProtocolErrorKind::DepthLimit,
                        ..
                    })
                ));
            }
        }
    }
}
