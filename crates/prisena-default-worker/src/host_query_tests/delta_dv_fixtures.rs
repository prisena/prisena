//! Caller-paid real protocol bytes only. This is neither an input grant nor a
//! bitmap decoder: tests write these bytes before the original native Open.
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
const MAGIC: u32 = 1_681_511_377;
const ALPHABET: &[u8; 85] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?&<>()[]{}@%$#";
#[derive(Clone, Copy, Debug)]
pub(super) enum Kind {
    Array,
    Bitmap,
    Run,
    Empty,
    AllDeleted,
}
pub(super) fn deleted(kind: Kind) -> Vec<u16> {
    match kind {
        Kind::Array => vec![0, 255, 8191],
        Kind::Bitmap => (0..6000).collect(),
        Kind::Run => (100..600).collect(),
        Kind::Empty => vec![],
        Kind::AllDeleted => (0..16384).collect(),
    }
}
pub(super) fn payload(kind: Kind) -> Vec<u8> {
    let values = deleted(kind);
    let mut out = MAGIC.to_le_bytes().to_vec();
    out.extend_from_slice(&u64::from(!values.is_empty()).to_le_bytes());
    if values.is_empty() {
        return out;
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    if matches!(kind, Kind::Run) {
        out.extend_from_slice(&12_347u32.to_le_bytes());
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&((values.len() - 1) as u16).to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&100u16.to_le_bytes());
        out.extend_from_slice(&499u16.to_le_bytes());
    } else {
        out.extend_from_slice(&12_346u32.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&((values.len() - 1) as u16).to_le_bytes());
        out.extend_from_slice(&16u32.to_le_bytes());
        if values.len() <= 4096 {
            for value in values {
                out.extend_from_slice(&value.to_le_bytes());
            }
        } else {
            let mut words = [0u64; 1024];
            for value in values {
                words[usize::from(value) / 64] |= 1u64 << (value % 64);
            }
            for word in words {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
    }
    out
}
pub(super) fn frame(payload: &[u8]) -> Vec<u8> {
    let mut crc = !0u32;
    for &byte in payload {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    let mut out = vec![1];
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(payload);
    out.extend_from_slice(&(!crc).to_be_bytes());
    out
}
fn z85(bytes: &[u8]) -> String {
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let missing = 4 - chunk.len();
        let mut input = [0; 4];
        input[missing..].copy_from_slice(chunk);
        let mut value = u32::from_be_bytes(input);
        let mut digits = [0; 5];
        for digit in digits.iter_mut().rev() {
            *digit = ALPHABET[(value % 85) as usize];
            value /= 85;
        }
        digits[..missing].fill(b'#');
        out.extend_from_slice(&digits);
    }
    String::from_utf8(out).unwrap()
}
pub(super) fn install(
    root: &Path,
    raw: &[u8],
    cardinality: usize,
    inline: bool,
    external: Option<&[u8]>,
) -> Option<PathBuf> {
    let log = root.join("_delta_log/00000000000000000000.json");
    let mut actions = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    actions[0] = json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["deletionVectors"],"writerFeatures":["deletionVectors"]}});
    actions[1]["metaData"]["configuration"]["delta.enableDeletionVectors"] =
        json!(true.to_string());
    let vector = descriptor(raw, cardinality, inline, 1);
    let add = actions
        .iter_mut()
        .find_map(|action| action.get_mut("add"))
        .unwrap();
    add["deletionVector"] = vector;
    // This value agrees with the actual independently checked writer footer.
    // Tests derive kept rows directly from source values/deleted ordinal sets.
    add["stats"] = json!(json!({"numRecords":16384}).to_string());
    std::fs::write(
        log,
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
    if inline {
        None
    } else {
        let path = root.join("deletion_vector_00000000-0000-0000-0000-000000000000.bin");
        std::fs::write(&path, external.map_or_else(|| frame(raw), <[u8]>::to_vec)).unwrap();
        Some(path)
    }
}

/// Test serializer for the finite portable single array-container fixture.
/// Its separate row oracle is the caller's explicit ordinal set.
pub(super) fn array_payload(values: &[u16]) -> Vec<u8> {
    assert!(!values.is_empty() && values.len() <= 4096);
    assert!(values.windows(2).all(|pair| pair[0] < pair[1]));
    let mut out = MAGIC.to_le_bytes().to_vec();
    out.extend_from_slice(&1u64.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&12_346u32.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&((values.len() - 1) as u16).to_le_bytes());
    out.extend_from_slice(&16u32.to_le_bytes());
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}
pub(super) fn descriptor(raw: &[u8], cardinality: usize, inline: bool, offset: u64) -> Value {
    if inline {
        json!({"storageType":"i","pathOrInlineDv":z85(raw),"sizeInBytes":raw.len(),"cardinality":cardinality})
    } else {
        json!({"storageType":"u","pathOrInlineDv":"00000000000000000000","offset":offset,"sizeInBytes":raw.len(),"cardinality":cardinality})
    }
}
