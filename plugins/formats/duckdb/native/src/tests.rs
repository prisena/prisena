//! Actual native leaf/Document fixtures, not submitted-Job or Host admission proof.
//!
//! The private writer only creates disposable local inputs. A clean close,
//! real shared OFD lock and three negative sibling observations precede the
//! direct leaf Open. `LocalSource::for_tests` does not manufacture Host proof.
//! Real Hosted Open, owner cancellation and admission remain separate gates.
#![cfg(target_os = "macos")]

use super::*;
use std::ffi::{CStr, CString};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::Mutex;

use libduckdb_sys as ffi;
use prisena_format_plugin_contract::grpc_wire::OwnerKind;
use prisena_format_worker_runtime::AdapterReadPolicy;
use prisena_model::document::{
    Block, DocumentPageResultV1, LinkTarget, MAX_LABEL_BYTES, OpenDocumentResultV1, Page, Value,
};
use tempfile::TempDir;

use crate::document::CatalogRequest;

#[path = "preview_tests.rs"]
mod preview;
#[path = "query_tests.rs"]
mod rows;

// The leaf has a process-wide finite native-owner cap. These tests serialize
// their independent fixture readers rather than racing that unrelated limit.
static NATIVE_FIXTURE: Mutex<()> = Mutex::new(());
const SUCCESS: ffi::duckdb_state = ffi::duckdb_state_DuckDBSuccess;
const WAL_SUFFIXES: [&str; 3] = [".wal", ".wal.checkpoint", ".wal.recovery"];

#[test]
fn native_prefix_truncation_reaches_the_public_operation_diagnostic() {
    let error =
        Error::new(ErrorCode::NativeOpen, "read-only-descriptor").with_diagnostic(&"x".repeat(81));
    let failure = leaf_failure(error);
    assert_eq!(failure.code, "duckdbNativeOpen");
    assert_eq!(failure.subject, "duckdb");
    let diagnostic = failure.diagnostic().unwrap();
    assert!(diagnostic.truncated);
    assert!(diagnostic.message.ends_with(&"x".repeat(80)));
}

// Reproducible logical contents for the one checked-in Hosted metadata input.
// Its generated artifact hash is recorded beside the fixture. The reader never
// receives this writer or SQL entry point in a non-test build.
const HOSTED_METADATA_DDL: &str = r#"
CREATE TABLE main.parent (
    a BIGINT,
    b BIGINT,
    label VARCHAR DEFAULT 'parent',
    PRIMARY KEY (a, b)
);
CREATE SCHEMA "模式""catalog";
CREATE TABLE main."子""δ" (
    id BIGINT,
    a BIGINT,
    b BIGINT,
    note VARCHAR DEFAULT 'child',
    UNIQUE (id),
    FOREIGN KEY (a, b) REFERENCES main.parent(a, b),
    CHECK (id > 0)
);
INSERT INTO main.parent VALUES (1, 10, 'one'), (2, 20, 'two'), (3, 30, DEFAULT);
INSERT INTO main."子""δ" (id, a, b)
    VALUES (1, 1, 10), (2, 2, 20), (3, 3, 30);
CREATE TABLE "模式""catalog".data (id BIGINT, value DOUBLE);
INSERT INTO "模式""catalog".data VALUES (1, 1.5), (2, -2.0), (3, NULL);
CREATE VIEW main.parent_view AS SELECT a, b, label FROM main.parent;
"#;

#[test]
#[ignore = "explicit fixture regeneration; requires a fresh disposable output path"]
fn record_hosted_metadata_fixture() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    assert_eq!(
        unsafe { CStr::from_ptr(ffi::duckdb_library_version()) }.to_bytes(),
        prisena_duckdb::EXPECTED_NATIVE_VERSION.as_bytes(),
        "fixture generation uses the exact qualified native artifact label"
    );
    let path = std::env::var_os("PRISENA_DUCKDB_FIXTURE_OUTPUT")
        .map(PathBuf::from)
        .expect("set PRISENA_DUCKDB_FIXTURE_OUTPUT to a fresh disposable .duckdb path");
    assert!(path.is_absolute(), "fixture output must be absolute");
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        other => panic!("fixture regeneration requires an absent output path: {other:?}"),
    }
    {
        let mut writer = FixtureWriter::new(&path);
        writer.execute(HOSTED_METADATA_DDL);
        writer.execute("CHECKPOINT");
    }
    for suffix in WAL_SUFFIXES {
        let mut name = path.file_name().unwrap().to_os_string();
        name.push(suffix);
        assert_eq!(
            std::fs::symlink_metadata(path.with_file_name(name))
                .unwrap_err()
                .raw_os_error(),
            Some(libc::ENOENT),
            "the generated fixture must be closed and checkpointed"
        );
    }
    eprintln!("wrote closed Hosted metadata fixture: {}", path.display());
}

struct WriterConfig(ffi::duckdb_config);
impl Drop for WriterConfig {
    fn drop(&mut self) {
        unsafe { ffi::duckdb_destroy_config(&mut self.0) };
    }
}
struct FixtureWriter {
    database: ffi::duckdb_database,
    connection: ffi::duckdb_connection,
}
impl FixtureWriter {
    fn new(path: &Path) -> Self {
        let mut config = WriterConfig(ptr::null_mut());
        assert_eq!(unsafe { ffi::duckdb_create_config(&mut config.0) }, SUCCESS);
        for (name, value) in [
            (c"access_mode", c"READ_WRITE"),
            (c"temp_directory", c""),
            (c"enable_external_access", c"false"),
            (c"autoinstall_known_extensions", c"false"),
            (c"autoload_known_extensions", c"false"),
            (c"threads", c"1"),
            (c"memory_limit", c"64MiB"),
        ] {
            assert_eq!(
                unsafe { ffi::duckdb_set_config(config.0, name.as_ptr(), value.as_ptr()) },
                SUCCESS
            );
        }
        let mut writer = Self {
            database: ptr::null_mut(),
            connection: ptr::null_mut(),
        };
        let path = CString::new(path.as_os_str().as_bytes()).unwrap();
        let mut error = ptr::null_mut();
        let status = unsafe {
            ffi::duckdb_open_ext(path.as_ptr(), &mut writer.database, config.0, &mut error)
        };
        let message = native_message(error);
        unsafe { ffi::duckdb_free(error.cast()) };
        assert_eq!(status, SUCCESS, "private fixture writer: {message}");
        assert_eq!(
            unsafe { ffi::duckdb_connect(writer.database, &mut writer.connection) },
            SUCCESS
        );
        writer
    }

    fn execute(&mut self, sql: &str) {
        // This SQL has fixture-creation authority only; the plugin never takes SQL.
        let sql = CString::new(sql).unwrap();
        let mut result = unsafe { std::mem::zeroed() };
        let status = unsafe { ffi::duckdb_query(self.connection, sql.as_ptr(), &mut result) };
        let message = native_message(unsafe { ffi::duckdb_result_error(&mut result) });
        unsafe { ffi::duckdb_destroy_result(&mut result) };
        assert_eq!(status, SUCCESS, "private fixture statement: {message}");
    }
}
impl Drop for FixtureWriter {
    fn drop(&mut self) {
        unsafe {
            if !self.connection.is_null() {
                ffi::duckdb_disconnect(&mut self.connection);
            }
            if !self.database.is_null() {
                ffi::duckdb_close(&mut self.database);
            }
        }
    }
}
fn native_message(pointer: *const std::ffi::c_char) -> String {
    if pointer.is_null() {
        String::new()
    } else {
        // The private C API promises a terminated diagnostic owned by its result.
        let bytes = unsafe { CStr::from_ptr(pointer) }.to_bytes();
        String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).into_owned()
    }
}
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('"', "\"\""))
}
fn ofd_lock(file: &File, kind: libc::c_short) -> io::Result<()> {
    let mut lock: libc::flock = unsafe { std::mem::zeroed() };
    lock.l_type = kind;
    lock.l_whence = libc::SEEK_SET as libc::c_short;
    // Darwin F_OFD_SETLK, the exact admitted whole-file primitive.
    if unsafe { libc::fcntl(file.as_raw_fd(), 90, &mut lock) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn assert_writer_excluded(file: &File) {
    let error =
        ofd_lock(file, libc::F_WRLCK).expect_err("the original RO OFD must exclude a writer");
    assert!(matches!(
        error.raw_os_error(),
        Some(libc::EAGAIN | libc::EACCES)
    ));
}
struct Fixture {
    path: PathBuf,
    _directory: TempDir,
}
impl Fixture {
    fn new(sql: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory
            .path()
            .canonicalize()
            .unwrap()
            .join("fixture.duckdb");
        {
            let mut writer = FixtureWriter::new(&path);
            writer.execute(sql);
            writer.execute("CHECKPOINT");
        }
        Self {
            path,
            _directory: directory,
        }
    }

    fn open(&self) -> DuckDbSession {
        let original = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&self.path)
            .unwrap();
        ofd_lock(&original, libc::F_RDLCK).unwrap();
        for suffix in WAL_SUFFIXES {
            let sidecar = self.path.with_file_name(format!("fixture.duckdb{suffix}"));
            assert_eq!(
                std::fs::symlink_metadata(sidecar)
                    .unwrap_err()
                    .raw_os_error(),
                Some(libc::ENOENT),
                "only an actual missing sibling supplies this fixture precondition"
            );
        }
        let source = LocalSource::for_tests(original.try_clone().unwrap(), self.path.clone());
        let cancelled = AtomicBool::new(false);
        let control = OperationControl {
            deadline: Instant::now() + Duration::from_secs(10),
            cancelled: &cancelled,
            checkpoint: None,
        };
        let database = Database::open(
            Arc::new(original),
            OpenLimits {
                managed_bytes: MANAGED_OPEN as usize,
                ..OpenLimits::default()
            },
            &control,
        )
        .unwrap();
        DuckDbSession {
            database,
            source,
            source_reference: "fixture-direct-leaf-not-host-proof".into(),
        }
    }
}

fn overview(session: &DuckDbSession) -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "session-fixture".into(),
        source_name: "fixture.duckdb".into(),
        source_path: session.source.path().display().to_string(),
        source_revision: session.source.source_revision(),
        file_size: Some(session.source.stamp().bytes),
        modified_at: None,
        warnings: vec![WARNING.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: Some(super::query_catalog::query_catalog_hints(&session.database).unwrap()),
    }
}
fn open_document(session: &DuckDbSession) -> OpenDocumentResultV1 {
    let overview = overview(session);
    let document = document::open(session, &overview).unwrap();
    let bytes = encode_open_document(overview, document).unwrap();
    let result: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    result.validate().unwrap();
    result
}
fn project(session: &DuckDbSession, request: CatalogRequest) -> Page {
    let page = document::project(session, request).unwrap();
    let bytes = encode_document_page(page).unwrap();
    let result: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
    result.validate().unwrap();
    result.page
}
fn rows(page: &Page) -> &[Vec<Value>] {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows.as_slice()),
            _ => None,
        })
        .expect("the projected page has a metadata table")
}
fn field<'a>(page: &'a Page, label: &str) -> &'a Value {
    page.blocks
        .iter()
        .filter_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find(|row| row.label == label)
        .map(|row| &row.value)
        .expect("the expected metadata field exists")
}
fn code(value: &Value) -> &str {
    match value {
        Value::Code { value, .. } => value,
        _ => panic!("expected literal native evidence, got {value:?}"),
    }
}
fn relation(session: &DuckDbSession, name: &str) -> u32 {
    session
        .database
        .catalog()
        .tables()
        .position(|table| table.name() == name)
        .unwrap() as u32
}
fn request(operation: &prisena_model::document::OperationRef) -> CatalogRequest {
    assert_eq!(operation.function_id, "duckdb.catalog");
    serde_json::from_value(operation.request.clone()).unwrap()
}
fn linked_request(value: &Value) -> CatalogRequest {
    match value {
        Value::Link {
            target: LinkTarget::DeferredPage { page },
            ..
        } => request(&page.load),
        _ => panic!("expected a retained catalog route"),
    }
}
fn next_request(page: &Page) -> Option<CatalogRequest> {
    page.blocks.iter().find_map(|block| match block {
        Block::Table {
            more: Some(more), ..
        } => Some(request(more)),
        _ => None,
    })
}
fn previous_request(page: &Page) -> Option<CatalogRequest> {
    page.blocks.iter().find_map(|block| match block {
        Block::Table {
            previous: Some(previous),
            ..
        } => Some(request(previous)),
        _ => None,
    })
}
fn table_total(page: &Page) -> u64 {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { total, .. } => *total,
            _ => None,
        })
        .unwrap()
}
fn populated_sql(long_name: &str) -> String {
    let mut sql = format!(
        "CREATE SCHEMA \"分析. \"\"模式\"\"\"; CREATE TABLE \"分析. \"\"模式\"\"\".{}(\"a.b\" BIGINT);\
         CREATE TABLE parent(a INTEGER,b INTEGER,c INTEGER,PRIMARY KEY(a,b),UNIQUE(b,c));\
         CREATE TABLE child(x INTEGER,y INTEGER,score INTEGER DEFAULT 7,\
         doubled INTEGER GENERATED ALWAYS AS(score*2),\
         FOREIGN KEY(x,y) REFERENCES main.parent(a,b),CHECK(score>=0));\
         CREATE TABLE doomed(i INTEGER); CREATE VIEW invalid_view AS SELECT * FROM doomed; DROP TABLE doomed;",
        quoted(long_name)
    );
    let columns = (0..20)
        .map(|index| format!("c{index:02} INTEGER NOT NULL"))
        .collect::<Vec<_>>()
        .join(",");
    sql.push_str(&format!("CREATE TABLE wide({columns});"));
    let group_columns = (0..20)
        .map(|index| format!("c{index:02} INTEGER"))
        .collect::<Vec<_>>()
        .join(",");
    let group_names = (0..20)
        .map(|index| format!("c{index:02}"))
        .collect::<Vec<_>>()
        .join(",");
    sql.push_str(&format!(
        "CREATE TABLE group20({group_columns},UNIQUE({group_names}));"
    ));
    for index in 0..17 {
        sql.push_str(&format!(
            "CREATE SCHEMA s{index}; CREATE TABLE s{index}.t(i INTEGER);"
        ));
    }
    sql
}

#[test]
fn actual_leaf_documents_page_native_names_and_bound_every_metadata_window() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let long_name = format!("data.\"{}", "β".repeat(MAX_LABEL_BYTES));
    assert!(long_name.len() > MAX_LABEL_BYTES);
    let fixture = Fixture::new(&populated_sql(&long_name));
    let session = fixture.open();
    let opened = open_document(&session);
    assert!(opened.overview.query_catalog.is_some());
    assert!(opened.overview.query_columns.is_empty());
    assert!(opened.overview.query_tables.is_empty());
    assert!(
        opened
            .document
            .pages
            .iter()
            .flat_map(|page| &page.blocks)
            .all(|block| !matches!(block, Block::Rows { .. }))
    );
    assert!(
        opened
            .document
            .pages
            .iter()
            .all(|page| page.title.len() <= MAX_LABEL_BYTES)
    );

    for initial in [
        CatalogRequest::Schemas { offset: 0 },
        CatalogRequest::Tables {
            schema: None,
            offset: 0,
        },
    ] {
        let mut request = initial;
        let mut seen = 0;
        loop {
            let page = project(&session, request);
            assert!(rows(&page).len() <= document::WINDOW);
            assert_eq!(previous_request(&page).is_some(), seen > 0);
            seen += rows(&page).len() as u64;
            match next_request(&page) {
                Some(next) => request = next,
                None => {
                    assert_eq!(seen, table_total(&page));
                    break;
                }
            }
        }
        assert!(seen > document::WINDOW as u64);
    }
    let ordinal = relation(&session, &long_name);
    let page = project(&session, CatalogRequest::Table { table: ordinal });
    assert_eq!(code(field(&page, "Native name")), long_name);
    assert!(matches!(field(&page, "Rows"), Value::Absent { .. }));
    let schema = session
        .database
        .catalog()
        .schemas()
        .position(|schema| schema.name() == "分析. \"模式\"")
        .unwrap() as u32;
    let page = project(
        &session,
        CatalogRequest::Tables {
            schema: Some(schema),
            offset: 0,
        },
    );
    assert_eq!(rows(&page).len(), 1);
    assert_eq!(code(&rows(&page)[0][1]), "分析. \"模式\"");
    assert_eq!(code(&rows(&page)[0][2]), long_name);
    assert!(matches!(rows(&page)[0][5], Value::Absent { .. }));

    let wide = relation(&session, "wide");
    for initial in [
        CatalogRequest::Columns {
            table: wide,
            offset: 0,
        },
        CatalogRequest::Constraints {
            table: wide,
            offset: 0,
        },
    ] {
        let first = project(&session, initial);
        assert_eq!(rows(&first).len(), 16);
        let second = project(&session, next_request(&first).unwrap());
        assert_eq!(rows(&second).len(), 4);
        assert_eq!(table_total(&second), 20);
        assert!(next_request(&second).is_none());
        assert_eq!(project(&session, previous_request(&second).unwrap()), first);
    }
}

fn constraint_page(session: &DuckDbSession, table: u32, kind: &str) -> Page {
    let groups = project(session, CatalogRequest::Constraints { table, offset: 0 });
    let row = rows(&groups)
        .iter()
        .find(|row| matches!(&row[1], Value::Text { value, .. } if value == kind))
        .unwrap();
    project(session, linked_request(&row[0]))
}

#[test]
fn actual_native_constraint_groups_preserve_order_references_and_unknown_check_associations() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new(&populated_sql("literal.\"table"));
    let session = fixture.open();
    let parent = relation(&session, "parent");
    let primary = constraint_page(&session, parent, "PRIMARY KEY");
    assert_eq!(
        rows(&primary)
            .iter()
            .map(|row| code(&row[1]))
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(matches!(
        field(&primary, "Data validity"),
        Value::Absent { .. }
    ));
    let unique = constraint_page(&session, parent, "UNIQUE");
    assert_eq!(
        rows(&unique)
            .iter()
            .map(|row| code(&row[1]))
            .collect::<Vec<_>>(),
        ["b", "c"]
    );
    let group = constraint_page(&session, relation(&session, "group20"), "UNIQUE");
    let tail = project(&session, next_request(&group).unwrap());
    assert_eq!(rows(&group).len(), 16);
    assert_eq!(rows(&tail).len(), 4);
    assert_eq!(table_total(&tail), 20);
    assert_eq!(code(&rows(&group)[0][1]), "c00");
    assert_eq!(code(&rows(&tail)[3][1]), "c19");
    assert_eq!(project(&session, previous_request(&tail).unwrap()), group);
    let child = relation(&session, "child");
    let foreign = constraint_page(&session, child, "FOREIGN KEY");
    assert_eq!(code(field(&foreign, "Referenced schema")), "main");
    assert_eq!(code(field(&foreign, "Referenced table")), "parent");
    assert_eq!(
        rows(&foreign)
            .iter()
            .map(|row| (code(&row[1]), code(&row[2])))
            .collect::<Vec<_>>(),
        [("x", "a"), ("y", "b")]
    );
    let check = constraint_page(&session, child, "CHECK");
    assert!(matches!(field(&check, "Columns"), Value::Absent { .. }));
    assert!(check.blocks.iter().any(|block| matches!(block, Block::Code { text, .. } if text.contains("score") && text.contains("CHECK"))));
    assert!(
        !check
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { .. }))
    );

    let columns = project(
        &session,
        CatalogRequest::Columns {
            table: child,
            offset: 0,
        },
    );
    for (name, generated, default) in [("score", false, true), ("doubled", true, false)] {
        let row = rows(&columns)
            .iter()
            .find(|row| code(&row[1]) == name)
            .unwrap();
        assert_eq!(row[3], Value::boolean(generated));
        assert_eq!(row[4], Value::boolean(default));
    }
}

#[test]
fn empty_and_view_documents_do_not_fabricate_rows_or_callable_query_relations() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let empty_fixture = Fixture::new("CREATE SCHEMA \"empty.\"\"schema\"");
    let empty = empty_fixture.open();
    let opened = open_document(&empty);
    let hints = opened.overview.query_catalog.as_ref().unwrap();
    assert!(hints.tables.is_empty() && hints.default_table.is_none());
    assert_eq!(empty.database.catalog().tables().len(), 0);
    let page = project(
        &empty,
        CatalogRequest::Tables {
            schema: None,
            offset: 0,
        },
    );
    assert!(rows(&page).is_empty());
    assert_eq!(table_total(&page), 0);
    assert!(next_request(&page).is_none());
    assert!(matches!(
        field(&opened.document.pages[0], "Rows"),
        Value::Absent { .. }
    ));
    drop(empty);

    let fixture = Fixture::new(
        "CREATE TABLE doomed(i INTEGER); CREATE VIEW broken AS SELECT * FROM doomed; DROP TABLE doomed;",
    );
    let session = fixture.open();
    let ordinal = relation(&session, "broken");
    let page = project(&session, CatalogRequest::Table { table: ordinal });
    assert!(matches!(
        field(&page, "Columns and constraints"),
        Value::Absent { .. }
    ));
    for request in [
        CatalogRequest::Columns {
            table: ordinal,
            offset: 0,
        },
        CatalogRequest::Constraints {
            table: ordinal,
            offset: 0,
        },
    ] {
        assert_eq!(
            document::project(&session, request).unwrap_err().code,
            "invalidWindow"
        );
    }
}

#[test]
fn private_routes_refuse_unknown_fields_and_out_of_range_metadata_without_source_fallback() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE bounded(i INTEGER CHECK(i>=0));");
    let session = fixture.open();
    let table = relation(&session, "bounded");
    for request in [
        CatalogRequest::Schemas { offset: 1 },
        CatalogRequest::Tables {
            schema: Some(u32::MAX),
            offset: 0,
        },
        CatalogRequest::Tables {
            schema: None,
            offset: 16,
        },
        CatalogRequest::Table { table: u32::MAX },
        CatalogRequest::Columns {
            table,
            offset: u32::MAX,
        },
        CatalogRequest::Constraints { table, offset: 16 },
        CatalogRequest::Constraint {
            table,
            constraint: u32::MAX,
            offset: 0,
        },
    ] {
        assert_eq!(
            document::project(&session, request).unwrap_err().code,
            "invalidWindow"
        );
    }
    for value in [
        serde_json::json!({"section":"schemas","offset":0,"path":"/tmp/source"}),
        serde_json::json!({"section":"table","table":0,"sql":"SELECT 1"}),
        serde_json::json!({"section":"constraints","table":0,"sourceReference":"foreign"}),
        serde_json::json!({"section":"columns","table":0,"offset":-1}),
    ] {
        assert!(serde_json::from_value::<CatalogRequest>(value).is_err());
    }
}

fn retention_policy() -> AdapterReadPolicy {
    AdapterReadPolicy {
        session_retained_mib: 64,
        process_retained_mib: 64,
        process_sessions: 1,
        open_deadline_seconds: 30,
        evidence_window_rows: 100,
    }
}

#[test]
fn real_covered_publication_keeps_original_admission_and_ofd_until_last_session_alias() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE retained(i BIGINT);");
    let runtime = CaptureRuntime::new(
        "duckdb-publication-fixture",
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
    let original = runtime
        .reserve(ResourceDelta::default().working_bytes(MANAGED_OPEN + 64 * 1024))
        .unwrap();
    let session = fixture.open();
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
    let admission = Arc::new(SessionAdmission::default());
    let store = SessionStore::<CoveredSession<DuckDbSession>>::new(Arc::clone(&admission));
    let publication = store
        .prepare_covered(
            &runtime,
            "retained",
            "window",
            audit,
            retention_policy(),
            session,
        )
        .unwrap();
    let measured = publication
        .retained_audit(publication.session().audit().unwrap())
        .unwrap();
    drop(original);
    runtime.seal(measured).unwrap();
    store.publish_covered(publication).unwrap();
    let first = store.owned("retained", Some("window"), "fixture").unwrap();
    let second = Arc::clone(&first);
    assert_eq!(
        store
            .owned("retained", Some("foreign"), "fixture")
            .err()
            .unwrap()
            .code,
        "sessionOwnerMismatch"
    );
    let headroom = store.retained_headroom(retention_policy()).unwrap();
    let writer = OpenOptions::new().write(true).open(&fixture.path).unwrap();
    assert_writer_excluded(&writer);
    store.release_owner(&OwnerReference {
        kind: OwnerKind::Process as i32,
        window_id: Some("window".into()),
        owner_id: Some("process".into()),
    });
    assert!(store.get("retained", "fixture").is_err());
    assert_eq!(
        store.retained_headroom(retention_policy()).unwrap(),
        headroom
    );
    assert_eq!(
        admission
            .reserve("next", 1, retention_policy())
            .err()
            .unwrap()
            .code,
        "workerSessionLimit"
    );
    drop(first);
    assert_writer_excluded(&writer);
    drop(second);
    ofd_lock(&writer, libc::F_WRLCK).unwrap();
    assert_eq!(
        store.retained_headroom(retention_policy()).unwrap(),
        64 * MIB
    );
}

#[test]
fn noncooperating_source_change_refuses_live_fences_but_retained_projection_is_immutable() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new("CREATE TABLE original(i BIGINT);");
    let session = fixture.open();
    let before = project(
        &session,
        CatalogRequest::Tables {
            schema: None,
            offset: 0,
        },
    );
    // This deliberately noncooperating writer takes no OFD lock. Length makes
    // the witness change deterministic, without relying on clock granularity.
    let writer = OpenOptions::new().write(true).open(&fixture.path).unwrap();
    writer.set_len(session.source.stamp().bytes + 1).unwrap();
    assert_eq!(
        session.source.ensure_unchanged().unwrap_err().code,
        "sourceChanged"
    );
    let cancelled = AtomicBool::new(false);
    let control = OperationControl {
        deadline: Instant::now() + Duration::from_secs(10),
        cancelled: &cancelled,
        checkpoint: None,
    };
    assert_eq!(
        session.database.check_source(&control).unwrap_err().code,
        ErrorCode::SourceChanged
    );
    let retained = project(
        &session,
        CatalogRequest::Tables {
            schema: None,
            offset: 0,
        },
    );
    assert_eq!(
        retained, before,
        "retained metadata projections do not perform live source I/O"
    );
}

#[test]
fn only_whole_eligible_table_pages_offer_the_typed_preview_action() {
    let _serial = NATIVE_FIXTURE.lock().unwrap();
    let fixture = Fixture::new(
        "CREATE TABLE stored(i INTEGER); CREATE TABLE generated(i INTEGER,g INTEGER GENERATED ALWAYS AS(i+1)); CREATE TABLE unsupported(i INTEGER[]); CREATE VIEW view_only AS SELECT i FROM stored;",
    );
    let session = fixture.open();
    for (name, available) in [
        ("stored", true),
        ("generated", false),
        ("unsupported", false),
        ("view_only", false),
    ] {
        let ordinal = relation(&session, name);
        let page = project(&session, CatalogRequest::Table { table: ordinal });
        let operations = page
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Rows { operation, .. } => Some(operation),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert!(page.blocks.iter().any(|block| matches!(
            block,
            Block::KeyValues {
                tool: Some(prisena_model::document::BlockTool::Properties),
                ..
            }
        )));
        if available {
            assert_eq!(operations.len(), 1);
            assert_eq!(operations[0].function_id, "duckdb.preview");
            assert_eq!(operations[0].request, serde_json::json!({"table":ordinal}));
            match page.actions.as_slice() {
                [
                    Value::Link {
                        target: prisena_model::document::LinkTarget::Rows { operation },
                        ..
                    },
                ] => assert_eq!(operation, operations[0]),
                _ => panic!("eligible table owns one matching Preview action"),
            }
        } else {
            assert!(operations.is_empty() && page.actions.is_empty());
        }
    }
}
