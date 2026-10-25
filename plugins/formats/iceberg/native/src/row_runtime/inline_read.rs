//! Ready-only adapter for the existing SDK producer and official checked stream.
//!
//! The admitted serial identity/registered row-only family performs synchronous
//! held-range reads. It has no timer, external wakeup or core task. This adapter
//! polls that SAME stream on the SDK producer; it never drives another runtime
//! or plan. Pending is a prepaid typed refusal, followed by real stream Drop.
use std::alloc::Layout;
use std::fmt;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use arrow_array::RecordBatch;
use datafusion::error::DataFusionError;
use iceberg::arrow::ScanMetrics;
use iceberg::scan::ArrowRecordBatchStream;
use prisena_plugin_sdk::blocking_source::BlockingBatches;
use prisena_plugin_sdk::query_funding::PlanningLease;

use super::planning_quote::PaidPlanned;
use super::ranges::{ExecutionSource, RangeError};
use super::reader::NativeReader;
use super::schema_escrow::RegisteredExpected;

/// Trusted test stream input type; it confers no native reader authority.
#[cfg(feature = "test-support")]
pub type ProbeStream = ArrowRecordBatchStream;

/// Caller-created before Open, explicit tests only. The callback borrows the
/// ACTUAL successfully projected/forwarded batch and may clone immutable raw
/// Buffer aliases. Its storage is trusted fixture setup, not a source grant.
/// The independent drop atomic is the only part stored in ReaderOwner; no
/// closure/raw-alias back-edge can make the observed owner cyclic.
#[cfg(feature = "test-support")]
#[derive(Clone)]
pub struct ProjectedBatchProbe {
    /// Borrows the already-projected native output before its actual SDK send.
    pub on_batch: Arc<dyn Fn(&RecordBatch) + Send + Sync>,
    /// Independent fixture atomic; ReaderOwner retains no callback or aliases.
    pub reader_drops: Arc<std::sync::atomic::AtomicUsize>,
}
#[cfg(not(feature = "test-support"))]
type ProjectedBatchProbe = ();

/// The stream's real physical metrics. This owner introduces no counter and
/// refers to the same official read stream; it is not another physical plan.
pub struct ReadBatches {
    pub batches: BlockingBatches,
    pub metrics: ScanMetrics,
}
#[derive(Debug)]
enum Cause {
    Source(RangeError),
    Official(iceberg::Error),
    Pending,
}
/// One actual error Box, paid before any read/stream construction. Original
/// causes remain typed and retain their original leases; the shell has its own
/// original P and cannot use a late allocation or another Query's allowance.
pub struct ReadFailure {
    cause: Cause,
    _execution: ExecutionSource,
    _payment: PlanningLease,
}
impl ReadFailure {
    /// Typed readiness refusal; inspecting it constructs no diagnostic.
    pub fn is_pending(&self) -> bool {
        matches!(&self.cause, Cause::Pending)
    }
}
impl fmt::Debug for ReadFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for ReadFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.cause {
            Cause::Source(cause) => cause.fmt(f),
            Cause::Official(cause) => cause.fmt(f),
            Cause::Pending => f.write_str(
                "Asynchronous checked stream is not yet admitted by the synchronous native reader",
            ),
        }
    }
}
impl std::error::Error for ReadFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            Cause::Source(cause) => Some(cause),
            Cause::Official(cause) => Some(cause),
            Cause::Pending => None,
        }
    }
}
struct FailurePermit {
    execution: ExecutionSource,
    payment: PlanningLease,
}
impl FailurePermit {
    fn own(self, cause: Cause) -> DataFusionError {
        let original = match &cause {
            Cause::Source(error) => self
                .execution
                .query_source()
                .cooperative_error(self.execution.checkpoint_ref(), error),
            Cause::Official(error) => self
                .execution
                .query_source()
                .cooperative_error(self.execution.checkpoint_ref(), error),
            Cause::Pending => None,
        };
        if let Some(original) = original {
            // This wrapper has not escaped. Drop its real native payload and
            // original fee before returning the SAME SDK-owned Shared stop.
            // Earlier delivered aliases keep all their independent P/W leases.
            drop(cause);
            return original;
        }
        DataFusionError::External(Box::new(ReadFailure {
            cause,
            _execution: self.execution,
            _payment: self.payment,
        }))
    }
}
struct ReadIterator {
    // All stream/helper/official aliases drop before the iterator shell debit.
    stream: Option<ArrowRecordBatchStream>,
    _metrics: ScanMetrics,
    failure: Option<FailurePermit>,
    #[cfg(feature = "test-support")]
    probe: Option<ProjectedBatchProbe>,
    _payment: PlanningLease,
}
impl ReadIterator {
    fn fail(&mut self, cause: Cause) -> Option<datafusion::error::Result<RecordBatch>> {
        // Actual stream Drop is part of stop/drain. Do not merely retire an
        // activity while its closures/source/decoder payload are still live.
        self.stream = None;
        self.failure.take().map(|permit| Err(permit.own(cause)))
    }
}
impl Iterator for ReadIterator {
    type Item = datafusion::error::Result<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        self.stream.as_ref()?;
        if let Err(cause) = self.failure.as_ref()?.execution.checkpoint() {
            return self.fail(Cause::Source(cause));
        }
        let mut context = Context::from_waker(Waker::noop());
        match self.stream.as_mut()?.as_mut().poll_next(&mut context) {
            Poll::Ready(Some(Ok(batch))) => {
                #[cfg(feature = "test-support")]
                if let Some(probe) = &self.probe {
                    (probe.on_batch)(&batch);
                }
                Some(Ok(batch))
            }
            Poll::Ready(Some(Err(cause))) => self.fail(Cause::Official(cause)),
            Poll::Ready(None) => {
                self.stream = None;
                None
            }
            Poll::Pending => self.fail(Cause::Pending),
        }
    }
}
impl PaidPlanned {
    /// Invoke inside the same actual funded Fn4 after planning. Reader W comes
    /// only from this plan's bound ExecutionSource; callers cannot substitute a
    /// matching pool, fresh W owner or independently prepared metadata reader.
    pub fn into_ready_batches(
        self,
        expected: RegisteredExpected,
        batch_rows: usize,
    ) -> Result<ReadBatches, ReadyReadError> {
        self.into_ready_batches_with(expected, batch_rows, |stream| stream)
    }
    /// Trusted test stream substitution only. The actual planned metadata,
    /// source, original W and production ReadIterator/error path are retained.
    /// The fixture stream is constructed by the caller before Open; it grants
    /// no native source/decoder/row permission and is never a product fallback.
    #[cfg(feature = "test-support")]
    pub fn probe_ready_stream<F>(
        self,
        expected: RegisteredExpected,
        batch_rows: usize,
        fixture: F,
    ) -> Result<ReadBatches, ReadyReadError>
    where
        F: FnOnce(ArrowRecordBatchStream) -> ArrowRecordBatchStream,
    {
        self.into_ready_batches_with(expected, batch_rows, fixture)
    }
    fn into_ready_batches_with<F>(
        self,
        expected: RegisteredExpected,
        batch_rows: usize,
        replace: F,
    ) -> Result<ReadBatches, ReadyReadError>
    where
        F: FnOnce(ArrowRecordBatchStream) -> ArrowRecordBatchStream,
    {
        self.into_ready_batches_observing(expected, batch_rows, replace, None)
    }
    /// Observe real native projected batches on the actual original Fn4.
    /// No stock reader, synthetic values, source permissions or W owner added.
    #[cfg(feature = "test-support")]
    pub fn probe_projected_batches(
        self,
        expected: RegisteredExpected,
        batch_rows: usize,
        probe: ProjectedBatchProbe,
    ) -> Result<ReadBatches, ReadyReadError> {
        self.into_ready_batches_observing(expected, batch_rows, |stream| stream, Some(probe))
    }
    fn into_ready_batches_observing<F>(
        self,
        expected: RegisteredExpected,
        batch_rows: usize,
        replace: F,
        probe: Option<ProjectedBatchProbe>,
    ) -> Result<ReadBatches, ReadyReadError>
    where
        F: FnOnce(ArrowRecordBatchStream) -> ArrowRecordBatchStream,
    {
        #[cfg(not(feature = "test-support"))]
        let _ = probe;
        let execution = self.execution().clone();
        if !expected.matches(execution.query_source()) {
            return Err(ReadyReadError::Before(RangeError::Refused(
                "Different Query schema registration",
            )));
        }
        let planning = execution.query_source().planning();
        let failure = FailurePermit {
            payment: planning
                .reserve(Layout::new::<ReadFailure>().size())
                .map_err(|e| ReadyReadError::Before(e.into()))?,
            execution: execution.clone(),
        };
        let payment = match planning.reserve(Layout::new::<ReadIterator>().size()) {
            Ok(payment) => payment,
            Err(cause) => {
                return Err(ReadyReadError::Owned(
                    failure.own(Cause::Source(cause.into())),
                ));
            }
        };
        let reader = match NativeReader::new(execution, expected, batch_rows) {
            Ok(reader) => reader,
            Err(cause) => return Err(ReadyReadError::Owned(failure.own(Cause::Source(cause)))),
        };
        #[cfg(feature = "test-support")]
        if let Some(probe) = &probe {
            reader.observe_owner_drop(probe.reader_drops.clone());
        }
        self.read_ready(reader, failure, payment, replace, probe)
    }
    fn read_ready<F>(
        self,
        reader: Arc<NativeReader>,
        failure: FailurePermit,
        payment: PlanningLease,
        replace: F,
        probe: Option<ProjectedBatchProbe>,
    ) -> Result<ReadBatches, ReadyReadError>
    where
        F: FnOnce(ArrowRecordBatchStream) -> ArrowRecordBatchStream,
    {
        #[cfg(not(feature = "test-support"))]
        let _ = probe;
        let result = match self.read_checked(reader) {
            Ok(result) => result,
            Err(cause) => return Err(ReadyReadError::Owned(failure.own(Cause::Official(cause)))),
        };
        let metrics = result.metrics().clone();
        Ok(ReadBatches {
            batches: Box::new(ReadIterator {
                stream: Some(replace(result.stream())),
                _metrics: metrics.clone(),
                failure: Some(failure),
                #[cfg(feature = "test-support")]
                probe,
                _payment: payment,
            }),
            metrics,
        })
    }
}
#[derive(Debug)]
pub enum ReadyReadError {
    Before(RangeError),
    Owned(DataFusionError),
}
impl fmt::Display for ReadyReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Before(cause) => cause.fmt(f),
            Self::Owned(cause) => cause.fmt(f),
        }
    }
}
impl std::error::Error for ReadyReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Before(cause) => Some(cause),
            Self::Owned(cause) => Some(cause),
        }
    }
}
