//! Actual opaque-Store publication and pure current-payer metadata routing.
//! Nominal Runtime outcomes retain original/current identity without naked
//! header/error Strings. External codec/source qualification remains CLOSED;
//! no legacy Subject/Store fallback or source profile is fabricated here.
use crate::document::hdfs_retained;
use crate::source::hdfs_job_open::capture_from_job;
use prisena_format_worker_runtime::{
    AdapterJob, AdapterPayload, HdfsAllocationLoan, HdfsExecutionError, JobExecutionContext,
    NativeHdfsBaseCensus, OwnedHdfsOpenOutcome, OwnedHdfsOpenSuccess, OwnedHdfsProjectionOutcome,
    PayloadMemoryError, RetainedProjectionRequest,
};
use prisena_parquet::capture_funding::FundedParquetSubject;
use prisena_plugin_sdk::hdfs_session_store::{
    HdfsSessionError, HdfsSessionPublication, HdfsSessionStore,
};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

struct Session {
    capture: FundedParquetSubject<HdfsAllocationLoan>,
    projection_limit: usize,
}
impl Session {
    fn window(&self, requested: usize) -> usize {
        requested.clamp(1, self.projection_limit)
    }
}
pub(crate) struct Sessions {
    store: HdfsSessionStore<Session>,
    // Logical successful-publication history ONLY; no funding/Source credit.
    // Ordinary release before any HDFS Session must not initialize lazy Mutex.
    published: AtomicBool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Failure {
    Capture {
        code: &'static str,
        subject: &'static str,
    },
    Original(HdfsExecutionError),
    Store(HdfsSessionError),
    Current(PayloadMemoryError),
    Model(hdfs_retained::Failure),
    Request,
    TextRequest(super::hdfs_schema_request::Failure),
    QuickLookRequest(super::hdfs_quicklook_request::Failure),
    MissingWindow,
    Identity,
}
fn current_descriptor(error: PayloadMemoryError) -> (&'static str, &'static str) {
    (
        match error {
            PayloadMemoryError::Capacity => "hdfsProjectionCapacity",
            PayloadMemoryError::Closed => "hdfsProjectionClosed",
            PayloadMemoryError::Canceled => "hdfsProjectionCanceled",
            PayloadMemoryError::Shutdown => "hdfsProjectionShutdown",
            PayloadMemoryError::Foreign => "hdfsProjectionForeign",
            PayloadMemoryError::Invariant => "hdfsProjectionInvariant",
        },
        "projection",
    )
}
impl Failure {
    /// Fixed product descriptors; owning outcome construction below preserves
    /// the real original/current identity without formatting a bare error.
    fn descriptor(self) -> (&'static str, &'static str) {
        match self {
            Self::Capture { code, subject } => (code, subject),
            Self::Original(error) => (
                match error {
                    HdfsExecutionError::Capacity => "hdfsOriginalCapacity",
                    HdfsExecutionError::Authority => "hdfsOriginalAuthority",
                    HdfsExecutionError::Deadline => "hdfsOriginalDeadline",
                    HdfsExecutionError::Invariant => "hdfsOriginalInvariant",
                },
                "open",
            ),
            Self::Store(error) => (
                match error {
                    HdfsSessionError::Authority => "hdfsSessionAuthority",
                    HdfsSessionError::Capacity => "hdfsSessionCapacity",
                    HdfsSessionError::Identity => "hdfsSessionIdentity",
                    HdfsSessionError::Closed => "hdfsSessionClosed",
                    HdfsSessionError::Duplicate => "hdfsSessionDuplicate",
                    HdfsSessionError::Admission => "hdfsSessionAdmission",
                    HdfsSessionError::Invariant => "hdfsSessionInvariant",
                    HdfsSessionError::UnknownSession => "hdfsSessionUnknown",
                    HdfsSessionError::Foreign => "hdfsSessionForeign",
                },
                "session",
            ),
            Self::Current(error) => current_descriptor(error),
            Self::Model(error) => (
                match error {
                    hdfs_retained::Failure::Arithmetic => "hdfsProjectionArithmetic",
                    hdfs_retained::Failure::Allocation => "hdfsProjectionAllocation",
                    hdfs_retained::Failure::Capacity => "hdfsProjectionCapacity",
                    hdfs_retained::Failure::Invariant => "hdfsProjectionInvariant",
                    hdfs_retained::Failure::MissingEvidence => "hdfsProjectionEvidenceMissing",
                    hdfs_retained::Failure::Model => "hdfsProjectionModel",
                    hdfs_retained::Failure::Encoding => "hdfsProjectionEncoding",
                    hdfs_retained::Failure::Memory(error) => return current_descriptor(error),
                },
                "projection",
            ),
            Self::TextRequest(error) => (
                match error {
                    super::hdfs_schema_request::Failure::Syntax => "hdfsProjectionRequest",
                    super::hdfs_schema_request::Failure::Allocation => "hdfsProjectionAllocation",
                    super::hdfs_schema_request::Failure::Capacity => "hdfsProjectionCapacity",
                    super::hdfs_schema_request::Failure::Memory(error) => {
                        return current_descriptor(error);
                    }
                },
                "schema",
            ),
            Self::QuickLookRequest(error) => (
                match error {
                    super::hdfs_quicklook_request::Failure::Memory(error) => {
                        return current_descriptor(error);
                    }
                    super::hdfs_quicklook_request::Failure::Syntax => "hdfsProjectionRequest",
                    super::hdfs_quicklook_request::Failure::Arithmetic => {
                        "hdfsProjectionArithmetic"
                    }
                    super::hdfs_quicklook_request::Failure::Allocation => {
                        "hdfsProjectionAllocation"
                    }
                },
                "quick-look",
            ),
            Self::Request => ("hdfsProjectionRequest", "projection"),
            Self::MissingWindow => ("hdfsOwnerWindowMissing", "open"),
            Self::Identity => ("hdfsOriginalIdentityMismatch", "session"),
        }
    }
}
impl Sessions {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            store: HdfsSessionStore::new(admission),
            published: AtomicBool::new(false),
        }
    }
    pub(crate) fn native_hdfs_components(
        &self,
        census: &mut NativeHdfsBaseCensus,
    ) -> Result<(), HdfsExecutionError> {
        self.store.native_base_components(census)
    }
    /// Genuine actual Job only: factory-bound bases, same Context, capture and
    /// final completion all precede the Store's independently repeated checks.
    pub(crate) fn publish_actual(
        &self,
        mut job: AdapterJob,
        context: &JobExecutionContext,
    ) -> Result<OwnedHdfsOpenSuccess, Failure> {
        let execution = job
            .hdfs_execution
            .as_ref()
            .ok_or(Failure::Identity)?
            .clone();
        context
            .validate_original_hdfs_execution(&execution)
            .map_err(Failure::Original)?;
        let bases = job
            .take_hdfs_native_bases(context)
            .map_err(Failure::Original)?;
        let completed = capture_from_job(&mut job, context).map_err(|error| Failure::Capture {
            code: error.code(),
            subject: error.subject(),
        })?;
        let (capture, payload, fence) = completed.completed.into_parts();
        context
            .validate_original_hdfs_execution(&execution)
            .map_err(Failure::Original)?;
        execution
            .validate_completion_fence(&fence)
            .map_err(Failure::Original)?;
        let session_id = capture.overview().session_id.as_str();
        // Mint the nominal owning outcome BEFORE any Store mutation. Runtime
        // checks canonical payload provenance, actual Context/execution/fence
        // and the exact session-<actual Job> identity; no String is constructed.
        let success = context
            .owned_hdfs_open_success(payload, session_id, fence)
            .map_err(|refused| {
                let error = refused.error;
                drop(refused.payload);
                drop(refused.completion);
                Failure::Original(error)
            })?;
        let window = job
            .owner
            .window_id
            .as_deref()
            .ok_or(Failure::MissingWindow)?;
        let retained = capture.semantic_retained_bytes();
        let publication = HdfsSessionPublication {
            execution: &execution,
            completion: success.completion(),
            native_base: bases.native(),
            admission_base: bases.admission(),
            session_id: success.session_id(),
            window_id: window,
            retained_bytes: retained,
            policy: job.read_policy,
        };
        let value = Session {
            capture,
            projection_limit: completed.projection_limit,
        };
        match self.store.publish(publication, value) {
            Ok(()) => {
                self.published.store(true, Ordering::Release);
                // Close may race the first publication while history was false.
                // Genuine Window release cancels this actual Runtime Context;
                // repeat current/fence AFTER publishing the history before any
                // successful return so that race cannot strand the new entry.
                if let Err(error) = context
                    .validate_original_hdfs_execution(&execution)
                    .and_then(|()| execution.validate_completion_fence(success.completion()))
                {
                    self.store.release_window(window);
                    drop(success);
                    return Err(Failure::Original(error));
                }
                Ok(success)
            }
            Err(refused) => {
                let error = refused.error;
                // Exact nonpublished S is returned inline. Both private
                // capture/response aliases physically retire before bare error.
                drop(success);
                drop(refused.owner);
                Err(Failure::Store(error))
            }
        }
    }
    pub(crate) fn open_owned(
        &self,
        job: AdapterJob,
        context: &JobExecutionContext,
    ) -> OwnedHdfsOpenOutcome {
        match self.publish_actual(job, context) {
            Ok(success) => OwnedHdfsOpenOutcome::Success(success),
            Err(error) => {
                let (code, subject) = error.descriptor();
                OwnedHdfsOpenOutcome::Failure(context.owned_hdfs_open_failure(code, subject))
            }
        }
    }
    /// The ordinary generated path never calls this owned HDFS entry. An
    /// unmarked request still refuses BEFORE touching any HDFS Store field.
    pub(crate) fn project_actual(
        &self,
        mut request: RetainedProjectionRequest,
    ) -> OwnedHdfsProjectionOutcome {
        let result = if request.hdfs_session.is_none() {
            Err(Failure::Identity)
        } else {
            self.project_marked(&mut request)
        };
        match result {
            Ok(payload) => match request.owned_hdfs_projection_success(payload) {
                Ok(success) => OwnedHdfsProjectionOutcome::Success(success),
                Err(refused) => {
                    let error = refused.error;
                    drop(refused.payload);
                    let (code, subject) = Failure::Current(error).descriptor();
                    OwnedHdfsProjectionOutcome::Failure(
                        request.owned_hdfs_projection_failure(code, subject),
                    )
                }
            },
            Err(error) => {
                let (code, subject) = error.descriptor();
                OwnedHdfsProjectionOutcome::Failure(
                    request.owned_hdfs_projection_failure(code, subject),
                )
            }
        }
    }
    fn project_marked(
        &self,
        request: &mut RetainedProjectionRequest,
    ) -> Result<AdapterPayload, Failure> {
        let current = request.memory.as_ref().ok_or(Failure::Identity)?.clone();
        current.checkpoint().map_err(Failure::Current)?;
        let base = request.take_native_hdfs_base().map_err(Failure::Current)?;
        let session = self
            .store
            .get(&request.session_id, &current, &base)
            .map_err(Failure::Store)?;
        // Frozen declared payload ceiling; no original/source account is lent.
        let output_limit = u64::from(prisena_plugin_sdk::catalog::declared_response_bytes(
            prisena_format_plugin_contract::OperationClassV1::RetainedProjection,
        ));
        let encoded = if request.operation_key == "parquet.schema.v1" {
            let schema = super::hdfs_schema_request::decode(&request.private_request, &current)
                .map_err(Failure::TextRequest)?;
            match (&schema.value.field_path, &schema.value.outline) {
                (None, None) if schema.value.offset.is_none() && schema.value.limit.is_none() => {
                    hdfs_retained::schema_page::project(&session.capture, &current, output_limit)
                }
                (None, Some(listing))
                    if schema.value.offset.is_none() && schema.value.limit.is_none() =>
                {
                    hdfs_retained::schema_outline::project(
                        &session.capture,
                        listing.parent.as_deref(),
                        listing.offset,
                        session.window(listing.limit),
                        &current,
                        output_limit,
                    )
                }
                (Some(path), None) => hdfs_retained::schema_field::project(
                    &session.capture,
                    path,
                    schema.value.offset.unwrap_or(0),
                    session.window(schema.value.limit.unwrap_or(crate::document::WINDOW_ROWS)),
                    &current,
                    output_limit,
                ),
                _ => return Err(Failure::Request),
            }
        } else if request.operation_key == "parquet.quick-look.v1" {
            let quick_look =
                super::hdfs_quicklook_request::decode(&request.private_request, &current)
                    .map_err(Failure::QuickLookRequest)?;
            hdfs_retained::quick_look::project(
                &session.capture,
                &quick_look.value,
                &current,
                output_limit,
            )
        } else {
            let decoded = super::hdfs_numeric_projection::decode(
                &request.operation_key,
                &request.private_request,
            )
            .map_err(|_| Failure::Request)?;
            use super::hdfs_numeric_projection::Decoded;
            match decoded {
                Decoded::RowGroups(page) => {
                    if page.outline {
                        hdfs_retained::row_group_outline(
                            &session.capture,
                            page.offset,
                            session.window(page.limit),
                            &current,
                            output_limit,
                        )
                    } else {
                        hdfs_retained::row_groups_page::project(
                            &session.capture,
                            page.offset,
                            session.window(page.limit),
                            &current,
                            output_limit,
                        )
                    }
                }
                Decoded::ColumnChunks(page) => {
                    if page.outline {
                        hdfs_retained::column_chunk_outline(
                            &session.capture,
                            page.row_group,
                            page.offset,
                            session.window(page.limit),
                            &current,
                            output_limit,
                        )
                    } else {
                        hdfs_retained::row_group_page::project(
                            &session.capture,
                            page.row_group,
                            page.offset,
                            session.window(page.limit),
                            &current,
                            output_limit,
                        )
                    }
                }
                Decoded::Pages(page) => match (page.page, page.outline) {
                    (Some(ordinal), false) => hdfs_retained::physical_page::project(
                        &session.capture,
                        page.row_group,
                        page.column,
                        ordinal,
                        &current,
                        output_limit,
                    ),
                    (None, true) => hdfs_retained::page_outline(
                        &session.capture,
                        page.row_group,
                        page.column,
                        page.offset,
                        session.window(page.limit),
                        &current,
                        output_limit,
                    ),
                    (None, false) => hdfs_retained::column_chunk_page::project(
                        &session.capture,
                        page.row_group,
                        page.column,
                        page.offset,
                        session.window(page.limit),
                        &current,
                        output_limit,
                    ),
                    (Some(_), true) => return Err(Failure::Request),
                },
            }
        }
        .map_err(Failure::Model)?;
        let private_result =
            hdfs_retained::mint_current_payload(&current, encoded).map_err(Failure::Model)?;
        Ok(private_result)
    }
    pub(crate) fn release_native_session(
        &self,
        id: &str,
        original: &prisena_format_worker_runtime::HdfsExecutionHandle,
    ) -> Result<(), prisena_format_worker_runtime::NativeHdfsSessionReleaseError> {
        if !self.published.load(Ordering::Acquire) {
            return Err(prisena_format_worker_runtime::NativeHdfsSessionReleaseError::Unknown);
        }
        self.store.release_native_session(id, original)
    }
    #[cfg(test)]
    pub(crate) fn release_session(&self, id: &str) {
        if self.published.load(Ordering::Acquire) {
            self.store.release_session(id);
        }
    }
    #[cfg(test)]
    pub(crate) fn release_window(&self, window: &str) {
        if self.published.load(Ordering::Acquire) {
            self.store.release_window(window);
        }
    }
}

pub(crate) fn native_session_source_layouts()
-> Result<prisena_plugin_sdk::hdfs_session_store::HdfsSessionSourceLayouts, HdfsSessionError> {
    prisena_plugin_sdk::hdfs_session_store::hdfs_session_source_layouts::<Session>()
}
pub(crate) fn session_working_source_layouts() -> [std::alloc::Layout; 3] {
    [
        std::alloc::Layout::new::<Session>(),
        std::alloc::Layout::new::<Sessions>(),
        std::alloc::Layout::new::<Failure>(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_owning_outcome_failure_descriptor_is_inline_and_allocation_free() {
        let originals = [
            HdfsExecutionError::Capacity,
            HdfsExecutionError::Authority,
            HdfsExecutionError::Deadline,
            HdfsExecutionError::Invariant,
        ];
        let stores = [
            HdfsSessionError::Authority,
            HdfsSessionError::Capacity,
            HdfsSessionError::Identity,
            HdfsSessionError::Closed,
            HdfsSessionError::Duplicate,
            HdfsSessionError::Admission,
            HdfsSessionError::Invariant,
            HdfsSessionError::UnknownSession,
            HdfsSessionError::Foreign,
        ];
        let currents = [
            PayloadMemoryError::Capacity,
            PayloadMemoryError::Closed,
            PayloadMemoryError::Canceled,
            PayloadMemoryError::Shutdown,
            PayloadMemoryError::Foreign,
            PayloadMemoryError::Invariant,
        ];
        let models = [
            hdfs_retained::Failure::Arithmetic,
            hdfs_retained::Failure::Allocation,
            hdfs_retained::Failure::Capacity,
            hdfs_retained::Failure::Invariant,
            hdfs_retained::Failure::MissingEvidence,
            hdfs_retained::Failure::Model,
            hdfs_retained::Failure::Encoding,
        ];
        let texts = [
            super::super::hdfs_schema_request::Failure::Syntax,
            super::super::hdfs_schema_request::Failure::Allocation,
            super::super::hdfs_schema_request::Failure::Capacity,
        ];
        let quick = [
            super::super::hdfs_quicklook_request::Failure::Syntax,
            super::super::hdfs_quicklook_request::Failure::Arithmetic,
            super::super::hdfs_quicklook_request::Failure::Allocation,
        ];
        let (_, calls) = crate::retained_allocation_probe::measure(|| {
            for failure in originals
                .into_iter()
                .map(Failure::Original)
                .chain(stores.into_iter().map(Failure::Store))
                .chain(models.into_iter().map(Failure::Model))
                .chain(texts.into_iter().map(Failure::TextRequest))
                .chain(quick.into_iter().map(Failure::QuickLookRequest))
                .chain([
                    Failure::Capture {
                        code: "capture",
                        subject: "open",
                    },
                    Failure::Request,
                    Failure::MissingWindow,
                    Failure::Identity,
                ])
            {
                let (code, subject) = failure.descriptor();
                assert!(!code.is_empty() && !subject.is_empty());
            }
            for error in currents {
                let expected = Failure::Current(error).descriptor();
                assert_eq!(
                    Failure::Model(hdfs_retained::Failure::Memory(error)).descriptor(),
                    expected
                );
                assert_eq!(
                    Failure::QuickLookRequest(
                        super::super::hdfs_quicklook_request::Failure::Memory(error)
                    )
                    .descriptor(),
                    expected
                );
                assert_eq!(
                    Failure::TextRequest(super::super::hdfs_schema_request::Failure::Memory(error))
                        .descriptor(),
                    expected
                );
            }
        });
        assert_eq!(calls, 0);
    }
    #[test]
    fn ordinary_cleanup_before_any_hdfs_publication_never_initializes_native_store_mutex() {
        let sessions = Sessions::new(Arc::new(SessionAdmission::default()));
        let (_, allocations) = crate::retained_allocation_probe::measure(|| {
            sessions.release_session("ordinary-session");
            sessions.release_window("ordinary-window");
        });
        assert_eq!(
            allocations, 0,
            "ordinary cleanup must not touch an unpaid lazy HDFS mutex"
        );
        assert!(!sessions.published.load(Ordering::Acquire));
    }
}
