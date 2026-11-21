//! Every compiled repository operation has a valid fixture and a semantic
//! assertion through the real adapter/runtime/Host path. This test-only table
//! does not register operations or generate production declarations. Adding an
//! operation without its fixture fails coverage before any requests run.
//!
//! Recognition is deliberately not a Job: its catalog declaration is checked
//! separately. Query and Generate cases exist only with their compiled features.
//! Values are decoded and retained locally before acknowledgement, so this
//! harness does not depend on native post-claim payload retention.

use std::collections::{BTreeMap, BTreeSet};

use datafusion::arrow::array::Int64Array;
use prisena_core::FormatResultReceipt;
use prisena_format_plugin_contract::grpc_wire::AckDisposition;
use prisena_format_plugin_contract::{
    InspectionTargetShapeV1, OperationClassV1, OperationDeclarationV1,
};
use prisena_format_plugin_host::HostJobResult;
use prisena_model::document::{
    DocumentOutlineResultV1, DocumentPageResultV1, OpenDocumentResultV1, Page,
};
use serde_json::json;

#[cfg(feature = "plugin-delta")]
use crate::plugin_host_tests::plugin_delta::fixtures::Source as DeltaFixture;
#[cfg(feature = "plugin-hudi")]
use crate::plugin_host_tests::plugin_hudi::cow_fixture::HudiFixture;

use super::*;

#[path = "cancellation.rs"]
mod cancellation;
#[path = "default_recording.rs"]
pub(super) mod default_recording;
#[path = "file_revision.rs"]
mod file_revision;
#[path = "row_windows.rs"]
mod row_windows;
#[path = "seeded_mutation.rs"]
mod seeded_mutation;
#[path = "session_ownership.rs"]
mod session_ownership;

pub(crate) type Exercise = fn(&HostedPlugin, &str, &OperationDeclarationV1, CaseContext<'_>);

#[derive(Clone, Copy)]
pub(crate) struct CaseContext<'a> {
    pub(crate) driver: &'a Driver,
    pub(crate) request: &'a FixtureRequest,
    pub(crate) open: &'a OpenDocumentResultV1,
    pub(crate) source: LocalSourceSelection<'a>,
}

pub(crate) type ResolveJson = fn(&HostedPlugin, &str, &OpenDocumentResultV1) -> ResolvedJson;

pub(crate) struct ResolvedJson {
    pub(crate) body: serde_json::Value,
    pub(crate) page_id: Option<String>,
}

impl From<serde_json::Value> for ResolvedJson {
    fn from(body: serde_json::Value) -> Self {
        Self {
            body,
            page_id: None,
        }
    }
}

/// Input a test can replay on a Session of the case's fixture. Some requests
/// derive identities or revisions from the actual Open or retained pages.
pub(crate) enum FixtureRequest {
    Json(serde_json::Value),
    SessionJson(ResolveJson),
    Query(&'static str),
}

impl From<serde_json::Value> for FixtureRequest {
    fn from(value: serde_json::Value) -> Self {
        Self::Json(value)
    }
}

impl From<&'static str> for FixtureRequest {
    fn from(sql: &'static str) -> Self {
        Self::Query(sql)
    }
}

impl FixtureRequest {
    pub(crate) fn json(&self) -> serde_json::Value {
        let Self::Json(value) = self else {
            panic!("fixture request is not a fixed JSON payload");
        };
        value.clone()
    }

    pub(crate) fn resolve_json(
        &self,
        hosted: &HostedPlugin,
        session: &str,
        open: &OpenDocumentResultV1,
        operation: &OperationDeclarationV1,
    ) -> ResolvedJson {
        let value = match self {
            Self::SessionJson(resolve) => resolve(hosted, session, open),
            _ => self.json().into(),
        };
        assert_valid_json(&value.body, operation);
        value
    }

    pub(crate) fn sql(&self) -> &'static str {
        let Self::Query(sql) = self else {
            panic!("fixture request is not SQL");
        };
        sql
    }
}

pub(crate) struct OperationFixture {
    key: &'static str,
    class: OperationClassV1,
    request: Option<FixtureRequest>,
    companion: Option<CompanionFixture>,
    rows: RowsFixture,
    table_revision: Option<TableRevision>,
    exercise: Exercise,
}

pub(crate) type WithTableFixture = fn(&mut dyn FnMut(LocalSourceSelection<'_>));

#[derive(Clone, Copy)]
enum CompanionFixture {
    File(&'static str),
    Table(WithTableFixture),
}

#[derive(Clone, Copy)]
enum RevisionMember {
    Path(&'static str),
    Resolve(fn(&HostedPlugin, &str, &OpenDocumentResultV1) -> PathBuf),
}

#[derive(Clone, Copy)]
struct TableRevision {
    member: RevisionMember,
    write_replacement: fn(&std::path::Path, &mut std::fs::File),
}

#[derive(Default)]
struct RowsFixture {
    population: Option<u64>,
    reports_end_total: bool,
}

impl OperationFixture {
    /// Replay this case on a companion file when its operation needs evidence
    /// absent from the driver's primary fixture.
    pub(crate) fn with_file_fixture(mut self, source: &'static str) -> Self {
        self.companion = Some(CompanionFixture::File(source));
        self
    }

    /// Replay this case on an owned table prepared by its existing test writer.
    pub(crate) fn with_table_fixture(mut self, prepare: WithTableFixture) -> Self {
        self.companion = Some(CompanionFixture::Table(prepare));
        self
    }

    /// Exact row population of a case whose companion differs from the primary source.
    pub(crate) fn with_expected_rows(mut self, rows: u64) -> Self {
        self.rows.population = Some(rows);
        self
    }

    pub(crate) fn with_end_row_total(mut self) -> Self {
        self.rows.reports_end_total = true;
        self
    }

    /// Name a held Parquet member and use a smaller, valid Parquet replacement.
    pub(crate) fn with_parquet_revision_member(self, relative: &'static str) -> Self {
        self.with_revision_member(relative, file_revision::write_smaller_parquet)
    }

    /// Name a held fixture member and write a valid replacement for its format.
    pub(crate) fn with_revision_member(
        self,
        relative: &'static str,
        write_replacement: fn(&std::path::Path, &mut std::fs::File),
    ) -> Self {
        self.with_revision(RevisionMember::Path(relative), write_replacement)
    }

    pub(crate) fn with_resolved_parquet_revision_member(
        self,
        resolve: fn(&HostedPlugin, &str, &OpenDocumentResultV1) -> PathBuf,
    ) -> Self {
        self.with_revision(
            RevisionMember::Resolve(resolve),
            file_revision::write_smaller_parquet,
        )
    }

    fn with_revision(
        mut self,
        member: RevisionMember,
        write_replacement: fn(&std::path::Path, &mut std::fs::File),
    ) -> Self {
        self.table_revision = Some(TableRevision {
            member,
            write_replacement,
        });
        self
    }

    fn file_fixture(&self) -> Option<&'static str> {
        match self.companion {
            Some(CompanionFixture::File(source)) => Some(source),
            _ => None,
        }
    }

    fn with_source(
        &self,
        primary: LocalSourceSelection<'_>,
        exercise: impl FnOnce(LocalSourceSelection<'_>),
    ) {
        match self.companion {
            Some(CompanionFixture::File(source)) => {
                exercise(LocalSourceSelection::StandaloneFile(&fixture(source)));
            }
            Some(CompanionFixture::Table(prepare)) => {
                let mut exercise = Some(exercise);
                prepare(&mut |source| exercise.take().expect("one table fixture")(source));
                assert!(
                    exercise.is_none(),
                    "{} did not supply its table fixture",
                    self.key
                );
            }
            None => exercise(primary),
        }
    }

    fn with_session(
        &self,
        hosted: &HostedPlugin,
        driver: &Driver,
        primary: LocalSourceSelection<'_>,
        session: &str,
        open: &OpenDocumentResultV1,
        exercise: impl FnOnce(&str, CaseContext<'_>),
    ) {
        let exercise =
            |session: &str, open: &OpenDocumentResultV1, source: LocalSourceSelection<'_>| {
                exercise(
                    session,
                    CaseContext {
                        driver,
                        request: self.request.as_ref().unwrap(),
                        open,
                        source,
                    },
                );
            };
        if self.companion.is_some() {
            self.with_source(primary, |source| {
                let (session, open) = open_fixture(hosted, driver, "conformance-companion", source);
                exercise(&session, &open, source);
                assert!(hosted.release_file(&session).unwrap());
            });
            assert!(hosted.connection.is_live());
        } else {
            exercise(session, open, primary);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ConformanceCheck {
    SourceRevision,
    OpenCancellation,
    LiveReadCancellation,
    SessionOwnership,
    SessionCapacity,
    RowWindows,
    SeededMutations,
}

pub(crate) struct ConformanceException {
    pub(crate) check: ConformanceCheck,
    pub(crate) reason: &'static str,
}

pub(crate) struct Driver {
    pub(crate) source: &'static str,
    pub(crate) rows: i64,
    pub(crate) open: &'static str,
    pub(crate) open_request: serde_json::Value,
    pub(crate) exceptions: &'static [ConformanceException],
    /// The tables the Open states beside `data`, each read by the Query case.
    pub(crate) query_tables: &'static [&'static str],
    pub(crate) cases: Vec<OperationFixture>,
}

impl Driver {
    fn requires_check(&self, plugin: &str, check: ConformanceCheck) -> bool {
        let Some(exception) = self
            .exceptions
            .iter()
            .find(|exception| exception.check == check)
        else {
            return true;
        };
        eprintln!("{plugin} skips {check:?} ({})", exception.reason);
        false
    }
}

pub(crate) fn case(
    key: &'static str,
    class: OperationClassV1,
    request: impl Into<FixtureRequest>,
    exercise: Exercise,
) -> OperationFixture {
    OperationFixture {
        key,
        class,
        request: Some(request.into()),
        companion: None,
        rows: RowsFixture::default(),
        table_revision: None,
        exercise,
    }
}

fn driver(plugin: &str) -> Driver {
    crate::plugin_host_tests::driver(plugin)
        .unwrap_or_else(|| panic!("compiled plugin {plugin} has no operation conformance driver"))
}

fn check_coverage(driver: &Driver, declarations: &[OperationDeclarationV1]) {
    check_exceptions(driver.open, driver.exceptions);
    let declared = declarations
        .iter()
        .filter(|operation| operation.class != OperationClassV1::Control)
        .map(|operation| (operation.operation_key.as_str(), operation.class))
        .collect::<BTreeMap<_, _>>();
    let mut fixtures = BTreeMap::from([(driver.open, OperationClassV1::Open)]);
    for case in &driver.cases {
        assert!(
            fixtures.insert(case.key, case.class).is_none(),
            "duplicate fixture {}",
            case.key
        );
    }
    assert_eq!(
        declared, fixtures,
        "every callable operation needs a valid fixture of its declared class"
    );
    for operation in declarations {
        match operation.class {
            OperationClassV1::Control => continue,
            OperationClassV1::Open => assert_valid_json(&driver.open_request, operation),
            _ => {
                let case = driver
                    .cases
                    .iter()
                    .find(|case| case.key == operation.operation_key)
                    .unwrap();
                let request = case
                    .request
                    .as_ref()
                    .unwrap_or_else(|| panic!("{} requires fixture request data", case.key));
                match (case.class, request) {
                    (OperationClassV1::EngineExecution, FixtureRequest::Query(sql)) => {
                        assert_valid_sql(sql, operation)
                    }
                    (
                        OperationClassV1::LiveRead | OperationClassV1::RetainedProjection,
                        FixtureRequest::SessionJson(_),
                    ) => {}
                    (
                        OperationClassV1::LiveRead
                        | OperationClassV1::RetainedProjection
                        | OperationClassV1::Generation,
                        FixtureRequest::Json(value),
                    ) => assert_valid_json(value, operation),
                    _ => panic!(
                        "{} has request data for a different operation class",
                        case.key
                    ),
                }
            }
        }
    }
}

fn check_exceptions(open: &str, exceptions: &[ConformanceException]) {
    let mut checks = BTreeSet::new();
    for &ConformanceException { check, reason } in exceptions {
        assert!(
            !reason.trim().is_empty(),
            "{open} {check:?} exception needs a reason"
        );
        assert!(
            checks.insert(check),
            "{open} has a duplicate {check:?} exception"
        );
    }
}

fn assert_valid_json(value: &serde_json::Value, operation: &OperationDeclarationV1) {
    assert!(
        value.is_object()
            && serde_json::to_vec(value).unwrap().len() <= operation.max_request_bytes as usize,
        "{} requires a bounded JSON request object",
        operation.operation_key,
    );
}

fn assert_valid_sql(sql: &str, operation: &OperationDeclarationV1) {
    assert!(
        !sql.trim().is_empty()
            && sql.chars().count() <= prisena_model::query_result::MAX_SQL_CHARS
            && prisena_plugin_harness::query_payload(sql, "collect").is_ok_and(|payload| {
                payload.as_bytes().len() <= operation.max_request_bytes as usize
            }),
        "{} requires bounded fixture SQL",
        operation.operation_key,
    );
}

pub(crate) fn claim<T>(
    hosted: &HostedPlugin,
    job: &str,
    decode: impl FnOnce(&HostJobResult) -> T,
) -> (T, FormatResultReceipt) {
    let snapshot = hosted.wait_terminal(job);
    assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
    let result = hosted
        .workbench
        .fetch_result(job)
        .unwrap()
        .expect("succeeded fixture has a result");
    let decoded = decode(&result);
    let receipt = hosted
        .workbench
        .accept_decoded_result(job, result.reference)
        .unwrap();
    assert!(matches!(
        receipt.disposition,
        AckDisposition::Claimed | AckDisposition::AlreadyApplied
    ));
    (decoded, receipt)
}

pub(crate) fn read<T>(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: serde_json::Value,
    decode: impl FnOnce(&[u8]) -> T,
) -> T {
    let request = PrivateFormatPayload::new(serde_json::to_vec(&request).unwrap()).unwrap();
    if operation.class == OperationClassV1::RetainedProjection {
        let payload = hosted
            .workbench
            .project_retained(&operation.operation_key, session, request)
            .unwrap();
        decode(payload.as_bytes())
    } else {
        assert_eq!(operation.class, OperationClassV1::LiveRead);
        let job = hosted
            .workbench
            .submit_job(
                &operation.operation_key,
                &FormatJobTarget::Session {
                    session_handle: session.into(),
                },
                request,
                HostedPlugin::policy(),
            )
            .unwrap();
        claim(hosted, &job, |result| decode(&result.private_result)).0
    }
}

pub(crate) fn page(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: serde_json::Value,
    expected: &str,
) -> Page {
    read(hosted, session, operation, request, |bytes| {
        let result: DocumentPageResultV1 = serde_json::from_slice(bytes).unwrap();
        result.validate().unwrap();
        assert_eq!(result.page.id, expected);
        result.page
    })
}

pub(crate) fn outline(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: serde_json::Value,
    expected_first: &str,
) {
    read(hosted, session, operation, request, |bytes| {
        let result: DocumentOutlineResultV1 = serde_json::from_slice(bytes).unwrap();
        result.validate().unwrap();
        assert_eq!(
            result.nodes[0].deferred_page.as_ref().unwrap().id,
            expected_first
        );
    });
}

// These retired member routes are deliberately not restored by the local table
// plugins. In particular delta.bytes is a different, retained metadata operation.
const UNAVAILABLE_MEMBER_FUNCTIONS: [&str; 6] = [
    "child.parquet.preview",
    "child.parquet.page-introspect",
    "child.orc.preview",
    "child.orc.stream-introspect",
    "child.avro.preview",
    "child.avro.block-detail",
];

#[test]
fn table_local_limits_preserve_logical_functions_and_exclude_retired_member_routes() {
    for plugin in crate::plugin_factories::COMPILED
        .iter()
        .filter(|plugin| matches!(plugin.manifest.id, "delta" | "iceberg"))
    {
        let assembly = crate::ServedPlugin::Declared(plugin)
            .assemble(&native_platform())
            .unwrap();
        let operations = &assembly.catalog().operation_catalog().operations;
        let name = plugin.manifest.id;
        let class = |function: &str| {
            operations
                .iter()
                .find(|operation| operation.function_id == function)
                .map(|operation| operation.class)
        };
        assert_eq!(
            class(&format!("{name}.preview")),
            Some(OperationClassV1::LiveRead)
        );
        #[cfg(feature = "query")]
        assert_eq!(
            class(&format!("{name}.query")),
            Some(OperationClassV1::EngineExecution)
        );
        for suffix in UNAVAILABLE_MEMBER_FUNCTIONS {
            assert_eq!(class(&format!("{name}.{suffix}")), None);
        }
        if name == "delta" {
            assert_eq!(
                class("delta.cdf"),
                Some(OperationClassV1::RetainedProjection)
            );
            assert_eq!(
                class("delta.bytes"),
                Some(OperationClassV1::RetainedProjection)
            );
            assert_eq!(class("delta.cdf.rows"), None);
        } else {
            assert_eq!(
                class("iceberg.raw"),
                Some(OperationClassV1::RetainedProjection)
            );
        }
    }
}

fn table_local_limit_refusals_recover_same_session(
    hosted: &HostedPlugin,
    session: &str,
    plugin: &str,
) {
    use prisena_core::SelectedHostErrorCode;
    let sessions = hosted.workbench.ownership_snapshot().sessions;
    let mut unavailable = UNAVAILABLE_MEMBER_FUNCTIONS.to_vec();
    if plugin == "delta" {
        unavailable.push("cdf.rows");
    }
    for suffix in unavailable {
        let function = format!("{plugin}.{suffix}");
        assert!(!hosted.describes_function(&function));
        let refused = hosted
            .workbench
            .submit_job(
                &format!("{function}.v1"),
                &FormatJobTarget::Session {
                    session_handle: session.into(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap_err();
        assert_eq!(refused.code, SelectedHostErrorCode::UnknownOperation);
        assert!(
            refused.operation_failure.is_none(),
            "no Worker read was dispatched"
        );
        assert_eq!(hosted.workbench.ownership_snapshot().sessions, sessions);
        let payload = hosted
            .workbench
            .project_retained(
                &format!("{plugin}.schema.v1"),
                session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            )
            .unwrap();
        let recovered: DocumentPageResultV1 = serde_json::from_slice(payload.as_bytes()).unwrap();
        recovered.validate().unwrap();
        assert_eq!(
            recovered.page.id,
            match plugin {
                "delta" => "schema",
                "iceberg" => "schemas",
                other => panic!("unexpected local table recovery plugin {other}"),
            }
        );
        assert!(hosted.connection.is_live());
    }
}

struct PreparedDriver {
    plugin: &'static crate::plugin::CompiledPlugin,
    driver: Driver,
    declarations: Vec<OperationDeclarationV1>,
}

fn prepare_driver(plugin: &'static crate::plugin::CompiledPlugin) -> PreparedDriver {
    let driver = driver(plugin.manifest.id);
    let assembly = crate::ServedPlugin::Declared(plugin)
        .assemble(&native_platform())
        .unwrap();
    let declarations = assembly.catalog().operation_catalog().operations.clone();
    check_coverage(&driver, &declarations);
    PreparedDriver {
        plugin,
        driver,
        declarations,
    }
}

fn prepare_drivers(select: impl Fn(&crate::plugin::CompiledPlugin) -> bool) -> Vec<PreparedDriver> {
    crate::plugin_factories::COMPILED
        .iter()
        .filter(|plugin| select(plugin))
        .map(prepare_driver)
        .collect()
}

fn drivers_for(
    check: ConformanceCheck,
    select: impl Fn(&crate::plugin::CompiledPlugin) -> bool,
) -> impl Iterator<Item = PreparedDriver> {
    prepare_drivers(select).into_iter().filter(move |prepared| {
        prepared
            .driver
            .requires_check(prepared.plugin.manifest.id, check)
    })
}

#[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
fn lock_duckdb_capacity(plugin_id: &str) -> Option<std::sync::MutexGuard<'static, ()>> {
    (plugin_id == "duckdb").then(|| {
        crate::plugin_host_tests::plugin_duckdb::fixtures::NATIVE
            .lock()
            .unwrap()
    })
}

fn open_file_fixture(
    hosted: &HostedPlugin,
    driver: &Driver,
    path: &std::path::Path,
) -> (String, OpenDocumentResultV1) {
    open_fixture(
        hosted,
        driver,
        "conformance-file-open",
        LocalSourceSelection::StandaloneFile(path),
    )
}

fn open_fixture(
    hosted: &HostedPlugin,
    driver: &Driver,
    request_id: &str,
    source: LocalSourceSelection<'_>,
) -> (String, OpenDocumentResultV1) {
    let selected_path = match source {
        LocalSourceSelection::StandaloneFile(path)
        | LocalSourceSelection::TableRoot(path)
        | LocalSourceSelection::TableRootWithMetadata { root: path, .. } => path,
    }
    .canonicalize()
    .unwrap();
    prisena_plugin_harness::open(
        &hosted.workbench,
        driver.open,
        request_id,
        source,
        &serde_json::to_vec(&driver.open_request).unwrap(),
        |payload| decode_fixture_open_for_source(&payload, &selected_path),
    )
    .unwrap()
}

fn decode_fixture_open_for_source(
    payload: &[u8],
    selected_path: &std::path::Path,
) -> Result<OpenDocumentResultV1, HarnessError> {
    let open = decode_fixture_open(payload)?;
    if std::path::Path::new(&open.overview.source_path) != selected_path {
        return Err(HarnessError::InvalidReply("conformance Open source path"));
    }
    Ok(open)
}

fn decode_fixture_open(payload: &[u8]) -> Result<OpenDocumentResultV1, HarnessError> {
    let open: OpenDocumentResultV1 = serde_json::from_slice(payload)?;
    open.validate()
        .map_err(|_| HarnessError::InvalidReply("conformance Open document"))?;
    Ok(open)
}

fn submit_fixture_open(
    hosted: &HostedPlugin,
    driver: &Driver,
    request_id: &str,
    selection: LocalSourceSelection<'_>,
) -> String {
    prisena_plugin_harness::submit_open(
        &hosted.workbench,
        driver.open,
        request_id,
        selection,
        &serde_json::to_vec(&driver.open_request).unwrap(),
    )
    .unwrap()
}

fn submit_open_with_one_slot(
    hosted: &HostedPlugin,
    driver: &Driver,
    request_id: &str,
    source: LocalSourceSelection<'_>,
) -> String {
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            process_sessions: 1,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();
    hosted
        .workbench
        .accept_local_source(driver.open, request_id, source)
        .unwrap();
    hosted
        .workbench
        .submit_job(
            driver.open,
            &FormatJobTarget::Opening {
                open_request_id: request_id.into(),
            },
            PrivateFormatPayload::new(serde_json::to_vec(&driver.open_request).unwrap()).unwrap(),
            policy,
        )
        .unwrap()
}

fn claim_fixture_open(
    hosted: &HostedPlugin,
    driver: &Driver,
    job: &str,
) -> (String, OpenDocumentResultV1) {
    let claimed = hosted
        .claim(job, |result| decode_fixture_open(&result.private_result))
        .unwrap_or_else(|error| panic!("{} failed to publish its fixture: {error:?}", driver.open));
    (
        claimed.receipt.attachment.unwrap().session_handle,
        claimed.payload,
    )
}

fn with_primary_source(
    plugin: &crate::plugin::CompiledPlugin,
    driver: &Driver,
    exercise: impl FnOnce(LocalSourceSelection<'_>),
) {
    #[cfg(feature = "plugin-delta")]
    let delta_source = (plugin.manifest.id == "delta").then(DeltaFixture::new);
    #[cfg(feature = "plugin-hudi")]
    let hudi_source = (plugin.manifest.id == "hudi").then(HudiFixture::new);
    // Keep generated fixture owners alive through the Host exercise. Their
    // driver source labels are not paths into the tracked fixture directory.
    let source = match plugin.manifest.id {
        #[cfg(feature = "plugin-delta")]
        "delta" => delta_source.as_ref().unwrap().root.clone(),
        #[cfg(feature = "plugin-hudi")]
        "hudi" => hudi_source.as_ref().unwrap().root.clone(),
        _ => fixture(driver.source),
    };
    let selection = match plugin.manifest.target_shape {
        InspectionTargetShapeV1::File => LocalSourceSelection::StandaloneFile(&source),
        InspectionTargetShapeV1::Directory if plugin.manifest.id == "iceberg" => {
            let metadata = source.join("metadata/00001.metadata.json");
            return exercise(LocalSourceSelection::TableRootWithMetadata {
                root: &source,
                metadata: &metadata,
            });
        }
        InspectionTargetShapeV1::Directory => LocalSourceSelection::TableRoot(&source),
    };
    exercise(selection);
}

#[test]
fn every_compiled_operation_has_a_successful_semantic_fixture() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in prepare_drivers(|_| true)
    {
        // The native process-wide four-database cap also applies to this
        // ordinary Host path; serialize with the real DuckDB ownership tests.
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        let controls = declarations
            .iter()
            .filter(|operation| operation.class == OperationClassV1::Control)
            .collect::<Vec<_>>();
        assert_eq!(
            controls.len(),
            1,
            "only recognition is outside Job execution"
        );
        let recognition = controls[0];
        assert_eq!(
            recognition.function_id,
            format!("{}.recognize", plugin.manifest.format_id)
        );
        assert!(!recognition.cancellable && !recognition.requires_execution_permit);
        assert!(recognition.required_authority.is_empty());
        match plugin.manifest.target_shape {
            InspectionTargetShapeV1::File => {
                assert!(!plugin.manifest.recognition.extensions.is_empty());
                assert!(plugin.manifest.recognition.directory_markers.is_empty());
            }
            InspectionTargetShapeV1::Directory => {
                assert!(plugin.manifest.recognition.extensions.is_empty());
                assert!(!plugin.manifest.recognition.directory_markers.is_empty());
            }
        }
        with_primary_source(plugin, &driver, |source| {
            exercise_semantic_fixture(plugin.manifest.id, &driver, &declarations, source);
        });
    }
}

fn exercise_semantic_fixture(
    plugin_id: &str,
    driver: &Driver,
    declarations: &[OperationDeclarationV1],
    selection: LocalSourceSelection<'_>,
) {
    let hosted = HostedPlugin::start(plugin_id);
    let job = submit_fixture_open(&hosted, driver, "conformance-open", selection);
    let (open, receipt) = claim(&hosted, &job, |result| {
        let open = decode_fixture_open(&result.private_result).unwrap();
        assert_eq!(
            open.overview.source_name,
            std::path::Path::new(driver.source)
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
        );
        assert!(!open.overview.source_revision.is_empty());
        let tables = open
            .overview
            .query_tables
            .iter()
            .map(|table| table.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(tables, driver.query_tables);
        assert!(
            open.overview
                .query_tables
                .iter()
                .all(|table| !table.columns.is_empty())
        );
        assert!(open.document.pages.iter().any(|page| page.id == "overview"));
        open
    });
    let session = receipt.attachment.unwrap().session_handle;
    assert!(!open.overview.session_id.is_empty());
    if matches!(plugin_id, "delta" | "iceberg") {
        table_local_limit_refusals_recover_same_session(&hosted, &session, plugin_id);
    }
    for case in &driver.cases {
        let operation = declarations
            .iter()
            .find(|operation| operation.operation_key == case.key)
            .unwrap();
        case.with_session(
            &hosted,
            driver,
            selection,
            &session,
            &open,
            |session, context| {
                (case.exercise)(&hosted, session, operation, context);
            },
        );
    }
}

#[test]
#[cfg(any(
    feature = "plugin-parquet",
    feature = "plugin-csv",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-paimon",
    feature = "plugin-delta"
))]
#[should_panic(expected = "every callable operation needs a valid fixture")]
fn coverage_rejects_a_catalog_operation_without_a_fixture() {
    let (plugin, mut driver) = crate::plugin_factories::COMPILED
        .iter()
        .find_map(|plugin| {
            let driver = crate::plugin_host_tests::driver(plugin.manifest.id)?;
            (!driver.cases.is_empty()).then_some((plugin, driver))
        })
        .expect("a selected plugin declares a case beyond Open and recognition");
    let assembly = crate::ServedPlugin::Declared(plugin)
        .assemble(&native_platform())
        .unwrap();
    driver.cases.pop();
    check_coverage(&driver, &assembly.catalog().operation_catalog().operations);
}

fn lifecycle_projection_fixture(
    request: Option<FixtureRequest>,
) -> (Driver, Vec<OperationDeclarationV1>) {
    let operations =
        prisena_format_plugin_contract::lifecycle_test_operation_catalog_v1(&native_platform())
            .operations
            .into_iter()
            .filter(|operation| {
                matches!(
                    operation.operation_key.as_str(),
                    "lifecycle.open" | "lifecycle.project"
                )
            })
            .collect::<Vec<_>>();
    let driver = Driver {
        source: "unused",
        rows: 0,
        open: "lifecycle.open",
        open_request: json!({}),
        exceptions: &[ConformanceException {
            check: ConformanceCheck::SessionOwnership,
            reason: "This fixture exercises catalog preflight only.",
        }],
        query_tables: &[],
        cases: vec![OperationFixture {
            key: "lifecycle.project",
            class: OperationClassV1::RetainedProjection,
            request,
            companion: None,
            rows: RowsFixture::default(),
            table_revision: None,
            exercise: |_, _, _, _| panic!("coverage must precede dispatch"),
        }],
    };
    (driver, operations)
}

#[test]
fn named_exception_applies_to_one_shared_check() {
    let (driver, operations) = lifecycle_projection_fixture(Some(json!({}).into()));
    check_coverage(&driver, &operations);
    assert!(!driver.requires_check("lifecycle", ConformanceCheck::SessionOwnership));
    assert!(driver.requires_check("lifecycle", ConformanceCheck::OpenCancellation));
}

#[test]
#[should_panic(expected = "lifecycle.open SessionOwnership exception needs a reason")]
fn a_conformance_exception_requires_an_explanation() {
    check_exceptions(
        "lifecycle.open",
        &[ConformanceException {
            check: ConformanceCheck::SessionOwnership,
            reason: " ",
        }],
    );
}

#[test]
#[should_panic(expected = "lifecycle.open has a duplicate SessionOwnership exception")]
fn a_conformance_check_has_one_exception_reason() {
    check_exceptions(
        "lifecycle.open",
        &[
            ConformanceException {
                check: ConformanceCheck::SessionOwnership,
                reason: "First reason.",
            },
            ConformanceException {
                check: ConformanceCheck::SessionOwnership,
                reason: "Second reason.",
            },
        ],
    );
}

#[test]
#[should_panic(expected = "lifecycle.project requires fixture request data")]
fn coverage_rejects_a_case_without_request_data_before_dispatch() {
    let (driver, operations) = lifecycle_projection_fixture(None);
    check_coverage(&driver, &operations);
}

#[test]
#[should_panic(expected = "lifecycle.query requires bounded fixture SQL")]
fn fixture_sql_limit_includes_the_encoded_run_input() {
    let mut operation =
        prisena_format_plugin_contract::lifecycle_test_operation_catalog_v1(&native_platform())
            .operations
            .into_iter()
            .find(|operation| operation.operation_key == "lifecycle.query")
            .unwrap();
    let sql = "SELECT 1";
    operation.max_request_bytes = sql.len() as u32;
    assert_valid_sql(sql, &operation);
}

pub(crate) fn query_count(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    assert_eq!(
        query_value(hosted, session, operation, case.request.sql(), &["data"]),
        case.driver.rows,
    );
    // Every table the Open stated is registered beside `data`.
    for table in case.driver.query_tables {
        assert!(single_count(hosted, session, operation, table) > 0);
    }
}

pub(crate) const COUNT_DATA_SQL: &str = "SELECT COUNT(*) AS n FROM data";

/// `COUNT(*)` of one Session table, whose Run names that table alone.
pub(crate) fn single_count(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    table: &str,
) -> i64 {
    let sql = format!("SELECT COUNT(*) AS n FROM {table}");
    query_value(hosted, session, operation, &sql, &[table])
}

/// The one `BIGINT` value `n` a statement returns, checking that its Run
/// names `tables`.
pub(crate) fn query_value(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    sql: &str,
    tables: &[&str],
) -> i64 {
    let job = hosted.submit_function_query(&operation.function_id, session, sql);
    claim(hosted, &job, |result| {
        assert!(result.query_run.as_ref().unwrap().settings.values.contains(
            &prisena_format_plugin_contract::QuerySettingValueV1::Integer {
                key: "queryEngine.executorThreads".into(),
                value: 1,
            }
        ));
        let (header, schema, batches) = decode_frame(&result.private_result);
        assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
        assert_eq!(header["sql"], sql);
        assert_eq!(header["tables"], json!(tables));
        assert_eq!(header["coverage"]["totalRows"], 1);
        assert_eq!(schema.field(0).name(), "n");
        assert_eq!(rows(&batches), 1);
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0)
    })
    .0
}

#[cfg(feature = "plugin-hudi")]
#[path = "hudi_footer_spawned_test.rs"]
mod hudi_footer_host_tests;
