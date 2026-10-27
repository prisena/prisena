//! Real existing constructor mutex held across original-input invalidation.
//! No sleeps, forged Job, dummy normalizer or production observer seam.
use super::*;
use crate::source_control::{OriginalCaptureControl, SourceControlFailure};
use prisena_format_worker_runtime::AdapterFailure;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

struct AtNormalize {
    original: OriginalCaptureControl,
    reached: SyncSender<()>,
    proceed: Receiver<()>,
    phase: Arc<AtomicBool>,
}
impl CompleteControl for AtNormalize {
    type Error = SourceControlFailure;
    type Permit = CaptureReservation;
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.original.checkpoint()
    }
    fn reserve_working(&mut self, bytes: u64) -> Result<Self::Permit, Self::Error> {
        self.original.reserve_working(bytes)
    }
}
impl Control for AtNormalize {
    fn reserve_official(&mut self, input: OfficialInput<'_>) -> Result<Self::Permit, Self::Error> {
        self.original.reserve_official(input)
    }
    fn constructor(&mut self, point: Constructor) {
        if matches!(point, Constructor::Normalize) {
            self.reached.send(()).unwrap();
            self.proceed.recv_timeout(Duration::from_secs(20)).unwrap();
            self.phase.store(true, Ordering::Release);
        }
    }
}
#[test]
fn original_v1_values_and_fees_survive_cancel_or_alive_refusal_during_constructor_wait() {
    for cancel in [true, false] {
        // Caller-owned trusted setup precedes the actual original dispatcher.
        let fixture = fixtures::list_fixture(FormatVersion::V1, true, Codec::Null);
        crate::official_quote::bootstrap::ensure_v1_schema().unwrap();
        let setup = Current::new();
        let runtime = setup.runtime.clone();
        let (bytes, owner, source_dropped) = source(&setup, &fixture.bytes);
        let expected_rows = fixture.values.len();
        let phase = Arc::new(AtomicBool::new(false));
        let invalidate = Arc::new(AtomicBool::new(false));
        let sent = Arc::new(AtomicBool::new(false));
        let expected = AdapterFailure::new("sourceChanged", "original-v1-alive");
        let (reached_tx, reached_rx) = sync_channel(1);
        let (proceed_tx, proceed_rx) = sync_channel(1);
        let (before_wait_tx, before_wait_rx) = sync_channel(1);
        let alive: CompleteCheck<SourceControlFailure> = {
            let runtime = runtime.clone();
            let phase = phase.clone();
            let invalidate = invalidate.clone();
            let expected = expected.clone();
            Arc::new(move || {
                // Compute this invocation's actual liveness BEFORE signalling.
                // Main holds the real gate until invalidation; this old Ok may
                // not be reused after the subsequent constructor lock returns.
                let result = runtime
                    .check_live()
                    .map_err(SourceControlFailure::Runtime)
                    .and_then(|()| {
                        if invalidate.load(Ordering::Acquire) {
                            Err(SourceControlFailure::Current(expected.clone()))
                        } else {
                            Ok(())
                        }
                    });
                if phase.load(Ordering::Acquire) && !sent.swap(true, Ordering::AcqRel) {
                    before_wait_tx.send(()).unwrap();
                }
                result
            })
        };
        let mut control = AtNormalize {
            original: OriginalCaptureControl::fixture(runtime.clone()),
            reached: reached_tx,
            proceed: proceed_rx,
            phase,
        };
        let read = std::thread::spawn(move || {
            manifest_list(
                bytes,
                owner,
                CompleteCodec::Null,
                &mut control,
                alive,
                FormatVersion::V1,
            )
            .unwrap_err()
        });
        reached_rx.recv_timeout(Duration::from_secs(20)).unwrap();
        let gate = crate::official_quote::bootstrap::enter_constructor().unwrap();
        // The producer's writer and complete source/payment stages already
        // finished. Only the upcoming genuine-normalizer lock is now blocked.
        proceed_tx.send(()).unwrap();
        let before_wait = before_wait_rx.recv_timeout(Duration::from_secs(20));
        if cancel {
            runtime.request_cancel();
        } else {
            invalidate.store(true, Ordering::Release);
        }
        drop(gate);
        before_wait.unwrap();
        let failure = read.join().unwrap();
        let Some(Semantic::Current(cause)) = failure.semantic() else {
            panic!("original typed post-wait cause required: {failure:?}")
        };
        if cancel {
            assert!(matches!(
                cause,
                SourceControlFailure::Runtime(prisena_capture::CaptureFailure::Canceled)
            ));
        } else {
            assert!(matches!(cause, SourceControlFailure::Current(error) if error == &expected));
        }
        assert_eq!(
            failure.partial_values().len(),
            expected_rows,
            "normalizer must not take Values after wait invalidation"
        );
        assert_eq!(source_dropped.load(Ordering::SeqCst), 1);
        assert!(
            runtime.progress().working_bytes > 0,
            "original error/Values retain real original fees"
        );
        drop(failure);
        assert_eq!(runtime.progress().working_bytes, 0);
        assert_eq!(runtime.progress().outstanding_reservations, 0);
    }
}
