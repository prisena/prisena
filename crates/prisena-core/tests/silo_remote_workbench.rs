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

#[path = "support/paimon_query_cases.rs"]
mod paimon_query_cases;

const FIXTURE_ROWS: u64 = 6_000;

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
    for fixture in paimon_query_cases::paimon_query_fixtures() {
        let relative_path = format!("{}/{}", target.paimon_prefix, fixture.name);
        let (workbench, overview) =
            activate_workspace_target(target, mount, &relative_path, "paimon").await;
        assert_remote_open(
            &overview,
            "paimonTable",
            "paimonOpen",
            &format!("s3://{}/{}/{relative_path}", target.bucket, target.prefix),
        );
        let overview_json = serde_json::to_value(&overview).unwrap();
        let mut run_ids = std::collections::BTreeSet::new();
        let preview = prisena_core::preview_paimon_rows_with_typed_error(
            &workbench,
            overview.session_id().to_owned(),
            prisena_core::PaimonPreviewScope::Table,
            0,
            100,
        )
        .await
        .unwrap_or_else(|error| panic!("{} logical Preview: {error}", fixture.name));
        fixture.assert_preview(&serde_json::to_value(preview).unwrap());
        if fixture.name == "partitioned_buckets" {
            let mut pages = Vec::new();
            for kind in [
                prisena_paimon::PaimonAccountPageKind::Partitions,
                prisena_paimon::PaimonAccountPageKind::BucketCoordinates,
            ] {
                let page = prisena_core::get_paimon_account_page(
                    &workbench,
                    overview.session_id().to_owned(),
                    prisena_paimon::PaimonAccountPageRequest {
                        kind,
                        parent: None,
                        offset: 0,
                        limit: 100,
                    },
                )
                .await
                .unwrap();
                pages.push(serde_json::to_value(page).unwrap());
            }
            for (scope, mut expected) in fixture.layout_previews(&pages[0], &pages[1]) {
                let preview = prisena_core::preview_paimon_rows_with_typed_error(
                    &workbench,
                    overview.session_id().to_owned(),
                    serde_json::from_value(scope).unwrap(),
                    0,
                    100,
                )
                .await
                .unwrap();
                let preview = serde_json::to_value(preview).unwrap();
                let mut rows = preview["rows"].as_array().unwrap().clone();
                rows.sort_by_key(serde_json::Value::to_string);
                expected.sort_by_key(serde_json::Value::to_string);
                assert_eq!(rows, expected, "exact remote layout population");
            }
        }
        for case in &fixture.cases {
            let query = prisena_core::run_query_with_typed_error(
                &workbench,
                overview.session_id(),
                case.sql.to_owned(),
                case.preview_rows,
            )
            .await
            .unwrap_or_else(|error| panic!("{} / {}: {error}", fixture.name, case.label));
            let query = serde_json::to_value(query).unwrap();
            assert!(run_ids.insert(query["runId"].as_str().expect("Run identity").to_owned()));
            case.assert_run(&query, &overview_json);
        }
        for sql in paimon_query_cases::REJECTED_SQL {
            let failure = prisena_core::run_query_with_typed_error(
                &workbench,
                overview.session_id(),
                sql.to_owned(),
                5,
            )
            .await;
            let Err(failure) = failure else {
                panic!("write SQL must not publish a successful Run");
            };
            let failure = serde_json::to_value(failure).unwrap();
            assert_eq!(failure["operation"], "query");
            assert_eq!(failure["remoteReadSummary"]["outcome"], "failed");
        }

        let intent = prisena_core::remote_session_access_intent(&workbench, overview.session_id())
            .await
            .expect("project opaque remote Paimon reacquisition intent")
            .expect("remote Paimon Open Latest requires a fresh lease");
        let fresh_lease = mount
            .authority
            .reacquire_session(intent)
            .await
            .expect("reacquire exact Paimon Connection Revision");
        let latest = prisena_core::open_latest_remote_revision(
            &workbench,
            overview.session_id(),
            fresh_lease,
        )
        .await
        .expect("Open Latest reopens remote Paimon through a fresh Generation");
        assert_ne!(latest.session_id(), overview.session_id());
        assert_eq!(latest.source_path(), overview.source_path());
        assert_eq!(latest.source_revision(), overview.source_revision());

        // Execute both Sessions after Open Latest. A new Session must not
        // replace the old binding, and rejected statements cannot poison it.
        let first = &fixture.cases[0];
        for current in [&overview, &latest] {
            let query = prisena_core::run_query(
                &workbench,
                current.session_id(),
                first.sql.to_owned(),
                first.preview_rows,
            )
            .await
            .expect("query the original and newly opened Paimon Sessions");
            let query = serde_json::to_value(query).unwrap();
            assert!(run_ids.insert(query["runId"].as_str().expect("Run identity").to_owned()));
            first.assert_run(&query, &serde_json::to_value(current).unwrap());
            assert!(prisena_core::close_inspection_session(&workbench, current.session_id()).await);
        }
    }
}

async fn activate_workspace_target(
    target: &SiloTestTarget,
    mount: &mut RegisteredMount,
    relative_path: &str,
    recognition_kind: &str,
) -> (Workbench, prisena_core::FileOverview) {
    let lease = acquire_lease(mount).await;
    let prepared = prisena_core::prepare_mounted_workspace_root(
        prisena_core::connection_registry::MountedRootProjection {
            mount_id: mount.mount_id.clone(),
            connection_id: mount.connection_id.clone(),
            display_name: format!("Silo {recognition_kind} fixture"),
            bucket: target.bucket.clone(),
            prefix: target.prefix.clone(),
            region_binding: RegionBinding::ConnectionDefault,
        },
        lease,
    )
    .expect("prepare Silo table-format Workspace Root");
    let workbench = Workbench::default();
    let root = prisena_core::bind_prepared_mounted_workspace_root_if_blank(&workbench, &prepared)
        .await
        .expect("bind Silo table-format Root")
        .expect("blank Workbench accepts Silo table-format Root");

    let mut parent = None;
    let mut final_entry = None;
    let mut generation = None;
    for segment in relative_path
        .split('/')
        .filter(|segment| !segment.is_empty())
    {
        let page = prisena_core::list_workspace_entries(
            &workbench,
            root.root_id.clone(),
            parent,
            None,
            Some(100),
        )
        .await
        .expect("list one Silo table-format path segment");
        let page = serde_json::to_value(page).expect("serialize Silo table-format page");
        generation = page["generation"].as_u64();
        let entry = page["items"]
            .as_array()
            .and_then(|items| items.iter().find(|entry| entry["name"] == segment))
            .and_then(|entry| entry["entryId"].as_str())
            .unwrap_or_else(|| panic!("Silo fixture path segment is discoverable: {segment}"))
            .to_owned();
        parent = Some(entry.clone());
        final_entry = Some(entry);
    }
    let final_entry = final_entry.expect("Silo target path is not empty");
    let recognized = prisena_core::recognize_workspace_entries(
        &workbench,
        root.root_id.clone(),
        generation.expect("Silo Workspace listing has a generation"),
        Some(100),
    )
    .await
    .expect("recognize Silo table-format target through opaque entries");
    let recognized =
        serde_json::to_value(recognized).expect("serialize Silo table-format recognition");
    assert!(
        recognized["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|entry| {
                entry["entryId"] == final_entry
                    && entry["recognition"]["targetKind"] == recognition_kind
            })),
        "the exact opaque entry must be recognized as {recognition_kind}"
    );

    let activated = prisena_core::activate_workspace_entry_with_typed_error(
        &workbench,
        root.root_id,
        final_entry,
        prisena_core::workspace_root::WorkspaceActivationMode::Fresh,
        None,
    )
    .await
    .expect("activate Silo table-format target through opaque Root/Entry IDs");
    let overview = match activated {
        prisena_core::workspace_root::WorkspaceEntryActivation::Opened { overview } => *overview,
        prisena_core::workspace_root::WorkspaceEntryActivation::Existing { .. } => {
            panic!("fresh Silo table-format activation must open a Session")
        }
    };
    (workbench, overview)
}

fn assert_remote_open(
    overview: &prisena_core::FileOverview,
    target_kind: &str,
    operation: &str,
    expected_source_path: &str,
) {
    let value = serde_json::to_value(overview).expect("serialize Silo table-format Overview");
    assert_eq!(value["targetKind"], target_kind);
    assert_eq!(value["sourcePath"], expected_source_path);
    assert_eq!(value["sourceAccess"]["kind"], "remote");
    assert_eq!(value["remoteReadSummary"]["operation"], operation);
    assert_eq!(value["remoteReadSummary"]["outcome"], "succeeded");
}

async fn assert_open_latest(
    workbench: &Workbench,
    mount: &mut RegisteredMount,
    overview: &prisena_core::FileOverview,
) {
    let session_id = overview.session_id().to_owned();
    let intent = prisena_core::remote_session_access_intent(workbench, &session_id)
        .await
        .expect("project table-format Open Latest reacquisition intent")
        .expect("remote table-format Session requires a fresh Access Lease");
    let fresh_lease = mount
        .authority
        .reacquire_session(intent)
        .await
        .expect("reacquire exact table-format Connection Revision for Open Latest");
    let latest = prisena_core::open_latest_remote_revision(workbench, &session_id, fresh_lease)
        .await
        .expect("Open Latest uses a fresh table-format credential Generation");
    assert_ne!(latest.session_id(), session_id);
    assert_eq!(latest.source_path(), overview.source_path());
    assert_eq!(latest.source_revision(), overview.source_revision());
    assert!(prisena_core::close_inspection_session(workbench, latest.session_id()).await);
}

async fn assert_iceberg_round_trip(target: &SiloTestTarget, mount: &mut RegisteredMount) {
    let (workbench, overview) =
        activate_workspace_target(target, mount, &target.iceberg_metadata, "iceberg").await;
    assert_remote_open(
        &overview,
        "icebergTable",
        "icebergOpen",
        &format!(
            "s3://{}/{}/{}",
            target.bucket, target.prefix, target.iceberg_metadata
        ),
    );
    let session_id = overview.session_id().to_owned();
    let intent = prisena_core::remote_iceberg_query_access_intent(&workbench, &session_id)
        .await
        .expect("project Iceberg Query reacquisition intent")
        .expect("remote Iceberg Query requires a fresh Access Lease");
    let query_lease = mount
        .authority
        .reacquire_session(intent)
        .await
        .expect("reacquire exact Iceberg Connection Revision for Query");
    let query = prisena_core::run_remote_iceberg_query_with_settings(
        &workbench,
        &session_id,
        "SELECT CAST(SUM(id) AS BIGINT) FROM data".to_owned(),
        5,
        prisena_core::application_preferences::QueryEngineSection::default().effective(),
        query_lease,
    )
    .await
    .expect("query the generated all-Parquet Iceberg v2 Snapshot");
    let query = serde_json::to_value(query).expect("serialize Silo Iceberg Query");
    assert_eq!(query["status"], "completed");
    assert_eq!(query["targetBinding"]["targetKind"], "icebergTable");
    assert_eq!(query["remoteReadSummary"]["operation"], "query");
    assert_eq!(query["rows"], serde_json::json!([["6"]]));
    assert_open_latest(&workbench, mount, &overview).await;
    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
}

async fn assert_delta_round_trip(target: &SiloTestTarget, mount: &mut RegisteredMount) {
    let (workbench, overview) =
        activate_workspace_target(target, mount, &target.delta_table, "delta").await;
    assert_remote_open(
        &overview,
        "deltaTable",
        "deltaOpen",
        &format!(
            "s3://{}/{}/{}",
            target.bucket, target.prefix, target.delta_table
        ),
    );
    let overview_value = serde_json::to_value(&overview).expect("serialize Silo Delta Overview");
    assert_eq!(overview_value["boundVersion"]["version"], "1");
    assert_eq!(overview_value["audit"]["deletionVectors"], "1");
    let session_id = overview.session_id().to_owned();
    let intent = prisena_core::remote_delta_query_access_intent(&workbench, &session_id)
        .await
        .expect("project Delta Query reacquisition intent")
        .expect("remote Delta Query requires a fresh Access Lease");
    let query_lease = mount
        .authority
        .reacquire_session(intent)
        .await
        .expect("reacquire exact Delta Connection Revision for Query");
    let query = prisena_core::run_remote_delta_query_with_settings(
        &workbench,
        &session_id,
        "SELECT CAST(SUM(value) AS BIGINT) FROM data".to_owned(),
        5,
        prisena_core::application_preferences::QueryEngineSection::default().effective(),
        query_lease,
    )
    .await
    .expect("query the admitted official Delta V1 deletion-vector fixture");
    let query = serde_json::to_value(query).expect("serialize Silo Delta Query");
    assert_eq!(query["status"], "completed");
    assert_eq!(query["targetBinding"]["targetKind"], "deltaTable");
    assert_eq!(query["remoteReadSummary"]["operation"], "query");
    assert_eq!(query["rows"], serde_json::json!([["36"]]));
    assert_open_latest(&workbench, mount, &overview).await;
    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
}

async fn assert_hudi_round_trip(target: &SiloTestTarget, mount: &mut RegisteredMount) {
    let (workbench, overview) =
        activate_workspace_target(target, mount, &target.hudi_table, "hudi").await;
    assert_remote_open(
        &overview,
        "hudiTable",
        "hudiOpen",
        &format!(
            "s3://{}/{}/{}",
            target.bucket, target.prefix, target.hudi_table
        ),
    );
    let overview_value = serde_json::to_value(&overview).expect("serialize Silo Hudi Overview");
    assert_eq!(
        overview_value["tableContract"]["tableType"],
        "COPY_ON_WRITE"
    );
    assert_eq!(overview_value["tableContract"]["tableVersion"], "6");
    let session_id = overview.session_id().to_owned();
    let intent = prisena_core::remote_hudi_query_access_intent(&workbench, &session_id)
        .await
        .expect("project Hudi Query reacquisition intent")
        .expect("remote Hudi Query requires a fresh Access Lease");
    let query_lease = mount
        .authority
        .reacquire_session(intent)
        .await
        .expect("reacquire exact Hudi Connection Revision for Query");
    let query = prisena_core::run_remote_hudi_query_with_settings(
        &workbench,
        &session_id,
        "SELECT COUNT(*) FROM data".to_owned(),
        5,
        prisena_core::application_preferences::QueryEngineSection::default().effective(),
        query_lease,
    )
    .await
    .expect("query the admitted Hudi v6 COW fixture");
    let query = serde_json::to_value(query).expect("serialize Silo Hudi Query");
    assert_eq!(query["status"], "completed");
    assert_eq!(query["targetBinding"]["targetKind"], "hudiTable");
    assert_eq!(query["remoteReadSummary"]["operation"], "query");
    assert_eq!(query["rows"], serde_json::json!([["4"]]));
    assert_open_latest(&workbench, mount, &overview).await;
    assert!(prisena_core::close_inspection_session(&workbench, &session_id).await);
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
    assert_iceberg_round_trip(&target, &mut signed).await;
    assert_delta_round_trip(&target, &mut signed).await;
    assert_hudi_round_trip(&target, &mut signed).await;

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
