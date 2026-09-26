//! Exercise the checked public reader at real OCF Header/Block sync boundaries.
//!
//! Unit-level port of the former `tests/fragmented_ocf.rs` integration target:
//! the only workspace regressions for ADR-0090's audited Header/Block
//! sync-fragment fixes and stored/decompressed block budgets.
use std::io::{self, BufRead, Cursor, Read};

use crate::checked_arrow_reader_from_bufread;
use arrow_avro::reader::read_header_info;
use prisena_model::AvroOpenBudget;

const OCF: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test-data/paimon/avro_append/bucket-0/",
    "data-2e266fb3-7fcd-4f01-82c9-4e8cfeb446a2-0.avro"
));

fn policy() -> AvroOpenBudget {
    AvroOpenBudget {
        subject_retained_bytes: 1024 * 1024,
        header_bytes: 1024 * 1024,
        metadata_entries: 128,
        schema_nodes: 128,
        blocks: 128,
        stored_block_bytes: 1024 * 1024,
        decompressed_block_bytes: 1024 * 1024,
    }
}

struct Fragmented<'a> {
    bytes: &'a [u8],
    position: usize,
    boundary: usize,
}
impl<'a> Fragmented<'a> {
    fn new(bytes: &'a [u8], boundary: usize) -> Self {
        Self {
            bytes,
            position: 0,
            boundary,
        }
    }
}
impl BufRead for Fragmented<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        let end = if self.position < self.boundary {
            self.boundary
        } else {
            self.bytes.len()
        };
        Ok(&self.bytes[self.position..end])
    }
    fn consume(&mut self, amount: usize) {
        self.position += amount;
    }
}
impl Read for Fragmented<'_> {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let source = self.fill_buf()?;
        let size = target.len().min(source.len());
        target[..size].copy_from_slice(&source[..size]);
        self.consume(size);
        Ok(size)
    }
}

#[test]
fn valid_zstandard_ocf_survives_every_header_and_block_sync_split() {
    let header = read_header_info(Cursor::new(OCF)).unwrap();
    let baseline = checked_arrow_reader_from_bufread(Cursor::new(OCF), &policy())
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        baseline.iter().map(|batch| batch.num_rows()).sum::<usize>(),
        1
    );
    for (name, marker_start) in [
        ("Header", header.header_len() as usize - 16),
        ("Block", OCF.len() - 16),
    ] {
        for split in 1..16 {
            let input = Fragmented::new(OCF, marker_start + split);
            let reader = checked_arrow_reader_from_bufread(input, &policy()).unwrap();
            assert_eq!(
                reader.avro_header().sync(),
                header.sync(),
                "{name} split {split}: Header marker changed"
            );
            let batches = reader
                .collect::<Result<Vec<_>, _>>()
                .unwrap_or_else(|error| panic!("{name} sync split {split}: {error}"));
            assert_eq!(
                batches, baseline,
                "{name} sync split {split}: records changed"
            );
        }
    }
}

#[test]
fn corrupted_sync_is_rejected_even_when_the_marker_is_fragmented() {
    let marker_start = OCF.len() - 16;
    let mut corrupted = OCF.to_vec();
    corrupted[marker_start + 7] ^= 0x80;
    for split in 1..16 {
        let reader = checked_arrow_reader_from_bufread(
            Fragmented::new(&corrupted, marker_start + split),
            &policy(),
        )
        .unwrap();
        let error = reader.collect::<Result<Vec<_>, _>>().unwrap_err();
        assert!(
            error.to_string().contains("sync marker does not match"),
            "split {split}: {error}"
        );
    }
}

fn avro_long(bytes: &[u8], position: &mut usize) -> i64 {
    let mut value = 0_u64;
    for shift in (0..70).step_by(7) {
        let byte = bytes[*position];
        *position += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return (value >> 1) as i64 ^ -((value & 1) as i64);
        }
    }
    panic!("invalid fixture long")
}

#[test]
fn checked_reader_keeps_stored_and_decoded_block_budget_rejection() {
    let header = read_header_info(Cursor::new(OCF)).unwrap();
    let mut offset = header.header_len() as usize;
    assert_eq!(avro_long(OCF, &mut offset), 1);
    let stored = u64::try_from(avro_long(OCF, &mut offset)).unwrap();
    let mut exact = policy();
    exact.stored_block_bytes = stored;
    let rows = checked_arrow_reader_from_bufread(Cursor::new(OCF), &exact)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(rows.iter().map(|batch| batch.num_rows()).sum::<usize>(), 1);
    let mut below = exact;
    below.stored_block_bytes = stored - 1;
    let error = checked_arrow_reader_from_bufread(Cursor::new(OCF), &below)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("stored block exceeds caller limit")
    );
    let mut decoded = policy();
    decoded.decompressed_block_bytes = 1;
    let error = checked_arrow_reader_from_bufread(Cursor::new(OCF), &decoded)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("decompressed block exceeds caller limit")
    );
}
