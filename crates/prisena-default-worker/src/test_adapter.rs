use prisena_format_plugin_contract::{
    OperationAuthorityKindV1, OperationClassV1, OperationDeclarationV1, PlatformIdentity,
    Sha256Digest,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, RetainedProjectionRequest,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::adapter::DefaultFormatAdapter;
use crate::catalog::{
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    InspectionTargetKind, OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind,
};

pub(crate) struct LifecycleTestAdapter;

impl DefaultFormatAdapter for LifecycleTestAdapter {
    fn contribution(&self, _platform: &PlatformIdentity) -> AdapterContribution {
        let frontend_profile = profile(
            "frontend.parquet.lifecycle.v1",
            PrivateProfileKind::Frontend,
        );
        let editor_profile = profile("editor.datafusion.lifecycle.v1", PrivateProfileKind::Editor);
        let mut profiles = vec![frontend_profile.clone(), editor_profile.clone()];
        let operations = [
            operation(
                "lifecycle.open",
                "parquet.recognize",
                OperationClassV1::Open,
                &[],
                false,
                vec![
                    OperationAuthorityKindV1::LocalFileRead,
                    OperationAuthorityKindV1::RemoteRead,
                ],
                None,
                &mut profiles,
            ),
            operation(
                "lifecycle.query",
                "parquet.recognize",
                OperationClassV1::EngineExecution,
                &["lifecycle.open"],
                true,
                vec![OperationAuthorityKindV1::LocalFileRead],
                Some(editor_profile.profile_id.clone()),
                &mut profiles,
            ),
            operation(
                "lifecycle.project",
                "parquet.recognize",
                OperationClassV1::RetainedProjection,
                &["lifecycle.open"],
                false,
                Vec::new(),
                None,
                &mut profiles,
            ),
        ]
        .into_iter()
        .collect();
        AdapterContribution {
            adapter_id: "adapter.parquet.lifecycle-test.v1".into(),
            format_id: "parquet".into(),
            inspection_target_kinds: vec![InspectionTargetKind::ParquetFile],
            functions: vec![function(
                "parquet.recognize",
                &[],
                &frontend_profile.profile_id,
            )],
            profiles,
            operations,
            production_ready: false,
        }
    }

    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let request: LifecycleRequest = serde_json::from_slice(&job.private_request)
            .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "request"))?;
        context.check_cancelled()?;
        if job.source.is_some() {
            context.authorize_read_attempt()?;
            context.admit_read_completion()?;
        }
        context.report_progress("running", 1, Some(1));
        let published_session_id =
            (job.operation_key == "lifecycle.open").then(|| format!("session-{}", job.job_id));
        let private_result = serde_json::to_vec(&serde_json::json!({
            "operationKey": job.operation_key,
            "value": request.value,
            "sessionId": published_session_id.as_ref().or(job.session_id.as_ref()),
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        Ok(AdapterResult {
            private_result,
            published_session_id,
        })
    }

    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        let value: serde_json::Value = serde_json::from_slice(&request.private_request)
            .map_err(|_| AdapterFailure::new("privateSchemaMismatch", "projection"))?;
        let private_result = serde_json::to_vec(&serde_json::json!({
            "operationKey": request.operation_key,
            "sessionId": request.session_id,
            "request": value,
        }))
        .map_err(|_| AdapterFailure::new("privateResult", "serialization"))?;
        Ok(AdapterResult {
            private_result,
            published_session_id: None,
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LifecycleRequest {
    #[serde(default)]
    value: String,
}

fn function(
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

#[allow(clippy::too_many_arguments)]
fn operation(
    operation_key: &str,
    function_id: &str,
    class: OperationClassV1,
    requires: &[&str],
    requires_execution_permit: bool,
    required_authority: Vec<OperationAuthorityKindV1>,
    editor_profile_id: Option<String>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    let request = profile(
        &format!("schema.{operation_key}.request.v1"),
        PrivateProfileKind::RequestSchema,
    );
    let result = profile(
        &format!("schema.{operation_key}.result.v1"),
        PrivateProfileKind::ResultSchema,
    );
    profiles.extend([request.clone(), result.clone()]);
    AdapterOperationDeclaration {
        operation: OperationDeclarationV1 {
            operation_key: operation_key.into(),
            function_id: function_id.into(),
            class,
            request_schema_sha256: request.sha256.clone(),
            response_schema_sha256: result.sha256.clone(),
            max_request_bytes: 1024 * 1024,
            max_response_bytes: 2 * 1024 * 1024,
            cancellable: class != OperationClassV1::RetainedProjection,
            requires_execution_permit,
            required_authority,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![InspectionTargetKind::ParquetFile],
        profiles: OperationProfiles {
            request_profile_id: request.profile_id,
            result_profile_id: result.profile_id,
            settings_profile_id: None,
            evidence_profile_ids: Vec::new(),
            editor_profile_id,
        },
    }
}

fn profile(profile_id: &str, kind: PrivateProfileKind) -> PrivateProfileDeclaration {
    PrivateProfileDeclaration {
        profile_id: profile_id.into(),
        kind,
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}
