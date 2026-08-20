//! Opt-in black-box integration against the exact Silo pin in
//! `tests/silo/pin.toml`.
//!
//! The controller owns the external process, fixtures, and credentials. These
//! ignored tests consume only an explicit loopback endpoint and public Prisena
//! interfaces, so ordinary workspace tests never start or depend on Silo.

use prisena_core::Workbench;
use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, NativeSettings, RegionBinding, SettingsStartup,
    TransportSecurity,
};
use prisena_core::connection_registry::{
    AccessIntent, ConnectionAuthority, ConnectionChangeIntent, ConnectionMutationOutcome,
    ConnectionMutationTarget, CredentialSourceIntent, RegistryDerivedTarget,
};
use prisena_core::remote_access::{
    BucketPagingSemantics, RemoteAccessErrorCode, RemoteDirectoryEntryKind, RemoteReadBudgetPolicy,
    S3BucketDiscoveryClient, S3ConnectionClient,
};

const FIXTURE_ROWS: u64 = 6_000;

struct SiloTestTarget {
    endpoint: String,
    bucket: String,
    prefix: String,
    object_name: String,
    paimon_table: String,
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
        paimon_table: required_environment("PRISENA_SILO_PAIMON_TABLE"),
    }
}

fn first_run_authority(path: &std::path::Path) -> ConnectionAuthority {
    match NativeSettings::open(path).expect("open isolated Silo integration settings") {
        SettingsStartup::FirstRun(settings) => ConnectionAuthority::new(settings),
        _ => panic!("isolated Silo integration settings must begin at first run"),
    }
}

fn register_mount(
    target: &SiloTestTarget,
    credential_source: CredentialSourceIntent,
    display_name: &str,
) -> (tempfile::TempDir, RegisteredMount) {
    let settings_directory = tempfile::tempdir().expect("create isolated settings directory");
    let mut authority = first_run_authority(settings_directory.path());
    let connection = authority
        .apply(ConnectionChangeIntent::CreateConnection {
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
            credential_source,
        })
        .expect("create Silo integration Connection");
    let ConnectionMutationOutcome::Applied(connection) = connection else {
        panic!("non-Keychain Silo Connection must not request native handoff")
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

async fn acquire_client(mount: &mut RegisteredMount) -> S3ConnectionClient {
    let lease = acquire_lease(mount).await;
    S3ConnectionClient::from_lease(lease, RemoteReadBudgetPolicy::default())
        .expect("construct lease-bound Silo client")
}

async fn acquire_lease(
    mount: &mut RegisteredMount,
) -> prisena_core::connection_registry::AccessLease {
    mount
        .authority
        .acquire(AccessIntent {
            connection_id: mount.connection_id.clone(),
            connection_revision: mount.connection_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount.mount_id.clone(),
            },
        })
        .await
        .expect("acquire exact Silo Mounted Root capability")
}

async fn assert_parquet_round_trip(target: &SiloTestTarget, mount: &mut RegisteredMount) {
    let client = acquire_client(mount).await;
    let page = client
        .mounted_scope()
        .list_directory("", 100)
        .await
        .expect("list the mounted Silo prefix through ListObjectsV2");
    assert!(
        page.entries.iter().any(|entry| {
            entry.relative_path == target.object_name
                && entry.kind == RemoteDirectoryEntryKind::File
        }),
        "the structural directory page must contain the checked-in Parquet fixture before recognition"
    );

    let lease = mount
        .authority
        .acquire(AccessIntent {
            connection_id: mount.connection_id.clone(),
            connection_revision: mount.connection_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount.mount_id.clone(),
            },
        })
        .await
        .expect("acquire a fresh Session-bound Silo capability");
    let workbench = Workbench::default();
    let overview =
        prisena_core::open_remote_parquet_file(&workbench, lease, target.object_name.clone())
            .await
            .expect("open the Silo Parquet object through guarded ranges");
    assert_eq!(
        overview.source_path(),
        format!(
            "s3://{}/{}/{}",
            target.bucket, target.prefix, target.object_name
        )
    );
    let session_id = overview.session_id().to_owned();
    let preview = prisena_core::preview_parquet_data(
        &workbench,
        session_id.clone(),
        None,
        prisena_core::parquet_inspection::ParquetPreviewScope::File,
        0,
        5,
    )
    .await
    .expect("preview Silo rows through the retained Session");
    let preview = serde_json::to_value(preview).expect("serialize Preview evidence");
    assert_eq!(preview["rows"].as_array().map(Vec::len), Some(5));
    assert_eq!(preview["remoteReadSummary"]["operation"], "liveRead");
    assert_eq!(preview["remoteReadSummary"]["outcome"], "succeeded");
    let query = prisena_core::run_query(
        &workbench,
        &session_id,
        "SELECT COUNT(*) AS row_count FROM data".to_owned(),
        5,
    )
    .await
    .expect("query the Silo object through the guarded DataFusion reader");
    let query = serde_json::to_value(query).expect("serialize Query evidence");
    assert_eq!(query["status"], "completed");
    assert_eq!(query["rows"][0][0], FIXTURE_ROWS.to_string());
    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
}

async fn assert_paimon_round_trip(target: &SiloTestTarget, mount: &mut RegisteredMount) {
    let lease = acquire_lease(mount).await;
    let prepared = prisena_core::prepare_mounted_workspace_root(
        prisena_core::connection_registry::MountedRootProjection {
            mount_id: mount.mount_id.clone(),
            connection_id: mount.connection_id.clone(),
            display_name: "Silo Paimon fixture".to_owned(),
            bucket: target.bucket.clone(),
            prefix: target.prefix.clone(),
            region_binding: RegionBinding::ConnectionDefault,
        },
        lease,
    )
    .expect("prepare Silo Paimon Workspace Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind Silo Paimon Root")
        .expect("blank Workbench accepts Silo Root");

    let segments = target.paimon_table.split('/').collect::<Vec<_>>();
    assert_eq!(
        segments.len(),
        2,
        "test controller supplies a two-level table path"
    );
    let root_page = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        None,
        None,
        Some(100),
    )
    .await
    .expect("list Silo fixture prefix");
    let root_page = serde_json::to_value(root_page).expect("serialize Silo root page");
    let generation = root_page["generation"]
        .as_u64()
        .expect("Silo root page carries its generation");
    let parent = root_page["items"]
        .as_array()
        .and_then(|items| items.iter().find(|entry| entry["name"] == segments[0]))
        .and_then(|entry| entry["entryId"].as_str())
        .expect("Paimon parent directory is discoverable")
        .to_owned();
    let parent_page = prisena_core::list_workspace_entries(
        &workbench,
        root.root_id.clone(),
        Some(parent),
        None,
        Some(100),
    )
    .await
    .expect("list Silo Paimon parent");
    let parent_page = serde_json::to_value(parent_page).expect("serialize Paimon parent page");
    let table_entry = parent_page["items"]
        .as_array()
        .and_then(|items| items.iter().find(|entry| entry["name"] == segments[1]))
        .and_then(|entry| entry["entryId"].as_str())
        .expect("Paimon table directory is discoverable")
        .to_owned();
    prisena_core::recognize_workspace_entries(
        &workbench,
        root.root_id.clone(),
        generation,
        Some(100),
    )
    .await
    .expect("recognize the listed Silo entries before activation");
    let activated = prisena_core::activate_workspace_entry_with_typed_error(
        &workbench,
        root.root_id,
        table_entry,
        prisena_core::workspace_root::WorkspaceActivationMode::FocusOrOpen,
        None,
    )
    .await
    .expect("recognize and open Silo Paimon table");
    let overview = match activated {
        prisena_core::workspace_root::WorkspaceEntryActivation::Opened { overview } => overview,
        prisena_core::workspace_root::WorkspaceEntryActivation::Existing { .. } => {
            panic!("first Silo Paimon activation must open a Session")
        }
    };
    assert_eq!(
        overview.source_path(),
        format!(
            "s3://{}/{}/{}",
            target.bucket, target.prefix, target.paimon_table
        )
    );
    let session_id = overview.session_id().to_owned();
    let query = prisena_core::run_query(
        &workbench,
        &session_id,
        "SELECT COUNT(*) AS row_count FROM data".to_owned(),
        5,
    )
    .await
    .expect("query Silo Paimon through its frozen object closure");
    let query = serde_json::to_value(query).expect("serialize Silo Paimon Query");
    assert_eq!(query["status"], "completed");
    assert_eq!(query["rows"][0][0], "5");
    assert_eq!(query["remoteReadSummary"]["operation"], "query");

    let intent = prisena_core::remote_session_access_intent(&workbench, &session_id)
        .await
        .expect("project opaque remote Paimon reacquisition intent")
        .expect("remote Paimon requires a fresh lease");
    let fresh_lease = mount
        .authority
        .reacquire_session(intent)
        .await
        .expect("reacquire exact Paimon Connection Revision");
    let latest = prisena_core::open_latest_remote_revision(&workbench, &session_id, fresh_lease)
        .await
        .expect("Open Latest reopens remote Paimon through a fresh Generation");
    assert_ne!(latest.session_id(), session_id);
    assert_eq!(latest.source_path(), overview.source_path());
}

#[tokio::test]
#[ignore = "requires the exact external Silo pin; use scripts/ci/run-silo-integration.sh"]
async fn silo_remote_workbench_round_trip() {
    let target = test_target();
    let (_settings, mut signed) = register_mount(
        &target,
        CredentialSourceIntent::EnvironmentOnly,
        "Silo signed",
    );

    let discovery_lease = signed
        .authority
        .acquire_bucket_discovery(&signed.connection_id, &signed.connection_revision)
        .await
        .expect("acquire signed Silo Bucket Discovery capability");
    let discovery =
        S3BucketDiscoveryClient::from_lease(discovery_lease, RemoteReadBudgetPolicy::default())
            .expect("construct signed Silo Bucket Discovery client")
            .discover_buckets(None, None, 500)
            .await
            .expect("normalize Silo's bounded legacy ListBuckets response");
    assert_eq!(
        discovery.page.paging,
        BucketPagingSemantics::BoundedSnapshot
    );
    assert!(
        discovery
            .page
            .buckets
            .iter()
            .any(|bucket| bucket.name == target.bucket)
    );
    assert_parquet_round_trip(&target, &mut signed).await;
    assert_paimon_round_trip(&target, &mut signed).await;

    let (_anonymous_settings, mut anonymous) =
        register_mount(&target, CredentialSourceIntent::Anonymous, "Silo anonymous");
    assert_parquet_round_trip(&target, &mut anonymous).await;
}

#[tokio::test]
#[ignore = "requires the controller to stop the exact Silo container"]
async fn silo_endpoint_unavailable_is_typed() {
    let target = test_target();
    let (_settings, mut mount) = register_mount(
        &target,
        CredentialSourceIntent::EnvironmentOnly,
        "Silo unavailable",
    );
    let client = acquire_client(&mut mount).await;
    let error = client
        .mounted_scope()
        .list_directory("", 100)
        .await
        .expect_err("a stopped Silo endpoint must fail closed");
    assert_eq!(error.code(), RemoteAccessErrorCode::EndpointUnavailable);
}
