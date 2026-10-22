use crate::budget::{DeltaLimit, limit};
use crate::json::invalid;
use crate::{DeltaError, DeltaOpenBudget};

/// Decode Delta percent spelling once, then reject every non-normal reference.
/// Ambiguous double-percent spelling is deliberately unadmitted in this slice.
pub(crate) fn relative<E>(raw: &str, b: &DeltaOpenBudget) -> Result<String, DeltaError<E>> {
    limit(DeltaLimit::PathBytes, raw.len(), b.max_path_bytes)?;
    if raw.is_empty() {
        return Err(DeltaError::OutsideScope { subject: "path" });
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(raw.len())
        .map_err(|_| DeltaError::Allocation)?;
    let mut at = 0;
    let input = raw.as_bytes();
    while at < input.len() {
        if input[at] == b'%' {
            let hi = input.get(at + 1).and_then(|v| hex(*v));
            let lo = input.get(at + 2).and_then(|v| hex(*v));
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(invalid("path", "invalid percent escape"));
            };
            bytes.push((hi << 4) | lo);
            at += 3;
        } else {
            bytes.push(input[at]);
            at += 1;
        }
    }
    let decoded =
        String::from_utf8(bytes).map_err(|_| invalid("path", "decoded path is not UTF-8"))?;
    if decoded
        .chars()
        .any(|c| c.is_control() || matches!(c, '\\' | ':' | '?' | '#' | '%'))
    {
        return Err(DeltaError::OutsideScope { subject: "path" });
    }
    let mut depth = 0;
    for part in decoded.split('/') {
        if matches!(part, "" | "." | "..") {
            return Err(DeltaError::OutsideScope { subject: "path" });
        }
        limit(DeltaLimit::NameBytes, part.len(), b.max_name_bytes)?;
        depth += 1;
        limit(DeltaLimit::PathDepth, depth, b.max_path_depth)?;
    }
    Ok(decoded)
}
fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}
pub(crate) fn listing_name<E>(name: &str, b: &DeltaOpenBudget) -> Result<(), DeltaError<E>> {
    limit(DeltaLimit::NameBytes, name.len(), b.max_name_bytes)?;
    if name.is_empty()
        || name.contains('/')
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | ':'))
        || matches!(name, "." | "..")
    {
        return Err(DeltaError::OutsideScope {
            subject: "log entry",
        });
    }
    Ok(())
}
pub(crate) fn dv_uuid_spelling<E>(value: &str, b: &DeltaOpenBudget) -> Result<(), DeltaError<E>> {
    const Z85: &[u8] =
        b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#";
    if value.len() < 20 || !value.is_ascii() {
        return Err(invalid("deletion vector", "invalid UUID-relative spelling"));
    }
    let (prefix, suffix) = value.split_at(value.len() - 20);
    if !suffix.bytes().all(|c| Z85.contains(&c)) {
        return Err(invalid("deletion vector", "invalid base85 UUID spelling"));
    }
    if !prefix.is_empty() {
        relative::<E>(prefix, b)?;
    }
    Ok(())
}
pub(crate) fn dv_inline_spelling<E>(value: &str) -> Result<(), DeltaError<E>> {
    const Z85: &[u8] =
        b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#";
    if value.len() < 5 || !value.len().is_multiple_of(5) || !value.bytes().all(|c| Z85.contains(&c))
    {
        return Err(invalid("deletion vector", "invalid inline base85 spelling"));
    }
    Ok(())
}
