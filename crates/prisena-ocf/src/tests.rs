use super::*;
use std::io::{Cursor, Read, Seek, SeekFrom};

// Literal OCF Header plus one payload. This is not a second encoder/parser.
// A zero-field writer record keeps the fixture independent of Arrow features.
fn source() -> (Vec<u8>, std::ops::Range<u64>) {
    let schema = br#"{"type":"record","name":"Empty","fields":[]}"#;
    let mut bytes = b"Obj\x01\x02\x16avro.schema".to_vec();
    bytes.push((schema.len() * 2) as u8);
    bytes.extend_from_slice(schema);
    bytes.push(0);
    bytes.extend_from_slice(b"ocf-neutral-0001");
    bytes.extend_from_slice(&[2, 6]); // declared one record, three stored bytes
    let start = bytes.len() as u64;
    bytes.extend_from_slice(&[0xff, 0xff, 0xff]); // deliberately not a datum proof
    let end = bytes.len() as u64;
    bytes.extend_from_slice(b"ocf-neutral-0001");
    (bytes, start..end)
}

#[test]
fn framing_only_surface_remains_lazy_with_invalid_stored_payload() {
    struct HeaderOnly {
        bytes: Cursor<Vec<u8>>,
        payload: std::ops::Range<u64>,
    }
    impl Read for HeaderOnly {
        fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
            let start = self.bytes.position();
            let remaining = (self.bytes.get_ref().len() as u64).saturating_sub(start);
            let end = start.saturating_add((output.len() as u64).min(remaining));
            if start < self.payload.end && self.payload.start < end {
                return Err(std::io::Error::other("stored payload read forbidden"));
            }
            self.bytes.read(output)
        }
    }
    impl Seek for HeaderOnly {
        fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
            self.bytes.seek(from)
        }
    }
    let (bytes, payload) = source();
    let size = bytes.len() as u64;
    let mut input = HeaderOnly {
        bytes: Cursor::new(bytes),
        payload,
    };
    let capture = inspect(&mut input, size, &OcfOpenBudget::default(), &mut || Ok(())).unwrap();
    assert_eq!(capture.total_rows, 1); // declared framing only
    assert_eq!(capture.blocks.len(), 1);
    assert_eq!(capture.source_bytes, size - 3);
    assert_eq!(capture.compression, "null");
    assert!(format!("{capture:?}").starts_with("AvroInspection {"));
    assert_eq!(capture.schema[0].kind, "record");
}
