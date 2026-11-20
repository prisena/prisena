//! Common lifecycle steps for an adapter's Open or LiveRead.

use std::time::{Duration, Instant};

use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterReadPolicy, AdapterResult, JobExecutionContext,
    WorkerTimingStage,
};

use crate::{local_source::LocalSource, session_store::SessionStore};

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
        self.context.check_cancelled()?;
        source.ensure_unchanged()?;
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
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(self.session_id),
            query_run: None,
            generation_result: None,
        })
    }
}

#[derive(Clone, Copy)]
pub struct OpenDeadline(Instant);

impl OpenDeadline {
    pub fn instant(self) -> Instant {
        self.0
    }

    pub fn check(self, context: &JobExecutionContext) -> Result<(), AdapterFailure> {
        context.check_cancelled()?;
        if Instant::now() >= self.0 {
            return Err(AdapterFailure::new("openDeadlineExceeded", "open"));
        }
        Ok(())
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

    pub fn checkpoint(&self) -> Result<(), AdapterFailure> {
        self.context.check_cancelled()
    }

    pub fn complete(
        self,
        validate_revision: impl FnOnce() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        self.context.admit_read_completion()?;
        validate_revision()?;
        self.context.check_cancelled()
    }
}
