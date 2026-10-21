//! Deterministic tiny OCF generated directly from the Avro binary contract.
//! These bytes are local test evidence, never fabricated runtime evidence.

pub const DEMO_SCHEMA: &str = r#"{"type":"record","name":"Demo","namespace":"prisena","fields":[{"name":"id","type":"long"},{"name":"name","type":"string"},{"name":"active","type":["null","boolean"]},{"name":"score","type":"double"}]}"#;
pub const SYNC: [u8; 16] = *b"prisena-avro-001";

pub fn encode_long(value: i64, out: &mut Vec<u8>) {
    let mut n = ((value << 1) ^ (value >> 63)) as u64;
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

pub fn encode_bytes(bytes: &[u8], out: &mut Vec<u8>) {
    encode_long(bytes.len() as i64, out);
    out.extend_from_slice(bytes);
}

pub fn ocf(schema: &str, codec: &str, blocks: &[(i64, Vec<u8>)]) -> Vec<u8> {
    let mut out = b"Obj\x01".to_vec();
    encode_long(2, &mut out);
    encode_bytes(b"avro.schema", &mut out);
    encode_bytes(schema.as_bytes(), &mut out);
    encode_bytes(b"avro.codec", &mut out);
    encode_bytes(codec.as_bytes(), &mut out);
    encode_long(0, &mut out);
    out.extend(SYNC);
    for (count, payload) in blocks {
        encode_long(*count, &mut out);
        encode_long(payload.len() as i64, &mut out);
        out.extend(payload);
        out.extend(SYNC);
    }
    out
}

pub fn demo_avro_bytes() -> Vec<u8> {
    let mut payload = Vec::new();
    for (id, name, active, score) in [
        (1, "alpha", Some(true), 1.5_f64),
        (2, "beta", None, 2.5),
        (3, "gamma", Some(false), 3.5),
    ] {
        encode_long(id, &mut payload);
        encode_bytes(name.as_bytes(), &mut payload);
        match active {
            Some(value) => {
                encode_long(1, &mut payload);
                payload.push(u8::from(value));
            }
            None => encode_long(0, &mut payload),
        }
        payload.extend(score.to_le_bytes());
    }
    ocf(DEMO_SCHEMA, "null", &[(3, payload)])
}

/// Writer-schema evidence for manual Schema/Block/Preview/Query acceptance.
#[cfg(feature = "test-support")]
pub const RICH_SCHEMA: &str = r#"{"type":"record","name":"RichDemo","namespace":"prisena","doc":"Deterministic local Avro development fixture; declared rows are verified by the checked reader during scans.","fields":[{"name":"id","type":"long"},{"name":"label","type":"string"},{"name":"active","type":["null","boolean"]},{"name":"amount","type":{"type":"bytes","logicalType":"decimal","precision":12,"scale":2}},{"name":"observed_at","type":{"type":"long","logicalType":"timestamp-micros"}},{"name":"day","type":{"type":"int","logicalType":"date"}},{"name":"payload","type":"bytes"},{"name":"code","type":{"type":"fixed","name":"Code","size":4}},{"name":"category","type":{"type":"enum","name":"Category","symbols":["A","B","C"]}},{"name":"values","type":{"type":"array","items":"long"}},{"name":"tags","type":{"type":"map","values":"string"}},{"name":"nested","type":{"type":"record","name":"Nested","fields":[{"name":"n","type":"long"},{"name":"s","type":"string"}]}},{"name":"choice","type":["long","string"]},{"name":"empty","type":{"type":"record","name":"Empty","fields":[]}},{"name":"maybe_empty","type":["null","Empty"]}]}"#;

/// A deterministic multi-Block fixture with every currently exercised Avro
/// shape, including zero-width nested records and a two-value dense union.
/// `codec` is `null` or `deflate`; this is fixture generation, not the product's
/// Generate capability. Inputs stay within the leaf's declared capture caps.
#[cfg(feature = "test-support")]
pub fn rich_avro_bytes(rows: u32, rows_per_block: u32, codec: &str) -> Result<Vec<u8>, String> {
    use std::io::Write;
    if !(1..=50_000).contains(&rows)
        || !(1..=1024).contains(&rows_per_block)
        || rows.div_ceil(rows_per_block) > 16_384
    {
        return Err("Rich Avro fixture requires 1..50000 rows, 1..1024 rows per Block and at most 16384 Blocks".into());
    }
    if !matches!(codec, "null" | "deflate") {
        return Err("Rich Avro fixture codec must be null or deflate".into());
    }
    let mut blocks = Vec::new();
    for first in (1..=rows).step_by(rows_per_block as usize) {
        let end = rows.saturating_add(1).min(first + rows_per_block);
        let mut payload = Vec::new();
        for id in first..end {
            let id = i64::from(id);
            encode_long(id, &mut payload);
            encode_bytes(format!("row-{id} · 测试").as_bytes(), &mut payload);
            if id % 3 == 0 {
                encode_long(0, &mut payload);
            } else {
                encode_long(1, &mut payload);
                payload.push(u8::from(id % 2 == 0));
            }
            let amount = (id * 123 - 500_000).to_be_bytes();
            let mut start = 0;
            while start < amount.len() - 1
                && ((amount[start] == 0 && amount[start + 1] & 128 == 0)
                    || (amount[start] == 255 && amount[start + 1] & 128 != 0))
            {
                start += 1;
            }
            encode_bytes(&amount[start..], &mut payload);
            encode_long(1_735_689_600_000_000 + id * 1_000_001, &mut payload);
            encode_long(20_089 + id % 31, &mut payload);
            encode_bytes(&[id as u8, (id >> 8) as u8, 0, 255], &mut payload);
            payload.extend([b'P', b'R', (id >> 8) as u8, id as u8]);
            encode_long(id % 3, &mut payload);
            if id % 7 == 0 {
                encode_long(0, &mut payload);
            } else {
                encode_long(3, &mut payload);
                for value in [id, id * 2, id * 3] {
                    encode_long(value, &mut payload);
                }
                encode_long(0, &mut payload);
            }
            encode_long(2, &mut payload);
            encode_bytes(b"group", &mut payload);
            encode_bytes(format!("g{}", id % 3).as_bytes(), &mut payload);
            encode_bytes(b"source", &mut payload);
            encode_bytes(b"fixture", &mut payload);
            encode_long(0, &mut payload);
            encode_long(-id, &mut payload);
            encode_bytes(format!("nested-{id}").as_bytes(), &mut payload);
            if id % 2 == 0 {
                encode_long(0, &mut payload);
                encode_long(id * 10, &mut payload);
            } else {
                encode_long(1, &mut payload);
                encode_bytes(format!("choice-{id}").as_bytes(), &mut payload);
            }
            // Empty is zero bytes; maybe_empty contributes only its union tag.
            encode_long(id % 2, &mut payload);
        }
        let count = i64::from(end - first);
        let stored = if codec == "deflate" {
            let mut encoder =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            encoder
                .write_all(&payload)
                .map_err(|e| format!("Cannot encode deterministic Avro fixture: {e}"))?;
            encoder
                .finish()
                .map_err(|e| format!("Cannot finish deterministic Avro fixture: {e}"))?
        } else {
            payload
        };
        blocks.push((count, stored));
    }
    Ok(ocf(RICH_SCHEMA, codec, &blocks))
}
