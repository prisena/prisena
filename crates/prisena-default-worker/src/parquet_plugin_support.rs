//! Worker glue shared by the statically compiled Parquet plugin adapters.
//!
//! Each Parquet plugin owns its Session model, private request/result DTOs and
//! routes in its own adapter module. What lives here is plugin-neutral: the
//! Job-bound capture control for the public leaf reader, frozen Open-budget
//! validation, bounded payload encoding, source-authority failure mapping,
//! generation progress, and the catalog declaration builders for the
//! host-managed Parquet Function schemas.
#![cfg_attr(prisena_plugin_selected, allow(dead_code))]

use std::io;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationAuthorityKindV1, OperationClassV1, OperationDeclarationV1,
    PARQUET_FRONTEND_CONTRACT_REVISION_V2, QueryEvidenceBindingV1, QueryEvidenceDeclarationV1,
    QueryEvidenceKindV1, QueryExecutionLocusV1, QueryImplementationDeclarationV1,
    QueryProfileIdentityV1, QuerySettingDescriptorV1, QuerySourceBindingKindV1, Sha256Digest,
    managed_frontend_contracts_v1,
};
use prisena_format_worker_runtime::{AdapterFailure, AdapterReadPolicy, JobExecutionContext};
#[cfg(feature = "generate-parquet")]
use prisena_generator::{GenerationError, GenerationObserver, WriterProgress};
use prisena_model::{OpenBudgetPolicy, ParquetOpenBudget};
use prisena_parquet::ParquetCaptureControl;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    InspectionTargetKind, OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind,
};

const MIB: u64 = 1024 * 1024;

/// The host-managed Parquet frontend contract every Parquet plugin declares.
pub(crate) fn parquet_frontend_profile() -> PrivateProfileDeclaration {
    let digest = managed_frontend_contracts_v1()
        .into_iter()
        .find(|contract| {
            contract.format_id == "parquet"
                && contract
                    .semantic_inputs
                    .iter()
                    .any(|input| input.revision == PARQUET_FRONTEND_CONTRACT_REVISION_V2)
        })
        .expect("the managed catalog contains the Parquet frontend contract")
        .digest_sha256;
    PrivateProfileDeclaration {
        profile_id: "frontend.parquet.v2".into(),
        kind: PrivateProfileKind::Frontend,
        sha256: digest,
    }
}

pub(crate) struct WorkerCaptureControl {
    context: JobExecutionContext,
    started: Instant,
    deadline: Duration,
    maximum_source_bytes: u64,
    retained_headroom: u64,
    admitted: std::sync::atomic::AtomicU64,
    delivered: std::sync::atomic::AtomicU64,
    failure: Mutex<Option<AdapterFailure>>,
}

impl WorkerCaptureControl {
    pub(crate) fn new(
        context: JobExecutionContext,
        deadline: Duration,
        maximum_source_bytes: u64,
        retained_headroom: u64,
    ) -> Self {
        Self {
            context,
            started: Instant::now(),
            deadline,
            maximum_source_bytes,
            retained_headroom,
            admitted: std::sync::atomic::AtomicU64::new(0),
            delivered: std::sync::atomic::AtomicU64::new(0),
            failure: Mutex::new(None),
        }
    }

    fn check(&self) -> Result<(), AdapterFailure> {
        self.context.check_cancelled()?;
        if self.started.elapsed() >= self.deadline {
            Err(AdapterFailure::new("openDeadlineExceeded", "open"))
        } else {
            Ok(())
        }
    }

    fn retain_failure(&self, result: Result<(), AdapterFailure>) -> Result<(), String> {
        if let Err(failure) = &result
            && let Ok(mut retained) = self.failure.lock()
        {
            *retained = Some(failure.clone());
        }
        result.map_err(|failure| format!("{}:{}", failure.code, failure.subject))
    }

    pub(crate) fn failure_or(&self, code: &str, subject: &str) -> AdapterFailure {
        self.failure
            .lock()
            .ok()
            .and_then(|failure| failure.clone())
            .unwrap_or_else(|| AdapterFailure::new(code, subject))
    }
}

impl ParquetCaptureControl for WorkerCaptureControl {
    fn check_live(&self) -> Result<(), String> {
        self.retain_failure(self.check())
    }

    fn checkpoint(&self, completed_units: u64, total_units: Option<u64>) -> Result<(), String> {
        self.context
            .report_progress("capture", completed_units, total_units);
        self.retain_failure(self.check())
    }

    fn before_metadata_read(&self, bytes: u64) -> Result<(), String> {
        let result = self.check().and_then(|()| {
            self.context.authorize_read_attempt()?;
            self.admitted
                .fetch_update(
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                    |total| {
                        total
                            .checked_add(bytes)
                            .filter(|next| *next <= self.maximum_source_bytes)
                    },
                )
                .map(|_| ())
                .map_err(|_| AdapterFailure::new("openSourceByteLimit", "open"))
        });
        self.retain_failure(result)
    }

    fn after_metadata_read(&self, requested: u64, delivered: u64) -> Result<(), String> {
        let result = self.context.admit_read_completion().and_then(|()| {
            self.delivered
                .fetch_update(
                    std::sync::atomic::Ordering::AcqRel,
                    std::sync::atomic::Ordering::Acquire,
                    |total| total.checked_add(delivered),
                )
                .map(|_| ())
                .map_err(|_| AdapterFailure::new("openSourceByteLimit", "open"))?;
            if delivered < requested {
                self.admitted
                    .fetch_sub(requested - delivered, std::sync::atomic::Ordering::AcqRel);
            }
            Ok(())
        });
        self.retain_failure(result)
    }

    fn retained_byte_limit(&self) -> Option<u64> {
        Some(self.retained_headroom)
    }
}

#[cfg(feature = "generate-parquet")]
pub(crate) struct WorkerGenerationObserver<'a> {
    pub(crate) context: &'a JobExecutionContext,
    pub(crate) total_outputs: u32,
}

#[cfg(feature = "generate-parquet")]
impl GenerationObserver for WorkerGenerationObserver<'_> {
    fn checkpoint(&self) -> Result<(), GenerationError> {
        self.context
            .check_cancelled()
            .map_err(|failure| GenerationError::new(&failure.code, failure.subject))
    }

    fn update(&self, progress: WriterProgress) {
        self.context.report_generation_progress(
            "generating",
            Some(progress.table.as_str()),
            Some(progress.format.as_str()),
            progress.rows_written,
            progress.completed_outputs,
            self.total_outputs,
        );
    }
}

#[cfg(feature = "generate-parquet")]
pub(crate) fn generation_failure(error: GenerationError) -> AdapterFailure {
    if error.code == "canceled" {
        AdapterFailure::canceled()
    } else {
        AdapterFailure::new(&error.code, "generation")
    }
}

pub(crate) fn resolve_open_budget(
    requested: Option<ParquetOpenBudget>,
    worker: AdapterReadPolicy,
) -> Result<ParquetOpenBudget, AdapterFailure> {
    let maximum = OpenBudgetPolicy::default().parquet;
    let mut policy = requested.unwrap_or_else(|| maximum.clone());
    let values = [
        policy.subject_retained_bytes,
        policy.footer_bytes,
        policy.schema_fields,
        policy.row_groups,
        policy.column_chunks,
        policy.pages,
        policy.page_header_bytes,
        policy.offset_index_bytes_per_subject,
        policy.offset_index_bytes_per_session,
    ];
    let maxima = [
        maximum.subject_retained_bytes,
        maximum.footer_bytes,
        maximum.schema_fields,
        maximum.row_groups,
        maximum.column_chunks,
        maximum.pages,
        maximum.page_header_bytes,
        maximum.offset_index_bytes_per_subject,
        maximum.offset_index_bytes_per_session,
    ];
    if values.contains(&0)
        || values
            .iter()
            .zip(maxima)
            .any(|(value, maximum)| *value > maximum)
    {
        return Err(AdapterFailure::new("invalidOpenBudget", "parquet"));
    }
    let worker_limit = worker
        .session_retained_mib
        .checked_mul(MIB)
        .ok_or_else(|| AdapterFailure::new("openBudgetOverflow", "session"))?;
    policy.subject_retained_bytes = policy.subject_retained_bytes.min(worker_limit);
    if policy.subject_retained_bytes == 0 {
        return Err(AdapterFailure::new("invalidOpenBudget", "session"));
    }
    Ok(policy)
}

pub(crate) fn decode<T: for<'de> Deserialize<'de>>(
    bytes: &[u8],
    subject: &str,
) -> Result<T, AdapterFailure> {
    serde_json::from_slice(bytes).map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))
}

pub(crate) fn encode(value: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    serde_json::to_vec(value).map_err(|_| AdapterFailure::new("privateResult", "serialization"))
}

// Serialize directly from the retained Query output, without a second full
// serde_json::Value tree. A valid oversized result is a Job capacity failure,
// so reject it before constructing the success envelope. This bounds encoded
// payload accumulation, not DataFusion execution or retained-row allocation.
pub(crate) fn encode_query_result(
    value: &impl Serialize,
    maximum_bytes: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    let mut writer = QueryResultWriter {
        bytes: Vec::new(),
        maximum_bytes: usize::try_from(maximum_bytes).unwrap_or(usize::MAX),
        exceeded: false,
    };
    match serde_json::to_writer(&mut writer, value) {
        Ok(()) => Ok(writer.bytes),
        Err(_) if writer.exceeded => Err(AdapterFailure::new("resultTooLarge", "result")),
        Err(_) => Err(AdapterFailure::new("privateResult", "serialization")),
    }
}

struct QueryResultWriter {
    bytes: Vec<u8>,
    maximum_bytes: usize,
    exceeded: bool,
}

impl io::Write for QueryResultWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.maximum_bytes.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::Error::other("query result exceeds the payload budget"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn current_thread_runtime(
    subject: &str,
) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AdapterFailure::new("runtimeUnavailable", subject))
}

pub(crate) fn source_access_failure(
    error: prisena_format_worker_runtime::AdapterSourceAccessError,
) -> AdapterFailure {
    match error {
        prisena_format_worker_runtime::AdapterSourceAccessError::Revoked => {
            AdapterFailure::new("connectionRevisionRevoked", "source")
        }
        prisena_format_worker_runtime::AdapterSourceAccessError::Released => {
            AdapterFailure::new("sourceReleased", "source")
        }
        prisena_format_worker_runtime::AdapterSourceAccessError::OutsideScope => {
            AdapterFailure::new("sourceOutsideScope", "source")
        }
        prisena_format_worker_runtime::AdapterSourceAccessError::SourceChanged => {
            AdapterFailure::new("sourceChanged", "source")
        }
    }
}

pub(crate) fn function(
    function_id: &str,
    requires: &[&str],
    frontend_profile_id: &str,
) -> AdapterFunctionDeclaration {
    AdapterFunctionDeclaration {
        function_id: function_id.into(),
        requires: requires.iter().map(|value| (*value).into()).collect(),
        frontend_profile_id: frontend_profile_id.into(),
    }
}

pub(crate) fn production_operation(
    operation_key: &str,
    function_id: &str,
    class: OperationClassV1,
    requires: &[&str],
    required_authority: Vec<OperationAuthorityKindV1>,
    editor_profile_id: Option<String>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    let request = profile(
        &format!("schema.{operation_key}.request"),
        PrivateProfileKind::RequestSchema,
    );
    let response = profile(
        &format!("schema.{operation_key}.result"),
        PrivateProfileKind::ResultSchema,
    );
    profiles.extend([request.clone(), response.clone()]);
    let (query, settings_profile_id, evidence_profile_ids) =
        if class == OperationClassV1::EngineExecution {
            let settings = profile(
                "settings.datafusion.parquet.v1",
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                (
                    "evidence.datafusion.raw.parquet.v1",
                    QueryEvidenceKindV1::Raw,
                ),
                (
                    "evidence.datafusion.map.parquet.v1",
                    QueryEvidenceKindV1::Map,
                ),
                (
                    "evidence.datafusion.profile.parquet.v1",
                    QueryEvidenceKindV1::Profile,
                ),
                (
                    "evidence.datafusion.metrics.parquet.v1",
                    QueryEvidenceKindV1::Metrics,
                ),
                (
                    "evidence.datafusion.plan-only.parquet.v1",
                    QueryEvidenceKindV1::PlanOnly,
                ),
            ]
            .map(|(id, kind)| (profile(id, PrivateProfileKind::Evidence), kind));
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = profiles
                .iter()
                .find(|profile| Some(&profile.profile_id) == editor_profile_id.as_ref())
                .expect("the Parquet Query editor profile is declared");
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![InspectionTargetKindV1::ParquetFile],
                engine_id: "datafusion".into(),
                engine_display_name: "DataFusion".into(),
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
                source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
                default_for_owned_session: true,
                settings_schema: query_profile(&settings),
                settings: datafusion_setting_descriptors(),
                editor_profile: query_profile(editor),
                evidence: evidence
                    .iter()
                    .map(|(profile, kind)| QueryEvidenceDeclarationV1 {
                        kind: *kind,
                        profile: query_profile(profile),
                        execution_binding: if *kind == QueryEvidenceKindV1::PlanOnly {
                            QueryEvidenceBindingV1::PlanOnly
                        } else {
                            QueryEvidenceBindingV1::SameExecution
                        },
                        required: false,
                    })
                    .collect(),
            };
            (
                Some(query),
                Some(settings.profile_id),
                evidence
                    .into_iter()
                    .map(|(profile, _)| profile.profile_id)
                    .collect(),
            )
        } else {
            (None, None, Vec::new())
        };
    AdapterOperationDeclaration {
        operation: OperationDeclarationV1 {
            operation_key: operation_key.into(),
            function_id: function_id.into(),
            class,
            request_schema_sha256: request.sha256.clone(),
            response_schema_sha256: response.sha256.clone(),
            max_request_bytes: 1024 * 1024,
            max_response_bytes: crate::catalog::declared_response_bytes(class),
            cancellable: !matches!(
                class,
                OperationClassV1::RetainedProjection | OperationClassV1::Control
            ),
            requires_execution_permit: class == OperationClassV1::EngineExecution,
            required_authority,
            opened_target_kind: (class == OperationClassV1::Open)
                .then_some(InspectionTargetKindV1::ParquetFile),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::ParquetFile],
        profiles: OperationProfiles {
            request_profile_id: request.profile_id,
            result_profile_id: response.profile_id,
            settings_profile_id,
            evidence_profile_ids,
            editor_profile_id,
        },
    }
}

pub(crate) fn query_profile(profile: &PrivateProfileDeclaration) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile.profile_id.clone(),
        sha256: profile.sha256.clone(),
    }
}

pub(crate) fn query_profile_identity(profile_id: &str) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile_id.into(),
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

pub(crate) fn datafusion_setting_descriptors() -> Vec<QuerySettingDescriptorV1> {
    vec![
        QuerySettingDescriptorV1::NullableInteger {
            key: "queryEngine.memoryLimitMib".into(),
            display_name: "Memory limit (MiB)".into(),
            minimum: 256,
            maximum: 1_048_576,
            default: None,
        },
        QuerySettingDescriptorV1::Boolean {
            key: "queryEngine.diskSpill".into(),
            display_name: "Disk spill".into(),
            default: true,
        },
        QuerySettingDescriptorV1::Integer {
            key: "queryEngine.targetPartitions".into(),
            display_name: "Target partitions".into(),
            minimum: 0,
            maximum: 64,
            default: 0,
        },
        QuerySettingDescriptorV1::Integer {
            key: "queryEngine.batchSize".into(),
            display_name: "Batch size".into(),
            minimum: 512,
            maximum: 65_536,
            default: 8_192,
        },
        QuerySettingDescriptorV1::Boolean {
            key: "queryEngine.parquetPushdownFilters".into(),
            display_name: "Parquet filter pushdown".into(),
            default: false,
        },
    ]
}

pub(crate) fn profile(profile_id: &str, kind: PrivateProfileKind) -> PrivateProfileDeclaration {
    PrivateProfileDeclaration {
        profile_id: profile_id.into(),
        kind,
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

pub(crate) fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}

pub(crate) fn query_revision(source_revision: &str) -> String {
    if prisena_format_plugin_contract::grpc::valid_wire_id(source_revision, 160) {
        source_revision.to_owned()
    } else {
        let digest = format!("{:x}", Sha256::digest(source_revision.as_bytes()));
        format!("revision-{}", &digest[..24])
    }
}

/// Each compiled adapter supplies only its own declaration-only wire contract.
/// Artifact receipts still bind implementation bytes; shared engine profiles
/// keep their separately versioned meanings.
pub(crate) fn bind_parquet_wire_contract(
    mut contribution: AdapterContribution,
    plugin_id: &str,
    document: &str,
) -> AdapterContribution {
    assert!(
        document.len() <= 1024 * 1024,
        "private contract exceeds its bound"
    );
    let contract: serde_json::Value =
        serde_json::from_str(document).expect("compiled private schema JSON");
    assert_eq!(contract["schemaVersion"], "prisena-plugin-wire-contract-v1");
    assert_eq!(
        contract["pluginId"], plugin_id,
        "private schema has another producer"
    );
    for declaration in &mut contribution.operations {
        let key = &declaration.operation.operation_key;
        let definition = contract["operations"]
            .get(key)
            .expect("operation has a private wire contract");
        for (direction, id, digest_slot) in [
            (
                "request",
                &mut declaration.profiles.request_profile_id,
                &mut declaration.operation.request_schema_sha256,
            ),
            (
                "result",
                &mut declaration.profiles.result_profile_id,
                &mut declaration.operation.response_schema_sha256,
            ),
        ] {
            let profile = contribution
                .profiles
                .iter_mut()
                .find(|profile| &profile.profile_id == id)
                .expect("private profile belongs to its adapter");
            assert!(
                definition.get(direction).is_some(),
                "wire schema direction is missing"
            );
            let profile_id = format!("{}.schema2", profile.profile_id);
            let canonical = canonical_schema_value(&serde_json::json!({
                "schemaVersion": contract["schemaVersion"], "pluginId": plugin_id,
                "profileId": profile_id, "semantics": contract["semantics"],
                "semanticsRevision": definition["semanticsRevision"], "schema": definition[direction],
            }));
            let sha = digest(&serde_json::to_vec(&canonical).expect("canonical private schema"));
            *id = profile_id.clone();
            profile.profile_id = profile_id;
            profile.sha256 = sha.clone();
            *digest_slot = sha;
        }
    }
    contribution
}

fn canonical_schema_value(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(object) => {
            let mut entries = object.iter().collect::<Vec<_>>();
            entries.sort_by_key(|(key, _)| *key);
            serde_json::Value::Object(
                entries
                    .into_iter()
                    .map(|(key, value)| (key.clone(), canonical_schema_value(value)))
                    .collect(),
            )
        }
        serde_json::Value::Array(array) => {
            serde_json::Value::Array(array.iter().map(canonical_schema_value).collect())
        }
        value => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_wire_identity_is_local_to_the_changed_profile() {
        fn contribution() -> AdapterContribution {
            let mut profiles = Vec::new();
            let operations = ["parquet.open.v1", "parquet.preview.v1"]
                .into_iter()
                .map(|key| {
                    production_operation(
                        key,
                        "parquet.open",
                        OperationClassV1::Open,
                        &[],
                        vec![],
                        None,
                        &mut profiles,
                    )
                })
                .collect();
            AdapterContribution {
                adapter_id: "test".into(),
                format_id: "parquet".into(),
                inspection_target_kinds: vec![],
                functions: vec![],
                profiles,
                operations,
                production_ready: false,
            }
        }
        let document = serde_json::json!({"schemaVersion":"prisena-plugin-wire-contract-v1", "pluginId":"test",
            "semantics":{"lifetime":"scoped"}, "operations":{
                "parquet.open.v1":{"request":{"type":"object"},"result":{"type":"object"},"semanticsRevision":"one"},
                "parquet.preview.v1":{"request":{"type":"object"},"result":{"type":"object"},"semanticsRevision":"one"}}});
        let original = bind_parquet_wire_contract(contribution(), "test", &document.to_string());
        let pretty = bind_parquet_wire_contract(
            contribution(),
            "test",
            &serde_json::to_string_pretty(&document).unwrap(),
        );
        assert_eq!(original, pretty);
        let mut changed = document.clone();
        changed["operations"]["parquet.open.v1"]["result"]["properties"] =
            serde_json::json!({"newField":{"type":"integer"}});
        let changed = bind_parquet_wire_contract(contribution(), "test", &changed.to_string());
        assert_eq!(
            original.operations[0].operation.request_schema_sha256,
            changed.operations[0].operation.request_schema_sha256
        );
        assert_ne!(
            original.operations[0].operation.response_schema_sha256,
            changed.operations[0].operation.response_schema_sha256
        );
        assert_eq!(original.operations[1], changed.operations[1]);
        assert!(
            original.operations[0]
                .profiles
                .result_profile_id
                .ends_with(".schema2")
        );
        assert!(
            std::panic::catch_unwind(|| bind_parquet_wire_contract(
                contribution(),
                "another",
                &document.to_string()
            ))
            .is_err()
        );
    }

    #[test]
    fn query_payload_limit_counts_encoded_utf8_and_json_escaping() {
        let value = serde_json::json!({"value": "水\n\"\\"});
        let expected = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            encode_query_result(&value, expected.len() as u64).unwrap(),
            expected
        );
        let failure = encode_query_result(&value, expected.len() as u64 - 1).unwrap_err();
        assert_eq!(failure, AdapterFailure::new("resultTooLarge", "result"));
    }
}
