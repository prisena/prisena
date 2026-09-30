//! Raw Page headers, independent of parquet-rs's private Thrift types.

use std::io::Read;

use polars_parquet_format::PageHeader;
use polars_parquet_format::thrift::protocol::{
    TCompactInputProtocol, TFieldIdentifier, TInputProtocol, TListIdentifier, TMapIdentifier,
    TMessageIdentifier, TSetIdentifier, TStructIdentifier,
};
use polars_parquet_format::thrift::{Error, ProtocolError, ProtocolErrorKind, Result};

pub(crate) fn decode<R: Read>(reader: R, max_header_bytes: u64) -> Result<PageHeader> {
    // A forward field may contain a list of empty structs: one wire byte per
    // element, one usize of container accounting and one i16 of struct
    // accounting. This bounds allocations without rejecting such headers
    // inside the existing wire limit. The caller separately limits source I/O.
    let allocation_bytes = usize::try_from(max_header_bytes)
        .ok()
        .and_then(|bytes| bytes.checked_mul(size_of::<usize>() + size_of::<i16>()))
        .and_then(|bytes| bytes.checked_add(size_of::<i16>()))
        .ok_or_else(|| {
            Error::Protocol(ProtocolError {
                kind: ProtocolErrorKind::SizeLimit,
                message: "Parquet Page header allocation limit is not addressable".into(),
            })
        })?;
    let mut protocol = HeaderProtocol(TCompactInputProtocol::new(reader, allocation_bytes));
    PageHeader::read_from_in_protocol(&mut protocol)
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
