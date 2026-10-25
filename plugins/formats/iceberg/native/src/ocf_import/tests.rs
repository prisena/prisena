//! Actual native bridge refusal/order tests. Source and working permits use one
//! real CaptureRuntime. No official constructor quota or success authority is
//! supplied here: every official reservation deliberately refuses.
use super::*;
use apache_avro::{Codec, Writer};
use prisena_capture::{CaptureLimits, CaptureReservation, CaptureRuntime, ResourceDelta};
use std::alloc::Layout;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug)]
struct Stop {
    reason: &'static str,
    identity: Arc<()>,
}
impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason)
    }
}
impl std::error::Error for Stop {}
struct Current {
    runtime: CaptureRuntime,
    identity: Arc<()>,
    requests: Vec<u64>,
    constructors: Vec<Constructor>,
    official_calls: usize,
    refuse_first: bool,
}
impl Current {
    fn new() -> Self {
        Self {
            runtime: CaptureRuntime::new(
                "iceberg-native-refusal-test-v1",
                CaptureLimits {
                    retained_bytes: 1024 * 1024,
                    accounted_high_water_bytes: 128 * 1024 * 1024,
                    metadata_source_read_bytes: 1024 * 1024,
                    witnessed_subjects: 1,
                    provider_paths: 1,
                    opaque_handles: 1,
                    deadline_millis: 60_000,
                    max_blocking_tasks: 1,
                    max_open_subjects: 1,
                },
            )
            .unwrap(),
            identity: Arc::new(()),
            requests: Vec::new(),
            constructors: Vec::new(),
            official_calls: 0,
            refuse_first: false,
        }
    }
    fn stop(&self, reason: &'static str) -> Stop {
        Stop {
            reason,
            identity: self.identity.clone(),
        }
    }
    fn alive(&self) -> CompleteCheck<Stop> {
        let runtime = self.runtime.clone();
        let identity = self.identity.clone();
        Arc::new(move || {
            runtime.check_live().map_err(|_| Stop {
                reason: "original current stopped",
                identity: identity.clone(),
            })
        })
    }
}
impl CompleteControl for Current {
    type Error = Stop;
    type Permit = CaptureReservation;
    fn checkpoint(&mut self) -> Result<(), Stop> {
        self.runtime
            .check_live()
            .map_err(|_| self.stop("original current stopped"))
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Stop> {
        self.requests.push(bytes);
        if self.refuse_first && self.requests.len() == 1 {
            return Err(self.stop("original wrapper refused"));
        }
        self.runtime
            .reserve(ResourceDelta::default().working_bytes(bytes))
            .map_err(|_| self.stop("original working refused"))
    }
}
impl Control for Current {
    fn reserve_official(&mut self, input: OfficialInput<'_>) -> Result<Self::Permit, Stop> {
        // Inspect the actual borrowed Header; no caller-fabricated dimensions
        // or fixture budget is accepted as a production constructor bound.
        let OfficialInput::Ocf {
            header,
            kind: ImportKind::ManifestList,
        } = input
        else {
            panic!("only actual list Header expected")
        };
        assert!(!header.writer_schema.is_empty());
        self.official_calls += 1;
        Err(self.stop("original official refused"))
    }
    fn constructor(&mut self, point: Constructor) {
        self.constructors.push(point);
    }
}
struct SourceOwner {
    bytes: Arc<[u8]>,
    _permit: CaptureReservation,
    dropped: Arc<AtomicUsize>,
}
impl Drop for SourceOwner {
    fn drop(&mut self) {
        assert_eq!(
            Arc::strong_count(&self.bytes),
            1,
            "external source aliases must drain first"
        );
        self.dropped.fetch_add(1, Ordering::SeqCst);
    }
}
fn source(current: &Current, bytes: &[u8]) -> (Arc<[u8]>, SourceOwner, Arc<AtomicUsize>) {
    let layout = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<u8>(bytes.len()).unwrap())
        .unwrap()
        .0
        .pad_to_align();
    let permit = current
        .runtime
        .reserve(ResourceDelta::default().working_bytes(layout.size() as u64))
        .unwrap();
    let bytes: Arc<[u8]> = Arc::from(bytes);
    let dropped = Arc::new(AtomicUsize::new(0));
    let owner = SourceOwner {
        bytes: bytes.clone(),
        _permit: permit,
        dropped: dropped.clone(),
    };
    (bytes, owner, dropped)
}
fn empty_records(rows: usize, block_each: bool) -> Vec<u8> {
    let schema = Schema::parse_str(r#"{"type":"record","name":"empty","fields":[]}"#).unwrap();
    let mut writer = Writer::with_codec(&schema, Vec::new(), Codec::Null).unwrap();
    for _ in 0..rows {
        writer.append(Value::Record(Vec::new())).unwrap();
        if block_each {
            writer.flush().unwrap();
        }
    }
    writer.into_inner().unwrap()
}
fn list(
    current: &mut Current,
    bytes: &[u8],
) -> (
    Failure<Stop, CaptureReservation, SourceOwner>,
    Arc<AtomicUsize>,
) {
    let (bytes, owner, dropped) = source(current, bytes);
    let alive = current.alive();
    let failure = manifest_list(
        bytes,
        owner,
        CompleteCodec::Null,
        current,
        alive,
        FormatVersion::V2,
    )
    .unwrap_err();
    (failure, dropped)
}
#[test]
fn official_refusal_precedes_every_real_apache_and_iceberg_constructor() {
    let mut current = Current::new();
    let (failure, source_dropped) = list(&mut current, &empty_records(1, false));
    assert_eq!(current.official_calls, 1);
    assert!(current.constructors.is_empty());
    let Some(complete) = failure.complete() else {
        panic!("owning Complete failure expected")
    };
    let CompleteCause::Resource(error) = complete.cause() else {
        panic!("original resource error expected")
    };
    assert_eq!(error.reason, "original official refused");
    assert!(Arc::ptr_eq(&error.identity, &current.identity));
    assert!(failure.partial_values().is_empty());
    assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
    assert!(current.runtime.progress().working_bytes > 0);
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
    assert_eq!(current.runtime.progress().outstanding_reservations, 0);
}
#[test]
fn actual_list_row_ceiling_refuses_before_official_payment_or_construction() {
    let mut current = Current::new();
    let (failure, _) = list(
        &mut current,
        &empty_records(MAX_MANIFEST_LIST_ROWS + 1, false),
    );
    assert_eq!(current.official_calls, 0);
    assert!(current.constructors.is_empty());
    assert!(matches!(
        failure.semantic(),
        Some(Semantic::Shape(ShapeError::Range))
    ));
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}
#[test]
fn tiny_physical_blocks_each_receive_an_actual_batch_permit_slot() {
    let mut current = Current::new();
    let blocks = MAX_MANIFEST_LIST_ROWS;
    let (failure, _) = list(&mut current, &empty_records(blocks, true));
    // Header requests this exact native Permit Vec before official admission.
    // 128 one-record blocks require 128 slots, whereas ceil(total/64) is only2.
    let slots = values::array_layout::<CaptureReservation>(blocks + 2).unwrap() as u64;
    assert!(current.requests.contains(&slots));
    assert_eq!(current.official_calls, 1);
    assert!(current.constructors.is_empty());
    drop(failure);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}
#[test]
fn wrapper_refusal_keeps_source_and_original_error_together_until_last_drop() {
    let mut current = Current::new();
    current.refuse_first = true;
    let (failure, source_dropped) = list(&mut current, &empty_records(1, false));
    assert_eq!(source_dropped.load(Ordering::SeqCst), 0);
    assert_eq!(current.official_calls, 0);
    let FailureKind::BeforeCapture { cause, .. } = &failure.inner else {
        panic!("pre-capture refusal expected")
    };
    assert!(Arc::ptr_eq(&cause.identity, &current.identity));
    assert_eq!(cause.reason, "original wrapper refused");
    assert!(current.runtime.progress().working_bytes > 0);
    drop(failure);
    assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
    assert_eq!(current.runtime.progress().working_bytes, 0);
}
