//! Normal metadata adapter wiring. Source/C qualification and native acceptance
//! remain separate. The candidate ordinary finite row closure reuses this same
//! capture/publication, never an alternate JSON Open or a fixture store.
use std::error::Error;

use prisena_capture::CaptureFailure;
use prisena_format_worker_runtime::AdapterFailure;

use crate::source_control::SourceControlFailure;

type CompleteSession = std::sync::Arc<
    prisena_plugin_sdk::session_store::CoveredSession<crate::snapshot_capture::RetainedSnapshot>,
>;

/// Borrow typed original causes; never format official/source-controlled error
/// detail into a new allocation. Only existing framework failures are cloned.
pub(crate) enum FailureClass<'a> {
    Adapter(&'a AdapterFailure),
    Capture(&'a CaptureFailure),
    Budget,
    Unsupported,
    Invalid,
}
impl FailureClass<'_> {
    pub(crate) fn outcome(self) -> AdapterFailure {
        match self {
            Self::Adapter(error) => error.clone(),
            Self::Capture(CaptureFailure::Canceled) => AdapterFailure::canceled(),
            Self::Capture(CaptureFailure::DeadlineExceeded { .. }) => {
                AdapterFailure::new("openDeadlineExceeded", "iceberg")
            }
            Self::Capture(_) | Self::Budget => budget_failure(),
            Self::Unsupported => crate::failure(
                "icebergUnsupported",
                "The selected metadata or referenced manifest is outside the supported local metadata profile",
            ),
            Self::Invalid => crate::failure(
                "icebergInvalidMetadata",
                "The selected JSON or a referenced manifest is invalid; select valid local table metadata",
            ),
        }
    }
}
pub(crate) fn current(error: &SourceControlFailure) -> FailureClass<'_> {
    match error {
        SourceControlFailure::Runtime(error) => FailureClass::Capture(error),
        SourceControlFailure::Current(error) => FailureClass::Adapter(error),
        SourceControlFailure::Bootstrap(error) => {
            if matches!(
                error,
                crate::official_quote::bootstrap::BootstrapError::Profile
            ) {
                FailureClass::Unsupported
            } else {
                FailureClass::Budget
            }
        }
        SourceControlFailure::Arithmetic
        | SourceControlFailure::Writer(crate::official_quote::writer_header::Error::Arithmetic)
        | SourceControlFailure::Table(crate::official_quote::table_metadata::Error::Arithmetic)
        | SourceControlFailure::Metadata(
            crate::official_quote::manifest_metadata::Error::Arithmetic,
        )
        | SourceControlFailure::List(crate::official_quote::list_v2::Error::Arithmetic)
        | SourceControlFailure::Manifest(crate::official_quote::manifest::Error::Arithmetic) => {
            FailureClass::Budget
        }
        _ => FailureClass::Unsupported,
    }
}
pub(crate) fn leaf(
    error: &prisena_iceberg::IcebergError<SourceControlFailure>,
) -> FailureClass<'_> {
    use prisena_iceberg::{IcebergError, JsonError};
    match error {
        IcebergError::Interrupted(error) | IcebergError::Json(JsonError::Interrupted(error)) => {
            current(error)
        }
        IcebergError::Allowance
        | IcebergError::Json(
            JsonError::Limit { .. }
            | JsonError::Allocation { .. }
            | JsonError::UnsupportedDepthLimit { .. },
        ) => FailureClass::Budget,
        IcebergError::Unsupported(_) => FailureClass::Unsupported,
        _ => FailureClass::Invalid,
    }
}
pub(crate) fn chain<'a>(error: &'a (dyn Error + 'static)) -> FailureClass<'a> {
    let mut next = Some(error);
    // These are closed native cause chains, not caller-supplied Error objects.
    // Bound the walk even if a future implementation accidentally cycles.
    for _ in 0..32 {
        let Some(error) = next else { break };
        if let Some(error) = error.downcast_ref::<SourceControlFailure>() {
            return current(error);
        }
        if let Some(error) =
            error.downcast_ref::<crate::official_quote::bootstrap::BootstrapError>()
        {
            return if matches!(
                error,
                crate::official_quote::bootstrap::BootstrapError::Profile
            ) {
                FailureClass::Unsupported
            } else {
                FailureClass::Budget
            };
        }
        if let Some(error) = error.downcast_ref::<prisena_ocf::complete::CompleteFailure<
            SourceControlFailure,
            prisena_capture::CaptureReservation,
        >>() {
            use prisena_ocf::complete::CompleteCause;
            return match error.cause() {
                CompleteCause::Interrupted(error) | CompleteCause::Resource(error) => {
                    current(error)
                }
                CompleteCause::Unsupported(_) => FailureClass::Unsupported,
                CompleteCause::Invalid(_) => FailureClass::Invalid,
            };
        }
        if let Some(error) =
            error.downcast_ref::<crate::schema_cache::CacheFailure<SourceControlFailure>>()
        {
            return match error {
                crate::schema_cache::CacheFailure::Current(error) => current(error),
                crate::schema_cache::CacheFailure::Depth => FailureClass::Unsupported,
            };
        }
        if let Some(error) = error.downcast_ref::<CaptureFailure>() {
            return FailureClass::Capture(error);
        }
        next = error.source();
    }
    FailureClass::Invalid
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum MetadataMode {
    JsonDeclarations,
    CompleteCurrent,
}
/// Decide from the same already admitted bytes/tree before referenced I/O.
/// JSON compatibility remains explicit for unqualified V1/V2 families and a
/// current manifest-list outside the selected local root profile. The same
/// borrowed lexical check allocates no path and performs no filesystem I/O.
/// Once CompleteCurrent is selected, no later failure can select JSON again.
pub(crate) fn mode(
    root: &std::path::Path,
    bytes: &[u8],
    inspection: &prisena_iceberg::IcebergInspection,
) -> Result<MetadataMode, AdapterFailure> {
    match crate::official_quote::table_metadata::quote(bytes, inspection) {
        Ok(_) => {
            use prisena_iceberg::snapshot_recipe::{
                SnapshotChoice, SnapshotRecipe, select_snapshot_recipe,
            };
            let local = match select_snapshot_recipe(inspection, SnapshotChoice::Current, || {
                Ok::<_, std::convert::Infallible>(())
            }) {
                Ok(SnapshotRecipe::ManifestList { location, .. }) => {
                    crate::local_reference::local_member_profile(root, location)
                }
                // This repair narrows only a known manifest-list reference.
                // Every other recipe/error retains the original quote-accepted
                // Complete selection and its later original refusal.
                Ok(_) | Err(_) => true,
            };
            Ok(if local {
                MetadataMode::CompleteCurrent
            } else {
                MetadataMode::JsonDeclarations
            })
        }
        Err(crate::official_quote::table_metadata::Error::Profile) => {
            Ok(MetadataMode::JsonDeclarations)
        }
        Err(crate::official_quote::table_metadata::Error::Arithmetic) => {
            Err(FailureClass::Budget.outcome())
        }
    }
}

/// Explicit proposed per-source permission, independent of compiled legacy
/// codecs. This candidate requires THIS round's complete source/artifact/backend/
/// C/native gates before adoption; cfg(feature) alone supplies no authority.
pub(crate) fn complete_codec_policy() -> prisena_ocf::complete::CompleteCodec {
    prisena_ocf::complete::CompleteCodec::NativeZlibRsDeflateV1
}

const COMPLETE_WARNING: &str = "The exact selected JSON is captured. Manifest metadata is captured only for an explicitly selected current Snapshot; other references remain declarations. Manifest counts and records remain declarations. Data/delete bodies, applied deletes, Preview and Query are unavailable; no historical or latest discovery is performed.";
const ROWS_WARNING: &str = "The exact selected JSON and current Snapshot manifests are captured. Row descriptors are closed for the finite local read-only profile. Preview and Query verify the captured current Snapshot; manifest record counts remain declarations. No historical/latest discovery or remote writes are performed.";
fn query_columns<P>(snapshot: &crate::snapshot_capture::CapturedSnapshot<P>) -> Vec<String> {
    if snapshot.row_members().is_none() {
        return Vec::new();
    }
    crate::ordinary_rows::selected_schema(snapshot.table_metadata(), snapshot.selection())
        .map(|schema| {
            schema
                .as_struct()
                .fields()
                .iter()
                .filter(|field| {
                    !field.name.is_empty()
                        && field.name.len() <= prisena_model::document::MAX_LABEL_BYTES
                        && !field.name.chars().any(char::is_control)
                })
                .map(|field| field.name.clone())
                .collect()
        })
        .unwrap_or_default()
}
fn payload_result(
    private_result: prisena_format_worker_runtime::AdapterPayload,
) -> prisena_format_worker_runtime::AdapterResult {
    prisena_format_worker_runtime::AdapterResult {
        private_result,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}
fn projection_error<E>(error: &crate::document_complete::ProjectionFailure<E>) -> AdapterFailure {
    match error {
        crate::document_complete::ProjectionFailure::Refused(
            crate::document_complete::Refusal::InvalidWindow
            | crate::document_complete::Refusal::UnknownOccurrence,
        ) => AdapterFailure::new("invalidWindow", "iceberg-metadata").with_static_developer_detail(
            "The Iceberg window or occurrence is invalid for the retained capture",
        ),
        crate::document_complete::ProjectionFailure::Refused(
            crate::document_complete::Refusal::Overview,
        ) => FailureClass::Unsupported.outcome(),
        crate::document_complete::ProjectionFailure::Refused(
            crate::document_complete::Refusal::InconsistentCapture,
        ) => AdapterFailure::new("adapterState", "iceberg-metadata"),
        _ => FailureClass::Budget.outcome(),
    }
}
#[track_caller]
fn budget_failure() -> AdapterFailure {
    AdapterFailure::new("icebergBudgetExceeded", "iceberg-metadata")
}
#[track_caller]
fn encoding_failure(cause: &crate::document_complete::EncodingCause) -> AdapterFailure {
    use crate::document_complete::EncodingCause;
    let detail = match cause {
        EncodingCause::Allocation => "Could not allocate the prepaid Iceberg Document buffer",
        EncodingCause::Model(_) => "The Iceberg Document failed validation before encoding",
        EncodingCause::Json(error) if error.is_io() => {
            "The Iceberg Document exceeded its fixed encoding buffer"
        }
        EncodingCause::Json(_) => "Could not serialize the validated Iceberg Document as JSON",
    };
    budget_failure().with_static_developer_detail(detail)
}
fn memory_error(error: prisena_format_worker_runtime::PayloadMemoryError) -> AdapterFailure {
    use prisena_format_worker_runtime::PayloadMemoryError;
    match error {
        PayloadMemoryError::Capacity => FailureClass::Budget.outcome(),
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
        PayloadMemoryError::Closed | PayloadMemoryError::Shutdown => {
            AdapterFailure::new("operationUnavailable", "iceberg-metadata")
        }
        PayloadMemoryError::Foreign | PayloadMemoryError::Invariant => {
            AdapterFailure::new("adapterState", "iceberg-metadata")
        }
    }
}
fn overview_quote<P>(
    root: &std::path::Path,
    job_id: &str,
    snapshot: &crate::snapshot_capture::CapturedSnapshot<P>,
) -> Result<u64, AdapterFailure> {
    let root_bytes = root.as_os_str().len();
    // Lossy path/name UTF8 uses at most3 bytes per original byte. The Job
    // ID clone and revision prefix+64 hex digits have separate source terms.
    // formatting's geometric request sum is <=4*max(len,8) per product.
    let text = root_bytes
        .checked_mul(6)
        .and_then(|n| n.checked_add(job_id.len().checked_mul(3)?))
        .and_then(|n| n.checked_add("Iceberg table".len()))
        .and_then(|n| n.checked_add(2 * ("iceberg-captured-sha256:".len() + 64)))
        .and_then(|n| n.checked_add(COMPLETE_WARNING.len().max(ROWS_WARNING.len())))
        .and_then(|n| {
            n.checked_add(
                snapshot
                    .rows_unavailable()
                    .map_or(0, |reason| reason.message().len()),
            )
        })
        .and_then(|n| n.checked_mul(4))
        .and_then(|n| n.checked_add(2 * std::mem::size_of::<String>()))
        .ok_or_else(|| FailureClass::Budget.outcome())?;
    let columns = if snapshot.row_members().is_some() {
        crate::ordinary_rows::selected_schema(snapshot.table_metadata(), snapshot.selection())
            .map(|schema| -> Result<usize, AdapterFailure> {
                let fields = schema.as_struct().fields();
                let mut bytes = crate::official_quote::layout_math::vector(
                    fields.len(),
                    std::alloc::Layout::new::<String>(),
                )
                .map_err(|_| FailureClass::Budget.outcome())?;
                for field in fields {
                    bytes = bytes
                        .checked_add(field.name.len())
                        .ok_or_else(|| FailureClass::Budget.outcome())?;
                }
                Ok(bytes)
            })
            .transpose()?
            .unwrap_or(0)
    } else {
        0
    };
    u64::try_from(
        text.checked_add(columns)
            .ok_or_else(|| FailureClass::Budget.outcome())?,
    )
    .map_err(|_| FailureClass::Budget.outcome())
}
impl crate::IcebergAdapter {
    pub(crate) fn open_complete<'a>(
        &self,
        request: crate::snapshot_capture::CaptureRequest<'a>,
        context: prisena_format_worker_runtime::JobExecutionContext,
        runtime: prisena_capture::CaptureRuntime,
        selected: crate::snapshot_capture::SelectedMetadata<'a>,
        mut control: crate::source_control::OriginalCaptureControl,
    ) -> Result<prisena_format_worker_runtime::AdapterResult, AdapterFailure> {
        use prisena_capture::ResourceDelta;
        use prisena_model::document::DocumentOverviewV1;
        use std::alloc::Layout;
        use std::sync::Arc;
        let job = request.job;
        let root = job
            .source
            .as_ref()
            .and_then(|source| source.local_table_root_path())
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "table-root"))?;
        let alive = {
            let runtime = runtime.clone();
            let context = context.clone();
            move || {
                runtime
                    .check_live()
                    .map_err(SourceControlFailure::Runtime)?;
                context
                    .authorize_read_attempt()
                    .map_err(SourceControlFailure::Current)
            }
        };
        let layout = Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(Layout::for_value(&alive))
            .map_err(|_| FailureClass::Budget.outcome())?
            .0
            .pad_to_align();
        let alive_payment = runtime
            .reserve(ResourceDelta::default().working_bytes(layout.size() as u64))
            .map_err(|error| FailureClass::Capture(&error).outcome())?;
        let alive: prisena_ocf::complete::CompleteCheck<SourceControlFailure> = Arc::new(alive);
        let captured = crate::snapshot_capture::capture_selected_snapshot(
            request,
            &mut control,
            alive.clone(),
            selected,
        )
        .map_err(|error| error.classification().outcome())?;
        let overview_payment = runtime
            .reserve(ResourceDelta::default().working_bytes(overview_quote(
                root,
                &job.job_id,
                &captured,
            )?))
            .map_err(|error| FailureClass::Capture(&error).outcome())?;
        let id = &job.job_id;
        let overview = DocumentOverviewV1 {
            session_id: id.clone(),
            source_name: root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Iceberg table".into()),
            source_path: root.display().to_string(),
            source_revision: format!(
                "iceberg-captured-sha256:{}",
                prisena_model::document::hex_of(&captured.revision())
            ),
            file_size: None,
            modified_at: None,
            warnings: if captured.row_members().is_some() {
                vec![ROWS_WARNING.into()]
            } else if let Some(reason) = captured.rows_unavailable() {
                vec![COMPLETE_WARNING.into(), reason.message().into()]
            } else {
                vec![COMPLETE_WARNING.into()]
            },
            query_columns: query_columns(&captured),
            query_tables: Vec::new(),
            query_catalog: None,
        };
        let projection = crate::document_complete::open_captured(
            &captured,
            &overview,
            &mut control,
        )
        .map_err(|error| match &error {
            crate::document_complete::ProjectionFailure::Current(error) => current(error).outcome(),
            _ => projection_error(&error),
        })?;
        let encoded = projection
            .encode()
            .map_err(|error| encoding_failure(error.cause()))?;
        if encoded.bytes().len() as u64 > job.result_policy.payload_bytes {
            return Err(AdapterFailure::new("resultTooLarge", "iceberg-document"));
        }
        let payload = encoded.into_open_payload(&mut control).map_err(|error| {
            use crate::document_complete::{OpenHandoffCause, ProjectionFailure};
            match error.cause() {
                ProjectionFailure::Current(OpenHandoffCause::Current(error)) => {
                    current(error).outcome()
                }
                ProjectionFailure::Current(OpenHandoffCause::Receiver(error)) => {
                    memory_error(*error)
                }
                ProjectionFailure::Current(
                    OpenHandoffCause::ForeignCapture | OpenHandoffCause::MissingOpenReceiver,
                ) => AdapterFailure::new("adapterState", "iceberg-metadata"),
                _ => FailureClass::Budget.outcome(),
            }
        })?;
        drop(overview);
        drop(overview_payment);
        drop(alive);
        drop(alive_payment);
        drop(control);
        #[cfg(feature = "test-support")]
        self.before_final_verification(job.read_policy)?;
        // Unchanged independent audit/receiver/source fence/drain/seal sequence.
        // Failure drops this real payload; it cannot return to JSON selection.
        captured
            .publish(&self.complete_sessions, id, job, &context)
            .map_err(|error| error.classification().outcome())?;
        Ok(prisena_format_worker_runtime::AdapterResult {
            private_result: payload,
            published_session_id: None,
            query_run: None,
            generation_result: None,
        })
    }
    pub(crate) fn complete_session(
        &self,
        id: &str,
    ) -> Result<Option<CompleteSession>, AdapterFailure> {
        match self.complete_sessions.get(id, "iceberg-projection") {
            Ok(snapshot) => Ok(Some(snapshot)),
            Err(error) if error.code == "unknownSession" => Ok(None),
            Err(error) => Err(error),
        }
    }
    pub(crate) fn project_complete(
        &self,
        snapshot: CompleteSession,
        projection: prisena_format_worker_runtime::RetainedProjectionRequest,
        request: crate::projection_request::Request,
        default: Option<crate::document::Section>,
    ) -> Result<prisena_format_worker_runtime::AdapterResult, AdapterFailure> {
        let memory = projection
            .memory
            .as_ref()
            .ok_or_else(|| AdapterFailure::new("projectionContextUnavailable", "iceberg"))?;
        let mut control = crate::source_control::RetainedProjectionControl::new(memory);
        let page = match request {
            crate::projection_request::Request::Complete(request) => {
                crate::document_complete::page(&snapshot, request, &mut control)
            }
            crate::projection_request::Request::Legacy(request) => {
                crate::document_complete::legacy_page(
                    &snapshot,
                    request.section.or(default),
                    request.offset,
                    &mut control,
                )
            }
        }
        .map_err(|error| match &error {
            crate::document_complete::ProjectionFailure::Current(error) => memory_error(*error),
            _ => projection_error(&error),
        })?;
        let encoded = page
            .encode()
            .map_err(|error| encoding_failure(error.cause()))?;
        let payload = encoded
            .into_payload(&mut control)
            .map_err(|error| match error.cause() {
                crate::document_complete::ProjectionFailure::Current(error) => memory_error(*error),
                error => projection_error(error),
            })?;
        Ok(payload_result(payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_current_source_and_original_deadline_causes_are_not_formatted_or_reclassified() {
        let original = AdapterFailure::new("sourceChanged", "actual-selected-member");
        let error = SourceControlFailure::Current(original.clone());
        let (class, requested, count) = crate::ocf_import::observe_test_requests(|| chain(&error));
        assert_eq!((requested, count), (0, 0));
        assert_eq!(class.outcome(), original);
        assert_eq!(
            current(&SourceControlFailure::Runtime(CaptureFailure::Canceled)).outcome(),
            AdapterFailure::canceled()
        );
        assert_eq!(
            current(&SourceControlFailure::Runtime(
                CaptureFailure::DeadlineExceeded { limit_millis: 1 }
            ))
            .outcome()
            .code,
            "openDeadlineExceeded"
        );
        assert_eq!(
            current(&SourceControlFailure::Writer(
                crate::official_quote::writer_header::Error::Profile
            ))
            .outcome()
            .code,
            "icebergUnsupported"
        );
        assert_eq!(
            current(&SourceControlFailure::Arithmetic).outcome().code,
            "icebergBudgetExceeded"
        );
        for error in [
            crate::official_quote::bootstrap::BootstrapError::Profile,
            crate::official_quote::bootstrap::BootstrapError::Arithmetic,
            crate::official_quote::bootstrap::BootstrapError::Poisoned,
            crate::official_quote::bootstrap::BootstrapError::Reentrant,
            crate::official_quote::bootstrap::BootstrapError::OwnerMismatch,
        ] {
            let wrapped = SourceControlFailure::Bootstrap(error);
            let ((direct, wrapped), requested, count) =
                crate::ocf_import::observe_test_requests(|| (chain(&error), chain(&wrapped)));
            assert_eq!((requested, count), (0, 0));
            assert_eq!(direct.outcome(), wrapped.outcome());
        }
        assert_eq!(
            memory_error(prisena_format_worker_runtime::PayloadMemoryError::Closed).code,
            "operationUnavailable"
        );
        assert_eq!(
            memory_error(prisena_format_worker_runtime::PayloadMemoryError::Invariant).code,
            "adapterState"
        );
    }
    #[test]
    fn json_v1_and_unqualified_v2_compatibility_mode_is_a_borrowed_pre_source_decision() {
        for version in [1, 2] {
            let mut metadata = serde_json::json!({
                "format-version":version,
                "current-snapshot-id":99,
                "snapshots":[{"snapshot-id":99,"timestamp-ms":1,"manifest-list":"missing.avro"}]
            });
            if version == 1 {
                metadata["schema"] = serde_json::json!({"type":"struct","fields":[]});
            } else {
                metadata["schemas"] =
                    serde_json::json!([{"type":"struct","schema-id":0,"fields":[]}]);
                metadata["current-schema-id"] = 0.into();
                metadata["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":[]}]);
                metadata["default-spec-id"] = 0.into();
                metadata["sort-orders"] = serde_json::json!([{"order-id":0,"fields":[]}]);
                metadata["default-sort-order-id"] = 0.into();
                metadata["snapshots"][0]["sequence-number"] = 0.into();
            }
            // Deliberately omit official Complete prerequisites such as the
            // table location: valid declarations still select JSON mode.
            let raw = serde_json::to_vec(&metadata).unwrap();
            let inspection =
                prisena_iceberg::inspect(&raw, || Ok::<_, std::convert::Infallible>(())).unwrap();
            let (selected, requested, allocations) =
                crate::ocf_import::observe_test_requests(|| {
                    mode(std::path::Path::new("/selected/table"), &raw, &inspection)
                });
            assert_eq!(selected.unwrap(), MetadataMode::JsonDeclarations);
            assert_eq!((requested, allocations), (0, 0));
        }
    }

    #[test]
    fn complete_selection_requires_a_local_current_reference_before_any_referenced_io() {
        let original =
            include_bytes!("../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json");
        let mut value: serde_json::Value = serde_json::from_slice(original).unwrap();
        let root = std::path::Path::new("/selected/table");
        for (reference, expected) in [
            (
                "s3://display-only-bucket/unopened-list.avro",
                MetadataMode::JsonDeclarations,
            ),
            (
                "file:///outside/unopened-list.avro",
                MetadataMode::JsonDeclarations,
            ),
            ("../unopened-list.avro", MetadataMode::JsonDeclarations),
            ("metadata/missing-list.avro", MetadataMode::CompleteCurrent),
            (
                "/selected/table/metadata/missing-list.avro",
                MetadataMode::CompleteCurrent,
            ),
            (
                "file:///selected/table/metadata/missing-list.avro",
                MetadataMode::CompleteCurrent,
            ),
        ] {
            value["snapshots"][0]["manifest-list"] = reference.into();
            let raw = serde_json::to_vec(&value).unwrap();
            let inspection =
                prisena_iceberg::inspect(&raw, || Ok::<_, std::convert::Infallible>(())).unwrap();
            assert!(crate::official_quote::table_metadata::quote(&raw, &inspection).is_ok());
            let (selected, requested, allocations) =
                crate::ocf_import::observe_test_requests(|| mode(root, &raw, &inspection));
            assert_eq!(selected.unwrap(), expected, "{reference}");
            assert_eq!(
                (requested, allocations),
                (0, 0),
                "borrowed local profile decision"
            );
        }
    }

    #[test]
    fn an_invalid_current_recipe_after_a_successful_quote_still_selects_complete() {
        let mut value: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"
        ))
        .unwrap();
        value["snapshots"][0]["manifest-list"] = "".into();
        let raw = serde_json::to_vec(&value).unwrap();
        let inspection =
            prisena_iceberg::inspect(&raw, || Ok::<_, std::convert::Infallible>(())).unwrap();
        assert!(crate::official_quote::table_metadata::quote(&raw, &inspection).is_ok());
        assert!(
            prisena_iceberg::snapshot_recipe::select_snapshot_recipe(
                &inspection,
                prisena_iceberg::snapshot_recipe::SnapshotChoice::Current,
                || Ok::<_, std::convert::Infallible>(()),
            )
            .is_err()
        );
        let (selected, requested, allocations) = crate::ocf_import::observe_test_requests(|| {
            mode(std::path::Path::new("/selected/table"), &raw, &inspection)
        });
        assert_eq!(selected.unwrap(), MetadataMode::CompleteCurrent);
        assert_eq!((requested, allocations), (0, 0));
    }
    #[test]
    fn a_legacy_manifest_array_keeps_the_original_quote_profile_decision() {
        let raw = br#"{"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":10,"snapshots":[{"snapshot-id":10,"timestamp-ms":1,"manifests":["metadata/manifest.avro"]}]}"#;
        let inspection =
            prisena_iceberg::inspect(raw, || Ok::<_, std::convert::Infallible>(())).unwrap();
        assert!(matches!(
            prisena_iceberg::snapshot_recipe::select_snapshot_recipe(
                &inspection,
                prisena_iceberg::snapshot_recipe::SnapshotChoice::Current,
                || Ok::<_, std::convert::Infallible>(()),
            )
            .unwrap(),
            prisena_iceberg::snapshot_recipe::SnapshotRecipe::LegacyManifestArray { .. }
        ));
        assert!(matches!(
            crate::official_quote::table_metadata::quote(raw, &inspection),
            Err(crate::official_quote::table_metadata::Error::Profile)
        ));
        let (selected, requested, allocations) = crate::ocf_import::observe_test_requests(|| {
            mode(std::path::Path::new("/selected/table"), raw, &inspection)
        });
        assert_eq!(selected.unwrap(), MetadataMode::JsonDeclarations);
        assert_eq!((requested, allocations), (0, 0));
    }
}
