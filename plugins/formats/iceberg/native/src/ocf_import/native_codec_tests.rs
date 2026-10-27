//! Same original-control invoice/owning-error path for both stored codecs.
//! Fixtures, oracle and fixed trace capacity are caller-owned setup. This is
//! not cold bootstrap, source/Job authority or a total-C allocation observation.
use super::*;
use crate::source_control::{OriginalCaptureControl, SourceControlFailure};
use prisena_ocf::complete::CompleteControl;
struct Trace {
    original: OriginalCaptureControl,
    events: Vec<Constructor>,
    stop_at_normalize: bool,
}
impl CompleteControl for Trace {
    type Error = SourceControlFailure;
    type Permit = CaptureReservation;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.original.checkpoint()
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        self.original.reserve_working(bytes)
    }
}
impl Control for Trace {
    fn reserve_official(&mut self, input: OfficialInput<'_>) -> Result<Self::Permit, Self::Error> {
        self.original.reserve_official(input)
    }
    fn constructor(&mut self, point: Constructor) {
        assert!(self.events.len() < self.events.capacity());
        self.events.push(point);
        if self.stop_at_normalize && matches!(point, Constructor::Normalize) {
            let _ = self.original.runtime().request_cancel();
        }
    }
}
fn run(codec: Codec, stop: bool) {
    let fixture = fixtures::list_fixture(FormatVersion::V2, true, codec);
    let oracle = ManifestList::parse_with_version(&fixture.bytes, FormatVersion::V2).unwrap();
    let dropped = Arc::new(AtomicUsize::new(0));
    let events = Vec::with_capacity(64); // caller-paid instrumentation, no native grant
    let runtime = exact_source_quote_runtime(32 * 1024 * 1024); // unchanged normal operational W ceiling
    let layout = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::array::<u8>(fixture.bytes.len()).unwrap())
        .unwrap()
        .0
        .pad_to_align();
    let source_payment = runtime
        .reserve(ResourceDelta::default().working_bytes(layout.size() as u64))
        .unwrap();
    let bytes: Arc<[u8]> = Arc::from(fixture.bytes.as_slice());
    let owner = SourceOwner {
        bytes: bytes.clone(),
        _permit: source_payment,
        dropped: dropped.clone(),
    };
    let check = {
        let runtime = runtime.clone();
        move || runtime.check_live().map_err(SourceControlFailure::Runtime)
    };
    let alive_layout = Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::for_value(&check))
        .unwrap()
        .0
        .pad_to_align();
    let alive_payment = runtime
        .reserve(ResourceDelta::default().working_bytes(alive_layout.size() as u64))
        .unwrap();
    let alive: prisena_ocf::complete::CompleteCheck<SourceControlFailure> = Arc::new(check);
    let mut control = Trace {
        original: OriginalCaptureControl::fixture(runtime.clone()),
        events,
        stop_at_normalize: stop,
    };
    let result = manifest_list(
        bytes,
        owner,
        CompleteCodec::NativeZlibRsDeflateV1,
        &mut control,
        alive.clone(),
        FormatVersion::V2,
    );
    assert!(
        control
            .events
            .iter()
            .any(|point| matches!(point, Constructor::WriterSchema))
    );
    assert!(
        control
            .events
            .iter()
            .any(|point| matches!(point, Constructor::ValueBatch(_)))
    );
    assert!(
        control
            .events
            .iter()
            .any(|point| matches!(point, Constructor::Normalize))
    );
    assert_eq!(
        dropped.load(Ordering::SeqCst),
        1,
        "original stored source aliases drained"
    );
    if stop {
        let failure = match result {
            Err(failure) => failure,
            Ok(_) => panic!("actual original cancel must refuse"),
        };
        assert!(runtime.progress().working_bytes > alive_layout.size() as u64);
        assert!(matches!(
            failure.semantic(),
            Some(Semantic::Current(SourceControlFailure::Runtime(
                prisena_capture::CaptureFailure::Canceled
            )))
        ));
        assert!(!failure.partial_values().is_empty());
        drop(failure);
    } else {
        let owned = result.unwrap();
        assert_eq!(owned.get(), &oracle);
        assert!(runtime.progress().working_bytes > alive_layout.size() as u64);
        drop(owned);
    }
    assert_eq!(runtime.progress().working_bytes, alive_layout.size() as u64);
    drop(alive);
    drop(alive_payment);
    drop(control);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(runtime.progress().outstanding_reservations, 0);
}
#[test]
fn native_null_and_raw_deflate_schema_values_and_normalization_use_actual_original_control() {
    for codec in [Codec::Null, Codec::Deflate(Default::default())] {
        run(codec, false);
    }
}
#[test]
fn native_null_and_raw_deflate_actual_cancel_owns_partial_values_until_failure_drop() {
    for codec in [Codec::Null, Codec::Deflate(Default::default())] {
        run(codec, true);
    }
}
