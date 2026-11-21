//! Common lifecycle steps for an adapter's Open and LiveRead, including
//! the binding of an ordinary read to its retained local file Session.

use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::error::ArrowError;
use datafusion::arrow::record_batch::{RecordBatch, RecordBatchReader};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterReadPolicy, AdapterResult,
    AdapterSourceAuthority, JobExecutionContext, WorkerTimingStage,
};

use crate::document_support::{RowsWindow, rows_result};
use crate::{local_source::LocalSource, session_store::SessionStore};

/// Match a delegated grant to the source reference of an owned Session.
/// The adapter supplies the retained binding and checks its source form,
/// Revision and Job read admission.
pub fn bind_session_source<'grant, 'session, T>(
    source: Option<&'grant AdapterSourceAuthority>,
    subject: &str,
    retained: impl FnOnce() -> (&'session str, T),
) -> Result<(&'grant AdapterSourceAuthority, T), AdapterFailure> {
    let source = source.ok_or_else(|| AdapterFailure::new("sourceUnavailable", subject))?;
    let (reference, binding) = retained();
    if source.source_reference() != reference {
        return Err(AdapterFailure::new("sessionSourceMismatch", subject));
    }
    Ok((source, binding))
}

/// Find the Window's Session, verify its local source reference, and check the
/// Revision of the descriptor it holds. The operation still uses its Job's
/// own read admission gates.
pub fn bind_local_file_session<S>(
    store: &SessionStore<S>,
    session_id: &str,
    window_id: Option<&str>,
    source: Option<&AdapterSourceAuthority>,
    subject: &str,
    binding: impl FnOnce(&S) -> (&str, &LocalSource),
) -> Result<Arc<S>, AdapterFailure> {
    with_local_file_session(
        store,
        session_id,
        window_id,
        source,
        subject,
        binding,
        |_, _| Ok(()),
    )
    .map(|(session, ())| session)
}

/// Complete setup using exactly the descriptor checked by the binding.
pub(crate) fn with_local_file_session<S, T>(
    store: &SessionStore<S>,
    session_id: &str,
    window_id: Option<&str>,
    source: Option<&AdapterSourceAuthority>,
    subject: &str,
    binding: impl FnOnce(&S) -> (&str, &LocalSource),
    prepare: impl FnOnce(&S, &LocalSource) -> Result<T, AdapterFailure>,
) -> Result<(Arc<S>, T), AdapterFailure> {
    let session = store.owned(session_id, window_id, subject)?;
    let (source, local) = bind_session_source(source, subject, || binding(&session))?;
    if source.local_form() != Some(AdapterLocalSourceForm::StandaloneFile) {
        return Err(AdapterFailure::new("sessionSourceMismatch", subject));
    }
    local.ensure_unchanged()?;
    let prepared = prepare(&session, local)?;
    Ok((session, prepared))
}

/// The Window, Session identifier and frozen read policy for an Open.
/// The adapter owns source recognition and the retained Session's contents
/// and byte estimate.
pub struct OpenScope<'job> {
    context: &'job JobExecutionContext,
    window_id: &'job str,
    session_id: String,
    policy: AdapterReadPolicy,
}

impl<'job> OpenScope<'job> {
    pub fn for_job(
        job: &'job AdapterJob,
        context: &'job JobExecutionContext,
    ) -> Result<Self, AdapterFailure> {
        let window_id = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        Ok(Self {
            context,
            window_id,
            session_id: format!("session-{}", job.job_id),
            policy: job.read_policy,
        })
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Resolve the deadline when this format starts its capture clock.
    pub fn deadline(&self) -> Result<OpenDeadline, AdapterFailure> {
        let limit = Duration::from_secs(self.policy.open_deadline_seconds);
        Instant::now()
            .checked_add(limit)
            .map(OpenDeadline)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))
    }

    pub fn begin_capture(&self) -> Result<(), AdapterFailure> {
        self.context.check_cancelled()?;
        self.context.report_progress("capture", 0, None);
        Ok(())
    }

    /// Report source setup and begin a capture whose reader checks its grant.
    pub fn begin_checked_capture(&self, source_started: Instant) -> Result<(), AdapterFailure> {
        self.context
            .report_timing(WorkerTimingStage::OpenSource, source_started.elapsed());
        self.context.report_progress("capture", 0, None);
        self.context.authorize_read_attempt()
    }

    /// Report a measured stage only after it completes successfully.
    pub fn measure<T>(
        &self,
        stage: WorkerTimingStage,
        started: Instant,
        action: impl FnOnce() -> Result<T, AdapterFailure>,
    ) -> Result<T, AdapterFailure> {
        let value = action()?;
        self.context.report_timing(stage, started.elapsed());
        Ok(value)
    }

    /// Capture the complete observed file under the Job's ordinary read gates.
    pub fn capture_local(
        &self,
        source: &LocalSource,
        deadline: OpenDeadline,
    ) -> Result<Vec<u8>, AdapterFailure> {
        self.measure(WorkerTimingStage::OpenRead, Instant::now(), || {
            source.capture(self.context, deadline)
        })
    }

    /// Validate captured bytes, then fence cancellation and the source Revision.
    pub fn validate_capture<T>(
        &self,
        source: &LocalSource,
        scan: impl FnOnce() -> Result<T, AdapterFailure>,
    ) -> Result<T, AdapterFailure> {
        self.context.report_progress("validate", 0, None);
        let value = scan()?;
        self.context.checkpoint_with(|| source.ensure_unchanged())?;
        Ok(value)
    }

    pub fn checkpoint(&self, deadline: OpenDeadline) -> Result<(), AdapterFailure> {
        deadline.check(self.context)
    }

    /// Publish an explicitly completed Session under the frozen read policy.
    pub fn publish<S>(
        self,
        store: &SessionStore<S>,
        retained_bytes: u64,
        session: S,
        private_result: Vec<u8>,
    ) -> Result<AdapterResult, AdapterFailure> {
        store.publish(
            &self.session_id,
            self.window_id,
            retained_bytes,
            self.policy,
            session,
        )?;
        self.context.report_progress("publish", 1, Some(1));
        Ok(AdapterResult::published_session(
            private_result,
            self.session_id,
        ))
    }
}

#[derive(Clone, Copy)]
pub struct OpenDeadline(Instant);

impl OpenDeadline {
    pub fn instant(self) -> Instant {
        self.0
    }

    pub fn check(self, context: &JobExecutionContext) -> Result<(), AdapterFailure> {
        context.checkpoint_with(|| {
            if Instant::now() >= self.0 {
                return Err(AdapterFailure::new("openDeadlineExceeded", "open"));
            }
            Ok(())
        })
    }
}

/// An authorized LiveRead of a source the adapter has bound to the Session.
/// The adapter owns decoding, its resource bounds and the Revision witness.
pub struct LiveReadScope<'job> {
    context: &'job JobExecutionContext,
}

impl<'job> LiveReadScope<'job> {
    pub fn start(context: &'job JobExecutionContext) -> Result<Self, AdapterFailure> {
        context.authorize_read_attempt()?;
        Ok(Self { context })
    }

    /// Bind a LiveRead to the Session named by its Job, then admit reading.
    pub fn start_local<S>(
        job: &AdapterJob,
        context: &'job JobExecutionContext,
        store: &SessionStore<S>,
        subject: &str,
        binding: impl FnOnce(&S) -> (&str, &LocalSource),
    ) -> Result<(Arc<S>, Self), AdapterFailure> {
        let session_id = job
            .session_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingSession", subject))?;
        let session = bind_local_file_session(
            store,
            session_id,
            job.owner.window_id.as_deref(),
            job.source.as_ref(),
            subject,
            binding,
        )?;
        Ok((session, Self::start(context)?))
    }

    pub fn checkpoint(&self) -> Result<(), AdapterFailure> {
        self.context.check_cancelled()
    }

    /// Read one already bounded range with the Job's per-delivery gates.
    pub fn read_range(
        &self,
        source: &LocalSource,
        range: Range<u64>,
    ) -> Result<Bytes, AdapterFailure> {
        read_gated_range(
            source,
            range,
            || self.context.authorize_read_attempt(),
            || self.admit_completion(),
        )
    }

    /// Admit the completion of a source delivery or a format-owned read.
    pub fn admit_completion(&self) -> Result<(), AdapterFailure> {
        self.context.admit_read_completion()
    }

    /// Take the requested window from a format's decoder. Check cancellation
    /// at each batch and prefer an observed Revision failure to a decode failure.
    /// The caller completes the read with its final Revision check.
    pub fn read_window(
        &self,
        reader: impl RecordBatchReader,
        offset: u64,
        limit: u64,
        source: &LocalSource,
        decode_failure: impl FnMut(ArrowError) -> AdapterFailure,
    ) -> Result<Vec<RecordBatch>, AdapterFailure> {
        read_batch_window(
            reader,
            offset,
            limit,
            || self.checkpoint(),
            source,
            decode_failure,
        )
    }

    /// Stream a checked reader's rows to a bounded consumer. Recheck grant
    /// admission before each batch, and keep a live source failure ahead of
    /// a decoder error. Unrequested batches remain with the reader.
    pub fn read_checked_window<'a>(
        &'a self,
        mut reader: impl RecordBatchReader + 'a,
        offset: u64,
        limit: u64,
        source: &'a LocalSource,
        mut decode_failure: impl FnMut(ArrowError) -> AdapterFailure + 'a,
    ) -> impl Iterator<Item = Result<RecordBatch, AdapterFailure>> + 'a {
        let batches = std::iter::from_fn(move || {
            if let Err(failure) = self.context.authorize_read_attempt() {
                return Some(Err(failure));
            }
            reader.next().map(|batch| {
                batch.map_err(|cause| {
                    self.source_failure(source)
                        .unwrap_or_else(|| decode_failure(cause))
                })
            })
        });
        batch_window(batches, offset, limit)
    }

    /// A Revision or live grant failure takes precedence over a decoder cause.
    pub fn source_failure(&self, source: &LocalSource) -> Option<AdapterFailure> {
        checked_read_failure(source, self.context)
    }

    /// Read and frame one window, admitting completion and rechecking the
    /// local Revision before the result is built. Use the projected schema
    /// even when a decoder reports its original schema before reading.
    pub fn rows(
        self,
        reader: impl RecordBatchReader,
        schema: SchemaRef,
        mut window: RowsWindow<'_>,
        payload_limit_bytes: u64,
        source: &LocalSource,
        decode_failure: impl FnMut(ArrowError) -> AdapterFailure,
    ) -> Result<AdapterResult, AdapterFailure> {
        let limit = window.total.map_or(window.limit, |total| {
            window.offset = window.offset.min(total);
            window.limit.min(total - window.offset)
        });
        let batches = self.read_window(reader, window.offset, limit, source, decode_failure)?;
        self.complete(|| source.ensure_unchanged())?;
        rows_result(schema, &batches, window, payload_limit_bytes)
    }

    pub fn complete(
        self,
        validate_revision: impl FnOnce() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        self.admit_completion()?;
        validate_revision()?;
        self.context.check_cancelled()
    }
}

fn read_gated_range(
    source: &LocalSource,
    range: Range<u64>,
    attempt: impl FnOnce() -> Result<(), AdapterFailure>,
    completion: impl FnOnce() -> Result<(), AdapterFailure>,
) -> Result<Bytes, AdapterFailure> {
    attempt()?;
    let bytes = source.read_range(range)?;
    completion()?;
    Ok(bytes)
}

fn read_batch_window(
    mut reader: impl RecordBatchReader,
    offset: u64,
    limit: u64,
    mut checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
    source: &LocalSource,
    mut decode_failure: impl FnMut(ArrowError) -> AdapterFailure,
) -> Result<Vec<RecordBatch>, AdapterFailure> {
    let batches = std::iter::from_fn(|| {
        if let Err(failure) = checkpoint() {
            return Some(Err(failure));
        }
        let batch = reader.next()?;
        Some(checkpoint().and_then(|()| {
            batch.map_err(|cause| {
                source
                    .ensure_unchanged()
                    .err()
                    .unwrap_or_else(|| decode_failure(cause))
            })
        }))
    });
    batch_window(batches, offset, limit).collect()
}

/// Apply an offset and limit to a format's checked batch stream. Bounds and
/// the first refusal stop upstream consumption.
pub fn batch_window(
    mut reader: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
    mut skip: u64,
    mut remaining: u64,
) -> impl Iterator<Item = Result<RecordBatch, AdapterFailure>> {
    std::iter::from_fn(move || {
        while remaining > 0 {
            let batch = match reader.next() {
                Some(Ok(batch)) => batch,
                Some(Err(failure)) => {
                    remaining = 0;
                    return Some(Err(failure));
                }
                None => {
                    remaining = 0;
                    return None;
                }
            };
            let rows = batch.num_rows() as u64;
            if skip >= rows {
                skip -= rows;
                continue;
            }
            let take = (rows - skip).min(remaining);
            let batch = batch.slice(skip as usize, take as usize);
            remaining -= take;
            skip = 0;
            return Some(Ok(batch));
        }
        None
    })
}

pub(crate) fn checked_read_failure(
    source: &LocalSource,
    context: &JobExecutionContext,
) -> Option<AdapterFailure> {
    source
        .ensure_unchanged()
        .err()
        .or_else(|| context.check_read_liveness().err())
}

#[cfg(test)]
#[path = "operation_scope_tests.rs"]
mod tests;
