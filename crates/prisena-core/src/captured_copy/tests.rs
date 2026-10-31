//! WP12a0 design-correctness tests: the sink's ordering, hashing, bounds and
//! revalidation intervals, admission before any data byte, request
//! validation, failure codes, the capture authority, sealing, and the fake
//! transport through the kernel.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::connection_registry::ConnectionAvailability;
use crate::connection_registry::ftps_access::FtpsAcquisitionError;
use crate::connection_registry::sftp_access::SftpAcquisitionError;
use crate::workspace_browser::contract::{
    BrowserClock, BrowserFailure, CleanupAction, CleanupAllowance, CleanupLimits, CleanupTicket,
    OperationId, StopReason, Tick, TicketRefusal, WorkCost,
};
use crate::workspace_browser::wire::{
    BrowserErrorCode, BrowserLimitReason, BrowserModifiedTime, BrowserQualificationReason,
    BrowserTimePrecision,
};

use super::tests_support::*;
use super::witness::seal;
use super::*;

fn pattern(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| u8::try_from((index * 31 + 7) % 251).unwrap_or(0))
        .collect()
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn modified(seconds: i64) -> BrowserModifiedTime {
    BrowserModifiedTime {
        unix_seconds: seconds,
        nanoseconds: 0,
        precision: BrowserTimePrecision::Seconds,
    }
}

fn observation(bytes: u64, basis: SizeBasis) -> CaptureObservation {
    CaptureObservation {
        kind: ObservedKind::RegularFile,
        size: Some(ObservedSize { bytes, basis }),
        modified: Some(modified(1_793_000_000)),
        unique: None,
    }
}

fn exact(bytes: u64) -> CaptureObservation {
    observation(bytes, SizeBasis::Exact)
}

/// A sink of an FTPS capture (no revalidation intervals) under `limits`.
fn sink(limits: &CaptureLimits, admitted: &CaptureObservation) -> CaptureSink {
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", *limits, None);
    CaptureAdmission::in_memory(&request, None)
        .admit(admitted)
        .expect("admitted")
}

/// Small revalidation intervals: 1 KiB writes, a 4 KiB reorder budget and
/// an interval of 8 KiB.
fn periodic_limits() -> CaptureLimits {
    CaptureLimits {
        max_write_bytes: 1024,
        reorder_bytes: 4 * 1024,
        memory_bytes: 16 * 1024,
        revalidation_bytes: 8 * 1024,
        ..test_limits()
    }
}

/// A checked-then-admitted SFTP sink, as an SFTP transport makes one.
fn sftp_sink(limits: CaptureLimits, length: u64) -> CaptureSink {
    let request = test_request(CaptureProtocol::Sftp, b"a.parquet", limits, None);
    let mut admission = CaptureAdmission::in_memory(&request, None);
    admission.check(&exact(length)).expect("checked");
    admission.admit(&exact(length)).expect("admitted")
}

fn report(copied: u64, total: Option<u64>) -> CaptureProgressReport {
    CaptureProgressReport { copied, total }
}

fn sink_refusal(failure: CaptureFailure) -> Option<SinkRefusal> {
    match failure.detail() {
        CaptureDetail::Sink(reason) => Some(reason),
        _ => None,
    }
}

fn missed_revalidation() -> CaptureDetail {
    CaptureDetail::MissingCheck(CaptureCheck::PeriodicHandle)
}

// --- Sink: ordering, hashing and bounds (B-R9, kernel part) ---

#[tokio::test]
async fn in_order_writes_hash_and_keep_the_whole_copy() {
    let content = pattern(10_000);
    let mut sink = sink(&test_limits(), &exact(10_000));
    for (index, chunk) in content.chunks(1_000).enumerate() {
        sink.write_at(index as u64 * 1_000, chunk).await.unwrap();
    }
    assert_eq!(sink.contiguous(), 10_000);
    let sealed = sink.seal().await.unwrap();
    assert_eq!(sealed.length(), 10_000);
    assert_eq!(sealed.basis(), LengthBasis::Exact);
    assert_eq!(sealed.sha256(), sha(&content));
    assert_eq!(sealed.bytes(), content);
}

#[tokio::test]
async fn out_of_order_writes_are_hashed_in_offset_order() {
    let content = pattern(64);
    let progress = Arc::new(RecordedProgress::default());
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", test_limits(), None);
    let mut sink = CaptureAdmission::in_memory(
        &request,
        Some(Arc::clone(&progress) as Arc<dyn CaptureProgress>),
    )
    .admit(&exact(64))
    .unwrap();
    for offset in [48usize, 16, 32] {
        sink.write_at(offset as u64, &content[offset..offset + 16])
            .await
            .unwrap();
        assert_eq!(sink.contiguous(), 0);
    }
    assert_eq!(sink.pending_bytes(), 48);
    sink.write_at(0, &content[..16]).await.unwrap();
    assert_eq!(sink.contiguous(), 64);
    assert_eq!(sink.pending_bytes(), 0);
    let sealed = sink.seal().await.unwrap();
    assert_eq!(sealed.sha256(), sha(&content));
    assert_eq!(sealed.bytes(), content);
    // Admission, then one advance: an out-of-order arrival reports nothing.
    assert_eq!(
        progress.reports(),
        vec![report(0, Some(64)), report(64, Some(64))]
    );
}

#[tokio::test]
async fn any_arrival_order_inside_the_window_gives_the_same_digest() {
    let content = pattern(4_000);
    let chunks: Vec<(u64, &[u8])> = content
        .chunks(96)
        .enumerate()
        .map(|(index, chunk)| (index as u64 * 96, chunk))
        .collect();
    // Within each block of 8 requests, deliver in a fixed permutation.
    let mut order = Vec::new();
    for block in chunks.chunks(8) {
        for index in [5usize, 2, 7, 0, 3, 6, 1, 4] {
            if let Some(chunk) = block.get(index) {
                order.push(*chunk);
            }
        }
    }
    let mut sink = sink(&test_limits(), &exact(4_000));
    for (offset, chunk) in order {
        sink.write_at(offset, chunk).await.unwrap();
    }
    let sealed = sink.seal().await.unwrap();
    assert_eq!(sealed.sha256(), sha(&content));
    assert_eq!(sealed.bytes(), content);
}

#[tokio::test]
async fn short_reads_complete_through_their_remainders() {
    let content = pattern(30);
    let mut sink = sink(&test_limits(), &exact(30));
    // Requests [0,10), [10,20) and [20,30): [10,20) comes back with 4 bytes
    // and its remainder [14,20) is asked again and answered last.
    sink.write_at(10, &content[10..14]).await.unwrap();
    sink.write_at(20, &content[20..30]).await.unwrap();
    sink.write_at(0, &content[..10]).await.unwrap();
    assert_eq!(sink.contiguous(), 14);
    assert_eq!(sink.pending_bytes(), 10);
    sink.write_at(14, &content[14..20]).await.unwrap();
    assert_eq!(sink.contiguous(), 30);
    let sealed = sink.seal().await.unwrap();
    assert_eq!(sealed.sha256(), sha(&content));
}

#[tokio::test]
async fn a_gap_or_a_short_total_is_incomplete() {
    let content = pattern(30);
    let mut gap = sink(&test_limits(), &exact(30));
    gap.write_at(0, &content[..10]).await.unwrap();
    gap.write_at(14, &content[14..30]).await.unwrap();
    let refused = gap.seal().await.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Incomplete);
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::Incomplete));

    let mut short = sink(&test_limits(), &exact(30));
    short.write_at(0, &content[..29]).await.unwrap();
    assert_eq!(
        short.seal().await.unwrap_err().code(),
        CaptureFailureCode::Incomplete
    );

    // T10: a stream end with a hole is incomplete too.
    let mut stream = sink(&test_limits(), &observation(10, SizeBasis::Approximate));
    stream.write_at(4, &[1; 4]).await.unwrap();
    assert_eq!(
        stream.seal().await.unwrap_err().code(),
        CaptureFailureCode::Incomplete
    );
}

#[tokio::test]
async fn bytes_past_the_exact_length_are_a_change_and_poison_the_sink() {
    let mut sink = sink(&test_limits(), &exact(10));
    sink.write_at(0, &[1; 8]).await.unwrap();
    let refused = sink.write_at(8, &[1; 4]).await.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        sink_refusal(refused),
        Some(SinkRefusal::BeyondExpectedLength)
    );
    // Poisoned: an in-bounds write, a revalidation and the seal all return
    // the first refusal.
    assert_eq!(sink.failure(), Some(refused));
    assert_eq!(sink.write_at(8, &[1; 2]).await.unwrap_err(), refused);
    assert_eq!(sink.revalidate(&exact(10)).unwrap_err(), refused);
    assert_eq!(sink.seal().await.unwrap_err(), refused);
}

#[tokio::test]
async fn a_stream_end_is_bounded_by_the_cap_not_its_advertised_size() {
    let limits = CaptureLimits {
        max_bytes: 16,
        ..test_limits()
    };
    let mut sink = sink(&limits, &observation(10, SizeBasis::Approximate));
    assert_eq!(
        sink.expectation(),
        LengthExpectation::StreamEnd {
            advertised: Some(10)
        }
    );
    assert_eq!(sink.limit(), 16);
    sink.append(&[1; 12]).await.unwrap();
    let refused = sink.append(&[1; 5]).await.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::TooLarge);
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::BeyondCap));

    let mut within = self::sink(&limits, &observation(10, SizeBasis::Approximate));
    within.append(&pattern(12)).await.unwrap();
    let sealed = within.seal().await.unwrap();
    assert_eq!(sealed.length(), 12);
    assert_eq!(sealed.basis(), LengthBasis::StreamEnd);
    assert_eq!(sealed.sha256(), sha(&pattern(12)));
}

#[tokio::test]
async fn bytes_already_accepted_or_waiting_are_never_written_again() {
    let content = pattern(16);
    let mut accepted = sink(&test_limits(), &exact(16));
    accepted.write_at(0, &content[..4]).await.unwrap();
    let refused = accepted.write_at(2, &content[2..6]).await.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Protocol);
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::Overlap));

    for (offset, end) in [(6usize, 10usize), (10, 12), (8, 12), (9, 10)] {
        let mut waiting = sink(&test_limits(), &exact(16));
        waiting.write_at(8, &content[8..12]).await.unwrap();
        let refused = waiting
            .write_at(offset as u64, &content[offset..end])
            .await
            .unwrap_err();
        assert_eq!(
            sink_refusal(refused),
            Some(SinkRefusal::Overlap),
            "{offset}..{end}"
        );
    }
}

#[tokio::test]
async fn out_of_order_writes_stay_inside_the_window_and_the_reorder_budget() {
    let limits = test_limits();
    let mut window = sink(&limits, &exact(limits.max_bytes));
    assert_eq!(window.window_end(), limits.reorder_bytes);
    let refused = window
        .write_at(limits.reorder_bytes, &[1])
        .await
        .unwrap_err();
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::OutsideWindow));

    // Many tiny chunks: each is charged its overhead, so they cannot hold
    // more memory than the reorder budget.
    let mut tiny = sink(&limits, &exact(limits.max_bytes));
    let fits = limits.reorder_bytes / (1 + PENDING_CHUNK_OVERHEAD_BYTES);
    for index in 0..fits {
        tiny.write_at(2 + 2 * index, &[1]).await.unwrap();
    }
    let refused = tiny.write_at(2 + 2 * fits, &[1]).await.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Protocol);
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::ReorderFull));
}

#[tokio::test]
async fn writes_above_the_write_bound_or_overflowing_are_refused() {
    let limits = test_limits();
    let mut large = sink(&limits, &exact(limits.max_bytes));
    assert_eq!(large.max_write_bytes(), limits.max_write_bytes);
    let chunk = vec![1; usize::try_from(limits.max_write_bytes).unwrap() + 1];
    let refused = large.write_at(0, &chunk).await.unwrap_err();
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::ChunkTooLarge));

    let mut overflow = sink(&limits, &exact(limits.max_bytes));
    let refused = overflow.write_at(u64::MAX, &[1]).await.unwrap_err();
    assert_eq!(sink_refusal(refused), Some(SinkRefusal::Overflow));
}

#[tokio::test]
async fn empty_writes_change_nothing_and_an_empty_file_seals() {
    let mut empty = sink(&test_limits(), &exact(0));
    empty.write_at(5, &[]).await.unwrap();
    empty.append(&[]).await.unwrap();
    assert_eq!(empty.failure(), None);
    let sealed = empty.seal().await.unwrap();
    assert_eq!(sealed.length(), 0);
    assert_eq!(sealed.sha256(), sha(&[]));
}

#[tokio::test]
async fn a_stopped_capture_admits_and_accepts_nothing_more() {
    let control = CaptureControl::new(FakeStop::default());
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", test_limits(), None);
    let mut admission = CaptureAdmission::in_memory(&request, None);
    admission.attach_stop(control.signal());
    let mut sink = admission.admit(&exact(8)).unwrap();
    sink.write_at(0, &[1; 4]).await.unwrap();
    control.request_stop(StopReason::Revoked);
    control.request_stop(StopReason::Cancelled);
    assert_eq!(control.reason(), Some(StopReason::Revoked));
    let refused = sink.write_at(4, &[1; 4]).await.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Revoked);
    assert_eq!(
        refused.detail(),
        CaptureDetail::Stopped(StopReason::Revoked)
    );
    assert!(refused.is_stop());

    let mut late = CaptureAdmission::in_memory(&request, None);
    late.attach_stop(control.signal());
    assert_eq!(
        late.check(&exact(8)).unwrap_err().code(),
        CaptureFailureCode::Revoked
    );
    assert_eq!(
        late.admit(&exact(8)).unwrap_err().code(),
        CaptureFailureCode::Revoked
    );
}

#[test]
fn sink_writes_are_send() {
    fn assert_send<T: Send>(_: &T) {}
    let mut sink = sink(&test_limits(), &exact(4));
    let bytes = [1u8; 4];
    let write = sink.write_at(0, &bytes);
    assert_send(&write);
}

// --- SFTP revalidation intervals (P1-1; ADR-0242 item 4) ---

#[tokio::test]
async fn a_revalidation_in_each_boundary_window_completes_the_intervals() {
    // Interior boundaries at 8 KiB and 16 KiB; a revalidation counts once
    // the contiguous end is within the reorder budget of its boundary, as a
    // pipelined FSTAT may land.
    let content = pattern(20 * 1024);
    let mut sink = sftp_sink(periodic_limits(), 20 * 1024);
    let mut written = 0usize;
    for (target, revalidate) in [(5 * 1024, true), (12 * 1024, true), (20 * 1024, false)] {
        while written < target {
            sink.write_at(written as u64, &content[written..written + 1024])
                .await
                .unwrap();
            written += 1024;
        }
        if revalidate {
            sink.revalidate(&exact(20 * 1024)).unwrap();
        }
    }
    assert_eq!(sink.revalidations(), 2);
    let sealed = sink.seal().await.unwrap();
    assert_eq!(sealed.sha256(), sha(&content));
}

#[tokio::test]
async fn early_revalidations_do_not_stand_in_for_a_boundary() {
    let content = pattern(20 * 1024);
    let mut sink = sftp_sink(periodic_limits(), 20 * 1024);
    // Before the first boundary's window: counted, not matched.
    sink.revalidate(&exact(20 * 1024)).unwrap();
    sink.revalidate(&exact(20 * 1024)).unwrap();
    assert_eq!(sink.revalidations(), 2);
    let mut refused = None;
    for offset in (0..16 * 1024).step_by(1024) {
        if let Err(failure) = sink
            .write_at(offset as u64, &content[offset..offset + 1024])
            .await
        {
            refused = Some((offset, failure));
            break;
        }
    }
    // The write that reaches the first boundary plus one interval fails.
    let (offset, failure) = refused.expect("a missed interval is refused");
    assert_eq!(offset, 15 * 1024);
    assert_eq!(failure.code(), CaptureFailureCode::Protocol);
    assert_eq!(failure.detail(), missed_revalidation());
}

#[tokio::test]
async fn a_revalidation_that_sees_a_change_fails_the_capture() {
    let mut sink = sftp_sink(periodic_limits(), 20 * 1024);
    sink.write_at(0, &[1; 1024]).await.unwrap();
    let touched = CaptureObservation {
        modified: Some(modified(1_793_000_001)),
        ..exact(20 * 1024)
    };
    let refused = sink.revalidate(&touched).unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        refused.detail(),
        CaptureDetail::Changed(ObservedField::Modified)
    );
    assert_eq!(sink.failure(), Some(refused));
}

#[tokio::test]
async fn an_sftp_capture_revalidates_once_per_interval() {
    let content = pattern(20 * 1024);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            chunk: 512,
            ..FakeScript::default()
        },
    );
    let request = test_request(CaptureProtocol::Sftp, b"a.parquet", periodic_limits(), None);
    let harness = Harness::new(&transport, request);
    let copy = harness.run(&transport).await.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(copy.witness.revalidations(), 2);
    assert!(copy.witness.checks().contains(CaptureCheck::PeriodicHandle));
    // 40 READs, 2 FSTATs and the READ at `size`.
    assert_eq!(copy.witness.counters().requests, 43);
    let revalidated: Vec<u64> = transport
        .events()
        .iter()
        .filter_map(|event| match event {
            FakeEvent::Revalidated { at } => Some(*at),
            _ => None,
        })
        .collect();
    assert_eq!(revalidated, vec![8 * 1024, 16 * 1024]);
}

#[tokio::test]
async fn a_missed_interval_is_refused_mid_transfer_or_at_the_seal() {
    // T2. With a later boundary window to pass, the write that passes it
    // fails; without one, the seal does.
    for (length, refused_at_seal) in [(20 * 1024, false), (12 * 1024, true)] {
        let content = pattern(length);
        let transport = fake(
            CaptureProtocol::Sftp,
            FakeRemote::file(&content),
            FakeScript {
                chunk: 512,
                skip_revalidation: true,
                ..FakeScript::default()
            },
        );
        let request = test_request(CaptureProtocol::Sftp, b"a.parquet", periodic_limits(), None);
        let harness = Harness::new(&transport, request);
        let failure = harness.run(&transport).await.result.unwrap_err();
        assert_eq!(failure.code(), CaptureFailureCode::Protocol, "{length}");
        assert_eq!(failure.detail(), missed_revalidation(), "{length}");
        let transfer_failed = transport.events().iter().any(|event| {
            matches!(event, FakeEvent::Finished(CaptureEnd::Failed(f)) if f.detail() == missed_revalidation())
        });
        assert_eq!(transfer_failed, !refused_at_seal, "{length}");
    }
}

#[tokio::test]
async fn a_change_caught_at_a_revalidation_ends_the_transfer_early() {
    let content = pattern(20 * 1024);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            chunk: 512,
            change: Some((2 * 1024, FakeChange::Touch)),
            ..FakeScript::default()
        },
    );
    let request = test_request(CaptureProtocol::Sftp, b"a.parquet", periodic_limits(), None);
    let harness = Harness::new(&transport, request);
    let failure = harness.run(&transport).await.result.unwrap_err();
    assert_eq!(failure.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        failure.detail(),
        CaptureDetail::Changed(ObservedField::Modified)
    );
    // Requests stop at the first boundary's window, long before the end.
    assert!(transport.events().iter().all(|event| match event {
        FakeEvent::Requested { offset, .. } => *offset < 12 * 1024,
        _ => true,
    }));
}

#[tokio::test]
async fn ftps_has_no_revalidation_intervals() {
    let content = pattern(20 * 1024);
    let transport = fake(
        CaptureProtocol::Ftps,
        FakeRemote::file(&content),
        FakeScript {
            chunk: 1024,
            ..FakeScript::default()
        },
    );
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", periodic_limits(), None);
    let harness = Harness::new(&transport, request);
    let copy = harness.run(&transport).await.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(copy.witness.revalidations(), 0);
}

// --- Admission before any data byte (B-R5, B-R6, B-R7) ---

#[test]
fn admission_refuses_in_profile_order_before_any_data_byte() {
    let max = test_limits().max_bytes;
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", test_limits(), None);
    let mut admission = CaptureAdmission::in_memory(&request, None);
    let kind = |kind| CaptureObservation { kind, ..exact(1) };
    let directory = CaptureObservation {
        size: None,
        ..kind(ObservedKind::Directory)
    };
    let sizeless = CaptureObservation {
        size: None,
        ..exact(1)
    };
    let timeless = CaptureObservation {
        modified: None,
        ..exact(1)
    };
    let huge_and_timeless = CaptureObservation {
        modified: None,
        ..exact(max + 1)
    };
    for (observed, code, reason) in [
        (
            directory,
            CaptureFailureCode::NotRegularFile,
            AdmissionRefusal::NotRegularFile,
        ),
        (
            kind(ObservedKind::Symlink),
            CaptureFailureCode::NotRegularFile,
            AdmissionRefusal::NotRegularFile,
        ),
        (
            kind(ObservedKind::Other),
            CaptureFailureCode::NotRegularFile,
            AdmissionRefusal::NotRegularFile,
        ),
        (
            kind(ObservedKind::Unknown),
            CaptureFailureCode::NotRegularFile,
            AdmissionRefusal::NotRegularFile,
        ),
        (
            sizeless,
            CaptureFailureCode::SizeUnavailable,
            AdmissionRefusal::SizeUnknown,
        ),
        (
            exact(max + 1),
            CaptureFailureCode::TooLarge,
            AdmissionRefusal::TooLarge,
        ),
        (
            observation(max + 1, SizeBasis::Approximate),
            CaptureFailureCode::TooLarge,
            AdmissionRefusal::TooLarge,
        ),
        (
            huge_and_timeless,
            CaptureFailureCode::TooLarge,
            AdmissionRefusal::TooLarge,
        ),
        (
            timeless,
            CaptureFailureCode::WitnessUnavailable,
            AdmissionRefusal::ModifiedUnknown,
        ),
    ] {
        let refused = admission.check(&observed).unwrap_err();
        assert_eq!(refused.code(), code, "{observed:?}");
        assert_eq!(refused.detail(), CaptureDetail::Admission(reason));
    }
    assert_eq!(
        admission.check(&exact(max)).unwrap(),
        LengthExpectation::Exact(max)
    );
    assert_eq!(
        admission
            .check(&observation(10, SizeBasis::Approximate))
            .unwrap(),
        LengthExpectation::StreamEnd {
            advertised: Some(10)
        }
    );
}

#[test]
fn an_admission_differing_from_its_check_is_a_change() {
    // B-R5, kernel part: the name changed between LSTAT and OPEN/FSTAT.
    let request = test_request(CaptureProtocol::Sftp, b"a.parquet", test_limits(), None);
    let mut admission = CaptureAdmission::in_memory(&request, None);
    admission.check(&exact(10)).unwrap();
    let refused = admission.admit(&exact(11)).unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        refused.detail(),
        CaptureDetail::Changed(ObservedField::Size)
    );

    let mut equal = CaptureAdmission::in_memory(&request, None);
    equal.check(&exact(10)).unwrap();
    assert!(equal.admit(&exact(10)).unwrap().compared());
    let unchecked = CaptureAdmission::in_memory(&request, None);
    assert!(!unchecked.admit(&exact(10)).unwrap().compared());
}

#[test]
fn observations_compare_kind_size_time_and_a_present_unique() {
    let before = CaptureObservation {
        unique: Some(ObservedUnique::new(b"801g2")),
        ..exact(10)
    };
    assert_eq!(before.first_difference(&before.clone()), None);
    let cases = [
        (
            CaptureObservation {
                kind: ObservedKind::Symlink,
                ..before.clone()
            },
            ObservedField::Kind,
        ),
        (
            CaptureObservation {
                size: Some(ObservedSize {
                    bytes: 11,
                    basis: SizeBasis::Exact,
                }),
                ..before.clone()
            },
            ObservedField::Size,
        ),
        (
            CaptureObservation {
                size: Some(ObservedSize {
                    bytes: 10,
                    basis: SizeBasis::Approximate,
                }),
                ..before.clone()
            },
            ObservedField::Size,
        ),
        (
            CaptureObservation {
                modified: Some(modified(1_793_000_001)),
                ..before.clone()
            },
            ObservedField::Modified,
        ),
        (
            CaptureObservation {
                modified: Some(BrowserModifiedTime {
                    precision: BrowserTimePrecision::Milliseconds,
                    ..modified(1_793_000_000)
                }),
                ..before.clone()
            },
            ObservedField::Modified,
        ),
        (
            CaptureObservation {
                unique: Some(ObservedUnique::new(b"801g3")),
                ..before.clone()
            },
            ObservedField::Unique,
        ),
        (
            CaptureObservation {
                unique: None,
                ..before.clone()
            },
            ObservedField::Unique,
        ),
    ];
    for (after, field) in cases {
        assert_eq!(before.first_difference(&after), Some(field), "{after:?}");
    }
    // A unique that was absent before takes no part.
    let without = exact(10);
    let with = CaptureObservation {
        unique: Some(ObservedUnique::new(b"801g2")),
        ..exact(10)
    };
    assert_eq!(without.first_difference(&with), None);
}

#[test]
fn unique_values_of_any_length_are_compared_and_never_printed() {
    // T7: a long value is still offered and compared, never "not offered".
    let long = vec![b'u'; 4096];
    let mut longer = long.clone();
    longer.push(b'v');
    let before = CaptureObservation {
        unique: Some(ObservedUnique::new(&long)),
        ..exact(10)
    };
    let changed = CaptureObservation {
        unique: Some(ObservedUnique::new(&longer)),
        ..exact(10)
    };
    assert_eq!(before.first_difference(&before.clone()), None);
    assert_eq!(
        before.first_difference(&changed),
        Some(ObservedField::Unique)
    );
    assert_ne!(ObservedUnique::new(b""), ObservedUnique::new(b"x"));
    let observed = CaptureObservation {
        unique: Some(ObservedUnique::new(b"801g2")),
        ..exact(10)
    };
    let printed = format!("{observed:?} {:?}", observed.facts());
    assert!(!printed.contains("801g2"), "{printed}");
}

// --- Requests and limits ---

#[test]
fn targets_join_a_bounded_mount_and_relative_path() {
    let root = CaptureTarget::new(b"/", b"a.parquet").unwrap();
    assert_eq!(root.locator(), b"/a.parquet");
    let nested = CaptureTarget::new(b"/srv/data", b"2026/a b.parquet").unwrap();
    assert_eq!(nested.locator(), b"/srv/data/2026/a b.parquet");
    assert_eq!(nested.mount_path(), b"/srv/data");
    assert_eq!(nested.relative_path(), b"2026/a b.parquet");
    let longest = vec![b'a'; MAX_CAPTURE_PATH_BYTES - 1];
    assert_eq!(
        CaptureTarget::new(b"/", &longest).unwrap().locator().len(),
        MAX_CAPTURE_PATH_BYTES
    );
}

#[test]
fn targets_refuse_unsafe_or_unbounded_paths() {
    let too_long = vec![b'a'; MAX_CAPTURE_PATH_BYTES];
    let longer = vec![b'a'; MAX_CAPTURE_PATH_BYTES + 1];
    let cases: [(&[u8], &[u8], RequestRefusal); 14] = [
        (b"data", b"a", RequestRefusal::MountPath),
        (b"", b"a", RequestRefusal::MountPath),
        (b"/data/", b"a", RequestRefusal::MountPath),
        (b"/da//ta", b"a", RequestRefusal::MountPath),
        (b"/data/..", b"a", RequestRefusal::MountPath),
        (b"/da\0ta", b"a", RequestRefusal::MountPath),
        (b"/data", b"/a", RequestRefusal::RelativePath),
        (b"/data", b"", RequestRefusal::RelativePath),
        (b"/data", b"a//b", RequestRefusal::RelativePath),
        (b"/data", b"a/./b", RequestRefusal::RelativePath),
        (b"/data", b"../a", RequestRefusal::RelativePath),
        (b"/data", b"a/", RequestRefusal::RelativePath),
        (b"/data", b"a\0", RequestRefusal::RelativePath),
        (b"/", &longer, RequestRefusal::RelativePath),
    ];
    for (mount, relative, reason) in cases {
        let refused = CaptureTarget::new(mount, relative).unwrap_err();
        assert_eq!(refused.code(), CaptureFailureCode::UnsupportedPath);
        assert_eq!(
            refused.detail(),
            CaptureDetail::Request(reason),
            "{:?} {:?}",
            mount.escape_ascii().to_string(),
            relative.len()
        );
    }
    let refused = CaptureTarget::new(b"/d", &too_long).unwrap_err();
    assert_eq!(
        refused.detail(),
        CaptureDetail::Request(RequestRefusal::PathTooLong)
    );
}

struct BindingInput {
    protocol: CaptureProtocol,
    binding: crate::workspace_browser::contract::BindingRevision,
    mount_id: String,
}

impl BindingInput {
    fn sftp() -> Self {
        Self {
            protocol: CaptureProtocol::Sftp,
            binding: test_binding(CaptureProtocol::Sftp),
            mount_id: "mount-1".to_owned(),
        }
    }

    fn endpoint(mut self, endpoint: &str) -> Self {
        self.binding.endpoint = endpoint.to_owned();
        self
    }

    fn trust_epoch(mut self, epoch: u64) -> Self {
        self.binding.trust_epoch = epoch;
        self
    }

    fn connection(mut self, connection: &str) -> Self {
        self.binding.connection = connection.to_owned();
        self
    }

    fn mount(mut self, mount: &str) -> Self {
        self.mount_id = mount.to_owned();
        self
    }

    fn request(self) -> Result<CaptureRequest, CaptureFailure> {
        CaptureRequest::new(
            OperationId(9),
            self.protocol,
            self.binding,
            self.mount_id,
            CaptureTarget::new(b"/data", b"a.parquet").unwrap(),
            None,
            test_limits(),
        )
    }
}

#[test]
fn requests_keep_a_confirmed_user_free_binding() {
    let valid = BindingInput::sftp().request().unwrap();
    assert_eq!(valid.binding().endpoint, "sftp://files.example:2222");
    assert_eq!(valid.mount_id(), "mount-1");
    assert_eq!(valid.target().locator(), b"/data/a.parquet");
    assert!(
        BindingInput::sftp()
            .endpoint("sftp://[::1]:22")
            .request()
            .is_ok()
    );

    let refusals = [
        (
            BindingInput::sftp().trust_epoch(0),
            CaptureFailureCode::TrustChanged,
            RequestRefusal::Unpinned,
        ),
        (
            BindingInput::sftp().endpoint("sftp://user@files.example:22"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Endpoint,
        ),
        (
            BindingInput::sftp().endpoint("ftps://files.example:21"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Endpoint,
        ),
        (
            BindingInput::sftp().endpoint("sftp://"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Endpoint,
        ),
        (
            BindingInput::sftp().endpoint("sftp://files.example:22/data"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Endpoint,
        ),
        (
            BindingInput::sftp().endpoint("sftp://files example:22"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Endpoint,
        ),
        (
            BindingInput::sftp().endpoint("sftp://files.example:22\n"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Endpoint,
        ),
        (
            BindingInput::sftp().connection(""),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Binding,
        ),
        (
            BindingInput::sftp().connection(&"c".repeat(MAX_CAPTURE_ID_BYTES + 1)),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Binding,
        ),
        (
            BindingInput::sftp().mount("mount\u{7}"),
            CaptureFailureCode::ConnectionChanged,
            RequestRefusal::Binding,
        ),
    ];
    for (input, code, reason) in refusals {
        let refused = input.request().unwrap_err();
        assert_eq!(refused.code(), code);
        assert_eq!(refused.detail(), CaptureDetail::Request(reason));
    }
    let ftps = BindingInput {
        protocol: CaptureProtocol::Ftps,
        ..BindingInput::sftp()
    };
    assert_eq!(
        ftps.request().unwrap_err().detail(),
        CaptureDetail::Request(RequestRefusal::Endpoint)
    );
}

#[test]
fn copy_again_keeps_the_authority_but_not_the_old_listing() {
    let listed = ListedFacts {
        size: Some(10),
        modified: Some(modified(1_793_000_000)),
    };
    let first = test_request(
        CaptureProtocol::Sftp,
        b"a.parquet",
        test_limits(),
        Some(listed.clone()),
    );
    let again = first.renewed(OperationId(10), None);
    assert_eq!(again.id(), OperationId(10));
    assert_eq!(again.binding(), first.binding());
    assert_eq!(again.target(), first.target());
    assert_eq!(again.limits(), first.limits());
    assert_eq!(first.listed(), Some(&listed));
    assert_eq!(again.listed(), None);
}

#[test]
fn limits_must_be_coherent() {
    let limits = test_limits();
    assert!(limits.validate().is_ok());
    assert_eq!(
        limits.transport_memory_bytes(),
        limits.memory_bytes - limits.reorder_bytes - limits.max_write_bytes
    );
    assert!(periodic_limits().validate().is_ok());
    for broken in [
        CaptureLimits {
            max_bytes: 0,
            ..limits
        },
        CaptureLimits {
            wall: Duration::ZERO,
            ..limits
        },
        CaptureLimits {
            connect: Duration::ZERO,
            ..limits
        },
        CaptureLimits {
            connect: limits.wall + Duration::from_millis(1),
            ..limits
        },
        CaptureLimits {
            handshake_input_bytes: 0,
            ..limits
        },
        CaptureLimits {
            max_write_bytes: 0,
            ..limits
        },
        CaptureLimits {
            reorder_bytes: limits.max_write_bytes + PENDING_CHUNK_OVERHEAD_BYTES - 1,
            ..limits
        },
        // The transport would have no memory left for one write.
        CaptureLimits {
            memory_bytes: limits.reorder_bytes + 2 * limits.max_write_bytes - 1,
            ..limits
        },
        // One write could carry the contiguous end past a boundary's window.
        CaptureLimits {
            revalidation_bytes: limits.reorder_bytes + limits.max_write_bytes,
            ..limits
        },
    ] {
        let refused = broken.validate().unwrap_err();
        assert_eq!(refused.code(), CaptureFailureCode::Protocol);
        assert_eq!(
            refused.detail(),
            CaptureDetail::Request(RequestRefusal::Limits)
        );
        assert!(
            CaptureRequest::new(
                OperationId(1),
                CaptureProtocol::Sftp,
                test_binding(CaptureProtocol::Sftp),
                "mount-1".to_owned(),
                CaptureTarget::new(b"/data", b"a").unwrap(),
                None,
                broken,
            )
            .is_err()
        );
    }
}

// --- Failure codes (research §9) ---

#[test]
fn failure_codes_are_frozen_distinct_bounded_ascii() {
    // Exhaustive: a new code needs a string here; `ALL` is generated with
    // the enum, so it cannot miss one.
    let expected = |code: CaptureFailureCode| match code {
        CaptureFailureCode::CredentialUnavailable => "credentialUnavailable",
        CaptureFailureCode::TrustChanged => "trustChanged",
        CaptureFailureCode::Unauthorized => "unauthorized",
        CaptureFailureCode::ConnectionAttemptLimit => "connectionAttemptLimit",
        CaptureFailureCode::TooLarge => "captureTooLarge",
        CaptureFailureCode::SizeUnavailable => "captureSizeUnavailable",
        CaptureFailureCode::WitnessUnavailable => "captureWitnessUnavailable",
        CaptureFailureCode::DiskSpace => "captureDiskSpace",
        CaptureFailureCode::Quota => "captureQuota",
        CaptureFailureCode::Busy => "captureBusy",
        CaptureFailureCode::NotRegularFile => "captureNotRegularFile",
        CaptureFailureCode::SourceUnavailable => "sourceUnavailable",
        CaptureFailureCode::SourceAccessDenied => "sourceAccessDenied",
        CaptureFailureCode::SourceChanged => "sourceChangedDuringCapture",
        CaptureFailureCode::Incomplete => "captureIncomplete",
        CaptureFailureCode::TlsNotQualified => "captureTlsNotQualified",
        CaptureFailureCode::Protocol => "protocol",
        CaptureFailureCode::EndpointUnavailable => "endpointUnavailable",
        CaptureFailureCode::Deadline => "captureDeadline",
        CaptureFailureCode::Revoked => "revoked",
        CaptureFailureCode::ConnectionChanged => "connectionChanged",
        CaptureFailureCode::Canceled => "canceled",
        CaptureFailureCode::UnsupportedPath => "unsupportedPath",
        CaptureFailureCode::StorageUnavailable => "captureStorageUnavailable",
    };
    let bounded = |text: &str| {
        !text.is_empty()
            && text.len() <= prisena_format_plugin_contract::MAX_OPERATION_FAILURE_VALUE_BYTES
            && text.starts_with(|c: char| c.is_ascii_lowercase())
            && text.chars().all(|c| c.is_ascii_alphanumeric())
    };
    let mut seen = std::collections::HashSet::new();
    for code in CaptureFailureCode::ALL {
        let text = code.as_str();
        assert_eq!(text, expected(*code));
        assert!(seen.insert(text), "duplicate {text}");
        assert!(bounded(text), "{text}");
    }
    assert_eq!(seen.len(), 24);
    assert!(bounded(CAPTURE_FAILURE_SUBJECT));
}

#[test]
fn browser_failures_keep_their_recovery_class() {
    use BrowserErrorCode as B;
    use CaptureFailureCode as C;
    let failure = |code, axis, qualification| BrowserFailure {
        code,
        limiting_axis: axis,
        qualification_reason: qualification,
        omissions: Default::default(),
    };
    let tls = Some(BrowserQualificationReason::TlsListingNotQualified);
    let cases = [
        (
            failure(B::CredentialUnavailable, None, None),
            C::CredentialUnavailable,
        ),
        (failure(B::Expired, None, None), C::CredentialUnavailable),
        (failure(B::Unauthorized, None, None), C::Unauthorized),
        (failure(B::Revoked, None, None), C::Revoked),
        (
            failure(B::PermissionDenied, None, None),
            C::SourceAccessDenied,
        ),
        (
            failure(B::EndpointUnavailable, None, None),
            C::EndpointUnavailable,
        ),
        (failure(B::Throttled, None, None), C::EndpointUnavailable),
        (failure(B::OperationExpired, None, None), C::Deadline),
        (failure(B::TrustChanged, None, None), C::TrustChanged),
        (failure(B::Protocol, None, None), C::Protocol),
        // The request rate and the attempt budget share this axis; only the
        // budget's own seam may say which.
        (
            failure(B::Limit, Some(BrowserLimitReason::Requests), None),
            C::Busy,
        ),
        (
            failure(B::Limit, Some(BrowserLimitReason::Deadline), None),
            C::Deadline,
        ),
        (
            failure(B::Limit, Some(BrowserLimitReason::ResourceCapacity), None),
            C::Busy,
        ),
        (
            failure(B::Limit, Some(BrowserLimitReason::QuarantineCapacity), None),
            C::Busy,
        ),
        (
            failure(B::Limit, Some(BrowserLimitReason::ProtocolInput), None),
            C::Protocol,
        ),
        (failure(B::Limit, None, None), C::Protocol),
        (failure(B::UnsupportedPath, None, None), C::UnsupportedPath),
        (failure(B::UnsupportedPath, None, tls), C::TlsNotQualified),
        (failure(B::NotFound, None, None), C::SourceUnavailable),
        (failure(B::UnknownCause, None, None), C::SourceUnavailable),
        (failure(B::Cancelled, None, None), C::Canceled),
        // T8: how the application reports a Binding that changed.
        (
            failure(B::ContinuationInvalid, None, None),
            C::ConnectionChanged,
        ),
        (failure(B::FeedGap, None, None), C::Protocol),
    ];
    for (browser, code) in cases {
        let mapped = CaptureFailure::from_browser(&browser, "test.step");
        assert_eq!(mapped.code(), code, "{browser:?}");
        assert_eq!(
            mapped.detail(),
            CaptureDetail::Transport {
                step: "test.step",
                code: None
            }
        );
    }
}

#[test]
fn acquisition_refusals_keep_their_meaning() {
    use CaptureFailureCode as C;
    for (error, code) in [
        (
            SftpAcquisitionError::ConfigurationChanged,
            C::ConnectionChanged,
        ),
        (SftpAcquisitionError::TrustUnresolved, C::TrustChanged),
        (
            SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Locked),
            C::CredentialUnavailable,
        ),
        (
            SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Revoked),
            C::Revoked,
        ),
        (SftpAcquisitionError::ObservationCapacity, C::Busy),
    ] {
        assert_eq!(
            CaptureFailure::from_sftp_acquisition(error).code(),
            code,
            "{error:?}"
        );
    }
    for (error, code) in [
        (
            FtpsAcquisitionError::ConfigurationChanged,
            C::ConnectionChanged,
        ),
        (FtpsAcquisitionError::TrustUnresolved, C::TrustChanged),
        (
            FtpsAcquisitionError::CredentialUnavailable(ConnectionAvailability::Missing),
            C::CredentialUnavailable,
        ),
        (
            FtpsAcquisitionError::CredentialUnavailable(ConnectionAvailability::Revoked),
            C::Revoked,
        ),
        (FtpsAcquisitionError::ObservationCapacity, C::Busy),
    ] {
        assert_eq!(
            CaptureFailure::from_ftps_acquisition(error).code(),
            code,
            "{error:?}"
        );
    }
}

#[test]
fn stops_fail_under_their_reasons_code() {
    for (reason, code) in [
        (StopReason::Cancelled, CaptureFailureCode::Canceled),
        (StopReason::OwnerReleased, CaptureFailureCode::Canceled),
        (StopReason::Revoked, CaptureFailureCode::Revoked),
        (StopReason::Deadline, CaptureFailureCode::Deadline),
        (StopReason::Rebinding, CaptureFailureCode::ConnectionChanged),
        (StopReason::Capacity, CaptureFailureCode::Busy),
    ] {
        let stopped = CaptureFailure::stopped(reason);
        assert_eq!(stopped.code(), code);
        assert!(stopped.is_stop());
    }
    assert!(!CaptureFailure::transport(CaptureFailureCode::Protocol, "x", Some(4)).is_stop());
    let io = CaptureFailure::io(
        CaptureFailureCode::StorageUnavailable,
        "store.write",
        io::ErrorKind::Other,
    );
    assert_eq!(
        io.detail(),
        CaptureDetail::Io {
            step: "store.write",
            kind: io::ErrorKind::Other
        }
    );
}

// --- The capture authority (B-R18, kernel part; ADR-0242 items 3, 7, 8) ---

fn authority_with(
    limits: &CaptureLimits,
    clock: Arc<dyn BrowserClock>,
    attempts: Arc<CountedAttempts>,
) -> Arc<CaptureAuthority> {
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", *limits, None);
    CaptureAuthority::new(&request, clock, attempts).unwrap()
}

#[test]
fn a_capture_debits_exactly_one_connection_attempt() {
    let attempts = CountedAttempts::new(4);
    let authority = authority_with(&test_limits(), test_clock(), Arc::clone(&attempts));
    assert!(!authority.attempt_debited());
    authority.admit_connection_attempt().unwrap();
    assert!(authority.attempt_debited());
    let repeated = authority.admit_connection_attempt().unwrap_err();
    assert_eq!(repeated.code(), CaptureFailureCode::Protocol);
    assert_eq!(
        repeated.detail(),
        CaptureDetail::Authority(AuthorityRefusal::AttemptRepeated)
    );
    assert_eq!(attempts.used(), 1);
}

#[test]
fn a_used_up_budget_refuses_and_is_never_retried() {
    let attempts = CountedAttempts::new(0);
    let authority = authority_with(&test_limits(), test_clock(), Arc::clone(&attempts));
    assert_eq!(
        authority.admit_connection_attempt().unwrap_err().code(),
        CaptureFailureCode::ConnectionAttemptLimit
    );
    assert!(!authority.attempt_debited());
    assert_eq!(
        authority.admit_connection_attempt().unwrap_err().detail(),
        CaptureDetail::Authority(AuthorityRefusal::AttemptRepeated)
    );
    assert_eq!(attempts.used(), 0);
}

#[test]
fn a_stopped_capture_debits_no_attempt_and_opens_no_data_connection() {
    // P1-2, at the authority: the stop decides, the budget is not touched.
    let attempts = CountedAttempts::new(4);
    let authority = authority_with(&test_limits(), test_clock(), Arc::clone(&attempts));
    let control = CaptureControl::new(FakeStop::default());
    assert!(authority.attach_stop(control.signal()));
    assert!(authority.attach_stop(control.signal()));
    assert!(!authority.attach_stop(CaptureControl::new(FakeStop::default()).signal()));
    control.request_stop(StopReason::Cancelled);
    let refused = authority.admit_connection_attempt().unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Canceled);
    assert_eq!(attempts.used(), 0);
    assert_eq!(
        authority.admit_data_connection().unwrap_err().code(),
        CaptureFailureCode::Canceled
    );
}

#[test]
fn data_connections_follow_the_attempt_and_the_protocol() {
    let ftps = authority_with(&test_limits(), test_clock(), CountedAttempts::new(4));
    assert_eq!(
        ftps.admit_data_connection().unwrap_err().detail(),
        CaptureDetail::Authority(AuthorityRefusal::AttemptMissing)
    );
    ftps.admit_connection_attempt().unwrap();
    ftps.admit_data_connection().unwrap();
    assert_eq!(
        ftps.admit_data_connection().unwrap_err().detail(),
        CaptureDetail::Authority(AuthorityRefusal::DataConnection)
    );
    assert_eq!(ftps.data_connections(), 1);

    let request = test_request(CaptureProtocol::Sftp, b"a.parquet", test_limits(), None);
    let sftp = CaptureAuthority::new(&request, test_clock(), CountedAttempts::new(4)).unwrap();
    assert_eq!(sftp.protocol(), CaptureProtocol::Sftp);
    sftp.admit_connection_attempt().unwrap();
    assert_eq!(
        sftp.admit_data_connection().unwrap_err().detail(),
        CaptureDetail::Authority(AuthorityRefusal::DataConnection)
    );
    assert_eq!(sftp.data_connections(), 0);
}

#[test]
fn no_attempt_or_data_connection_after_the_wall() {
    let clock = ManualClock::at(1_000);
    let limits = test_limits();
    let attempts = CountedAttempts::new(4);
    let authority = authority_with(
        &limits,
        Arc::clone(&clock) as Arc<dyn BrowserClock>,
        Arc::clone(&attempts),
    );
    let wall = u64::try_from(limits.wall.as_millis()).unwrap();
    assert_eq!(authority.deadline(), Tick(1_000 + wall));
    clock.set(1_000 + wall);
    assert_eq!(
        authority.admit_connection_attempt().unwrap_err().code(),
        CaptureFailureCode::Deadline
    );
    assert_eq!(attempts.used(), 0);
    assert_eq!(
        authority.admit_data_connection().unwrap_err().code(),
        CaptureFailureCode::Deadline
    );
}

#[test]
fn cleanup_ends_one_grace_after_the_run_or_the_wall() {
    // T4: an early stop does not leave cleanup the rest of the wall.
    let limits = test_limits();
    let grace = u64::try_from(limits.cleanup.grace.as_millis()).unwrap();
    let wall = u64::try_from(limits.wall.as_millis()).unwrap();
    let clock = ManualClock::at(0);
    let early = authority_with(
        &limits,
        Arc::clone(&clock) as Arc<dyn BrowserClock>,
        CountedAttempts::new(4),
    );
    assert_eq!(early.cleanup_deadline(), Tick(wall + grace));
    clock.set(1_000);
    early.begin_cleanup();
    assert_eq!(early.cleanup_deadline(), Tick(1_000 + grace));
    clock.set(1_000 + grace - 1);
    let ticket = early
        .admit_cleanup(CleanupAction::CloseOwnedChannel)
        .unwrap();
    assert_eq!(ticket.allowance.deadline, Tick(1_000 + grace));
    early.complete_cleanup(ticket, WorkCost::default()).unwrap();
    clock.set(1_000 + grace);
    assert!(
        early
            .admit_cleanup(CleanupAction::CloseOwnedChannel)
            .is_err()
    );
    // Only the first anchor counts.
    early.begin_cleanup();
    assert_eq!(early.cleanup_deadline(), Tick(1_000 + grace));

    let late_clock = ManualClock::at(0);
    let late = authority_with(
        &limits,
        Arc::clone(&late_clock) as Arc<dyn BrowserClock>,
        CountedAttempts::new(4),
    );
    late_clock.set(wall + 10_000);
    late.begin_cleanup();
    assert_eq!(late.cleanup_deadline(), Tick(wall + grace));
}

fn ticket_copy(ticket: &CleanupTicket) -> CleanupTicket {
    CleanupTicket {
        id: ticket.id,
        authority: ticket.authority,
        operation: ticket.operation,
        action: ticket.action,
        allowance: ticket.allowance,
    }
}

#[test]
fn cleanup_tickets_are_single_use_bounded_and_one_at_a_time() {
    let limits = CaptureLimits {
        cleanup: CleanupLimits {
            calls: 2,
            bytes: 1_000,
            tasks: 1,
            grace: Duration::from_secs(5),
        },
        ..test_limits()
    };
    let authority = authority_with(&limits, test_clock(), CountedAttempts::new(4));
    let close = authority
        .admit_cleanup(CleanupAction::CloseOwnedHandle)
        .unwrap();
    assert_eq!(close.operation, OperationId(7));
    assert_eq!(
        close.allowance,
        CleanupAllowance {
            calls: 1,
            bytes: 1_000,
            tasks: 0,
            deadline: authority.cleanup_deadline(),
        }
    );
    assert!(
        authority
            .admit_cleanup(CleanupAction::CloseOwnedChannel)
            .is_err()
    );
    assert_eq!(authority.cleanup_faults().unfinished_tickets, 1);
    // A forged copy with a larger allowance neither completes nor consumes.
    let forged = CleanupTicket {
        allowance: CleanupAllowance {
            bytes: 5_000,
            ..close.allowance
        },
        ..ticket_copy(&close)
    };
    assert_eq!(
        authority.complete_cleanup(forged, WorkCost::default()),
        Err(TicketRefusal::FrozenFactsMismatch)
    );
    let duplicate = ticket_copy(&close);
    let spent = WorkCost {
        cleanup_calls: 1,
        cleanup_bytes: 300,
        ..WorkCost::default()
    };
    authority.complete_cleanup(close, spent).unwrap();
    assert_eq!(
        authority.complete_cleanup(duplicate, spent),
        Err(TicketRefusal::UnknownOrRetired)
    );
    assert_eq!(authority.cleanup_faults(), CleanupFaults::default());
    // The next ticket carries what is left, and spending past it is overrun.
    let channel = authority
        .admit_cleanup(CleanupAction::CloseOwnedChannel)
        .unwrap();
    assert_eq!(channel.allowance.bytes, 700);
    authority
        .complete_cleanup(
            channel,
            WorkCost {
                cleanup_calls: 1,
                cleanup_bytes: 900,
                ..WorkCost::default()
            },
        )
        .unwrap();
    assert!(authority.overrun());
    assert!(authority.cleanup_faults().overrun);
    // Two messages are spent; a join needs no message, within its one task.
    assert!(
        authority
            .admit_cleanup(CleanupAction::CloseOwnedHandle)
            .is_err()
    );
    let join = authority
        .admit_cleanup(CleanupAction::JoinOwnedTask)
        .unwrap();
    assert_eq!((join.allowance.calls, join.allowance.tasks), (0, 1));
    authority
        .complete_cleanup(join, WorkCost::default())
        .unwrap();
    assert!(
        authority
            .admit_cleanup(CleanupAction::JoinOwnedTask)
            .is_err()
    );
}

#[test]
fn a_stopper_stops_a_capture_of_any_transport() {
    let control = CaptureControl::new(FakeStop::default());
    let stop = control.stopper();
    stop(StopReason::Revoked);
    stop(StopReason::Cancelled);
    assert_eq!(control.reason(), Some(StopReason::Revoked));
    assert!(control.stop_handle().is_stopped());
}

// --- Sealing (ADR-0242 items 4 and 5) ---

struct SealCase {
    protocol: CaptureProtocol,
    admitted: CaptureObservation,
    compare: bool,
    content: Vec<u8>,
    after: CaptureObservation,
    checks: CaptureChecks,
    data_connections: u32,
    debit: bool,
    listed: Option<ListedFacts>,
}

impl SealCase {
    fn sftp(content: &[u8]) -> Self {
        Self {
            protocol: CaptureProtocol::Sftp,
            admitted: exact(content.len() as u64),
            compare: true,
            content: content.to_vec(),
            after: exact(content.len() as u64),
            checks: CaptureChecks::required(CaptureProtocol::Sftp),
            data_connections: 0,
            debit: true,
            listed: None,
        }
    }

    fn ftps(content: &[u8]) -> Self {
        Self {
            protocol: CaptureProtocol::Ftps,
            compare: false,
            checks: CaptureChecks::required(CaptureProtocol::Ftps),
            data_connections: 1,
            ..Self::sftp(content)
        }
    }

    async fn seal(self) -> Result<CapturedCopy, CaptureFailure> {
        let request = test_request(self.protocol, b"a.parquet", test_limits(), self.listed);
        let authority =
            CaptureAuthority::new(&request, test_clock(), CountedAttempts::new(4)).unwrap();
        if self.debit {
            authority.admit_connection_attempt().unwrap();
            for _ in 0..self.data_connections {
                authority.admit_data_connection().unwrap();
            }
        }
        let mut admission = CaptureAdmission::in_memory(&request, None);
        if self.compare {
            admission.check(&self.admitted).unwrap();
        }
        let mut sink = admission.admit(&self.admitted).unwrap();
        if !self.content.is_empty() {
            sink.write_at(0, &self.content).await.unwrap();
        }
        let transferred = CaptureTransferred {
            sink,
            after: self.after,
            checks: self.checks,
            counters: CaptureCounters {
                requests: 3,
                short_reads: 1,
            },
        };
        seal(&request, transferred, &authority, 5).await
    }
}

#[tokio::test]
async fn a_sealed_copy_carries_a_bounded_observational_witness() {
    let content = pattern(100);
    let copy = SealCase::sftp(&content).seal().await.unwrap();
    assert_eq!(copy.content.bytes(), content);
    let witness = &copy.witness;
    assert_eq!(witness.protocol(), CaptureProtocol::Sftp);
    assert_eq!(witness.endpoint(), "sftp://files.example:2222");
    assert_eq!(witness.target().locator(), b"/data/a.parquet");
    assert_eq!(witness.before(), &exact(100).facts());
    assert_eq!(witness.before().kind, ObservedKind::RegularFile);
    assert_eq!(witness.before().size.map(|size| size.bytes), Some(100));
    assert_eq!(witness.before().modified, Some(modified(1_793_000_000)));
    assert_eq!(witness.after(), witness.before());
    assert_eq!(witness.unique(), UniqueCheck::NotOffered);
    assert_eq!(witness.length(), 100);
    assert_eq!(witness.basis(), LengthBasis::Exact);
    assert_eq!(witness.sha256(), &sha(&content));
    assert_eq!(
        witness.revision(),
        format!("sha256:{}", hex::encode(sha(&content)))
    );
    assert_eq!(witness.started_at_unix_ms(), 5);
    assert!(witness.finished_at_unix_ms() >= witness.started_at_unix_ms());
    assert_eq!(
        witness.checks(),
        CaptureChecks::required(CaptureProtocol::Sftp)
    );
    assert_eq!(witness.counters().requests, 3);
    assert_eq!(witness.counters().short_reads, 1);
    assert_eq!(witness.revalidations(), 0);
    assert_eq!(witness.data_connections(), 0);
    assert_eq!(witness.listing(), ListingComparison::NotListed);
}

#[tokio::test]
async fn sealing_refuses_a_missing_attempt_check_or_data_connection() {
    let content = pattern(10);
    let failure = |case: SealCase| async move { case.seal().await.unwrap_err() };

    let unpaid = failure(SealCase {
        debit: false,
        ..SealCase::sftp(&content)
    })
    .await;
    assert_eq!(unpaid.code(), CaptureFailureCode::Protocol);
    assert_eq!(
        unpaid.detail(),
        CaptureDetail::Authority(AuthorityRefusal::AttemptMissing)
    );

    for protocol in [CaptureProtocol::Sftp, CaptureProtocol::Ftps] {
        for check in CaptureChecks::required(protocol).iter() {
            let claimed = CaptureChecks::required(protocol)
                .iter()
                .filter(|claimed| *claimed != check)
                .fold(CaptureChecks::default(), CaptureChecks::with);
            let base = match protocol {
                CaptureProtocol::Sftp => SealCase::sftp(&content),
                CaptureProtocol::Ftps => SealCase::ftps(&content),
            };
            let refused = failure(SealCase {
                checks: claimed,
                ..base
            })
            .await;
            assert_eq!(refused.detail(), CaptureDetail::MissingCheck(check));
        }
    }

    // SFTP's HandleBefore is also the kernel's: the admitted observation
    // must have been compared with a checked one.
    let unchecked = failure(SealCase {
        compare: false,
        ..SealCase::sftp(&content)
    })
    .await;
    assert_eq!(
        unchecked.detail(),
        CaptureDetail::MissingCheck(CaptureCheck::HandleBefore)
    );

    // The authority counts FTPS's one data connection; none is a fault.
    let no_data = failure(SealCase {
        data_connections: 0,
        ..SealCase::ftps(&content)
    })
    .await;
    assert_eq!(no_data.detail(), CaptureDetail::DataConnections);
    let ftps = SealCase::ftps(&content).seal().await.unwrap();
    assert_eq!(ftps.witness.data_connections(), 1);
}

#[tokio::test]
async fn sealing_refuses_a_changed_or_incomplete_source() {
    let content = pattern(10);
    let changed = SealCase {
        after: CaptureObservation {
            modified: Some(modified(1_793_000_009)),
            ..exact(10)
        },
        ..SealCase::sftp(&content)
    }
    .seal()
    .await
    .unwrap_err();
    assert_eq!(changed.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        changed.detail(),
        CaptureDetail::Changed(ObservedField::Modified)
    );

    let incomplete = SealCase {
        admitted: exact(20),
        after: exact(20),
        ..SealCase::sftp(&content)
    }
    .seal()
    .await
    .unwrap_err();
    assert_eq!(incomplete.code(), CaptureFailureCode::Incomplete);
}

#[tokio::test]
async fn the_witness_records_unique_and_listing_comparisons_without_values() {
    let content = pattern(10);
    let unique = CaptureObservation {
        unique: Some(ObservedUnique::new(b"801g2")),
        ..exact(10)
    };
    let copy = SealCase {
        admitted: unique.clone(),
        after: unique,
        ..SealCase::ftps(&content)
    }
    .seal()
    .await
    .unwrap();
    assert_eq!(copy.witness.unique(), UniqueCheck::Matched);
    assert_eq!(copy.witness.endpoint(), "ftps://files.example:2222");
    let printed = format!("{copy:?}");
    assert!(!printed.contains("801g2"), "{printed}");

    for (listed, expected) in [
        (
            ListedFacts {
                size: Some(10),
                modified: Some(modified(1_793_000_000)),
            },
            ListingComparison::Matched,
        ),
        (
            ListedFacts {
                size: Some(10),
                modified: None,
            },
            ListingComparison::Matched,
        ),
        // T9: a row without facts compares nothing.
        (
            ListedFacts {
                size: None,
                modified: None,
            },
            ListingComparison::NotListed,
        ),
        (
            ListedFacts {
                size: Some(11),
                modified: Some(modified(1_793_000_000)),
            },
            ListingComparison::Differed,
        ),
        (
            ListedFacts {
                size: Some(10),
                modified: Some(modified(1_792_999_999)),
            },
            ListingComparison::Differed,
        ),
    ] {
        let copy = SealCase {
            listed: Some(listed),
            ..SealCase::sftp(&content)
        }
        .seal()
        .await
        .unwrap();
        assert_eq!(copy.witness.listing(), expected);
    }
}

#[test]
fn check_sets_name_each_protocols_required_checks() {
    let mut claimed = CaptureChecks::default();
    claimed.insert(CaptureCheck::NameBefore);
    assert!(claimed.contains(CaptureCheck::NameBefore));
    assert_eq!(
        claimed.first_missing(CaptureChecks::required(CaptureProtocol::Ftps)),
        Some(CaptureCheck::BinaryType)
    );
    let sftp = CaptureChecks::required(CaptureProtocol::Sftp);
    assert!(sftp.contains(CaptureCheck::PeriodicHandle));
    assert!(!sftp.contains(CaptureCheck::SizeWhenOffered));
    let ftps = CaptureChecks::required(CaptureProtocol::Ftps);
    assert!(ftps.contains(CaptureCheck::SizeWhenOffered));
    assert!(!ftps.contains(CaptureCheck::PeriodicHandle));
    assert_eq!(format!("{sftp:?}").matches(',').count(), 6);
}

// --- The fake transport through the kernel ---

fn fake(protocol: CaptureProtocol, remote: FakeRemote, script: FakeScript) -> FakeTransport {
    FakeTransport::new(protocol, remote, script)
}

fn request_for(protocol: CaptureProtocol) -> CaptureRequest {
    test_request(protocol, b"a.parquet", test_limits(), None)
}

fn position(events: &[FakeEvent], wanted: &FakeEvent) -> usize {
    events
        .iter()
        .position(|event| event == wanted)
        .unwrap_or(usize::MAX)
}

fn finished_with(events: &[FakeEvent]) -> Option<CaptureEnd> {
    events.iter().rev().find_map(|event| match event {
        FakeEvent::Finished(end) => Some(*end),
        _ => None,
    })
}

#[tokio::test]
async fn an_sftp_capture_of_an_unchanged_file_seals_its_bytes() {
    let content = pattern(1_000);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            chunk: 64,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let outcome = harness.run(&transport).await;
    let copy = outcome.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(copy.witness.sha256(), &sha(&content));
    assert_eq!(copy.witness.length(), 1_000);
    assert_eq!(copy.witness.basis(), LengthBasis::Exact);
    // 16 READs of the file and the READ at `size`.
    assert_eq!(copy.witness.counters().requests, 17);
    assert_eq!(copy.witness.data_connections(), 0);
    assert_eq!(harness.attempts.used(), 1);
    assert!(matches!(
        outcome.settlement.resources,
        CaptureResources::Released
    ));
    assert!(!outcome.settlement.faults.any());
    assert_eq!(outcome.settlement.cost.cleanup_calls, 1);

    let events = transport.events();
    let admitted = position(
        &events,
        &FakeEvent::Admitted(LengthExpectation::Exact(1_000)),
    );
    assert!(position(&events, &FakeEvent::Attempted) < position(&events, &FakeEvent::Connected));
    assert!(position(&events, &FakeEvent::Checked) < admitted);
    let first_request = events
        .iter()
        .position(|event| matches!(event, FakeEvent::Requested { .. }))
        .unwrap();
    assert!(admitted < first_request);
    assert!(position(&events, &FakeEvent::RunReturned) < events.len() - 1);
    assert_eq!(finished_with(&events), Some(CaptureEnd::Completed));

    let reports = harness.progress.reports();
    assert_eq!(reports.first(), Some(&report(0, Some(1_000))));
    assert_eq!(reports.last(), Some(&report(1_000, Some(1_000))));
    assert!(
        reports
            .windows(2)
            .all(|pair| pair[0].copied < pair[1].copied)
    );
}

#[tokio::test]
async fn reordered_and_short_replies_still_hash_in_offset_order() {
    let content = pattern(1_000);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            chunk: 50,
            window: 8,
            reverse: true,
            short_reads: vec![(100, 7), (350, 1), (600, 49)],
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let copy = harness.run(&transport).await.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(copy.witness.sha256(), &sha(&content));
    assert_eq!(copy.witness.counters().short_reads, 3);
    let reports = harness.progress.reports();
    assert!(
        reports
            .windows(2)
            .all(|pair| pair[0].copied < pair[1].copied)
    );
}

#[tokio::test]
async fn an_ftps_capture_streams_with_or_without_an_exact_size() {
    let content = pattern(700);
    let transport = fake(
        CaptureProtocol::Ftps,
        FakeRemote {
            unique: Some(vec![b'u'; 300]),
            ..FakeRemote::file(&content)
        },
        FakeScript {
            chunk: 256,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Ftps));
    let copy = harness.run(&transport).await.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(copy.witness.basis(), LengthBasis::Exact);
    assert_eq!(copy.witness.data_connections(), 1);
    // T7 end to end: a 300-byte unique is compared, not "not offered".
    assert_eq!(copy.witness.unique(), UniqueCheck::Matched);
    assert_eq!(
        copy.witness.checks(),
        CaptureChecks::required(CaptureProtocol::Ftps)
    );

    // Without SIZE the length rests on the authenticated stream end.
    let transport = fake(
        CaptureProtocol::Ftps,
        FakeRemote {
            size: FakeSize::Approximate,
            ..FakeRemote::file(&content)
        },
        FakeScript {
            chunk: 256,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Ftps));
    let copy = harness.run(&transport).await.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(copy.witness.basis(), LengthBasis::StreamEnd);
    assert_eq!(copy.witness.length(), 700);
    assert!(
        transport
            .events()
            .contains(&FakeEvent::Admitted(LengthExpectation::StreamEnd {
                advertised: Some(700)
            }))
    );
    assert!(
        harness
            .progress
            .reports()
            .iter()
            .all(|report| report.total.is_none())
    );
}

#[tokio::test]
async fn a_second_ftps_data_connection_is_refused() {
    let transport = fake(
        CaptureProtocol::Ftps,
        FakeRemote::file(&pattern(100)),
        FakeScript {
            extra_data_connection: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Ftps));
    let failure = harness.run(&transport).await.result.unwrap_err();
    assert_eq!(failure.code(), CaptureFailureCode::Protocol);
    assert_eq!(
        failure.detail(),
        CaptureDetail::Authority(AuthorityRefusal::DataConnection)
    );
    let events = transport.events();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == FakeEvent::DataConnection)
            .count(),
        1
    );
    assert_eq!(finished_with(&events), Some(CaptureEnd::Failed(failure)));
}

#[tokio::test]
async fn changes_during_a_capture_fail_without_a_copy() {
    let content = pattern(1_000);
    for protocol in [CaptureProtocol::Sftp, CaptureProtocol::Ftps] {
        for change in [
            FakeChange::Append(vec![9; 10]),
            FakeChange::Truncate(500),
            FakeChange::Rewrite {
                at: 900,
                bytes: vec![1; 10],
                restore_modified: false,
            },
            FakeChange::Touch,
        ] {
            let transport = fake(
                protocol,
                FakeRemote::file(&content),
                FakeScript {
                    chunk: 64,
                    change: Some((256, change.clone())),
                    ..FakeScript::default()
                },
            );
            let harness = Harness::new(&transport, request_for(protocol));
            let outcome = harness.run(&transport).await;
            let failure = outcome.result.unwrap_err();
            assert_eq!(
                failure.code(),
                CaptureFailureCode::SourceChanged,
                "{protocol:?} {change:?}"
            );
            assert!(matches!(
                outcome.settlement.resources,
                CaptureResources::Released
            ));
            // `finish` hears the failure the run ended with.
            assert_eq!(
                finished_with(&transport.events()),
                Some(CaptureEnd::Failed(failure))
            );
        }
    }
}

#[tokio::test]
async fn a_name_swapped_before_open_is_a_change() {
    // B-R5, kernel part: the handle's FSTAT differs from the name's LSTAT.
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(100)),
        FakeScript {
            change_before_open: Some(FakeChange::Touch),
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let failure = harness.run(&transport).await.result.unwrap_err();
    assert_eq!(failure.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        failure.detail(),
        CaptureDetail::Changed(ObservedField::Modified)
    );
    let events = transport.events();
    assert!(events.contains(&FakeEvent::Checked));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, FakeEvent::Admitted(_) | FakeEvent::Requested { .. }))
    );
}

#[tokio::test]
async fn a_same_size_rewrite_with_a_restored_mtime_is_only_observed() {
    // B-R4: no observation detects it. The copy is exactly the bytes
    // received, old before the rewrite and new after it, and the witness
    // claims nothing more.
    let original = pattern(1_000);
    let replacement: Vec<u8> = original.iter().map(|byte| byte ^ 0xff).collect();
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&original),
        FakeScript {
            chunk: 64,
            window: 1,
            change: Some((
                512,
                FakeChange::Rewrite {
                    at: 0,
                    bytes: replacement.clone(),
                    restore_modified: true,
                },
            )),
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let copy = harness.run(&transport).await.result.unwrap();
    let mut received = original[..512].to_vec();
    received.extend_from_slice(&replacement[512..]);
    assert_eq!(copy.content.bytes(), received);
    assert_eq!(copy.witness.sha256(), &sha(&received));
    assert_ne!(copy.witness.sha256(), &sha(&original));
    assert_ne!(copy.witness.sha256(), &sha(&replacement));
    assert_eq!(copy.witness.before(), copy.witness.after());
}

#[tokio::test]
async fn profile_refusals_come_before_any_data_byte() {
    let content = pattern(100);
    let small = CaptureLimits {
        max_bytes: 99,
        ..test_limits()
    };
    let cases = [
        (
            FakeRemote {
                kind: ObservedKind::Directory,
                ..FakeRemote::file(&content)
            },
            test_limits(),
            CaptureFailureCode::NotRegularFile,
        ),
        (
            FakeRemote {
                size: FakeSize::Missing,
                ..FakeRemote::file(&content)
            },
            test_limits(),
            CaptureFailureCode::SizeUnavailable,
        ),
        (
            FakeRemote::file(&content),
            small,
            CaptureFailureCode::TooLarge,
        ),
        (
            FakeRemote {
                modified: None,
                ..FakeRemote::file(&content)
            },
            test_limits(),
            CaptureFailureCode::WitnessUnavailable,
        ),
    ];
    for protocol in [CaptureProtocol::Sftp, CaptureProtocol::Ftps] {
        for (remote, limits, code) in cases.clone() {
            let transport = fake(protocol, remote, FakeScript::default());
            let harness = Harness::new(
                &transport,
                test_request(protocol, b"a.parquet", limits, None),
            );
            let outcome = harness.run(&transport).await;
            assert_eq!(outcome.result.unwrap_err().code(), code, "{protocol:?}");
            let events = transport.events();
            assert!(
                !events.iter().any(|event| matches!(
                    event,
                    FakeEvent::Admitted(_) | FakeEvent::Requested { .. }
                )),
                "{events:?}"
            );
            assert!(harness.progress.reports().is_empty());
            assert!(matches!(
                finished_with(&events),
                Some(CaptureEnd::Failed(failure)) if failure.code() == code
            ));
        }
    }
}

async fn stop_when_stalled(
    transport: &FakeTransport,
    control: &CaptureControl<FakeStop>,
    reason: StopReason,
) {
    while !transport.events().contains(&FakeEvent::Stalled) {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    control.request_stop(reason);
}

#[tokio::test]
async fn a_stop_ends_a_stalled_capture_under_its_reason() {
    let content = pattern(1_000);
    for (reason, code) in [
        (StopReason::Cancelled, CaptureFailureCode::Canceled),
        (StopReason::Revoked, CaptureFailureCode::Revoked),
        (StopReason::OwnerReleased, CaptureFailureCode::Canceled),
    ] {
        let transport = fake(
            CaptureProtocol::Sftp,
            FakeRemote::file(&content),
            FakeScript {
                chunk: 64,
                stall_after: Some(128),
                ..FakeScript::default()
            },
        );
        let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
        let (outcome, ()) = tokio::join!(
            harness.run(&transport),
            stop_when_stalled(&transport, &harness.control, reason)
        );
        assert_eq!(outcome.result.unwrap_err().code(), code);
        let events = transport.events();
        let stalled = position(&events, &FakeEvent::Stalled);
        assert!(
            !events[stalled..]
                .iter()
                .any(|event| matches!(event, FakeEvent::Requested { .. }))
        );
        assert!(matches!(
            finished_with(&events),
            Some(CaptureEnd::Failed(failure)) if failure.is_stop()
        ));
    }
}

/// A transport whose `prepare` succeeds while a cancel arrives (as during a
/// vault read).
struct StopDuringPrepare {
    inner: FakeTransport,
    control: Mutex<Option<CaptureControl<FakeStop>>>,
}

impl CaptureTransport for StopDuringPrepare {
    type Stop = FakeStop;
    type Capture = FakeCapture;

    fn protocol(&self) -> CaptureProtocol {
        self.inner.protocol()
    }

    fn new_stop_handle(&self, capture: OperationId) -> FakeStop {
        self.inner.new_stop_handle(capture)
    }

    async fn prepare(
        &self,
        request: CaptureRequest,
        stop: FakeStop,
        authority: Arc<CaptureAuthority>,
    ) -> Result<FakeCapture, CaptureFailure> {
        let prepared = self.inner.prepare(request, stop, authority).await;
        let control = self
            .control
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(control) = control {
            control.request_stop(StopReason::Cancelled);
        }
        prepared
    }
}

#[tokio::test]
async fn a_stop_during_prepare_debits_no_connection_attempt() {
    // T1 (P1-2): the run is skipped, `finish` still settles once.
    let transport = StopDuringPrepare {
        inner: fake(
            CaptureProtocol::Sftp,
            FakeRemote::file(&pattern(10)),
            FakeScript::default(),
        ),
        control: Mutex::new(None),
    };
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    *transport
        .control
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(harness.control.clone());
    let outcome = harness.run(&transport).await;
    assert_eq!(
        outcome.result.unwrap_err().code(),
        CaptureFailureCode::Canceled
    );
    assert_eq!(harness.attempts.used(), 0);
    let events = transport.inner.events();
    assert!(!events.contains(&FakeEvent::Attempted));
    assert!(!events.contains(&FakeEvent::RunReturned));
    assert!(matches!(
        finished_with(&events),
        Some(CaptureEnd::Failed(failure)) if failure.code() == CaptureFailureCode::Canceled
    ));
}

/// A transport whose `prepare` waits until stopped (a Binding permit or a
/// slow vault read).
struct WaitingPrepare(FakeTransport);

impl CaptureTransport for WaitingPrepare {
    type Stop = FakeStop;
    type Capture = FakeCapture;

    fn protocol(&self) -> CaptureProtocol {
        self.0.protocol()
    }

    fn new_stop_handle(&self, capture: OperationId) -> FakeStop {
        self.0.new_stop_handle(capture)
    }

    async fn prepare(
        &self,
        _request: CaptureRequest,
        stop: FakeStop,
        _authority: Arc<CaptureAuthority>,
    ) -> Result<FakeCapture, CaptureFailure> {
        stop.stopped().await;
        Err(CaptureFailure::stopped(StopReason::Cancelled))
    }
}

#[tokio::test]
async fn the_wall_also_bounds_prepare() {
    // T3 (P2-1).
    let limits = CaptureLimits {
        wall: Duration::from_millis(100),
        connect: Duration::from_millis(100),
        ..test_limits()
    };
    let transport = WaitingPrepare(fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(4)),
        FakeScript::default(),
    ));
    let harness = Harness::new(
        &transport,
        test_request(CaptureProtocol::Sftp, b"a.parquet", limits, None),
    );
    let outcome = tokio::time::timeout(Duration::from_secs(5), harness.run(&transport))
        .await
        .expect("capture must not outlive its wall inside prepare");
    assert_eq!(
        outcome.result.unwrap_err().code(),
        CaptureFailureCode::Deadline
    );
    assert_eq!(harness.control.reason(), Some(StopReason::Deadline));
}

#[tokio::test]
async fn the_wall_stops_a_run_and_the_kernel_waits_for_it_to_return() {
    let limits = CaptureLimits {
        wall: Duration::from_millis(100),
        connect: Duration::from_millis(100),
        ..test_limits()
    };
    let linger = Duration::from_millis(150);
    let transport = fake(
        CaptureProtocol::Ftps,
        FakeRemote::file(&pattern(100)),
        FakeScript {
            stall_after: Some(0),
            linger_after_stop: Some(linger),
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(
        &transport,
        test_request(CaptureProtocol::Ftps, b"a.parquet", limits, None),
    );
    let started = std::time::Instant::now();
    let outcome = harness.run(&transport).await;
    assert!(started.elapsed() >= linger);
    assert_eq!(
        outcome.result.unwrap_err().code(),
        CaptureFailureCode::Deadline
    );
    assert_eq!(harness.control.reason(), Some(StopReason::Deadline));
    // The run returned on its own before `finish`: it was never dropped.
    let events = transport.events();
    let returned = position(&events, &FakeEvent::RunReturned);
    assert!(position(&events, &FakeEvent::Stalled) < returned);
    assert!(returned < events.len() - 1);
    assert!(matches!(events.last(), Some(FakeEvent::Finished(_))));
}

#[tokio::test]
async fn the_kernel_anchors_cleanup_at_the_end_of_the_run() {
    let clock = ManualClock::at(1_000);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(100)),
        FakeScript::default(),
    );
    let harness = Harness::with_clock(
        &transport,
        request_for(CaptureProtocol::Sftp),
        Arc::clone(&clock) as Arc<dyn BrowserClock>,
    );
    assert!(harness.run(&transport).await.result.is_ok());
    let grace = u64::try_from(test_limits().cleanup.grace.as_millis()).unwrap();
    assert_eq!(harness.authority.cleanup_deadline(), Tick(1_000 + grace));
}

#[tokio::test]
async fn a_completion_after_a_stop_is_refused() {
    let content = pattern(1_000);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            chunk: 64,
            ignore_stop: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let control = harness.control.clone();
    harness.progress.on_report(move |report| {
        if report.copied == 1_000 {
            control.request_stop(StopReason::Revoked);
        }
    });
    let outcome = harness.run(&transport).await;
    assert_eq!(
        outcome.result.unwrap_err().code(),
        CaptureFailureCode::Revoked
    );
    // The transport itself completed; its late result was not sealed.
    assert_eq!(
        finished_with(&transport.events()),
        Some(CaptureEnd::Completed)
    );
}

#[tokio::test]
async fn a_used_up_attempt_budget_refuses_before_connecting() {
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(10)),
        FakeScript::default(),
    );
    let harness = Harness::with_attempts(
        &transport,
        request_for(CaptureProtocol::Sftp),
        CountedAttempts::new(0),
    );
    let outcome = harness.run(&transport).await;
    let failure = outcome.result.unwrap_err();
    assert_eq!(failure.code(), CaptureFailureCode::ConnectionAttemptLimit);
    assert_eq!(
        transport.events(),
        vec![
            FakeEvent::Prepared,
            FakeEvent::RunReturned,
            FakeEvent::Finished(CaptureEnd::Failed(failure)),
        ]
    );
}

#[tokio::test]
async fn a_transport_that_skips_an_attempt_or_a_check_is_never_sealed() {
    let content = pattern(100);
    let skipped = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            skip_attempt: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&skipped, request_for(CaptureProtocol::Sftp));
    let refused = harness.run(&skipped).await.result.unwrap_err();
    assert_eq!(
        refused.detail(),
        CaptureDetail::Authority(AuthorityRefusal::AttemptMissing)
    );

    let unchecked = fake(
        CaptureProtocol::Ftps,
        FakeRemote::file(&content),
        FakeScript {
            omit_check: Some(CaptureCheck::AuthenticatedStreamEnd),
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&unchecked, request_for(CaptureProtocol::Ftps));
    let refused = harness.run(&unchecked).await.result.unwrap_err();
    assert_eq!(
        refused.detail(),
        CaptureDetail::MissingCheck(CaptureCheck::AuthenticatedStreamEnd)
    );

    let unnamed = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            skip_name_check: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&unnamed, request_for(CaptureProtocol::Sftp));
    let refused = harness.run(&unnamed).await.result.unwrap_err();
    assert_eq!(
        refused.detail(),
        CaptureDetail::MissingCheck(CaptureCheck::HandleBefore)
    );
}

#[tokio::test]
async fn refusals_before_the_run_prepare_and_connect_nothing() {
    let content = pattern(10);
    let vault = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            prepare_failure: Some(CaptureFailure::from_sftp_acquisition(
                SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Locked),
            )),
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&vault, request_for(CaptureProtocol::Sftp));
    let outcome = harness.run(&vault).await;
    assert_eq!(
        outcome.result.unwrap_err().code(),
        CaptureFailureCode::CredentialUnavailable
    );
    assert!(vault.events().is_empty());
    assert_eq!(harness.attempts.used(), 0);
    assert!(matches!(
        outcome.settlement.resources,
        CaptureResources::Released
    ));

    let stopped = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript::default(),
    );
    let harness = Harness::new(&stopped, request_for(CaptureProtocol::Sftp));
    harness.control.request_stop(StopReason::Cancelled);
    assert_eq!(
        harness.run(&stopped).await.result.unwrap_err().code(),
        CaptureFailureCode::Canceled
    );
    assert!(stopped.events().is_empty());
}

#[tokio::test]
async fn parts_of_another_capture_are_an_internal_fault() {
    let content = pattern(10);
    let mismatch = || CaptureDetail::Request(RequestRefusal::Mismatch);

    // A transport of the other protocol.
    let ftps = fake(
        CaptureProtocol::Ftps,
        FakeRemote::file(&content),
        FakeScript::default(),
    );
    let harness = Harness::new(&ftps, request_for(CaptureProtocol::Sftp));
    let refused = harness.run(&ftps).await.result.unwrap_err();
    assert_eq!(refused.code(), CaptureFailureCode::Protocol);
    assert_eq!(refused.detail(), mismatch());
    assert!(ftps.events().is_empty());

    // An admission derived from another request.
    let sftp = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript::default(),
    );
    let harness = Harness::new(&sftp, request_for(CaptureProtocol::Sftp));
    let other = harness.request.renewed(OperationId(99), None);
    let outcome = capture(
        &sftp,
        harness.request.clone(),
        harness.control.clone(),
        Arc::clone(&harness.authority),
        CaptureAdmission::in_memory(&other, None),
    )
    .await;
    assert_eq!(outcome.result.unwrap_err().detail(), mismatch());

    // An authority already bound to another capture's stop control.
    assert!(harness.authority.attach_stop(harness.control.signal()));
    let outcome = capture(
        &sftp,
        harness.request.clone(),
        CaptureControl::new(FakeStop::default()),
        Arc::clone(&harness.authority),
        CaptureAdmission::in_memory(&harness.request, None),
    )
    .await;
    assert_eq!(outcome.result.unwrap_err().detail(), mismatch());
    assert!(sftp.events().is_empty());
}

#[tokio::test]
async fn unexited_cleanup_stays_paid_until_it_exits() {
    let content = pattern(100);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript {
            quarantine: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let outcome = harness.run(&transport).await;
    // The copy itself is complete; only the connection's work is unexited.
    assert_eq!(outcome.result.unwrap().content.bytes(), content);
    assert!(matches!(
        outcome.settlement.resources,
        CaptureResources::Quarantined(_)
    ));
    assert_eq!(outcome.settlement.live().tasks, 1);
    transport.release_quarantined();
    assert_eq!(outcome.settlement.live().tasks, 0);
}

#[tokio::test]
async fn an_overrun_or_a_lost_ticket_is_never_settled_as_released() {
    // T5 (P2-3).
    let overrun = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(10)),
        FakeScript {
            overspend_cleanup: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&overrun, request_for(CaptureProtocol::Sftp));
    let outcome = harness.run(&overrun).await;
    assert!(harness.authority.overrun());
    assert!(outcome.settlement.faults.overrun);
    assert!(matches!(
        outcome.settlement.resources,
        CaptureResources::Quarantined(_)
    ));

    let lost = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(10)),
        FakeScript {
            drop_cleanup_ticket: true,
            ..FakeScript::default()
        },
    );
    let harness = Harness::new(&lost, request_for(CaptureProtocol::Sftp));
    let outcome = harness.run(&lost).await;
    assert_eq!(outcome.settlement.faults.unfinished_tickets, 1);
    assert!(matches!(
        outcome.settlement.resources,
        CaptureResources::Quarantined(_)
    ));
    // Nobody can complete the lost ticket: its step stays paid.
    assert_eq!(outcome.settlement.live().tasks, 1);
}

#[tokio::test]
async fn a_renewed_request_captures_again_under_a_new_id() {
    let content = pattern(100);
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&content),
        FakeScript::default(),
    );
    let first = request_for(CaptureProtocol::Sftp);
    let again = first.renewed(OperationId(8), None);
    let harness = Harness::new(&transport, again);
    let copy = harness.run(&transport).await.result.unwrap();
    assert_eq!(copy.content.bytes(), content);
    assert_eq!(transport.remote().content, content);
}

#[test]
fn the_capture_future_is_send() {
    // T6: WP12f spawns it on a multi-threaded runtime.
    fn assert_send<T: Send>(_: &T) {}
    let transport = fake(
        CaptureProtocol::Sftp,
        FakeRemote::file(&pattern(4)),
        FakeScript::default(),
    );
    let harness = Harness::new(&transport, request_for(CaptureProtocol::Sftp));
    let future = harness.run(&transport);
    assert_send(&future);
}
