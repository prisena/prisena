//! Literal S3 path and ListObjectsV2 key encoding.

use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;

use crate::StorageFailure;

use super::location::MAX_KEY_BYTES;

/// AWS SigV4's URI encoding. Keep the delimiter only when encoding a path.
pub(super) fn uri_encode(bytes: &[u8], encode_slash: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(char::from(byte))
            }
            b'/' if !encode_slash => encoded.push('/'),
            _ => {
                encoded.push('%');
                encoded.push(char::from(HEX[(byte >> 4) as usize]));
                encoded.push(char::from(HEX[(byte & 0xf) as usize]));
            }
        }
    }
    encoded
}

/// The restored list dialect encodes spaces as either '+' or '%20'. A plus
/// in a listed key is escaped as '%2B'. Decode once and keep the raw bytes.
fn decode_list_key(mut wire: &[u8], max_bytes: usize) -> Option<Vec<u8>> {
    let mut decoded = Vec::with_capacity(wire.len().min(max_bytes));
    while let Some((&byte, rest)) = wire.split_first() {
        if decoded.len() == max_bytes {
            return None;
        }
        wire = rest;
        let byte = match byte {
            b'%' => {
                let ([high, low], rest) = wire.split_first_chunk::<2>()?;
                let high = char::from(*high).to_digit(16)? as u8;
                let low = char::from(*low).to_digit(16)? as u8;
                wire = rest;
                high * 16 + low
            }
            b'+' => b' ',
            byte => byte,
        };
        decoded.push(byte);
    }
    Some(decoded)
}

#[derive(Debug, Eq, PartialEq)]
pub(super) enum ListedName {
    Child(OsString),
    Marker,
    Unrepresentable,
}

pub(super) fn listed_name(
    wire: &[u8],
    prefix: &[u8],
    is_prefix: bool,
) -> Result<ListedName, StorageFailure> {
    let Some(key) = decode_list_key(wire, MAX_KEY_BYTES) else {
        return Ok(ListedName::Unrepresentable);
    };
    if key.is_empty() {
        return Err(StorageFailure::Protocol);
    }
    let name = key.strip_prefix(prefix).ok_or(StorageFailure::Protocol)?;
    if !is_prefix && name.is_empty() {
        return Ok(ListedName::Marker);
    }
    let component = if is_prefix {
        name.strip_suffix(b"/").ok_or(StorageFailure::Protocol)?
    } else {
        name
    };
    if component.contains(&b'/') {
        return Err(StorageFailure::Protocol);
    }
    Ok(ListedName::Child(OsString::from_vec(name.to_vec())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_encode_once_with_distinct_slash_plus_and_space() {
        assert_eq!(
            uri_encode(b"/k//%41+ \xff\0", false),
            "/k//%2541%2B%20%FF%00"
        );
        assert_eq!(
            uri_encode(b"/k//%41+ \xff\0", true),
            "%2Fk%2F%2F%2541%2B%20%FF%00"
        );
        assert_eq!(
            decode_list_key(b"k/%2541+%2b%20%ff", 9).as_deref(),
            Some(b"k/%41 + \xff".as_slice())
        );
    }

    #[test]
    fn decoding_refuses_broken_escapes_and_overlong_output() {
        assert_eq!(decode_list_key(b"%FF%FF", 1), None);
        assert_eq!(decode_list_key(b"bad%ZZ", 8), None);
        assert_eq!(decode_list_key(b"trunc%E", 8), None);
        assert_eq!(decode_list_key(b"", 0), Some(vec![]));
    }

    #[test]
    fn list_names_keep_distinct_prefix_and_object_facets_with_original_bytes() {
        assert_eq!(
            listed_name(b"p/%ff+%2541", b"p/", false),
            Ok(ListedName::Child(OsString::from_vec(b"\xff %41".to_vec())))
        );
        assert_eq!(
            listed_name(b"p/x/", b"p/", true),
            Ok(ListedName::Child("x/".into()))
        );
        assert_eq!(
            listed_name(b"p//", b"p/", true),
            Ok(ListedName::Child("/".into()))
        );
        assert_eq!(listed_name(b"p/", b"p/", false), Ok(ListedName::Marker));
        assert_eq!(
            listed_name(b"p/bad%ZZ", b"p/", false),
            Ok(ListedName::Unrepresentable)
        );
        assert_eq!(
            listed_name(b"other/x", b"p/", false),
            Err(StorageFailure::Protocol)
        );
        assert_eq!(
            listed_name(b"p/x/y", b"p/", false),
            Err(StorageFailure::Protocol)
        );
    }
}
