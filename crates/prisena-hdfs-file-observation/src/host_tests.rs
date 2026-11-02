//! Synthetic public protobuf values only. Vec storage here is test scratch,
//! not a production Funding implementation or native allocator qualification.
use super::*;
use prisena_hdfs_contract::{HdfsAbsolutePath, HdfsConnectionConfigV1, HdfsMountedRootV1};
use std::cell::Cell;

use crate::test_support::{TokenShape, config, frame, response};
struct Live;
impl Control for Live {
    fn checkpoint(&self) -> Result<()> {
        Ok(())
    }
}
fn host_case(logical: &[u8], config: &HdfsConnectionConfigV1) -> Result<(u64, usize, Vec<usize>)> {
    let root = HdfsMountedRootV1::new("/acceptance").unwrap();
    let path = HdfsAbsolutePath::new("/acceptance/oracle.parquet").unwrap();
    let request = HostObservationRequest::new(&root, &path, 7, &[1; 16]).unwrap();
    let length = LogicalLength::check(logical.len() as u32).unwrap();
    let requirements = host_requirements(&request, length, logical, &Live)?;
    let mut slots = vec![HostScratchSlot::EMPTY; requirements.block_slots];
    let mut order = vec![0; requirements.duplicate_order_slots];
    let observed = observe_host(
        &request, length, logical, config, &mut slots, &mut order, &Live,
    )?;
    let HostLocatedObservation::Closed(closed) = observed else {
        return Ok((0, 0, vec![]));
    };
    let content = closed.content();
    if content.block_count() > 0 {
        assert_eq!(content.block(0).unwrap().offset, 0);
        assert_eq!(
            content.block(content.block_count() - 1).unwrap().offset,
            content.length() - 1
        );
    }
    Ok((
        content.file_id(),
        content.block_count(),
        closed.configured_mappings().map(|(n, _)| n).collect(),
    ))
}

#[test]
fn host_request_is_token_free_and_reader_encoding_stays_token_bearing() {
    let root = HdfsMountedRootV1::new("/acceptance").unwrap();
    let path = HdfsAbsolutePath::new("/acceptance/oracle.parquet").unwrap();
    let mut target = [0; 256];
    let host = HostObservationRequest::new(&root, &path, 7, &[1; 16]).unwrap();
    assert_eq!(host.encode_body(&mut target).unwrap().last(), Some(&0));
    let reader = ObservationRequest::new(&root, &path, 7, &[1; 16]).unwrap();
    assert_eq!(reader.encode_body(&mut target).unwrap().last(), Some(&1));
    let outside = HdfsAbsolutePath::new("/other").unwrap();
    assert!(HostObservationRequest::new(&root, &outside, 7, &[1; 16]).is_err());
}

#[test]
fn host_preserves_content_empty_files_and_all_mappings_without_tokens() {
    assert_eq!(
        host_case(&response(2, 8, TokenShape::Empty, false), &config(8)).unwrap(),
        (42, 2, (0..8).collect())
    );
    assert_eq!(
        host_case(&response(0, 1, TokenShape::Empty, false), &config(1)).unwrap(),
        (42, 0, vec![])
    );
    assert_eq!(host_case(&frame(&[]), &config(1)).unwrap(), (0, 0, vec![]));
}

#[test]
fn host_does_not_accept_reader_tokens_or_missing_token_fields() {
    for shape in [
        TokenShape::Valid,
        TokenShape::Missing,
        TokenShape::MissingService,
    ] {
        assert!(host_case(&response(1, 1, shape, false), &config(1)).is_err());
    }
    let logical = response(1, 1, TokenShape::Empty, false);
    let checked = wire::preflight_get_located_file_info(
        LogicalLength::check(logical.len() as u32).unwrap(),
        &logical,
        7,
    )
    .unwrap();
    let mut slots = vec![wire::BlockShapeSlot::EMPTY; 2];
    assert!(wire::observe_closed_file(checked, &mut slots, &mut [0; 2]).is_err());
}

#[test]
fn host_requires_the_complete_tail_and_every_replica_mapping() {
    assert!(host_case(&response(2, 1, TokenShape::Empty, true), &config(1)).is_err());
    assert_eq!(
        host_case(&response(1, 2, TokenShape::Empty, false), &config(1)).err(),
        Some(Failure::Mapping)
    );
    let mut logical = response(1, 1, TokenShape::Empty, false);
    logical.pop();
    assert!(host_case(&logical, &config(1)).is_err());
}

#[test]
fn host_checks_original_cancellation_between_bounded_phases_and_blocks() {
    struct CancelAfter(Cell<usize>);
    impl Control for CancelAfter {
        fn checkpoint(&self) -> Result<()> {
            let count = self.0.get();
            self.0.set(count.saturating_sub(1));
            if count == 0 {
                Err(Failure::Canceled)
            } else {
                Ok(())
            }
        }
    }
    let root = HdfsMountedRootV1::new("/acceptance").unwrap();
    let path = HdfsAbsolutePath::new("/acceptance/oracle.parquet").unwrap();
    let request = HostObservationRequest::new(&root, &path, 7, &[1; 16]).unwrap();
    let logical = response(3, 1, TokenShape::Empty, false);
    let length = LogicalLength::check(logical.len() as u32).unwrap();
    let requirements = host_requirements(&request, length, &logical, &Live).unwrap();
    for remaining in [0, 1, 2, 3] {
        let mut slots = vec![HostScratchSlot::EMPTY; requirements.block_slots];
        let mut order = vec![0; requirements.duplicate_order_slots];
        assert_eq!(
            observe_host(
                &request,
                length,
                &logical,
                &config(1),
                &mut slots,
                &mut order,
                &CancelAfter(Cell::new(remaining))
            )
            .err(),
            Some(Failure::Canceled)
        );
    }
}

#[test]
fn host_maximum_wire_block_vector_remains_bounded_and_complete() {
    let logical = response(4095, 1, TokenShape::Empty, false);
    assert!(logical.len() < 8 * 1024 * 1024);
    let start = std::time::Instant::now();
    assert_eq!(
        host_case(&logical, &config(1)).unwrap(),
        (42, 4095, vec![0])
    );
    eprintln!(
        "HD10_HOST_MAX_SHAPE logical_bytes={} elapsed_us={}",
        logical.len(),
        start.elapsed().as_micros()
    );
    assert!(host_case(&response(4096, 1, TokenShape::Empty, false), &config(1)).is_err());
}
