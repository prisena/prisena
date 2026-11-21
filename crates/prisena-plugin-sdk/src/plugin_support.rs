//! Format-neutral glue for plugin adapters.
//!
//! Everything here is shared by any plugin, whatever its format: bounded
//! private payload encoding, the catalog contribution a declaration implies
//! (including the DataFusion Query declaration every engine-backed plugin
//! reuses), Query profile identities, source-authority failure mapping and
//! the per-Job runtime.

use std::io;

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
    AdapterContribution, AdapterFunctionDeclaration, AdapterOperationDeclaration,
    OperationProfiles, PrivateProfileDeclaration, PrivateProfileKind, declared_response_bytes,
};
use crate::plugin::{DeclaredQuerySetting, PluginManifest};

pub fn decode<T: for<'de> Deserialize<'de>>(
    bytes: &[u8],
    subject: &str,
) -> Result<T, AdapterFailure> {
    serde_json::from_slice(bytes).map_err(|error| {
        let explanation = match error.classify() {
            serde_json::error::Category::Io => "The private request could not be read",
            serde_json::error::Category::Syntax => "The private request is not valid JSON",
            serde_json::error::Category::Data => "A private request value violates its schema",
            serde_json::error::Category::Eof => "The private request ended inside JSON",
        };
        AdapterFailure::new("privateSchemaMismatch", subject)
            .with_static_developer_detail(explanation)
    })
}

pub fn encode(value: &impl Serialize) -> Result<Vec<u8>, AdapterFailure> {
    serde_json::to_vec(value).map_err(|error| serialization_failure(&error))
}

#[track_caller]
pub(crate) fn serialization_failure(error: &serde_json::Error) -> AdapterFailure {
    use serde_json::error::Category;

    let explanation = match error.classify() {
        Category::Io => "The private result could not be written",
        Category::Data => "A private result value could not be serialized",
        Category::Syntax | Category::Eof => "The private result's JSON could not be encoded",
    };
    AdapterFailure::new("privateResult", "serialization").with_static_developer_detail(explanation)
}

pub fn current_thread_runtime(subject: &str) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| runtime_unavailable(subject, &error))
}

/// A Query owns this runtime until execution, cancellation and cleanup finish.
/// Dropping it joins its workers and blocking tasks before the adapter returns.
/// `threads` limits async workers, not the caller or the blocking pool (512).
pub fn query_runtime(threads: u64) -> Result<tokio::runtime::Runtime, AdapterFailure> {
    query_runtime_builder(threads)?
        .enable_all()
        .build()
        .map_err(|error| runtime_unavailable("query", &error))
}

#[track_caller]
fn runtime_unavailable(subject: &str, error: &io::Error) -> AdapterFailure {
    let explanation = match error.kind() {
        io::ErrorKind::WouldBlock => "The operating system could not supply runtime resources",
        io::ErrorKind::PermissionDenied => "The operating system denied runtime initialization",
        _ => "Tokio could not construct the operation runtime",
    };
    AdapterFailure::new("runtimeUnavailable", subject).with_static_developer_detail(explanation)
}

fn query_runtime_builder(threads: u64) -> Result<tokio::runtime::Builder, AdapterFailure> {
    if !(1..=16).contains(&threads) {
        return Err(AdapterFailure::new(
            "querySettingsInvalid",
            "executorThreads",
        ));
    }
    let mut builder = if threads == 1 {
        tokio::runtime::Builder::new_current_thread()
    } else {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.worker_threads(threads as usize);
        builder
    };
    // Preserve Tokio's previous default explicitly. This is separate from k.
    builder.max_blocking_threads(512);
    Ok(builder)
}

#[track_caller]
pub fn source_access_failure(error: AdapterSourceAccessError) -> AdapterFailure {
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

/// The catalog contribution a repository plugin's declaration implies: one
/// `<function>.v1` operation per declared Function, of its declared class.
/// An Open, live read or Query requires the declared source authorities and
/// a generation the output transaction; a projection or control requires
/// none. The runtime narrows it to what the build compiles.
pub fn declared_contribution(manifest: &PluginManifest) -> AdapterContribution {
    let target = manifest.target_kind();
    let mut profiles = Vec::new();
    let operations = manifest
        .functions
        .iter()
        .map(|function| {
            let required_authority = match function.class {
                OperationClassV1::Open
                | OperationClassV1::LiveRead
                | OperationClassV1::EngineExecution => manifest.source_authorities.to_vec(),
                OperationClassV1::Generation => vec![OperationAuthorityKindV1::OutputTransaction],
                OperationClassV1::RetainedProjection | OperationClassV1::Control => Vec::new(),
            };
            let mut operation = declared_operation(
                manifest,
                &target,
                function.id,
                function.class,
                required_authority,
                &mut profiles,
            );
            if function.class == OperationClassV1::Open {
                operation.operation.local_file_read_lease =
                    manifest.local_file_read_lease.map(|lease| lease.policy());
            }
            operation
        })
        .collect();
    AdapterContribution {
        adapter_id: format!("adapter.{}.v1", manifest.id),
        format_id: manifest.format_id.into(),
        inspection_target_kinds: vec![target],
        functions: manifest
            .functions
            .iter()
            .map(|function| AdapterFunctionDeclaration {
                function_id: function.id.into(),
            })
            .collect(),
        profiles,
        operations,
    }
}

/// One Function's `<function>.v1` operation declaration. An
/// `EngineExecution` operation also declares the shared DataFusion Query
/// implementation: its settings schema and descriptors (the engine's own,
/// then the plugin's `query_settings`), evidence profiles and editor profile,
/// all named `<kind>.datafusion[.<evidence>].<format>.v1` and added to
/// `profiles`. The runtime executes such an operation from the adapter's
/// `table_provider`; the adapter never sees SQL.
fn declared_operation(
    manifest: &PluginManifest,
    target: &InspectionTargetKindV1,
    function_id: &str,
    class: OperationClassV1,
    required_authority: Vec<OperationAuthorityKindV1>,
    profiles: &mut Vec<PrivateProfileDeclaration>,
) -> AdapterOperationDeclaration {
    let format = manifest.format_id;
    let query_settings = manifest.query_settings;
    let (query, settings_profile_id, evidence_profile_ids, editor_profile_id) =
        if class == OperationClassV1::EngineExecution {
            let settings = profile(
                &format!("settings.datafusion.{format}.v2"),
                PrivateProfileKind::SettingsSchema,
            );
            let editor = profile(
                &format!("editor.datafusion.{format}.v1"),
                PrivateProfileKind::Editor,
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
            profiles.push(editor.clone());
            let query = QueryImplementationDeclarationV1 {
                table_layout: manifest.query_table_layout,
                accepted_target_kinds: vec![target.clone()],
                engine_id: "datafusion".into(),
                engine_display_name: "DataFusion".into(),
                execution_locus: QueryExecutionLocusV1::WorkerProcess,
                source_binding_kinds: vec![QuerySourceBindingKindV1::OwnedSessionRevision],
                default_for_owned_session: true,
                settings_schema: query_profile(&settings),
                settings: datafusion_setting_descriptors()
                    .into_iter()
                    .chain(query_settings.iter().map(plugin_setting_descriptor))
                    .collect(),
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
            operation_key: format!("{function_id}.v1"),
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
            local_file_read_lease: None,
            opened_target_kind: (class == OperationClassV1::Open).then(|| target.clone()),
            query,
        },
        accepted_target_kinds: vec![target.clone()],
        profiles: OperationProfiles {
            settings_profile_id,
            evidence_profile_ids,
            editor_profile_id,
        },
    }
}

pub fn query_profile(profile: &PrivateProfileDeclaration) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile.profile_id.clone(),
        sha256: profile.sha256.clone(),
    }
}

pub fn query_profile_identity(profile_id: &str) -> QueryProfileIdentityV1 {
    QueryProfileIdentityV1 {
        profile_id: profile_id.into(),
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

/// One Query setting a plugin declares, as its Query declaration states it.
pub fn plugin_setting_descriptor(setting: &DeclaredQuerySetting) -> QuerySettingDescriptorV1 {
    QuerySettingDescriptorV1::Boolean {
        key: setting.snapshot_key(),
        display_name: setting.display_name.into(),
        default: setting.default,
    }
}

/// The engine's own Query settings, which every plugin's Query declares
/// before its own.
pub fn datafusion_setting_descriptors() -> Vec<QuerySettingDescriptorV1> {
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
            key: "queryEngine.executorThreads".into(),
            display_name: "Executor threads".into(),
            minimum: 1,
            maximum: 16,
            default: 1,
        },
        QuerySettingDescriptorV1::Integer {
            key: "queryEngine.batchSize".into(),
            display_name: "Batch size".into(),
            minimum: 512,
            maximum: 65_536,
            default: 8_192,
        },
    ]
}

pub fn profile(profile_id: &str, kind: PrivateProfileKind) -> PrivateProfileDeclaration {
    PrivateProfileDeclaration {
        profile_id: profile_id.into(),
        kind,
        sha256: digest(format!("prisena-default-worker:{profile_id}").as_bytes()),
    }
}

pub fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest(format!("{:x}", Sha256::digest(bytes)))
}

/// A Session Revision as a bounded wire identifier: the published Revision
/// when it already is one, otherwise a stable digest of it.
pub fn query_revision(source_revision: &str) -> String {
    if prisena_format_plugin_contract::grpc::valid_wire_id(source_revision, 160) {
        source_revision.to_owned()
    } else {
        let digest = format!("{:x}", Sha256::digest(source_revision.as_bytes()));
        format!("revision-{}", &digest[..24])
    }
}

#[cfg(test)]
mod tests {
    use prisena_format_plugin_contract::InspectionTargetShapeV1;

    use super::*;
    use crate::plugin::{DeclaredFunction, PluginRecognition};

    const TARGET: InspectionTargetKindV1 = InspectionTargetKindV1::from_static("csvProbeFile");

    const fn declared(id: &'static str, class: OperationClassV1) -> DeclaredFunction {
        DeclaredFunction { id, class }
    }

    const MANIFEST: PluginManifest = PluginManifest {
        query_table_layout: prisena_format_plugin_contract::QueryTableLayoutV1::DataWithMetadata,
        id: "csv-probe",
        format_id: "csvprobe",
        target_kind: "csvProbeFile",
        target_shape: InspectionTargetShapeV1::File,
        open_order: 200,
        functions: &[
            declared("csvprobe.generate", OperationClassV1::Generation),
            declared("csvprobe.open", OperationClassV1::Open),
            declared("csvprobe.preview", OperationClassV1::LiveRead),
            declared("csvprobe.query", OperationClassV1::EngineExecution),
            declared("csvprobe.recognize", OperationClassV1::Control),
            declared("csvprobe.schema", OperationClassV1::RetainedProjection),
        ],
        local_file_read_lease: None,
        source_authorities: &[
            OperationAuthorityKindV1::LocalFileRead,
            OperationAuthorityKindV1::RemoteRead,
        ],
        recognition: PluginRecognition {
            directory_markers: &[],
            extensions: &[".csv"],
            magic_start_hex: None,
            magic_end_hex: None,
            magic_extensionless: false,
        },
        query_settings: &[DeclaredQuerySetting {
            key: "csvprobeTrim",
            display_name: "Trim fields",
            default: true,
            engine_keys: &["datafusion.catalog.has_header"],
        }],
        levels: &["record"],
    };

    #[test]
    fn engine_settings_compose_with_the_widest_remaining_contract_settings() {
        use prisena_format_plugin_contract::{
            MAX_QUERY_SETTINGS, MAX_QUERY_SETTINGS_SNAPSHOT_BYTES, QuerySettingValueV1,
            QuerySettingsSnapshotV1,
        };
        let engine = datafusion_setting_descriptors();
        assert_eq!(engine.len(), 5);
        let values = engine
            .iter()
            .map(|descriptor| match descriptor {
                QuerySettingDescriptorV1::Boolean { key, .. } => QuerySettingValueV1::Boolean {
                    key: key.clone(),
                    value: true,
                },
                QuerySettingDescriptorV1::Integer { key, maximum, .. } => {
                    QuerySettingValueV1::Integer {
                        key: key.clone(),
                        value: *maximum,
                    }
                }
                QuerySettingDescriptorV1::NullableInteger { key, maximum, .. } => {
                    QuerySettingValueV1::NullableInteger {
                        key: key.clone(),
                        value: Some(*maximum),
                    }
                }
                _ => unreachable!(),
            })
            .chain(
                (5..MAX_QUERY_SETTINGS).map(|index| QuerySettingValueV1::Choice {
                    key: format!("s{index:02}{}", "k".repeat(125)),
                    value: "c".repeat(160),
                }),
            )
            .collect();
        let mut declaration = declared_contribution(&MANIFEST)
            .operations
            .into_iter()
            .find_map(|operation| operation.operation.query)
            .unwrap();
        declaration.settings = engine
            .into_iter()
            .chain(
                (5..MAX_QUERY_SETTINGS).map(|index| QuerySettingDescriptorV1::Choice {
                    key: format!("s{index:02}{}", "k".repeat(125)),
                    display_name: "Setting".into(),
                    choices: vec!["c".repeat(160)],
                    default: "c".repeat(160),
                }),
            )
            .collect();
        prisena_format_plugin_contract::validate_query_implementation_v1(&declaration).unwrap();
        let snapshot = QuerySettingsSnapshotV1 {
            schema: declaration.settings_schema.clone(),
            values,
        };
        prisena_format_plugin_contract::validate_query_settings_v1(&declaration, &snapshot)
            .unwrap();
        assert!(serde_json::to_vec(&snapshot).unwrap().len() <= MAX_QUERY_SETTINGS_SNAPSHOT_BYTES);
        assert_eq!(snapshot.values.len(), MAX_QUERY_SETTINGS);
    }

    #[test]
    fn query_runtimes_select_the_flavor_and_run_k_tasks_in_parallel() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, mpsc};
        use std::time::Duration;
        use tokio::runtime::RuntimeFlavor;
        let runtime = query_runtime(1).unwrap();
        assert_eq!(
            runtime.handle().runtime_flavor(),
            RuntimeFlavor::CurrentThread
        );
        drop(runtime);
        for k in [2, 4] {
            let runtime = query_runtime(k).unwrap();
            assert_eq!(
                runtime.handle().runtime_flavor(),
                RuntimeFlavor::MultiThread
            );
            let release = Arc::new(AtomicBool::new(false));
            let (entered, ready) = mpsc::channel();
            let mut tasks = Vec::with_capacity(k as usize);
            let mut ids = Vec::with_capacity(k as usize);
            for _ in 0..k {
                let release = Arc::clone(&release);
                let entered = entered.clone();
                tasks.push(runtime.spawn(async move {
                    entered.send(std::thread::current().id()).unwrap();
                    // Occupy a worker until all k are observed, with a release
                    // even on failure so a wrong builder fails without hanging.
                    while !release.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }));
                // This deliberately blocking probe must not depend on Tokio
                // spreading one injected batch before its first worker blocks.
                // Earlier tasks stay blocked while the next real task enters.
                ids.push(ready.recv_timeout(Duration::from_secs(2)));
            }
            release.store(true, Ordering::SeqCst);
            assert!(ids.iter().all(Result::is_ok), "k tasks must enter together");
            assert_eq!(
                ids.into_iter()
                    .map(Result::unwrap)
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                k as usize
            );
            runtime.block_on(async {
                for task in tasks {
                    task.await.unwrap();
                }
            });
        }
        for k in [0, 17, u64::MAX] {
            assert!(query_runtime(k).is_err());
        }
    }

    #[test]
    fn query_runtime_drop_drains_tasks_and_joins_threads_before_return() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, mpsc};
        use std::time::Duration;
        struct Guard(Arc<AtomicUsize>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        for k in [1, 2, 4] {
            let tasks = Arc::new(AtomicUsize::new(0));
            let threads = Arc::new(AtomicUsize::new(0));
            let mut builder = query_runtime_builder(k).unwrap();
            let started = Arc::clone(&threads);
            let stopped = Arc::clone(&threads);
            builder
                .on_thread_start(move || {
                    started.fetch_add(1, Ordering::SeqCst);
                })
                .on_thread_stop(move || {
                    stopped.fetch_sub(1, Ordering::SeqCst);
                });
            let runtime = builder.enable_all().build().unwrap();
            let (release, blocked) = mpsc::channel();
            let live = Arc::clone(&tasks);
            runtime.block_on(async {
                let (entered, ready) = tokio::sync::oneshot::channel();
                tokio::spawn(async move {
                    live.fetch_add(1, Ordering::SeqCst);
                    let _guard = Guard(live);
                    entered.send(()).unwrap();
                    std::future::pending::<()>().await;
                });
                ready.await.unwrap();
                let (entered, ready) = tokio::sync::oneshot::channel();
                let live = Arc::clone(&tasks);
                tokio::task::spawn_blocking(move || {
                    live.fetch_add(1, Ordering::SeqCst);
                    let _guard = Guard(live);
                    entered.send(()).unwrap();
                    blocked.recv().unwrap();
                });
                ready.await.unwrap();
            });
            assert_eq!(tasks.load(Ordering::SeqCst), 2);
            let (returned, terminal) = mpsc::channel();
            let join = std::thread::spawn(move || {
                // The adapter can now return cancellation, failure or success;
                // each exit must first join the still-running nested task.
                drop(runtime);
                returned.send(()).unwrap();
            });
            assert!(terminal.recv_timeout(Duration::from_millis(30)).is_err());
            assert!(threads.load(Ordering::SeqCst) > 0);
            release.send(()).unwrap();
            terminal.recv_timeout(Duration::from_secs(2)).unwrap();
            join.join().unwrap();
            assert_eq!(tasks.load(Ordering::SeqCst), 0);
            assert_eq!(threads.load(Ordering::SeqCst), 0);
        }
    }

    #[test]
    fn a_declaration_implies_one_operation_per_function() {
        let contribution = declared_contribution(&MANIFEST);
        assert_eq!(contribution.format_id, "csvprobe");
        assert_eq!(contribution.inspection_target_kinds, [TARGET]);
        let operation = |function_id: &str| {
            contribution
                .operations
                .iter()
                .find(|operation| operation.operation.function_id == function_id)
                .unwrap()
        };
        let sources = MANIFEST.source_authorities;
        for (function_id, required) in [
            ("csvprobe.open", sources),
            ("csvprobe.preview", sources),
            ("csvprobe.query", sources),
            (
                "csvprobe.generate",
                &[OperationAuthorityKindV1::OutputTransaction][..],
            ),
            ("csvprobe.schema", &[][..]),
            ("csvprobe.recognize", &[][..]),
        ] {
            let declaration = &operation(function_id).operation;
            assert_eq!(declaration.operation_key, format!("{function_id}.v1"));
            assert_eq!(declaration.required_authority, required, "{function_id}");
        }

        // Only the engine-backed Function declares the Query, and its
        // profiles are named by the format alone.
        let query = operation("csvprobe.query");
        let declaration = query.operation.query.as_ref().unwrap();
        assert_eq!(declaration.accepted_target_kinds, [TARGET]);
        assert_eq!(
            declaration.settings_schema.profile_id,
            "settings.datafusion.csvprobe.v2"
        );
        assert_eq!(
            declaration.editor_profile.profile_id,
            "editor.datafusion.csvprobe.v1"
        );
        // The engine's own settings come first, then the plugin's.
        let keys = declaration
            .settings
            .iter()
            .map(QuerySettingDescriptorV1::key)
            .collect::<Vec<_>>();
        assert_eq!(
            keys,
            [
                "queryEngine.memoryLimitMib",
                "queryEngine.diskSpill",
                "queryEngine.targetPartitions",
                "queryEngine.executorThreads",
                "queryEngine.batchSize",
                "queryEngine.csvprobeTrim",
            ]
        );
        assert_eq!(
            declaration.settings.last(),
            Some(&QuerySettingDescriptorV1::Boolean {
                key: "queryEngine.csvprobeTrim".into(),
                display_name: "Trim fields".into(),
                default: true,
            })
        );
        assert!(query.operation.requires_execution_permit);
        assert_eq!(query.profiles.evidence_profile_ids.len(), 5);
        assert_eq!(contribution.profiles.len(), 7);
        let open = operation("csvprobe.open");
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
