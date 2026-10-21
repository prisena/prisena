use prisena_format_plugin_contract::MAX_EXTENSION_BYTES;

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
    for pair in value.as_bytes().as_chunks::<2>().0 {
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

/// Literal recognition marker paths, distinct from source-member paths.
pub(crate) fn valid_marker_path(value: &str) -> bool {
    use prisena_format_plugin_contract::{
        MAX_PATH_COMPONENT_BYTES, MAX_RECOGNITION_MARKER_DEPTH, MAX_RELATIVE_PATH_BYTES,
    };
    !value.is_empty()
        && value.len() <= MAX_RELATIVE_PATH_BYTES
        && !value
            .chars()
            .any(|character| character.is_control() || matches!(character, '\\' | ':'))
        && value.split('/').count() <= MAX_RECOGNITION_MARKER_DEPTH
        && value.split('/').all(|component| {
            !component.is_empty()
                && !matches!(component, "." | "..")
                && component.len() <= MAX_PATH_COMPONENT_BYTES
        })
}
