//! Actual native provider fixtures; no manufactured Job/Host proof. Production
//! Hosted Query and retained Run retirement remain separate acceptance gates.
use super::*;
use datafusion::arrow::array::{Array, Int64Array, StringArray};
use datafusion::catalog::SchemaProvider;
use datafusion::catalog::memory::MemorySchemaProvider;
use datafusion::execution::context::SessionContext;
use datafusion::physical_plan::collect;
use futures_util::StreamExt;
use prisena_plugin_sdk::adapter::QueryCatalog;

fn covered(session: DuckDbSession) -> Arc<CoveredSession<DuckDbSession>> {
    let runtime = CaptureRuntime::new(
        "duckdb-row-fixture",
        CaptureLimits {
            retained_bytes: 64 * MIB,
            accounted_high_water_bytes: 128 * MIB,
            metadata_source_read_bytes: 1,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 2,
            deadline_millis: 30_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap();
    let opening = runtime
        .reserve(ResourceDelta::default().working_bytes(MANAGED_OPEN + 64 * 1024))
        .unwrap();
    let audit = session.audit().unwrap();
    runtime
        .reserve(
            ResourceDelta::default()
                .retained_bytes(audit.retained_bytes)
                .witnessed_subjects(audit.witnessed_subjects)
                .provider_paths(audit.provider_paths)
                .opaque_handles(audit.opaque_handles),
        )
        .unwrap()
        .commit()
        .unwrap();
    let store = SessionStore::new(Arc::new(SessionAdmission::default()));
    let prepared = store
        .prepare_covered(
            &runtime,
            "rows",
            "window",
            audit,
            retention_policy(),
            session,
        )
        .unwrap();
    let measured = prepared
        .retained_audit(prepared.session().audit().unwrap())
        .unwrap();
    drop(opening);
    runtime.seal(measured).unwrap();
    store.publish_covered(prepared).unwrap();
    store.owned("rows", Some("window"), "fixture").unwrap()
}

async fn retire(catalog: QueryCatalog) {
    let owner = catalog
        .guard
        .retained_value_owner()
        .expect("native provider has a canonical value owner");
    catalog.guard.request_stop();
    catalog.guard.validate_after_execution().await.unwrap();
    drop(catalog);
    drop(owner);
}

fn register(context: &SessionContext, catalog: &QueryCatalog) {
    let namespace = context.catalog("datafusion").unwrap();
    for table in &catalog.tables {
        let schema = match namespace.schema(&table.schema) {
            Some(schema) => schema,
            None => {
                let schema = Arc::new(MemorySchemaProvider::new());
                namespace
                    .register_schema(
                        &table.schema,
                        Arc::clone(&schema) as Arc<dyn SchemaProvider>,
                    )
                    .unwrap();
                schema
            }
        };
        schema
            .register_table(table.table.clone(), Arc::clone(&table.provider))
            .unwrap();
    }
}
fn unregister(context: &SessionContext, catalog: &QueryCatalog) {
    let namespace = context.catalog("datafusion").unwrap();
    for table in &catalog.tables {
        drop(
            namespace
                .schema(&table.schema)
                .unwrap()
                .deregister_table(&table.table)
                .unwrap(),
        );
    }
}

#[test]
fn native_provider_projects_before_decode_and_zero_columns_count_real_rows() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
    let fixture = Fixture::new(
        "CREATE TABLE projected(id BIGINT, huge VARCHAR); INSERT INTO projected SELECT range, repeat('x',10000) FROM range(3);",
    );
    let session = covered(fixture.open());
    let context = SessionContext::new();
    let task = context.task_ctx();
    let catalog =
        crate::query_provider::fixture_catalog(Arc::clone(&session), &task, None).unwrap();
    assert_eq!(catalog.tables.len(), 1);
    let provider = &catalog.tables[0].provider;
    let plan = provider
        .scan(&context.state(), Some(&vec![0]), &[], None)
        .await
        .unwrap();
    let batches = collect(plan, Arc::clone(&task)).await.unwrap();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 3);
    let ids = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(ids.values().as_ref(), &[0, 1, 2]);
    drop(batches);
    let plan = provider
        .scan(&context.state(), Some(&vec![]), &[], None)
        .await
        .unwrap();
    let batches = collect(plan, Arc::clone(&task)).await.unwrap();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 3);
    assert!(batches.iter().all(|b| b.num_columns() == 0));
    drop(batches);
    // Actually selecting the oversized value refuses; zero/projection above
    // cannot obtain success by accidentally materializing the same large cell.
    let plan = provider
        .scan(&context.state(), Some(&vec![1]), &[], None)
        .await
        .unwrap();
    let error = collect(plan, Arc::clone(&task)).await.unwrap_err();
    assert!(error.to_string().contains("duckdb"), "{error}");
    assert_eq!(catalog.guard.explain_failure("queryExecutionFailed", "datafusion").code, "duckdbManagedCapacityExceeded");
        let owner = catalog.guard.retained_value_owner().unwrap();
        catalog.guard.request_stop();
        catalog.guard.validate_after_execution().await.unwrap();
        drop(catalog);
        let payment = task.memory_pool().reserved();
        drop(error);
        assert_eq!(task.memory_pool().reserved(), payment, "canonical owner still retains original payment");
        drop(owner);
    assert_eq!(task.memory_pool().reserved(), 0);
    session.source.ensure_unchanged().unwrap();
    });
}

#[test]
fn only_whole_supported_stored_base_tables_are_callable_and_ordinals_are_literal() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let fixture = Fixture::new(
            r#"
        CREATE SCHEMA "模式";
        CREATE TABLE "模式"."子""data"(a BIGINT DEFAULT 91, b BIGINT);
        INSERT INTO "模式"."子""data" VALUES (DEFAULT, 7), (2, NULL);
        CREATE TABLE generated(a BIGINT, b BIGINT GENERATED ALWAYS AS(a+1));
        CREATE TABLE unsupported(a BIGINT, nested INTEGER[]);
        CREATE VIEW view_only AS SELECT 1 a;
    "#,
        );
        let context = SessionContext::new();
        let task = context.task_ctx();
        let catalog =
            crate::query_provider::fixture_catalog(covered(fixture.open()), &task, None).unwrap();
        assert_eq!(
            catalog.tables.len(),
            1,
            "no partial schema or generated/view evaluation"
        );
        assert_eq!(catalog.tables[0].schema, "模式");
        assert_eq!(catalog.tables[0].table, "子\"data");
        let plan = catalog.tables[0]
            .provider
            .scan(&context.state(), Some(&vec![1, 0, 1]), &[], None)
            .await
            .unwrap();
        let batches = collect(plan, Arc::clone(&task)).await.unwrap();
        assert_eq!(batches[0].num_columns(), 3);
        for index in [0, 2] {
            let column = batches[0]
                .column(index)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert_eq!(column.value(0), 7);
            assert!(column.is_null(1));
        }
        assert_eq!(
            batches[0]
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .values()
                .as_ref(),
            &[91, 2]
        );
        drop(batches);
        retire(catalog).await;
        assert_eq!(task.memory_pool().reserved(), 0);
    });
}

#[test]
fn prior_binding_construction_failure_drops_partial_schema_holders_without_owner_capture() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE one(a BIGINT); CREATE TABLE two(b VARCHAR);");
    let session = covered(fixture.open());
    let context = SessionContext::new();
    let task = context.task_ctx();
    assert!(crate::query_provider::fixture_catalog(Arc::clone(&session), &task, Some(1)).is_err());
    assert_eq!(
        task.memory_pool().reserved(),
        0,
        "no binding/producer/Worker owner capture existed"
    );
    session.source.ensure_unchanged().unwrap();
    // The same actual resource context remains usable after that local refusal.
    let catalog = crate::query_provider::fixture_catalog(session, &task, None).unwrap();
    assert_eq!(catalog.tables.len(), 2);
    let owner = catalog.guard.retained_value_owner().unwrap();
    drop(catalog);
    drop(owner);
    assert_eq!(task.memory_pool().reserved(), 0);
}

#[test]
fn dynamic_plan_registration_refuses_the_129th_plan_before_native_execution() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let fixture = Fixture::new("CREATE TABLE bounded(a BIGINT);");
        let context = SessionContext::new();
        let task = context.task_ctx();
        let catalog =
            crate::query_provider::fixture_catalog(covered(fixture.open()), &task, None).unwrap();
        let mut plans = Vec::with_capacity(128);
        for _ in 0..128 {
            plans.push(
                catalog.tables[0]
                    .provider
                    .scan(&context.state(), Some(&vec![]), &[], None)
                    .await
                    .unwrap(),
            );
        }
        assert!(
            catalog.tables[0]
                .provider
                .scan(&context.state(), Some(&vec![]), &[], None)
                .await
                .is_err()
        );
        drop(plans);
        retire(catalog).await;
        assert_eq!(task.memory_pool().reserved(), 0);
    });
}

#[test]
fn actual_datafusion_join_reads_quoted_native_relations_nulls_defaults_and_limit() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let fixture = Fixture::new(r#"
            CREATE SCHEMA "模式";
            CREATE TABLE "模式"."左""表"(id BIGINT, value BIGINT DEFAULT 41);
            INSERT INTO "模式"."左""表" VALUES (1,10), (2,NULL), (3,DEFAULT);
            CREATE TABLE main."右.table"(id BIGINT, tag VARCHAR);
            INSERT INTO main."右.table" VALUES (1,'匹配'), (3,NULL), (4,'orphan');
        "#);
        let context = SessionContext::new();
        let task = context.task_ctx();
        let catalog = crate::query_provider::fixture_catalog(covered(fixture.open()), &task, None).unwrap();
        assert_eq!(catalog.tables.len(), 2);
        register(&context, &catalog);
        let batches = context.sql(r#"SELECT l.id,l.value,r.tag FROM "模式"."左""表" l LEFT JOIN "main"."右.table" r ON l.id=r.id ORDER BY l.id"#).await.unwrap().collect().await.unwrap();
        assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 3);
        let batch = &batches[0];
        assert_eq!(batch.column(0).as_any().downcast_ref::<Int64Array>().unwrap().values().as_ref(), &[1,2,3]);
        let values = batch.column(1).as_any().downcast_ref::<Int64Array>().unwrap();
        assert_eq!(values.value(0), 10);
        assert!(values.is_null(1));
        assert_eq!(values.value(2), 41);
        let tags = batch.column(2).as_any().downcast_ref::<StringArray>().unwrap();
        assert_eq!(tags.value(0), "匹配");
        assert!(tags.is_null(1));
        assert!(tags.is_null(2));
        drop(batches);
        let batches = context.sql(r#"SELECT id FROM "模式"."左""表" LIMIT 1"#).await.unwrap().collect().await.unwrap();
        assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 1);
        drop(batches);
        let batches = context.sql(r#"SELECT COUNT(*) n FROM "模式"."左""表""#).await.unwrap().collect().await.unwrap();
        assert_eq!(batches[0].column(0).as_any().downcast_ref::<Int64Array>().unwrap().value(0), 3);
        drop(batches);
        unregister(&context, &catalog);
        retire(catalog).await;
        assert_eq!(task.memory_pool().reserved(), 0);
    });
}

#[test]
fn empty_database_has_no_forced_data_relation_and_still_allows_literal_query() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let fixture = Fixture::new("SELECT 1;");
        let context = SessionContext::new();
        let task = context.task_ctx();
        let catalog =
            crate::query_provider::fixture_catalog(covered(fixture.open()), &task, None).unwrap();
        assert!(catalog.tables.is_empty());
        let batches = context
            .sql("SELECT 1")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            1
        );
        drop(batches);
        assert!(context.sql("SELECT * FROM data").await.is_err());
        retire(catalog).await;
        assert_eq!(task.memory_pool().reserved(), 0);
    });
}

#[test]
fn source_stop_drains_inflight_native_batches_and_final_change_fence_uses_original_fd() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        let fixture = Fixture::new(
            "CREATE TABLE stream(a BIGINT); INSERT INTO stream SELECT range FROM range(200000);",
        );
        let session = covered(fixture.open());
        let context = SessionContext::new();
        let task = context.task_ctx();
        let catalog =
            crate::query_provider::fixture_catalog(Arc::clone(&session), &task, None).unwrap();
        let plan = catalog.tables[0]
            .provider
            .scan(&context.state(), None, &[], None)
            .await
            .unwrap();
        let mut stream = plan.execute(0, Arc::clone(&task)).unwrap();
        let first = stream.next().await.unwrap().unwrap();
        assert!(first.num_rows() > 0 && first.num_rows() < 200000);
        drop(first);
        // Deliberately noncooperating test mutation of the held object; this
        // is not a path reopen or an authorized writer bypass in production.
        OpenOptions::new()
            .write(true)
            .open(&fixture.path)
            .unwrap()
            .set_len(0)
            .unwrap();
        catalog.guard.request_stop();
        while let Some(batch) = stream.next().await {
            drop(batch);
        }
        drop(stream);
        drop(plan);
        assert_eq!(
            catalog
                .guard
                .validate_after_execution()
                .await
                .unwrap_err()
                .code,
            "sourceChanged"
        );
        let owner = catalog.guard.retained_value_owner().unwrap();
        drop(catalog);
        drop(owner);
        assert_eq!(task.memory_pool().reserved(), 0);
        assert_eq!(
            session.source.ensure_unchanged().unwrap_err().code,
            "sourceChanged"
        );
    });
}

#[test]
fn exact_shared_hints_keep_quoted_components_default_and_encoded_size() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new(
        r#"
        CREATE SCHEMA "模式";
        CREATE TABLE "模式"."data"".子"("列\\x" BIGINT, "q""uote" VARCHAR);
        CREATE TABLE generated(a BIGINT,b BIGINT GENERATED ALWAYS AS(a+1));
        CREATE VIEW v AS SELECT 1 a;
    "#,
    );
    let session = fixture.open();
    let database = &session.database;
    let quote = crate::query_catalog::query_catalog_hint_bytes(database).unwrap();
    let hints = crate::query_catalog::query_catalog_hints(database).unwrap();
    hints.validate().unwrap();
    assert_eq!(hints.tables.len(), 1);
    assert_eq!(hints.tables[0].relation.schema, "模式");
    assert_eq!(hints.tables[0].relation.table, "data\".子");
    assert_eq!(hints.tables[0].columns[0].segments, ["列\\\\x"]);
    assert_eq!(
        hints.default_table.as_ref(),
        Some(&hints.tables[0].relation)
    );
    let encoded = serde_json::to_vec(&hints).unwrap();
    assert_eq!(
        encoded.len(),
        crate::query_catalog::fixture_encoded_bytes(database).unwrap()
    );
    assert!(
        quote > encoded.len(),
        "heap constructor/validation quote is independent"
    );
    let empty_fixture = Fixture::new("SELECT 1;");
    let empty = empty_fixture.open();
    let hints = crate::query_catalog::query_catalog_hints(&empty.database).unwrap();
    assert!(hints.tables.is_empty());
    assert!(hints.default_table.is_none());
    assert_eq!(
        serde_json::to_vec(&hints).unwrap().len(),
        crate::query_catalog::fixture_encoded_bytes(&empty.database).unwrap()
    );
}

#[test]
fn encoded_hint_expansion_refuses_the_whole_set_before_query_p_admission() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let mut ddl = String::new();
    let quotes = "\"".repeat(800);
    let mut raw_names = 0usize;
    for table in 0..11 {
        ddl.push_str(&format!("CREATE TABLE t{table}("));
        for column in 0..64 {
            if column != 0 {
                ddl.push(',');
            }
            let name = format!("c{column}_{quotes}");
            raw_names += name.len();
            ddl.push_str(&quoted(&name));
            ddl.push_str(" BIGINT");
        }
        ddl.push_str(");");
    }
    assert!(raw_names + 4096 < prisena_model::document::MAX_QUERY_CATALOG_HINT_BYTES);
    let fixture = Fixture::new(&ddl);
    let session = covered(fixture.open());
    assert_eq!(
        crate::query_catalog::query_catalog_hint_bytes(&session.database)
            .unwrap_err()
            .code,
        "duckdbQueryCatalogUnrepresentable"
    );
    assert_eq!(
        crate::query_catalog::query_catalog_hints(&session.database)
            .unwrap_err()
            .code,
        "duckdbQueryCatalogUnrepresentable"
    );
    let context = SessionContext::new();
    let task = context.task_ctx();
    assert!(crate::query_provider::fixture_catalog(session, &task, None).is_err());
    assert_eq!(
        task.memory_pool().reserved(),
        0,
        "whole-set validation precedes Query P"
    );
}
