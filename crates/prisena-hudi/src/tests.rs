use std::io::{Cursor, Read};
use std::sync::Arc;

use arrow_array::{Array, BooleanArray, Float64Array, Int32Array, RecordBatch, StringArray};
use async_trait::async_trait;
use datafusion::prelude::SessionContext;
use futures::stream::{self, BoxStream};
use futures::{StreamExt, TryStreamExt};
use object_store::memory::InMemory;
use object_store::path::Path;
use object_store::{
    CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, ObjectStore,
    ObjectStoreExt, PutMultipartOptions, PutOptions, PutPayload, PutResult, Result as StoreResult,
};
use zip::ZipArchive;

use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Fixture {
    Cow,
    AvroUpdate,
    AvroDelete,
    Rollback,
    LogOnly,
    LogCompaction,
    V8,
    V9,
}

impl Fixture {
    pub(crate) fn root(self) -> &'static str {
        match self {
            Self::Cow => "v6_nonpartitioned",
            Self::AvroUpdate => "v6_trips_8i1u",
            Self::AvroDelete => "v6_trips_8i3d",
            Self::Rollback => "v6_nonpartitioned_rollback",
            Self::LogOnly => "table_log_only",
            Self::LogCompaction => "table_log_compaction",
            Self::V8 => "v8_nonpartitioned",
            Self::V9 => "v9_txns_nonpart_nometa",
        }
    }

    pub(crate) fn bytes(self) -> &'static [u8] {
        match self {
            Self::Cow => include_bytes!("../../../test-data/hudi/v6_nonpartitioned.zip.fixture"),
            Self::AvroUpdate => {
                include_bytes!("../../../test-data/hudi/v6_trips_8i1u.zip.fixture")
            }
            Self::AvroDelete => {
                include_bytes!("../../../test-data/hudi/v6_trips_8i3d.zip.fixture")
            }
            Self::Rollback => {
                include_bytes!("../../../test-data/hudi/v6_nonpartitioned_rollback.zip.fixture")
            }
            Self::LogOnly => {
                include_bytes!("../../../test-data/hudi/table_log_only.zip.fixture")
            }
            Self::LogCompaction => {
                include_bytes!("../../../test-data/hudi/table_log_compaction.zip.fixture")
            }
            Self::V8 => {
                include_bytes!("../../../test-data/hudi/v8_nonpartitioned.zip.fixture")
            }
            Self::V9 => {
                include_bytes!("../../../test-data/hudi/v9_txns_nonpart_nometa.zip.fixture")
            }
        }
    }
}

pub(crate) async fn seeded(fixture: Fixture) -> Arc<InMemory> {
    let store = Arc::new(InMemory::new());
    let mut archive = ZipArchive::new(Cursor::new(fixture.bytes())).unwrap();
    let prefix = format!("{}/", fixture.root());
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        if entry.is_dir() || !entry.name().starts_with(&prefix) {
            continue;
        }
        let relative = entry.name()[prefix.len()..].to_string();
        if relative.is_empty() {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        store
            .put(&Path::from(format!("table/{relative}")), bytes.into())
            .await
            .unwrap();
    }
    store
}

pub(crate) async fn opened(fixture: Fixture) -> (Arc<InMemory>, Arc<HudiArena>) {
    let store = seeded(fixture).await;
    let source: Arc<dyn ObjectStore> = store.clone();
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selected = workbench.select_current().await.unwrap();
    let arena = workbench.open_selected(selected.as_str()).await.unwrap();
    (store, arena)
}

async fn query(arena: &HudiArena, sql: &str) -> Vec<RecordBatch> {
    let context = SessionContext::new();
    context
        .register_table("data", arena.table_provider().unwrap())
        .unwrap();
    let batches = context.sql(sql).await.unwrap().collect().await.unwrap();
    let audit = arena.store.inventory_audit(&arena.allowed_provider_paths);
    assert!(audit.complete, "provider inventory audit failed: {audit:?}");
    batches
}

#[tokio::test]
async fn cow_open_arena_pages_refs_audit_and_query_are_exact() {
    let (_store, arena) = opened(Fixture::Cow).await;
    assert_eq!(arena.table_contract.table_type, "COPY_ON_WRITE");
    assert_eq!(arena.table_contract.table_version, "6");
    assert!(!arena.active_base_files.is_empty());
    assert!(arena.log_blocks.is_empty());
    assert!(
        arena
            .raw_values
            .iter()
            .any(|value| value.label == "hoodie.properties")
    );

    let page = arena.timeline_page(0, 1).unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.total, arena.timeline_occurrences.len().to_string());
    assert!(matches!(
        arena.resolve_ref(&page.items[0].node_ref).unwrap(),
        HudiNodeAddress::TimelineOccurrence { .. }
    ));
    assert_eq!(
        arena.remeasure_resource_account().unwrap(),
        arena.resource_account.numeric
    );
    assert!(arena.resource_account.agrees);
    for value in arena.resource_account.values.values() {
        assert!(
            value.parse::<u64>().is_ok(),
            "resource values are canonical decimals"
        );
    }

    let batches = query(
        &arena,
        r#"SELECT id, name, "isActive" FROM data WHERE id IN (1, 4) ORDER BY id"#,
    )
    .await;
    assert_eq!(
        rows_i32_string_bool(&batches),
        [
            (1, "Alice".to_string(), false),
            (4, "Diana".to_string(), true)
        ]
    );
}

#[tokio::test]
async fn cow_query_decodes_url_paths_once_without_weakening_containment() {
    let original = seeded(Fixture::Cow).await;
    let source_objects = original.list(None).try_collect::<Vec<_>>().await.unwrap();
    // A literal percent-encoded slash is part of the directory name. It must
    // remain distinct from an actual separator after exactly one URL decode.
    let root = "inspection data 数据/literal%2Fname";
    let relocated = Arc::new(InMemory::new());
    for object in source_objects {
        let relative = object.location.as_ref().strip_prefix("table/").unwrap();
        let target = Path::parse(format!("{root}/{relative}")).unwrap();
        let bytes = original
            .get(&object.location)
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        relocated.put(&target, bytes.into()).await.unwrap();
    }
    let mut base_uri = Url::parse("memory:///").unwrap();
    base_uri
        .path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(root.split('/'));
    let source: Arc<dyn ObjectStore> = relocated;
    let workbench =
        HudiWorkbench::new(base_uri.as_str(), source, HudiOpenPolicy::default()).unwrap();
    let selected = workbench.select_current().await.unwrap();
    let arena = workbench.open_selected(selected.as_str()).await.unwrap();
    let batches = query(
        &arena,
        r#"SELECT id, name, "isActive" FROM data WHERE id IN (1, 4) ORDER BY id"#,
    )
    .await;
    assert_eq!(
        rows_i32_string_bool(&batches),
        [
            (1, "Alice".to_string(), false),
            (4, "Diana".to_string(), true)
        ]
    );
    assert!(
        arena
            .allowed_provider_paths
            .iter()
            .all(|path| path.starts_with(root))
    );
}

#[tokio::test]
async fn real_avro_update_and_delete_queries_match_fixture_truth() {
    let (_store, update) = opened(Fixture::AvroUpdate).await;
    assert!(
        update
            .log_blocks
            .iter()
            .any(|block| block.block_type == "avroData")
    );
    let batches = query(
        &update,
        "SELECT rider, fare FROM data WHERE city='san_francisco' AND rider='rider-D'",
    )
    .await;
    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 1);
    let rider = string_column(&batches[0], 0);
    let fare = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<Float64Array>()
        .unwrap();
    assert_eq!(rider.value(0), "rider-D");
    assert_eq!(fare.value(0), 25.0);

    let (_store, delete) = opened(Fixture::AvroDelete).await;
    assert!(
        delete
            .log_blocks
            .iter()
            .any(|block| block.block_type == "delete")
    );
    let batches = query(
        &delete,
        "SELECT rider FROM data WHERE city='san_francisco' ORDER BY rider",
    )
    .await;
    assert_eq!(string_rows(&batches, 0), ["rider-E".to_string()]);
}

#[tokio::test]
async fn rollback_log_only_and_compaction_matrix_is_retained_and_queryable() {
    let (_store, rollback) = opened(Fixture::Rollback).await;
    assert_eq!(rollback.operations.rollback_command_blocks, "1");
    let batches = query(
        &rollback,
        r#"SELECT id, name, "isActive" FROM data ORDER BY id"#,
    )
    .await;
    assert_eq!(
        rows_i32_string_bool(&batches),
        [
            (1, "Alice".to_string(), true),
            (2, "Bob".to_string(), true),
            (3, "Carol".to_string(), true)
        ]
    );

    let (_store, log_only) = opened(Fixture::LogOnly).await;
    assert!(log_only.active_base_files.is_empty());
    assert!(
        log_only
            .file_slices
            .iter()
            .any(|slice| slice.base_artifact_ref.is_none())
    );
    let batches = query(
        &log_only,
        "SELECT key, level FROM data WHERE severity >= 1 ORDER BY key",
    )
    .await;
    assert_eq!(
        rows_string_string(&batches),
        [
            ("k1".to_string(), "UPD".to_string()),
            ("k2".to_string(), "WARN".to_string())
        ]
    );

    let (_store, compacted) = opened(Fixture::LogCompaction).await;
    assert!(
        compacted
            .operations
            .compacted_source_references
            .parse::<u64>()
            .unwrap()
            > 0
    );
    let batches = query(
        &compacted,
        "SELECT key, level, severity, round FROM data ORDER BY key",
    )
    .await;
    assert_eq!(rows_compacted(&batches).len(), 3);
    assert_eq!(
        rows_compacted(&batches),
        [
            ("k1".to_string(), "U1".to_string(), 1, 2),
            ("k2".to_string(), "U2".to_string(), 2, 3),
            ("k3".to_string(), "ERROR".to_string(), 99, 4)
        ]
    );
}

#[tokio::test]
async fn v8_and_v9_basic_open_bind_upstream_completed_instants() {
    for (fixture, expected_version) in [(Fixture::V8, "8"), (Fixture::V9, "9")] {
        let (_store, arena) = opened(fixture).await;
        assert_eq!(arena.table_contract.table_version, expected_version);
        assert_eq!(arena.bound_instant.timeline_layout_version, "2");
        assert!(arena.bound_instant.completion_time.is_some());
    }
}

#[tokio::test]
async fn exact_second_open_rejects_properties_timeline_log_and_closure_drift() {
    for (fixture, suffix, expected_dimension) in [
        (Fixture::Cow, "hoodie.properties", "propertiesFingerprint"),
        (Fixture::Cow, ".commit", "timelineFingerprint"),
        (Fixture::AvroUpdate, ".log.", "logFingerprint"),
        (Fixture::Cow, ".parquet", "closureFingerprint"),
    ] {
        let store = seeded(fixture).await;
        let source: Arc<dyn ObjectStore> = store.clone();
        let workbench =
            HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
        let selected = workbench.select_current().await.unwrap();
        let path = find_object(&store, suffix).await;
        let mut bytes = store
            .get(&path)
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap()
            .to_vec();
        bytes.extend_from_slice(if suffix == ".log." { &[0] } else { b" " });
        store.put(&path, bytes.into()).await.unwrap();
        let error = match workbench.open_selected(selected.as_str()).await {
            Err(error) => error,
            Ok(_) => panic!("expected source drift in {expected_dimension}"),
        };
        assert!(
            matches!(error, HudiFailure::SourceDrift { ref dimension, .. } if dimension == expected_dimension),
            "expected drift in {expected_dimension}, got {error:?}"
        );
    }
}

#[tokio::test]
async fn selection_and_node_refs_are_opaque_and_no_lexicographic_guess_is_used() {
    let store = seeded(Fixture::Cow).await;
    store
        .put(
            &Path::from("table/.hoodie/99991231235959999.commit.inflight"),
            Vec::new().into(),
        )
        .await
        .unwrap();
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    assert!(matches!(
        workbench.open_selected("forged").await,
        Err(HudiFailure::UnknownSelection)
    ));
    let selected = workbench.select_current().await.unwrap();
    let arena = workbench.open_selected(selected.as_str()).await.unwrap();
    assert_ne!(arena.bound_instant.requested_time, "99991231235959999");
    assert!(matches!(
        arena.resolve_ref("forged"),
        Err(HudiFailure::ForgedReference)
    ));
}

#[tokio::test]
async fn containment_mutation_bounds_pages_and_audit_fail_closed() {
    let (_source, arena) = opened(Fixture::Cow).await;
    assert!(
        arena
            .store
            .get(&Path::from("outside/secret"))
            .await
            .is_err()
    );
    assert!(
        arena
            .store
            .put(&Path::from("table/forbidden"), "write".into())
            .await
            .is_err()
    );
    assert_eq!(arena.store.mutation_attempts(), 1);
    assert!(matches!(
        arena.provider_inventory_audit(),
        Err(HudiFailure::ProviderInventoryViolation)
    ));
    assert!(matches!(
        arena.timeline_page(0, 0),
        Err(HudiFailure::InvalidPage { .. })
    ));
    assert!(matches!(
        arena.timeline_page(0, arena.max_page_size + 1),
        Err(HudiFailure::InvalidPage { .. })
    ));

    let store = seeded(Fixture::Cow).await;
    let source: Arc<dyn ObjectStore> = store;
    let policy = HudiOpenPolicy {
        max_objects: 1,
        ..HudiOpenPolicy::default()
    };
    let workbench = HudiWorkbench::new("memory:///table", source, policy).unwrap();
    assert!(matches!(
        workbench.select_current().await,
        Err(HudiFailure::BoundExceeded { ref axis, .. }) if axis == "objects"
    ));
}

#[tokio::test]
async fn open_retains_evidence_not_data_payload_and_query_guards_exact_revision() {
    let (source, arena) = opened(Fixture::Cow).await;
    let base_bytes = arena
        .artifacts
        .iter()
        .filter(|artifact| artifact.kind == HudiArtifactKind::BaseFile)
        .map(|artifact| artifact.bytes.parse::<u64>().unwrap())
        .sum::<u64>();
    assert!(arena.resource_account.numeric.retained_bytes < base_bytes);

    let base_path = Path::from(format!(
        "table/{}",
        arena.active_base_files[0].relative_path
    ));
    source
        .put(&base_path, b"drifted".to_vec().into())
        .await
        .unwrap();
    let context = SessionContext::new();
    context
        .register_table("data", arena.table_provider().unwrap())
        .unwrap();
    let frame = context.sql("SELECT * FROM data").await.unwrap();
    let result = frame.collect().await;
    assert!(result.is_err());
}

#[tokio::test]
async fn log_parser_rejects_huge_counts_lengths_truncation_and_block_fanout_before_allocation() {
    let policy = HudiOpenPolicy::default();

    let huge_count = encoded_log_block(&u32::MAX.to_be_bytes());
    assert!(matches!(
        parse_log_fixture(&huge_count, &policy).await,
        Err(HudiFailure::BoundExceeded { ref axis, .. }) if axis == "logMetadataEntries"
    ));

    let mut huge_length_header = Vec::new();
    huge_length_header.extend_from_slice(&1_u32.to_be_bytes());
    huge_length_header.extend_from_slice(&0_u32.to_be_bytes());
    huge_length_header.extend_from_slice(&u32::MAX.to_be_bytes());
    let huge_length = encoded_log_block(&huge_length_header);
    assert!(matches!(
        parse_log_fixture(&huge_length, &policy).await,
        Err(HudiFailure::BoundExceeded { ref axis, .. }) if axis == "logMetadataValueBytes"
    ));

    let mut truncated_header = Vec::new();
    truncated_header.extend_from_slice(&1_u32.to_be_bytes());
    truncated_header.extend_from_slice(&0_u32.to_be_bytes());
    truncated_header.extend_from_slice(&10_u32.to_be_bytes());
    let truncated = encoded_log_block(&truncated_header);
    assert!(matches!(
        parse_log_fixture(&truncated, &policy).await,
        Err(HudiFailure::Decode { .. })
    ));

    let mut two_blocks = valid_empty_log_block();
    two_blocks.extend_from_slice(&valid_empty_log_block());
    let one_block_policy = HudiOpenPolicy {
        max_log_blocks: 1,
        ..HudiOpenPolicy::default()
    };
    assert!(matches!(
        parse_log_fixture(&two_blocks, &one_block_policy).await,
        Err(HudiFailure::BoundExceeded { ref axis, .. }) if axis == "logBlocks"
    ));

    let mut compacted_header = Vec::new();
    compacted_header.extend_from_slice(&1_u32.to_be_bytes());
    compacted_header.extend_from_slice(&4_u32.to_be_bytes());
    compacted_header.extend_from_slice(&3_u32.to_be_bytes());
    compacted_header.extend_from_slice(b"a,b");
    let compacted = valid_log_block_with_header(&compacted_header);
    let compacted_policy = HudiOpenPolicy {
        max_compacted_block_times: 1,
        ..HudiOpenPolicy::default()
    };
    assert!(matches!(
        parse_log_fixture(&compacted, &compacted_policy).await,
        Err(HudiFailure::BoundExceeded { ref axis, .. }) if axis == "compactedBlockTimes"
    ));
}

#[tokio::test]
async fn numeric_resource_account_detects_mismatch_and_overflow() {
    let (_source, arena) = opened(Fixture::Cow).await;
    let mut arena = Arc::try_unwrap(arena).unwrap_or_else(|_| panic!("arena still shared"));
    arena.resource_account.numeric.retained_bytes += 1;
    assert!(!arena.audit_resource_account().unwrap().agrees);
    assert!(matches!(
        checked_sum([u64::MAX, 1], "testOverflow"),
        Err(HudiFailure::BoundExceeded { ref axis, .. }) if axis == "testOverflow"
    ));

    let invalid = HudiOpenPolicy {
        max_page_size: 501,
        ..HudiOpenPolicy::default()
    };
    assert!(matches!(
        HudiWorkbench::new("memory:///table", Arc::new(InMemory::new()), invalid),
        Err(HudiFailure::InvalidConfiguration { .. })
    ));
}

#[tokio::test]
async fn injected_outside_root_list_entry_is_rejected_before_selection() {
    let inner = seeded(Fixture::Cow).await;
    inner
        .put(
            &Path::from("outside/forged.commit"),
            b"forged".to_vec().into(),
        )
        .await
        .unwrap();
    let injected = inner
        .head(&Path::from("outside/forged.commit"))
        .await
        .unwrap();
    let malicious: Arc<dyn ObjectStore> = Arc::new(InjectingListStore { inner, injected });
    let workbench =
        HudiWorkbench::new("memory:///table", malicious, HudiOpenPolicy::default()).unwrap();
    assert!(matches!(
        workbench.select_current().await,
        Err(HudiFailure::ContainmentViolation { ref path }) if path == "outside/forged.commit"
    ));
}

#[tokio::test]
async fn account_page_item_tags_are_unambiguous_and_artifact_kind_is_nested() {
    let (_source, cow) = opened(Fixture::Cow).await;
    for (kind, expected_tag) in [
        (HudiPageKind::TimelineOccurrences, "timelineOccurrence"),
        (HudiPageKind::InstantMetadata, "instantMetadata"),
        (HudiPageKind::Partitions, "partition"),
        (HudiPageKind::FileGroups, "fileGroup"),
        (HudiPageKind::FileSlices, "fileSlice"),
        (HudiPageKind::Artifacts, "artifact"),
        (HudiPageKind::ActiveBaseFiles, "activeBaseFile"),
        (HudiPageKind::RawValues, "rawValue"),
    ] {
        let page = cow
            .account_page(HudiPageRequest {
                kind,
                parent_ref: None,
                offset: 0,
                limit: 1,
            })
            .unwrap();
        let item = serde_json::to_value(&page.items[0]).unwrap();
        assert_eq!(item["kind"], expected_tag);
        if kind == HudiPageKind::Artifacts {
            assert_eq!(item["artifactKind"], "baseFile");
            assert_eq!(
                item.as_object()
                    .unwrap()
                    .keys()
                    .filter(|key| *key == "kind")
                    .count(),
                1
            );
        }
    }
    let (_source, mor) = opened(Fixture::AvroUpdate).await;
    let log = mor
        .account_page(HudiPageRequest {
            kind: HudiPageKind::LogBlocks,
            parent_ref: None,
            offset: 0,
            limit: 1,
        })
        .unwrap();
    assert_eq!(
        serde_json::to_value(&log.items[0]).unwrap()["kind"],
        "logBlock"
    );
}

#[derive(Debug)]
struct InjectingListStore {
    inner: Arc<InMemory>,
    injected: ObjectMeta,
}

impl std::fmt::Display for InjectingListStore {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("injecting-list-store")
    }
}

#[async_trait]
impl ObjectStore for InjectingListStore {
    async fn put_opts(
        &self,
        location: &Path,
        payload: PutPayload,
        options: PutOptions,
    ) -> StoreResult<PutResult> {
        self.inner.put_opts(location, payload, options).await
    }

    async fn put_multipart_opts(
        &self,
        location: &Path,
        options: PutMultipartOptions,
    ) -> StoreResult<Box<dyn MultipartUpload>> {
        self.inner.put_multipart_opts(location, options).await
    }

    async fn get_opts(&self, location: &Path, options: GetOptions) -> StoreResult<GetResult> {
        self.inner.get_opts(location, options).await
    }

    fn delete_stream(
        &self,
        locations: BoxStream<'static, StoreResult<Path>>,
    ) -> BoxStream<'static, StoreResult<Path>> {
        self.inner.delete_stream(locations)
    }

    fn list(&self, prefix: Option<&Path>) -> BoxStream<'static, StoreResult<ObjectMeta>> {
        Box::pin(
            self.inner
                .list(prefix)
                .chain(stream::once(futures::future::ready(Ok(self
                    .injected
                    .clone())))),
        )
    }

    async fn list_with_delimiter(&self, prefix: Option<&Path>) -> StoreResult<ListResult> {
        let mut result = self.inner.list_with_delimiter(prefix).await?;
        result.objects.push(self.injected.clone());
        Ok(result)
    }

    async fn copy_opts(&self, from: &Path, to: &Path, options: CopyOptions) -> StoreResult<()> {
        self.inner.copy_opts(from, to, options).await
    }
}

async fn parse_log_fixture(
    bytes: &[u8],
    policy: &HudiOpenPolicy,
) -> Result<super::log_summary::ParsedLogFile, HudiFailure> {
    let source = Arc::new(InMemory::new());
    let path = Path::from("table/test.log");
    source.put(&path, bytes.to_vec().into()).await.unwrap();
    let raw: Arc<dyn ObjectStore> = source;
    let contained = super::contained_store::ContainedReadOnlyStore::new(raw, Path::from("table"))?;
    let inventory = contained.inventory(policy).await?;
    let guarded = contained.guarded(&inventory);
    let store: Arc<dyn ObjectStore> = guarded;
    super::log_summary::parse_log_blocks(store, &path, u64::try_from(bytes.len()).unwrap(), policy)
        .await
}

fn encoded_log_block(header_bytes: &[u8]) -> Vec<u8> {
    let block_length = 4_u64 + 4 + u64::try_from(header_bytes.len()).unwrap() + 8;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"#HUDI#");
    bytes.extend_from_slice(&block_length.to_be_bytes());
    bytes.extend_from_slice(&1_u32.to_be_bytes());
    bytes.extend_from_slice(&0_u32.to_be_bytes());
    bytes.extend_from_slice(header_bytes);
    bytes.extend_from_slice(&(block_length + 6).to_be_bytes());
    bytes
}

fn valid_empty_log_block() -> Vec<u8> {
    valid_log_block_with_header(&0_u32.to_be_bytes())
}

fn valid_log_block_with_header(header: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&1_u32.to_be_bytes());
    body.extend_from_slice(&0_u32.to_be_bytes());
    body.extend_from_slice(header);
    body.extend_from_slice(&0_u64.to_be_bytes());
    body.extend_from_slice(&0_u32.to_be_bytes());
    let block_length = u64::try_from(body.len()).unwrap() + 8;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"#HUDI#");
    bytes.extend_from_slice(&block_length.to_be_bytes());
    bytes.extend_from_slice(&body);
    bytes.extend_from_slice(&(block_length + 6).to_be_bytes());
    bytes
}

#[tokio::test]
async fn unsupported_versions_formats_log_headers_and_mdt_are_typed_terminals() {
    let store = seeded(Fixture::Cow).await;
    rewrite_properties(&store, |text| {
        text.replace("hoodie.table.version=6", "hoodie.table.version=7")
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    assert!(matches!(
        workbench.select_current().await,
        Err(HudiFailure::Unsupported { ref code, .. }) if code == "hudiTableVersion"
    ));

    let store = seeded(Fixture::Cow).await;
    rewrite_properties(&store, |text| {
        format!("{text}\nhoodie.table.base.file.format=orc\n")
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    assert!(matches!(
        workbench.select_current().await,
        Err(HudiFailure::Unsupported { ref code, .. }) if code == "hudiBaseFileFormat"
    ));

    let store = seeded(Fixture::AvroUpdate).await;
    let log = find_object(&store, ".log.").await;
    let mut bytes = store
        .get(&log)
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap()
        .to_vec();
    bytes[14..18].copy_from_slice(&2_u32.to_be_bytes());
    store.put(&log, bytes.into()).await.unwrap();
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    assert!(matches!(
        workbench.open_selected(selection.as_str()).await,
        Err(HudiFailure::Unsupported { ref code, .. }) if code == "hudiLogFormatVersion"
    ));

    let store = seeded(Fixture::V9).await;
    store
        .put(
            &Path::from("table/.hoodie/metadata/unproved.hfile"),
            "unproved".into(),
        )
        .await
        .unwrap();
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let arena = workbench.open_selected(selection.as_str()).await.unwrap();
    assert!(matches!(
        arena.table_provider(),
        Err(HudiFailure::QueryUnavailable { .. })
    ));

    let store = seeded(Fixture::V9).await;
    store
        .put(
            &Path::from("table/.hoodie/timeline/history/manifest_1"),
            br#"{"version":1,"entries":[]}"#.to_vec().into(),
        )
        .await
        .unwrap();
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    assert!(matches!(
        workbench.select_current().await,
        Err(HudiFailure::Unsupported { ref code, .. }) if code == "hudiLsmTimelineHistory"
    ));
}

#[tokio::test]
async fn corrupted_logs_and_custom_merge_are_query_terminals_only_when_merge_is_required() {
    let store = seeded(Fixture::AvroUpdate).await;
    let log = find_object(&store, ".log.").await;
    let mut bytes = store
        .get(&log)
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap()
        .to_vec();
    // The first block type follows the six-byte magic, u64 block length, and
    // u32 format version. Ordinal 2 is Hudi's CORRUPT_BLOCK marker.
    bytes[18..22].copy_from_slice(&2_u32.to_be_bytes());
    store.put(&log, bytes.into()).await.unwrap();
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let corrupted = workbench.open_selected(selection.as_str()).await.unwrap();
    assert!(
        corrupted
            .log_blocks
            .iter()
            .any(|block| block.block_type == "corrupted")
    );
    assert!(matches!(
        corrupted.query_availability(),
        HudiQueryAvailability::Disabled { ref code, .. }
            if code == "hudiLogBlockUnsupported"
    ));
    assert!(matches!(
        corrupted.table_provider(),
        Err(HudiFailure::QueryUnavailable { .. })
    ));

    let store = seeded(Fixture::AvroUpdate).await;
    rewrite_properties(&store, |text| {
        format!("{text}\nhoodie.record.merge.mode=CUSTOM\n")
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let custom_mor = workbench.open_selected(selection.as_str()).await.unwrap();
    assert!(
        custom_mor
            .file_slices
            .iter()
            .any(|slice| !slice.log_artifact_refs.is_empty())
    );
    assert!(matches!(
        custom_mor.query_availability(),
        HudiQueryAvailability::Disabled { ref code, .. }
            if code == "hudiRecordMergeModeUnsupported"
    ));

    let store = seeded(Fixture::Cow).await;
    rewrite_properties(&store, |text| {
        format!("{text}\nhoodie.record.merge.mode=CUSTOM\n")
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let custom_cow = workbench.open_selected(selection.as_str()).await.unwrap();
    assert!(matches!(
        custom_cow.query_availability(),
        HudiQueryAvailability::Available {
            mor_execution: false,
            ..
        }
    ));
    assert!(custom_cow.table_provider().is_ok());
    assert_eq!(
        query(&custom_cow, "SELECT COUNT(*) FROM data")
            .await
            .iter()
            .map(RecordBatch::num_rows)
            .sum::<usize>(),
        1
    );

    let store = seeded(Fixture::AvroUpdate).await;
    let log_paths = store
        .list(None)
        .try_filter(|meta| futures::future::ready(meta.location.to_string().contains(".log.")))
        .map_ok(|meta| meta.location)
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    for path in log_paths {
        store.delete(&path).await.unwrap();
    }
    rewrite_properties(&store, |text| {
        format!("{text}\nhoodie.record.merge.mode=CUSTOM\n")
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let custom_base_only_mor = workbench.open_selected(selection.as_str()).await.unwrap();
    assert_eq!(
        custom_base_only_mor.table_contract.table_type,
        "MERGE_ON_READ"
    );
    assert!(
        custom_base_only_mor
            .file_slices
            .iter()
            .all(|slice| slice.log_artifact_refs.is_empty())
    );
    assert!(matches!(
        custom_base_only_mor.query_availability(),
        HudiQueryAvailability::Available {
            mor_execution: true,
            ..
        }
    ));
    assert!(custom_base_only_mor.table_provider().is_ok());
    assert_eq!(
        query(&custom_base_only_mor, "SELECT COUNT(*) FROM data")
            .await
            .iter()
            .map(RecordBatch::num_rows)
            .sum::<usize>(),
        1
    );
}

#[tokio::test]
async fn inferred_custom_payload_and_strategy_are_query_terminals_when_logs_require_merge() {
    fn with_only_merge_source(text: String, key: &str, value: &str) -> String {
        let retained = text
            .lines()
            .filter(|line| {
                ![
                    "hoodie.record.merge.mode=",
                    "hoodie.compaction.payload.class=",
                    "hoodie.datasource.write.payload.class=",
                    "hoodie.table.legacy.payload.class=",
                    "hoodie.record.merge.strategy.id=",
                    "hoodie.compaction.record.merger.strategy=",
                ]
                .iter()
                .any(|prefix| line.starts_with(prefix))
            })
            .collect::<Vec<_>>()
            .join("\n");
        format!("{retained}\n{key}={value}\n")
    }

    for (key, value) in [
        (
            "hoodie.compaction.payload.class",
            "example.CustomRecordPayload",
        ),
        (
            "hoodie.datasource.write.payload.class",
            "example.CustomRecordPayload",
        ),
        (
            "hoodie.record.merge.strategy.id",
            "00000000-0000-0000-0000-000000000001",
        ),
        (
            "hoodie.compaction.record.merger.strategy",
            "00000000-0000-0000-0000-000000000001",
        ),
    ] {
        let store = seeded(Fixture::AvroUpdate).await;
        rewrite_properties(&store, |text| with_only_merge_source(text, key, value)).await;
        let source: Arc<dyn ObjectStore> = store;
        let workbench =
            HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
        let selection = workbench.select_current().await.unwrap();
        let arena = workbench.open_selected(selection.as_str()).await.unwrap();
        assert_eq!(arena.table_contract.record_merge_mode, None, "{key}");
        assert!(
            arena
                .file_slices
                .iter()
                .any(|slice| !slice.log_artifact_refs.is_empty()),
            "{key} needs an actual merge"
        );
        assert!(
            matches!(
                arena.query_availability(),
                HudiQueryAvailability::Disabled { ref code, .. }
                    if code == "hudiRecordMergeModeUnsupported"
            ),
            "{key}"
        );
        assert!(
            matches!(
                arena.table_provider(),
                Err(HudiFailure::QueryUnavailable { .. })
            ),
            "{key}"
        );
    }

    let store = seeded(Fixture::Cow).await;
    rewrite_properties(&store, |text| {
        with_only_merge_source(
            text,
            "hoodie.compaction.payload.class",
            "example.CustomRecordPayload",
        )
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let custom_cow = workbench.open_selected(selection.as_str()).await.unwrap();
    assert!(matches!(
        custom_cow.query_availability(),
        HudiQueryAvailability::Available {
            mor_execution: false,
            ..
        }
    ));
    assert_eq!(
        query(&custom_cow, "SELECT COUNT(*) FROM data")
            .await
            .iter()
            .map(RecordBatch::num_rows)
            .sum::<usize>(),
        1
    );

    let store = seeded(Fixture::AvroUpdate).await;
    let log_paths = store
        .list(None)
        .try_filter(|meta| futures::future::ready(meta.location.to_string().contains(".log.")))
        .map_ok(|meta| meta.location)
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    for path in log_paths {
        store.delete(&path).await.unwrap();
    }
    rewrite_properties(&store, |text| {
        with_only_merge_source(
            text,
            "hoodie.record.merge.strategy.id",
            "00000000-0000-0000-0000-000000000001",
        )
    })
    .await;
    let source: Arc<dyn ObjectStore> = store;
    let workbench =
        HudiWorkbench::new("memory:///table", source, HudiOpenPolicy::default()).unwrap();
    let selection = workbench.select_current().await.unwrap();
    let custom_base_only_mor = workbench.open_selected(selection.as_str()).await.unwrap();
    assert!(
        custom_base_only_mor
            .file_slices
            .iter()
            .all(|slice| slice.log_artifact_refs.is_empty())
    );
    assert!(matches!(
        custom_base_only_mor.query_availability(),
        HudiQueryAvailability::Available {
            mor_execution: true,
            ..
        }
    ));
    assert_eq!(
        query(&custom_base_only_mor, "SELECT COUNT(*) FROM data")
            .await
            .iter()
            .map(RecordBatch::num_rows)
            .sum::<usize>(),
        1
    );
}

async fn find_object(store: &InMemory, suffix: &str) -> Path {
    store
        .list(None)
        .try_filter(|meta| futures::future::ready(meta.location.to_string().contains(suffix)))
        .try_next()
        .await
        .unwrap()
        .unwrap()
        .location
}

async fn rewrite_properties(store: &InMemory, rewrite: impl FnOnce(String) -> String) {
    let path = find_object(store, "hoodie.properties").await;
    let bytes = store.get(&path).await.unwrap().bytes().await.unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    store.put(&path, rewrite(text).into()).await.unwrap();
}

fn string_column(batch: &RecordBatch, index: usize) -> &StringArray {
    batch
        .column(index)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap()
}

fn string_rows(batches: &[RecordBatch], column: usize) -> Vec<String> {
    batches
        .iter()
        .flat_map(|batch| {
            let values = string_column(batch, column);
            (0..batch.num_rows())
                .map(|row| values.value(row).to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn rows_string_string(batches: &[RecordBatch]) -> Vec<(String, String)> {
    batches
        .iter()
        .flat_map(|batch| {
            let left = string_column(batch, 0);
            let right = string_column(batch, 1);
            (0..batch.num_rows())
                .map(|row| (left.value(row).to_string(), right.value(row).to_string()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn rows_i32_string_bool(batches: &[RecordBatch]) -> Vec<(i32, String, bool)> {
    let mut rows = Vec::new();
    for batch in batches {
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int32Array>()
            .unwrap();
        let names = string_column(batch, 1);
        let active = batch
            .column(2)
            .as_any()
            .downcast_ref::<BooleanArray>()
            .unwrap();
        for row in 0..batch.num_rows() {
            rows.push((
                ids.value(row),
                names.value(row).to_string(),
                active.value(row),
            ));
        }
    }
    rows
}

fn rows_compacted(batches: &[RecordBatch]) -> Vec<(String, String, i32, i32)> {
    let mut rows = Vec::new();
    for batch in batches {
        let keys = string_column(batch, 0);
        let levels = string_column(batch, 1);
        let severity = batch
            .column(2)
            .as_any()
            .downcast_ref::<Int32Array>()
            .unwrap();
        let round = batch
            .column(3)
            .as_any()
            .downcast_ref::<Int32Array>()
            .unwrap();
        for row in 0..batch.num_rows() {
            rows.push((
                keys.value(row).to_string(),
                levels.value(row).to_string(),
                severity.value(row),
                round.value(row),
            ));
        }
    }
    rows
}
