//! The composed v6 COW table, its held base file and the actual LocalLiveRead
//! footer Job. No fixture provider, replacement Task/P, path reopen or read
//! fallback.
use super::*;
use prisena_format_plugin_contract::{PlatformIdentity, grpc_wire::OwnerReference};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionHandle,
    RetainedProjectionRequest,
};
use prisena_model::document::{BlockProvenance, LinkTarget, PageDescriptor};
use prisena_plugin_sdk::{
    adapter::{
        DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile, QueryBinding, QueryTable,
        QueryTableRequest,
    },
    catalog::AdapterContribution,
};
use std::sync::{Mutex, mpsc};

const PHYSICAL: &str = "hudi.physical.v1";

/// Each footer read's actual account and Task, and a pause before one read
/// starts.
#[derive(Default)]
struct Observed {
    local: Mutex<
        Vec<(
            LocalExecutionHandle,
            std::sync::Weak<datafusion::execution::TaskContext>,
        )>,
    >,
    pause: Mutex<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}
struct Observe {
    inner: Arc<dyn DefaultFormatAdapter>,
    observed: Arc<Observed>,
}
impl DefaultFormatAdapter for Observe {
    fn contribution(&self, p: &PlatformIdentity) -> AdapterContribution {
        self.inner.contribution(p)
    }
    fn execute(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.execute(j, c)
    }
    fn project_retained(
        &self,
        r: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.inner.project_retained(r)
    }
    fn local_live_read_profile(&self, k: &str) -> Option<LocalLiveReadProfile> {
        self.inner.local_live_read_profile(k)
    }
    fn execute_local_live_read(
        &self,
        j: AdapterJob,
        c: JobExecutionContext,
        a: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        if j.operation_key == PHYSICAL {
            self.observed.local.lock().unwrap().push((
                j.local_execution.as_ref().unwrap().clone(),
                Arc::downgrade(a.task_context),
            ));
            if let Some((entered, released)) = self.observed.pause.lock().unwrap().take() {
                entered.send(()).unwrap();
                released.recv_timeout(Duration::from_secs(30)).unwrap();
            }
        }
        self.inner.execute_local_live_read(j, c, a)
    }
    fn table_provider(
        &self,
        id: &str,
        r: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.inner.table_provider(id, r)
    }
    fn query_binding(
        &self,
        id: &str,
        r: QueryTableRequest<'_>,
    ) -> Result<QueryBinding, AdapterFailure> {
        self.inner.query_binding(id, r)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner)
    }
    fn revoke_connection_revision(&self, revision: &str) -> Result<(), AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
fn hosted() -> (HostedPlugin, Arc<Observed>) {
    let observed = Arc::new(Observed::default());
    let copy = observed.clone();
    let hosted = HostedPlugin::start_with_adapter("hudi", move |inner| {
        Arc::new(Observe {
            inner,
            observed: copy,
        })
    });
    (hosted, observed)
}
/// Every footer read's actual P, Task and account have retired.
fn retired(observed: &Observed) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if observed
            .local
            .lock()
            .unwrap()
            .iter()
            .all(|(account, task)| {
                let usage = account.usage();
                usage.reserved == 0
                    && usage.registrations == 0
                    && !usage.fault
                    && task.upgrade().is_none()
            })
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "actual P/Task/account not retired"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn load(hosted: &HostedPlugin, session: &str, descriptor: &PageDescriptor) -> Page {
    let bytes = hosted
        .live_read(PHYSICAL, session, descriptor.load.request.clone())
        .unwrap_or_else(|snapshot| panic!("{}: {:?}", descriptor.id, snapshot.failure));
    let result: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
    result.validate().unwrap();
    assert_eq!(result.page.id, descriptor.id);
    result.page
}
fn value<'p>(page: &'p Page, label: &str) -> &'p Value {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues { rows, .. } => rows
                .iter()
                .find(|row| row.label == label)
                .map(|row| &row.value),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}
/// The bytes the read observed: metadata, then data.
fn counters(page: &Page) -> [u64; 2] {
    let rows = page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                provenance: Some(BlockProvenance::ObservedRead),
                rows,
                ..
            } => Some(rows),
            _ => None,
        })
        .unwrap();
    ["Metadata bytes read", "Data bytes read"].map(|name| {
        match &rows.iter().find(|row| row.label == name).unwrap().value {
            Value::Bytes { value, .. } => *value,
            other => panic!("{name} is {other:?}"),
        }
    })
}
/// The page a fact's value opens, such as a figure's count.
fn value_link(page: &Page, label: &str) -> PageDescriptor {
    match value(page, label) {
        Value::Link {
            target: LinkTarget::DeferredPage { page },
            ..
        } => (**page).clone(),
        other => panic!("{label} opens no page: {other:?}"),
    }
}
/// The first listed record's page in a page's table, by its section.
fn listed(page: &Page, section: &str) -> PageDescriptor {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.iter().flatten().find_map(|cell| match cell {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } if page.load.request["section"] == section => Some((**page).clone()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no listed {section}"))
}
fn actions(page: &Page) -> Vec<&str> {
    page.actions
        .iter()
        .map(|action| match action {
            Value::Link { label, .. } => label.as_str(),
            other => panic!("a page action is a link, not {other:?}"),
        })
        .collect()
}
fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[test]
fn hudi_held_footer_pages_read_only_metadata_of_the_held_base_file_and_lead_back_to_it() {
    let fixture = HudiFixture::new();
    let (hosted, observed) = hosted();
    let (session, open) = hudi_open(&hosted, &fixture, "hudi-footer");
    // The recipe lists the held base file with its footer, and the file's
    // slice page offers the same read after its own rows (S6d2).
    let footers = hudi_footers(&open);
    assert_eq!(footers.len(), 1);
    let slice = open
        .document
        .pages
        .iter()
        .find(|page| page.id == "cow-slice-0")
        .expect("one file group gets its slice page");
    let [
        Value::Link {
            target: LinkTarget::Rows { .. },
            ..
        },
        Value::Link {
            label,
            target: LinkTarget::DeferredPage { page: action },
            ..
        },
    ] = slice.actions.as_slice()
    else {
        panic!("the slice page offers its rows, then its base file's footer");
    };
    assert_eq!(label, "Parquet footer");
    assert_eq!(**action, footers[0]);
    let file = load(&hosted, &session, &footers[0]);
    assert_eq!(file.kind.as_deref(), Some("Data file"));
    assert_eq!(file.title, HUDI_SELECTED);
    // The data file page leads back (D21): the slice's own rows, the read
    // its slice page offers, then that page itself.
    let [
        Value::Link {
            label: rows,
            target: LinkTarget::Rows { operation },
            ..
        },
        Value::Link {
            label: back,
            target: LinkTarget::Page { page_id },
            ..
        },
    ] = file.actions.as_slice()
    else {
        panic!("rows and the slice page: {:?}", file.actions)
    };
    assert_eq!(
        (rows.as_str(), back.as_str()),
        ("Preview data", "File slice")
    );
    assert_eq!(
        operation,
        match &slice.actions[0] {
            Value::Link {
                target: LinkTarget::Rows { operation },
                ..
            } => operation,
            other => panic!("{other:?}"),
        }
    );
    assert_eq!(page_id, &slice.id);
    // The Slices catalog lists the slice's rows and its footer too, and the
    // landing page's bar opens its file group's own page.
    let catalog = open
        .document
        .pages
        .iter()
        .find(|page| page.id == "cow-slices-0")
        .unwrap();
    let Some(Block::Table { columns, rows, .. }) = catalog
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!("the Slices catalog")
    };
    assert_eq!(
        columns[columns.len() - 2..]
            .iter()
            .map(|column| column.label.as_str())
            .collect::<Vec<_>>(),
        ["Rows", "Footer"]
    );
    assert_eq!(rows[0][rows[0].len() - 2], slice.actions[0]);
    assert_eq!(rows[0][rows[0].len() - 1], slice.actions[1]);
    let bar = open.document.pages[0]
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues {
                layout: Some(prisena_model::document::KeyValuesLayout::Bars),
                rows,
                ..
            } => rows.first(),
            _ => None,
        })
        .unwrap();
    assert_eq!(bar.link, Some(LinkTarget::page("cow-group-0")));
    assert!(
        open.document
            .pages
            .iter()
            .any(|page| page.id == "cow-group-0")
    );
    assert_eq!(
        value(&file, "Rows"),
        &Value::count(hudi_selected_rows(&fixture))
    );
    // The physical schema keeps Hudi's own record columns.
    let schema = load(&hosted, &session, &value_link(&file, "Leaf columns"));
    assert!(
        serde_json::to_string(&schema)
            .unwrap()
            .contains("_hoodie_commit_time")
    );
    let groups = load(&hosted, &session, &value_link(&file, "Row Groups"));
    let group = load(&hosted, &session, &listed(&groups, "rowGroup"));
    let chunk = load(&hosted, &session, &listed(&group, "columnChunk"));
    for page in [&file, &schema, &groups, &group, &chunk] {
        assert!(counters(page)[0] > 0);
        assert_eq!(counters(page)[1], 0);
    }
    for page in [&schema, &groups, &group, &chunk] {
        assert_eq!(actions(page)[0], file.title, "{}", page.id);
    }
    retired(&observed);
    release(&hosted, &session);
    retired(&observed);
    assert!(hosted.connection.is_live());
}

#[test]
fn hudi_held_footer_refusals_fail_alone_and_the_same_session_recovers() {
    let fixture = HudiFixture::new();
    let (hosted, observed) = hosted();
    let (session, open) = hudi_open(&hosted, &fixture, "hudi-footer-refusals");
    let descriptor = hudi_footers(&open).remove(0);
    assert_eq!(
        descriptor.load.request["revision"],
        open.overview.source_revision
    );
    let patched = |patch: serde_json::Value| {
        let mut request = descriptor.load.request.clone();
        for (key, value) in patch.as_object().unwrap() {
            request[key] = value.clone();
        }
        request
    };
    for (request, code) in [
        // No held base file is this inventory ordinal.
        (
            patched(json!({"file": u32::MAX})),
            "hudiPhysicalFooterRefused",
        ),
        // A window off the grid, a Row Group and a Column Chunk past the footer.
        (
            patched(json!({"section": "schema", "offset": 1})),
            "hudiPhysicalFooterRefused",
        ),
        (
            patched(json!({"section": "rowGroup", "rowGroup": 99})),
            "hudiPhysicalFooterRefused",
        ),
        (
            patched(json!({"section": "columnChunk", "rowGroup": 0, "column": 999})),
            "hudiPhysicalFooterRefused",
        ),
        // Another Revision of the table.
        (
            patched(json!({"revision": "ff".repeat(32)})),
            "sourceChanged",
        ),
        // The earlier section names and a source path are not this request's.
        (
            patched(json!({"section": "overview"})),
            "privateSchemaMismatch",
        ),
        (
            patched(json!({"section": "columns"})),
            "privateSchemaMismatch",
        ),
        (
            patched(json!({"path": HUDI_SELECTED})),
            "privateSchemaMismatch",
        ),
    ] {
        let failed = hosted
            .live_read(PHYSICAL, &session, request.clone())
            .unwrap_err();
        assert_eq!(state(&failed), JobState::Failed, "{request}");
        assert_eq!(failure_code(&failed).as_deref(), Some(code), "{request}");
        assert!(failed.result.is_none());
        retired(&observed);
        assert!(hosted.connection.is_live());
        load(&hosted, &session, &descriptor);
        retired(&observed);
    }
    release(&hosted, &session);
    let expired = hosted.workbench.submit_job(
        PHYSICAL,
        &FormatJobTarget::Session {
            session_handle: session,
        },
        PrivateFormatPayload::new(serde_json::to_vec(&descriptor.load.request).unwrap()).unwrap(),
        HostedPlugin::policy(),
    );
    assert!(expired.is_err(), "a released Session reads no footer");
}

#[test]
fn hudi_held_footer_refuses_a_changed_base_file_or_required_member_and_a_new_open_recovers() {
    use std::io::Write;
    let (hosted, observed) = hosted();
    let grown = HudiFixture::new();
    let (session, open) = hudi_open(&hosted, &grown, "hudi-footer-grown");
    let descriptor = hudi_footers(&open).remove(0);
    std::fs::OpenOptions::new()
        .append(true)
        .open(grown.root.join(HUDI_SELECTED))
        .unwrap()
        .write_all(&[1])
        .unwrap();
    let failed = hosted
        .live_read(PHYSICAL, &session, descriptor.load.request.clone())
        .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("sourceChanged"),
        "{:?}",
        failed.failure
    );
    assert!(failed.result.is_none());
    retired(&observed);
    release(&hosted, &session);

    let rewritten = HudiFixture::new();
    let (session, open) = hudi_open(&hosted, &rewritten, "hudi-footer-rewritten");
    let descriptor = hudi_footers(&open).remove(0);
    std::fs::write(
        rewritten.root.join(".hoodie/20240418173551906.commit"),
        b"changed after Open",
    )
    .unwrap();
    let failed = hosted
        .live_read(PHYSICAL, &session, descriptor.load.request.clone())
        .unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("sourceChanged"),
        "{:?}",
        failed.failure
    );
    assert!(failed.result.is_none());
    retired(&observed);
    release(&hosted, &session);

    let fresh = HudiFixture::new();
    let (session, open) = hudi_open(&hosted, &fresh, "hudi-footer-new-open");
    let descriptor = hudi_footers(&open).remove(0);
    assert_eq!(counters(&load(&hosted, &session, &descriptor))[1], 0);
    retired(&observed);
    release(&hosted, &session);
    assert!(hosted.connection.is_live());
}

#[test]
fn hudi_held_footer_cancel_has_no_result_and_the_same_session_recovers() {
    let fixture = HudiFixture::new();
    let (hosted, observed) = hosted();
    let (session, open) = hudi_open(&hosted, &fixture, "hudi-footer-cancel");
    let descriptor = hudi_footers(&open).remove(0);
    let (entered, wait) = mpsc::channel();
    let (resume, resumed) = mpsc::channel();
    *observed.pause.lock().unwrap() = Some((entered, resumed));
    let job = hosted
        .workbench
        .submit_job(
            PHYSICAL,
            &FormatJobTarget::Session {
                session_handle: session.clone(),
            },
            PrivateFormatPayload::new(serde_json::to_vec(&descriptor.load.request).unwrap())
                .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    resume.send(()).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled);
    assert!(terminal.result.is_none());
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    retired(&observed);
    assert!(counters(&load(&hosted, &session, &descriptor))[0] > 0);
    retired(&observed);
    release(&hosted, &session);
    assert!(hosted.connection.is_live());
}

#[test]
#[ignore = "needs a built hudi-development Worker; reads a held footer through the confined Worker"]
fn hudi_spawned_confined_worker_reads_the_held_base_file_footer_and_recovers() {
    let _serialized = super::super::spawned_worker::one_spawned_worker_at_a_time();
    let fixture = HudiFixture::new();
    let hosted = HostedPlugin::spawn("hudi");
    assert!(hosted.live_reads.iter().any(|id| id == "hudi.physical"));
    let (session, open) = hudi_open(&hosted, &fixture, "spawned-hudi-footer");
    let footers = hudi_footers(&open);
    assert_eq!(footers.len(), 1);
    let bytes = hosted
        .live_read(PHYSICAL, &session, footers[0].load.request.clone())
        .unwrap();
    super::super::spawned_worker::table_rows::assert_data_file_page(
        &bytes,
        hudi_selected_rows(&fixture),
    );
    // A stale Revision refuses alone; the same Session reads again.
    let mut stale = footers[0].load.request.clone();
    stale["revision"] = json!("ff".repeat(32));
    let failed = hosted.live_read(PHYSICAL, &session, stale).unwrap_err();
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
    let again = hosted
        .live_read(PHYSICAL, &session, footers[0].load.request.clone())
        .unwrap();
    super::super::spawned_worker::table_rows::assert_data_file_page(
        &again,
        hudi_selected_rows(&fixture),
    );
    // The file slice's own rows (S6d2): its one base file's, stating the
    // slice and naming that footer page on every row.
    let bytes = hosted
        .live_read(
            "hudi.preview.v1",
            &session,
            json!({ "request": { "slice": 0 }, "offset": 0, "limit": 100 }),
        )
        .unwrap();
    let (header, _, batches) = decode_frame(&bytes);
    let header: prisena_model::document::DocumentRowsHeaderV1 =
        serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    let rows = hudi_selected_rows(&fixture);
    assert_eq!(header.retained_rows, rows);
    assert_eq!(
        batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
        rows as usize
    );
    assert_eq!(header.scope.len(), 1);
    assert_eq!(header.annotations[0].targets[0].page, footers[0]);
    // The retained capture as SQL tables beside `data` (ADR-0234), through
    // the confined Worker's Query.
    #[cfg(feature = "query")]
    {
        let result = hosted.claim_function_query(
            "hudi.query",
            &session,
            "SELECT (SELECT COUNT(*) FROM files) AS files, \
             (SELECT COUNT(*) FROM timeline WHERE state = 'completed') AS completed",
        );
        let (header, _, batches) = decode_frame(&result.frame);
        assert_eq!(header["tables"], json!(["timeline", "files"]));
        let count = |column: usize| {
            batches[0]
                .column(column)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0)
        };
        assert_eq!((count(0), count(1)), (1, 2));
    }
    release(&hosted, &session);
    assert!(hosted.connection.is_live());
}
