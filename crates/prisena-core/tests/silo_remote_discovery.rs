//! Opt-in black-box discovery integration against the exact Silo pin in
//! `tests/silo/pin.toml`.
//!
//! The controller owns the external process, fixtures and credentials. These
//! ignored tests consume only an explicit loopback endpoint and the public
//! `prisena-core` interfaces that remain in the host after ADR-0140: signed
//! Bucket Discovery, the Mounted Root check, contained directory listing and
//! marker-probe recognition. No object body is read here; the default Worker's
//! own Silo lanes cover every read.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
    TransportSecurity,
};
use prisena_core::connection_registry::{
    AccessIntent, AccessLease, ConnectionAuthority, ConnectionChangeIntent,
    ConnectionMutationOutcome, ConnectionMutationTarget, CredentialSourceIntent,
    NativeCredentialPayload, NativeCredentialStore, NativeCredentialStoreError,
    NativeStaticCredential, NativeStaticCredentialPresenter, NativeStaticCredentialPromptOutcome,
    RegistryDerivedTarget,
};
use prisena_core::remote_discovery::{
    BucketPagingSemantics, RemoteDiscoveryErrorCode, RemoteDiscoveryOperation, RemoteReadOutcome,
    S3DiscoveryClient,
};
use prisena_core::workspace_root::{
    RemoteRootFacts, SelectedWorkspaceRegistry, WorkspaceEntry, WorkspaceEntryRecognition,
    WorkspaceStructuralKind,
};

struct SiloTestTarget {
    endpoint: String,
    bucket: String,
    prefix: String,
    object_name: String,
    paimon_prefix: String,
    iceberg_metadata: String,
    delta_table: String,
    hudi_table: String,
}

struct RegisteredMount {
    authority: ConnectionAuthority,
    connection_id: String,
    connection_revision: String,
    mount_id: String,
}

fn required_environment(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| {
        panic!(
            "{name} is required; run this ignored test through scripts/ci/run-silo-integration.sh"
        )
    })
}

fn test_target() -> SiloTestTarget {
    SiloTestTarget {
        endpoint: required_environment("PRISENA_SILO_ENDPOINT"),
        bucket: required_environment("PRISENA_SILO_BUCKET"),
        prefix: required_environment("PRISENA_SILO_PREFIX"),
        object_name: required_environment("PRISENA_SILO_OBJECT"),
        paimon_prefix: required_environment("PRISENA_SILO_PAIMON_PREFIX"),
        iceberg_metadata: required_environment("PRISENA_SILO_ICEBERG_METADATA"),
        delta_table: required_environment("PRISENA_SILO_DELTA_TABLE"),
        hudi_table: required_environment("PRISENA_SILO_HUDI_TABLE"),
    }
}

fn first_run_authority(path: &std::path::Path) -> ConnectionAuthority {
    match NativeSettings::open(path).expect("open isolated Silo integration settings") {
        SettingsStartup::FirstRun(settings) => {
            let items = Arc::new(Mutex::new(HashMap::<String, Vec<u8>>::new()));
            let add_items = Arc::clone(&items);
            let read_items = Arc::clone(&items);
            let store = NativeCredentialStore::new(
                move |binding, value| {
                    let items = Arc::clone(&add_items);
                    async move {
                        items
                            .lock()
                            .unwrap()
                            .insert(binding, value.as_bytes().to_vec());
                        Ok(())
                    }
                },
                move |binding| {
                    let items = Arc::clone(&read_items);
                    async move {
                        let bytes = items
                            .lock()
                            .unwrap()
                            .get(&binding)
                            .cloned()
                            .ok_or(NativeCredentialStoreError::Missing)?;
                        NativeCredentialPayload::new(bytes)
                            .map_err(|_| NativeCredentialStoreError::Misconfigured)
                    }
                },
                move |binding| {
                    let items = Arc::clone(&items);
                    async move {
                        items.lock().unwrap().remove(&binding);
                        Ok(())
                    }
                },
            );
            ConnectionAuthority::new_with_native_credential_store(settings, store)
        }
        _ => panic!("isolated Silo integration settings must begin at first run"),
    }
}

async fn register_mount(
    target: &SiloTestTarget,
    display_name: &str,
) -> (tempfile::TempDir, RegisteredMount) {
    let settings_directory = tempfile::tempdir().expect("create isolated settings directory");
    let mut authority = first_run_authority(settings_directory.path());
    let connection = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: display_name.to_owned(),
                presentation_order: 0,
                endpoint: ConnectionEndpoint::Custom {
                    base_url: target.endpoint.clone(),
                    signing_region: "us-east-1".to_owned(),
                    default_bucket_region: "us-east-1".to_owned(),
                },
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::VaultStatic,
            },
            NativeStaticCredentialPresenter::new(|| async {
                let credential = NativeStaticCredential::new(
                    required_environment("AWS_ACCESS_KEY_ID"),
                    required_environment("AWS_SECRET_ACCESS_KEY"),
                    std::env::var("AWS_SESSION_TOKEN").ok(),
                )
                .expect("controller-owned test credential");
                Ok(NativeStaticCredentialPromptOutcome::Submitted(credential))
            }),
        )
        .await
        .expect("create Silo integration Connection");
    let ConnectionMutationOutcome::Applied(connection) = connection else {
        panic!("the controller-supplied Silo credential must complete native handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_id,
        connection_revision,
        ..
    } = connection.target
    else {
        panic!("Connection mutation must return a Connection target")
    };
    let mounted = authority
        .apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: connection.document_revision,
            connection_id: connection_id.clone(),
            display_name: "Silo fixture".to_owned(),
            bucket: target.bucket.clone(),
            prefix: target.prefix.clone(),
            region_binding: RegionBinding::ConnectionDefault,
        })
        .expect("create Silo integration Mounted Root");
    let ConnectionMutationOutcome::Applied(mounted) = mounted else {
        panic!("Mounted Root creation cannot request native handoff")
    };
    let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
        panic!("Mounted Root mutation must return its native identity")
    };
    (
        settings_directory,
        RegisteredMount {
            authority,
            connection_id,
            connection_revision,
            mount_id,
        },
    )
}

/// The registry drives its own current-thread runtime for listing, so lease
/// acquisition and direct client calls run on a separate multi-thread runtime
/// and never inside one another.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("build the Silo discovery test runtime")
}

fn acquire_lease(
    runtime: &tokio::runtime::Runtime,
    mount: &mut RegisteredMount,
) -> Arc<AccessLease> {
    let lease = runtime
        .block_on(mount.authority.acquire(AccessIntent {
            connection_id: mount.connection_id.clone(),
            connection_revision: mount.connection_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount.mount_id.clone(),
            },
        }))
        .expect("acquire exact Silo Mounted Root capability");
    Arc::new(lease)
}

fn remote_facts(mount: &RegisteredMount, display_name: &str) -> RemoteRootFacts {
    RemoteRootFacts {
        mount_id: mount.mount_id.clone(),
        connection_id: mount.connection_id.clone(),
        connection_name: display_name.to_owned(),
        connection_revision: mount.connection_revision.clone(),
        transport: TransportSecurity::HttpCleartext,
    }
}

/// Lists one directory page and recognizes every entry it exposed, exactly as
/// the Explorer does: one bounded listing, then recognition batches until no
/// entry is still `checking`.
fn list_recognized(
    registry: &SelectedWorkspaceRegistry,
    root_id: &str,
    parent: Option<&str>,
) -> Vec<WorkspaceEntry> {
    let page = registry
        .list(root_id, parent, None, Some(100))
        .expect("list one contained Silo directory through ListObjectsV2");
    assert!(!page.truncated, "the Silo fixture directories fit one page");
    let mut recognized = std::collections::BTreeMap::new();
    loop {
        let batch = registry
            .recognize(root_id, page.generation, Some(16))
            .expect("recognize listed Silo entries through marker probes");
        for entry in batch.items {
            recognized.insert(entry.entry_id.clone(), entry);
        }
        if batch.remaining == 0 {
            break;
        }
    }
    page.items
        .into_iter()
        .map(|entry| recognized.remove(&entry.entry_id).unwrap_or(entry))
        .inspect(|entry| {
            assert_ne!(
                entry.recognition,
                WorkspaceEntryRecognition::Checking,
                "every listed entry reaches a final recognition: {}",
                entry.relative_display_path
            );
        })
        .collect()
}

/// Walks one slash-separated fixture path from the Root, listing and
/// recognizing each segment, and returns the final entry.
fn walk(
    registry: &SelectedWorkspaceRegistry,
    root_id: &str,
    relative_path: &str,
) -> WorkspaceEntry {
    let mut parent: Option<String> = None;
    let mut current = None;
    for segment in relative_path
        .split('/')
        .filter(|segment| !segment.is_empty())
    {
        let entries = list_recognized(registry, root_id, parent.as_deref());
        let entry = entries
            .into_iter()
            .find(|entry| entry.name == segment)
            .unwrap_or_else(|| panic!("Silo fixture path segment is discoverable: {segment}"));
        parent = Some(entry.entry_id.clone());
        current = Some(entry);
    }
    current.expect("Silo fixture paths are not empty")
}

fn candidate(entry: &WorkspaceEntry) -> &str {
    match &entry.recognition {
        WorkspaceEntryRecognition::Candidate { target_kind } => target_kind,
        other => panic!(
            "{} must be recognized as a candidate, got {other:?}",
            entry.relative_display_path
        ),
    }
}

#[test]
#[ignore = "requires the pinned Silo controller environment"]
fn silo_remote_discovery_round_trip() {
    let target = test_target();
    let runtime = runtime();
    let (_settings, mut mount) = runtime.block_on(register_mount(&target, "Silo signed"));

    // Account-level Bucket Discovery through the exact-Revision discovery
    // lease. Silo answers one bounded legacy ListBuckets snapshot.
    let discovery_lease = runtime
        .block_on(
            mount
                .authority
                .acquire_bucket_discovery(&mount.connection_id, &mount.connection_revision),
        )
        .expect("acquire signed Silo Bucket Discovery capability");
    let discovery = S3DiscoveryClient::from_discovery_lease(Arc::new(discovery_lease))
        .expect("construct signed Silo Bucket Discovery client");
    let buckets = runtime
        .block_on(discovery.discover_buckets(None, 500, None))
        .expect("normalize Silo's bounded ListBuckets response");
    assert_eq!(buckets.page.paging, BucketPagingSemantics::BoundedSnapshot);
    assert_eq!(buckets.page.connection_revision, mount.connection_revision);
    assert!(
        buckets
            .page
            .buckets
            .iter()
            .any(|bucket| bucket.name == target.bucket),
        "the controller's bucket is discoverable"
    );
    assert_eq!(
        buckets.remote_read_summary.operation,
        RemoteDiscoveryOperation::BucketDiscovery
    );
    assert_eq!(
        buckets.remote_read_summary.outcome,
        RemoteReadOutcome::Succeeded
    );
    assert_eq!(buckets.remote_read_summary.admitted_source_bytes, 0);
    // A custom endpoint has no AWS regional routing to resolve.
    let unsupported = runtime
        .block_on(discovery.resolve_aws_bucket_region(&target.bucket))
        .expect_err("bucket region resolution is AWS-only");
    assert_eq!(unsupported.code(), RemoteDiscoveryErrorCode::Unsupported);
    assert!(!unsupported.retryable());

    // The Mounted Root check and direct contained probes.
    let lease = acquire_lease(&runtime, &mut mount);
    let client = S3DiscoveryClient::from_access_lease(Arc::clone(&lease))
        .expect("construct lease-bound Silo Mounted Root client");
    assert_eq!(client.prefix(), format!("{}/", target.prefix));
    let check = runtime
        .block_on(client.check_mounted_root())
        .expect("HEAD the mounted Silo bucket");
    assert_eq!(check.operation, RemoteDiscoveryOperation::MountedRootCheck);
    assert_eq!(check.outcome, RemoteReadOutcome::Succeeded);
    assert_eq!(check.http_attempts, 1);
    assert!(
        runtime
            .block_on(client.object_exists(&target.object_name))
            .expect("HEAD the checked-in Parquet fixture"),
        "the Parquet fixture exists under the mounted prefix"
    );
    assert!(
        !runtime
            .block_on(client.object_exists("never-written/missing.parquet"))
            .expect("HEAD a missing key answers false, not an error"),
    );
    let escape = runtime
        .block_on(client.list_directory("../", 100, None))
        .expect_err("a listing cannot leave the mounted prefix");
    assert_eq!(escape.code(), RemoteDiscoveryErrorCode::InvalidRequest);
    assert!(!escape.retryable());

    // The Workspace Root the Explorer binds: listing and recognition of the
    // fixture layout through the same client, without reading any object.
    let registry = SelectedWorkspaceRegistry::default();
    let root = registry
        .bind_remote(
            remote_facts(&mount, "Silo signed"),
            "Silo fixture".to_owned(),
            format!("s3://{}/{}/", target.bucket, target.prefix),
            Arc::new(
                S3DiscoveryClient::from_access_lease(Arc::clone(&lease))
                    .expect("construct the Explorer's Silo client"),
            ),
            BTreeSet::from(
                [
                    "parquet", "orc", "avro", "csv", "paimon", "iceberg", "delta", "hudi",
                ]
                .map(str::to_owned),
            ),
        )
        .expect("bind the Silo Mounted Root as an object-store Workspace Root");
    assert_eq!(
        registry
            .remote_root(&root.root_id)
            .expect("project the bound Root")
            .map(|facts| facts.mount_id),
        Some(mount.mount_id.clone())
    );

    let parquet = walk(&registry, &root.root_id, &target.object_name);
    assert_eq!(parquet.structural_kind, WorkspaceStructuralKind::File);
    assert_eq!(candidate(&parquet), "parquet");

    let delta = walk(&registry, &root.root_id, &target.delta_table);
    assert_eq!(delta.structural_kind, WorkspaceStructuralKind::Directory);
    assert_eq!(candidate(&delta), "delta");

    let hudi = walk(&registry, &root.root_id, &target.hudi_table);
    assert_eq!(hudi.structural_kind, WorkspaceStructuralKind::Directory);
    assert_eq!(candidate(&hudi), "hudi");

    let iceberg = walk(&registry, &root.root_id, &target.iceberg_metadata);
    assert_eq!(iceberg.structural_kind, WorkspaceStructuralKind::File);
    assert_eq!(candidate(&iceberg), "iceberg");

    let paimon_root = walk(&registry, &root.root_id, &target.paimon_prefix);
    assert_eq!(
        paimon_root.recognition,
        WorkspaceEntryRecognition::NotTarget,
        "the Paimon fixture parent is a plain directory"
    );
    let tables = list_recognized(&registry, &root.root_id, Some(&paimon_root.entry_id));
    assert!(!tables.is_empty(), "the Paimon fixture prefix holds tables");
    for table in &tables {
        assert_eq!(table.structural_kind, WorkspaceStructuralKind::Directory);
        assert_eq!(
            candidate(table),
            "paimon",
            "{}",
            table.relative_display_path
        );
    }

    // The host's recognition read no object body: its ledger counts requests
    // and list pages only.
    let listing = runtime
        .block_on(client.list_directory("", 100, None))
        .expect("list the mounted Silo prefix");
    assert!(
        listing
            .entries
            .iter()
            .any(|entry| entry.relative_path == target.object_name)
    );
    assert!(listing.continuation_token.is_none());
}

#[test]
#[ignore = "requires the pinned Silo controller environment with its endpoint stopped"]
fn silo_discovery_endpoint_unavailable_is_typed() {
    let target = test_target();
    let runtime = runtime();
    let (_settings, mut mount) = runtime.block_on(register_mount(&target, "Silo unavailable"));
    let lease = acquire_lease(&runtime, &mut mount);
    let client = S3DiscoveryClient::from_access_lease(lease)
        .expect("construct lease-bound Silo Mounted Root client");
    let error = runtime
        .block_on(client.list_directory("", 100, None))
        .expect_err("a stopped Silo endpoint must fail closed");
    assert_eq!(error.code(), RemoteDiscoveryErrorCode::EndpointUnavailable);
    assert!(error.retryable());
    let summary = error
        .remote_read_summary()
        .expect("a failed discovery attempt still publishes its ledger");
    assert_eq!(summary.operation, RemoteDiscoveryOperation::LiveRead);
    assert_eq!(summary.outcome, RemoteReadOutcome::Failed);
    assert_eq!(summary.admitted_source_bytes, 0);
}
