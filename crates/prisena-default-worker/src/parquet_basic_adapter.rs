//! The non-shipping `parquet-basic` plugin's native adapter.
//!
//! It implements only the accepted minimum Open contract: validate one local
//! standalone Parquet file through the public leaf reader, then publish and
//! retain its source identity and Revision. It keeps no structure arena,
//! offers no Preview, Query or Generate, and shares no Session, DTO or result
//! encoding with the default Parquet adapter.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::grpc_wire::{OwnerKind, OwnerReference};
use prisena_format_plugin_contract::{
    OperationAuthorityKindV1, OperationClassV1, PlatformIdentity,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use prisena_model::{OpenBudgetPolicy, ParquetOpenBudget, RemoteReadBudgetPolicy};
use prisena_parquet::{ensure_unchanged, inspect_parquet_file_with_control};
use serde::Deserialize;

use crate::adapter::DefaultFormatAdapter;
use crate::catalog::{AdapterContribution, InspectionTargetKind, PrivateProfileKind};
use crate::parquet_plugin_support::{
    WorkerCaptureControl, decode, encode, function, parquet_frontend_profile, production_operation,
    profile, resolve_open_budget, source_access_failure,
};
use crate::parquet_source::local_open_path;
use crate::session_admission::SessionAdmission;

const OPEN_RESULT_SCHEMA: &str = "prisena-parquet-basic-open-result-v1";

pub(crate) struct ParquetBasicAdapter {
    sessions: Mutex<BTreeMap<String, BasicSession>>,
    admission: Arc<SessionAdmission>,
}

/// The whole retained Session: its owner Window, nothing more.
struct BasicSession {
    window_id: String,
}

/// The host-owned Open request fields this plugin accepts; it serves only a
/// standalone local file, so a table member or remote read is refused.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BasicOpenRequest {
    #[serde(default)]
    table_member: Option<String>,
    #[serde(default)]
    open_budget: Option<ParquetOpenBudget>,
    #[serde(default, rename = "remoteReadBudget")]
    _remote_read_budget: Option<RemoteReadBudgetPolicy>,
}

impl ParquetBasicAdapter {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            sessions: Mutex::new(BTreeMap::new()),
            admission,
        }
    }

    fn open(
        &self,
        job: &AdapterJob,
        request: BasicOpenRequest,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let source = job
            .source
            .as_ref()
            .cloned()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "source"))?;
        if source.is_remote() || request.table_member.is_some() {
            return Err(AdapterFailure::new("unsupportedSource", "basic-local-file"));
        }
        let path = local_open_path(&source, None)?;
        let open_budget = resolve_open_budget(request.open_budget, job.read_policy)?;
        let session_id = format!("session-{}", job.job_id);
        let window_id = job
            .owner
            .window_id
            .clone()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let capture = Arc::new(WorkerCaptureControl::new(
            context.clone(),
            Duration::from_secs(job.read_policy.open_deadline_seconds),
            OpenBudgetPolicy::default()
                .common
                .metadata_source_read_bytes,
            self.admission.retained_headroom(job.read_policy)?,
        ));
        context.check_cancelled()?;
        context.report_progress("validate", 0, None);
        // The leaf reader performs the Parquet validation; this plugin keeps
        // only the identity it publishes and drops the structure arena.
        let (subject, overview) =
            inspect_parquet_file_with_control(&path, 0, &open_budget, capture.clone()).map_err(
                |_| {
                    if context.is_cancelled() {
                        AdapterFailure::canceled()
                    } else {
                        capture.failure_or("parquetCaptureFailed", "basic-open")
                    }
                },
            )?;
        context.authorize_read_attempt()?;
        source
            .authorize_local_path(subject.path())
            .map_err(source_access_failure)?;
        ensure_unchanged(&subject).map_err(|_| AdapterFailure::new("sourceChanged", "revision"))?;
        context.admit_read_completion()?;
        context.check_cancelled()?;
        drop(subject);
        let private_result = encode(&serde_json::json!({
            "schemaVersion": OPEN_RESULT_SCHEMA,
            "overview": {
                "sessionId": session_id,
                "sourceName": overview.source_name,
                "sourcePath": overview.source_path,
                "sourceRevision": overview.source_revision,
                "fileSize": overview.file_size,
                "modifiedAt": overview.modified_at,
                "warnings": overview.warnings,
            },
        }))?;
        let retained_bytes = private_result.len() as u64;
        let reservation = self
            .admission
            .reserve(&session_id, retained_bytes, job.read_policy)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| AdapterFailure::new("adapterState", "basic-session"))?;
        if sessions.contains_key(&session_id) {
            return Err(AdapterFailure::new("duplicateSession", "basic-session"));
        }
        sessions.insert(session_id.clone(), BasicSession { window_id });
        reservation.commit();
        context.report_progress("publish", 1, Some(1));
        Ok(AdapterResult {
            private_result,
            published_session_id: Some(session_id),
            query_run: None,
            generation_result: None,
        })
    }
}

impl DefaultFormatAdapter for ParquetBasicAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        basic_contribution()
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        match job.operation_key.as_str() {
            "parquet.open.v1" => {
                let request = decode::<BasicOpenRequest>(&job.private_request, "basic-open")?;
                self.open(&job, request, context)
            }
            _ => Err(AdapterFailure::new("unsupported", "basic operation")),
        }
    }

    fn project_retained(
        &self,
        _request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        Err(AdapterFailure::new(
            "unsupported",
            "basic retained projection",
        ))
    }

    fn release_session(&self, session_id: &str) {
        if let Ok(mut sessions) = self.sessions.lock()
            && sessions.remove(session_id).is_some()
        {
            self.admission.release(session_id);
        }
    }

    fn release_owner(&self, owner: &OwnerReference) {
        let Ok(mut sessions) = self.sessions.lock() else {
            return;
        };
        let mut released = Vec::new();
        match OwnerKind::try_from(owner.kind).ok() {
            Some(OwnerKind::Process) => sessions.retain(|session_id, session| {
                let keep = Some(session.window_id.as_str()) != owner.window_id.as_deref();
                if !keep {
                    released.push(session_id.clone());
                }
                keep
            }),
            Some(OwnerKind::Session) => {
                if let Some(session_id) = &owner.owner_id
                    && sessions.remove(session_id).is_some()
                {
                    released.push(session_id.clone());
                }
            }
            _ => {}
        }
        drop(sessions);
        for session_id in released {
            self.admission.release(&session_id);
        }
    }
}

fn basic_contribution() -> AdapterContribution {
    let frontend = parquet_frontend_profile();
    let mut profiles = vec![frontend.clone()];
    let mut operations = vec![
        production_operation(
            "parquet.recognize.v1",
            "parquet.recognize",
            OperationClassV1::Control,
            &[],
            vec![],
            None,
            &mut profiles,
        ),
        production_operation(
            "parquet.open.v1",
            "parquet.open",
            OperationClassV1::Open,
            &["parquet.recognize.v1"],
            vec![OperationAuthorityKindV1::LocalFileRead],
            None,
            &mut profiles,
        ),
    ];
    let minimal = profile(
        "schema.parquet-basic.open.v1.result",
        PrivateProfileKind::ResultSchema,
    );
    let open = operations
        .iter_mut()
        .find(|declaration| declaration.operation.function_id == "parquet.open")
        .expect("the Open-only plugin declares Open");
    let previous = std::mem::replace(
        &mut open.profiles.result_profile_id,
        minimal.profile_id.clone(),
    );
    open.operation.response_schema_sha256 = minimal.sha256.clone();
    profiles.retain(|profile| profile.profile_id != previous);
    profiles.push(minimal);
    crate::parquet_plugin_support::bind_parquet_wire_contract(
        AdapterContribution {
            adapter_id: "adapter.parquet.basic.open.v1".into(),
            format_id: "parquet".into(),
            inspection_target_kinds: vec![InspectionTargetKind::ParquetFile],
            functions: vec![
                function("parquet.recognize", &[], &frontend.profile_id),
                function("parquet.open", &["parquet.recognize"], &frontend.profile_id),
            ],
            profiles,
            operations,
            production_ready: true,
        },
        "parquet-basic",
        include_str!("../../../plugins/formats/parquet-basic/wire-contract.json"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_open_only_contribution_declares_local_open_and_its_own_result() {
        let contribution = basic_contribution();
        assert_eq!(contribution.adapter_id, "adapter.parquet.basic.open.v1");
        let functions = contribution
            .functions
            .iter()
            .map(|function| function.function_id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(functions, ["parquet.recognize", "parquet.open"]);
        let open = contribution
            .operations
            .iter()
            .find(|operation| operation.operation.function_id == "parquet.open")
            .unwrap();
        assert_eq!(
            open.operation.required_authority,
            [OperationAuthorityKindV1::LocalFileRead]
        );
        assert_eq!(
            open.profiles.result_profile_id,
            "schema.parquet-basic.open.v1.result.schema2"
        );
        assert!(
            contribution
                .operations
                .iter()
                .all(|operation| operation.operation.query.is_none())
        );
        assert!(
            contribution
                .profiles
                .iter()
                .all(|profile| profile.profile_id != "schema.parquet.open.v1.result")
        );
    }

    #[test]
    fn the_open_request_accepts_only_host_owned_fields() {
        assert!(decode::<BasicOpenRequest>(br#"{}"#, "basic-open").is_ok());
        assert!(decode::<BasicOpenRequest>(br#"{"tableMember":"m"}"#, "basic-open").is_ok());
        assert!(decode::<BasicOpenRequest>(br#"{"rowCount":1}"#, "basic-open").is_err());
    }
}
