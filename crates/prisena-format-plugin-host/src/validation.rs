use std::path::{Component, Path};

use prisena_format_plugin_contract::Sha256Digest;

use crate::{
    MAX_EXTENSION_BYTES, MAX_ID_BYTES, MAX_PATH_COMPONENT_BYTES, MAX_PATH_COMPONENTS,
    MAX_RELATIVE_PATH_BYTES, SHA256_HEX_LENGTH,
};

pub(crate) fn valid_id(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_ID_BYTES || !value.is_ascii() {
        return false;
    }
    let mut previous_separator = true;
    for byte in value.bytes() {
        let separator = matches!(byte, b'.' | b'-' | b'_');
        if separator {
            if previous_separator {
                return false;
            }
        } else if !byte.is_ascii_lowercase() && !byte.is_ascii_digit() {
            return false;
        }
        previous_separator = separator;
    }
    !previous_separator && value.as_bytes()[0].is_ascii_lowercase()
}

pub(crate) fn valid_digest(value: &Sha256Digest) -> bool {
    value.0.len() == SHA256_HEX_LENGTH
        && value
            .0
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn valid_relative_path(value: &str) -> bool {
    if value.is_empty()
        || value.len() > MAX_RELATIVE_PATH_BYTES
        || !value.is_ascii()
        || value.contains('\0')
        || value.contains('\\')
    {
        return false;
    }
    let path = Path::new(value);
    if path.is_absolute() {
        return false;
    }
    let mut components = 0usize;
    for component in path.components() {
        let Component::Normal(component) = component else {
            return false;
        };
        components += 1;
        if components > MAX_PATH_COMPONENTS {
            return false;
        }
        let Some(component) = component.to_str() else {
            return false;
        };
        if component.is_empty()
            || component.len() > MAX_PATH_COMPONENT_BYTES
            || !component.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+')
            })
        {
            return false;
        }
    }
    components > 0
}

pub(crate) fn valid_extension(value: &str) -> bool {
    value.len() >= 2
        && value.len() <= MAX_EXTENSION_BYTES
        && value.starts_with('.')
        && value[1..]
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub(crate) fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if value.is_empty() || !value.len().is_multiple_of(2) || !value.is_ascii() {
        return None;
    }
    let mut bytes = Vec::with_capacity(value.len() / 2);
    for pair in value.as_bytes().chunks_exact(2) {
        bytes.push((nibble(pair[0])? << 4) | nibble(pair[1])?);
    }
    Some(bytes)
}

fn nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

pub(crate) fn parse_decimal_u64(value: &str) -> Option<u64> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value.parse().ok()
}

pub(crate) fn hex_digest(bytes: &[u8]) -> Sha256Digest {
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        write!(&mut value, "{byte:02x}").expect("writing to String cannot fail");
    }
    Sha256Digest(value)
}
