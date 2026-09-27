//! Format-neutral glue for plugin adapters.
//!
//! Everything here is shared by any plugin, whatever its format: bounded
//! private payload encoding, the operation and Function declaration builders
//! (including the DataFusion Query declaration every engine-backed plugin
//! reuses), Query profile identities, source-authority failure mapping and
//! the per-Job runtime.

use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationAuthorityKindV1, OperationClassV1, OperationDeclarationV1,
    QueryEvidenceBindingV1, QueryEvidenceDeclarationV1, QueryEvidenceKindV1, QueryExecutionLocusV1,
    QueryImplementationDeclarationV1, QueryProfileIdentityV1, QuerySettingDescriptorV1,
    QuerySourceBindingKindV1, Sha256Digest,
};
use prisena_format_worker_runtime::{AdapterFailure, AdapterSourceAccessError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::catalog::{
    AdapterFunctionDeclaration, AdapterOperationDeclaration, OperationProfiles,
    PrivateProfileDeclaration, PrivateProfileKind, declared_response_bytes,
};

pub(crate) fn decode<T: for<'de> Deserialize<'de>>(
    bytes: &[u8],
    subject: &str,
) -> Result<T, AdapterFailure> {
    serde_json::from_slice(bytes).map_err(|_| AdapterFailure::new("privateSchemaMismatch", subject))
}

pub(crate) fn encode(value: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    serde_json::to_vec(value).map_err(|_| AdapterFailure::new("privateResult", "serialization"))
}

pub(crate) fn current_thread_runtime(
    subject: &str,
) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| AdapterFailure::new("runtimeUnavailable", subject))
}

pub(crate) fn source_access_failure(error: AdapterSourceAccessError) -> AdapterFailure {
    match error {
        AdapterSourceAccessError::Revoked => {
            AdapterFailure::new("connectionRevisionRevoked", "source")
        }
        AdapterSourceAccessError::Released => AdapterFailure::new("sourceReleased", "source"),
        AdapterSourceAccessError::OutsideScope => {
            AdapterFailure::new("sourceOutsideScope", "source")
        }
        AdapterSourceAccessError::SourceChanged => AdapterFailure::new("sourceChanged", "source"),
    }
}

pub(crate) fn function(function_id: &str, requires: &[&str]) -> AdapterFunctionDeclaration {
    AdapterFunctionDeclaration {
        function_id: function_id.into(),
        requires: requires.iter().map(|value| (*value).into()).collect(),
    }
}

/// The format and Inspection target an adapter's operations belong to, and
/// the Query editor profile its engine-backed operation names.
pub(crate) struct OperationScope<'a> {
    pub format_id: &'a str,
    pub target: &'a InspectionTargetKindV1,
    pub editor_profile_id: Option<&'a str>,
}

/// One operation declaration. An `EngineExecution` operation also declares
/// the shared DataFusion Query implementation: its settings schema and
/// descriptors, evidence profiles and the scope's editor profile, all named
/// `<kind>.datafusion[.<evidence>].<format>.v1`. The runtime executes such an
/// operation from the adapter's `table_provider`; the adapter never sees SQL.
pub(crate) fn production_operation(
    scope: &OperationScope<'_>,
    operation_key: &str,
    function_id: &str,
    class: OperationClassV1,
    requires: &[&str],
    required_authority: Vec<OperationAuthorityKindV1>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    let format = scope.format_id;
    let (query, settings_profile_id, evidence_profile_ids, editor_profile_id) =
        if class == OperationClassV1::EngineExecution {
            let settings = profile(
                &format!("settings.datafusion.{format}.v1"),
                PrivateProfileKind::SettingsSchema,
            );
            let evidence = [
                ("raw", QueryEvidenceKindV1::Raw),
                ("map", QueryEvidenceKindV1::Map),
                ("profile", QueryEvidenceKindV1::Profile),
                ("metrics", QueryEvidenceKindV1::Metrics),
                ("plan-only", QueryEvidenceKindV1::PlanOnly),
            ]
            .map(|(name, kind)| {
                (
                    profile(
                        &format!("evidence.datafusion.{name}.{format}.v1"),
                        PrivateProfileKind::Evidence,
                    ),
                    kind,
                )
            });
            profiles.push(settings.clone());
            profiles.extend(evidence.iter().map(|(profile, _)| profile.clone()));
            let editor = scope
                .editor_profile_id
                .and_then(|id| profiles.iter().find(|profile| profile.profile_id == id))
                .expect("an engine-backed operation names a declared editor profile")
                .clone();
            let query = QueryImplementationDeclarationV1 {
                accepted_target_kinds: vec![scope.target.clone()],
                engine_id: "datafusion".into(),
                engine_display_name: "DataFusion".into(),
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
                source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
                default_for_owned_session: true,
                settings_schema: query_profile(&settings),
                settings: datafusion_setting_descriptors(),
                editor_profile: query_profile(&editor),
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
                Some(editor.profile_id),
            )
        } else {
            (None, None, Vec::new(), None)
        };
    AdapterOperationDeclaration {
        operation: OperationDeclarationV1 {
            operation_key: operation_key.into(),
            function_id: function_id.into(),
            class,
            max_request_bytes: 1024 * 1024,
            max_response_bytes: declared_response_bytes(class),
            cancellable: !matches!(
                class,
                OperationClassV1::RetainedProjection | OperationClassV1::Control
            ),
            requires_execution_permit: class == OperationClassV1::EngineExecution,
            required_authority,
            opened_target_kind: (class == OperationClassV1::Open).then(|| scope.target.clone()),
            query,
        },
        requires: requires.iter().map(|value| (*value).into()).collect(),
        accepted_target_kinds: vec![scope.target.clone()],
        profiles: OperationProfiles {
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

/// A Session Revision as a bounded wire identifier: the published Revision
/// when it already is one, otherwise a stable digest of it.
pub(crate) fn query_revision(source_revision: &str) -> String {
    if prisena_format_plugin_contract::grpc::valid_wire_id(source_revision, 160) {
        source_revision.to_owned()
    } else {
        let digest = format!("{:x}", Sha256::digest(source_revision.as_bytes()));
        format!("revision-{}", &digest[..24])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: InspectionTargetKindV1 = InspectionTargetKindV1::from_static("csvProbeFile");

    #[test]
    fn the_query_declaration_is_named_by_any_plugin_format() {
        let mut profiles = vec![profile(
            "editor.datafusion.csvprobe.v1",
            PrivateProfileKind::Editor,
        )];
        let scope = OperationScope {
            format_id: "csvprobe",
            target: &TARGET,
            editor_profile_id: Some("editor.datafusion.csvprobe.v1"),
        };
        let query = production_operation(
            &scope,
            "csvprobe.query.v1",
            "csvprobe.query",
            OperationClassV1::EngineExecution,
            &[],
            vec![OperationAuthorityKindV1::LocalFileRead],
            &mut profiles,
        );
        let declaration = query.operation.query.as_ref().unwrap();
        assert_eq!(declaration.accepted_target_kinds, [TARGET]);
        assert_eq!(
            declaration.settings_schema.profile_id,
            "settings.datafusion.csvprobe.v1"
        );
        assert!(query.operation.requires_execution_permit);
        assert_eq!(
            query.profiles.editor_profile_id.as_deref(),
            Some("editor.datafusion.csvprobe.v1")
        );
        assert_eq!(query.profiles.evidence_profile_ids.len(), 5);
        assert_eq!(profiles.len(), 7);

        let open = production_operation(
            &scope,
            "csvprobe.open.v1",
            "csvprobe.open",
            OperationClassV1::Open,
            &[],
            vec![OperationAuthorityKindV1::LocalFileRead],
            &mut profiles,
        );
        assert_eq!(open.operation.opened_target_kind, Some(TARGET));
        assert!(open.operation.query.is_none());
        assert_eq!(open.profiles.editor_profile_id, None);
    }

    #[test]
    fn revisions_become_bounded_wire_identifiers() {
        assert_eq!(query_revision("revision-1"), "revision-1");
        let digested = query_revision("rev · 8f2a:35c1");
        assert!(digested.starts_with("revision-"));
        assert_eq!(digested.len(), "revision-".len() + 24);
    }
}
