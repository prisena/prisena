//! Official Paimon tables, their held data files and the actual LocalLiveRead
//! footer Job. No fixture provider, replacement Task/P, path reopen or read
//! fallback.
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use prisena_core::{FormatJobTarget, PrivateFormatPayload};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_format_plugin_contract::{PlatformIdentity, grpc_wire::OwnerReference};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionHandle,
    RetainedProjectionRequest,
};
use prisena_model::document::{
    Block, BlockProvenance, DocumentPageResultV1, LinkTarget, Page, PageDescriptor, Value,
};
use prisena_plugin_harness::state;
use prisena_plugin_sdk::{
    adapter::{DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile},
    catalog::AdapterContribution,
};
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

use super::fixtures::{Source, footers, open, projected, source_fds, value};

const PHYSICAL: &str = "paimon.physical.v1";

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
    fn release_session(&self, id: &str) {
        self.inner.release_session(id)
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.inner.release_owner(owner)
    }
}
fn hosted() -> (HostedPlugin, Arc<Observed>) {
    let observed = Arc::new(Observed::default());
    let copy = observed.clone();
    let hosted = HostedPlugin::start_with_adapter("paimon", move |inner| {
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
fn release(hosted: &HostedPlugin, session: &str, source: &Source) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while source_fds(&source.0) != 0 {
        assert!(
            Instant::now() < deadline,
            "source FDs must retire asynchronously"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn paimon_held_footers_read_only_metadata_of_every_held_file_and_lead_back_to_it() {
    for (profile, held) in [("append", 2), ("pk_mor", 4), ("pk_dv", 3)] {
        let source = Source::new(profile);
        let (hosted, observed) = hosted();
        let (session, _) = open(&hosted, &source, profile).unwrap();
        let footers = footers(&hosted, &session);
        assert_eq!(
            footers.len(),
            held,
            "{profile}: each held file links its footer"
        );
        // The Data files listing opens every held file's footer too (D21).
        let listing = projected(&hosted, &session, json!({"section":"files"}));
        let Some(Block::Table { columns, rows, .. }) = listing
            .blocks
            .iter()
            .find(|block| matches!(block, Block::Table { .. }))
        else {
            panic!("the Data files listing")
        };
        assert_eq!(columns.last().map(|c| c.label.as_str()), Some("Footer"));
        let linked = rows
            .iter()
            .filter_map(|row| match row.last() {
                Some(Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                }) => Some((**page).clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            linked,
            footers
                .iter()
                .map(|(descriptor, _)| descriptor.clone())
                .collect::<Vec<_>>(),
            "{profile}"
        );
        let descriptors = source_fds(&source.0);
        for (descriptor, records) in &footers {
            let file = load(&hosted, &session, descriptor);
            assert_eq!(file.kind.as_deref(), Some("Data file"));
            assert!(file.title.ends_with(".parquet"), "{}", file.title);
            // Each footer leads back to its file's manifest entry page, an
            // append file's own rows first.
            let expected: &[&str] = if profile == "append" {
                &["Preview data", "Manifest entry"]
            } else {
                &["Manifest entry"]
            };
            assert_eq!(actions(&file), expected, "{profile}");
            let Some(Value::Link {
                target: LinkTarget::DeferredPage { page: entry },
                ..
            }) = file.actions.last()
            else {
                panic!("the manifest entry's page")
            };
            let page = projected(&hosted, &session, entry.load.request.clone());
            assert_eq!(page.id, entry.id);
            assert!(page.actions.iter().any(|action| matches!(
                action,
                Value::Link { target: LinkTarget::DeferredPage { page }, .. }
                    if **page == *descriptor
            )));
            // The footer's rows are the records the manifest declares.
            assert_eq!(value(&file, "Rows"), &Value::count(*records));
            assert!(counters(&file)[0] > 0);
            assert_eq!(counters(&file)[1], 0);
        }
        // One held file's lower pages, each leading back to it by name.
        let file = load(&hosted, &session, &footers[0].0);
        let schema = load(&hosted, &session, &value_link(&file, "Leaf columns"));
        // A primary-key file's physical schema keeps its system columns.
        assert_eq!(
            serde_json::to_string(&schema)
                .unwrap()
                .contains("_SEQUENCE_NUMBER"),
            profile != "append",
            "{profile}"
        );
        let groups = load(&hosted, &session, &value_link(&file, "Row Groups"));
        let group = load(&hosted, &session, &listed(&groups, "rowGroup"));
        let chunk = load(&hosted, &session, &listed(&group, "columnChunk"));
        for page in [&schema, &groups, &group, &chunk] {
            assert_eq!(actions(page)[0], file.title, "{}", page.id);
            assert!(counters(page)[0] > 0);
            assert_eq!(counters(page)[1], 0);
        }
        assert_eq!(
            source_fds(&source.0),
            descriptors,
            "a footer read opens no source FD"
        );
        retired(&observed);
        release(&hosted, &session, &source);
        retired(&observed);
        assert!(hosted.connection.is_live());
    }
}

#[test]
fn paimon_held_footer_refusals_fail_alone_and_the_same_session_recovers() {
    let source = Source::new("append");
    let (hosted, observed) = hosted();
    let (session, opened) = open(&hosted, &source, "footer-refusals").unwrap();
    let (descriptor, _) = footers(&hosted, &session).remove(0);
    assert_eq!(
        descriptor.load.request["revision"],
        opened.overview.source_revision
    );
    let patched = |patch: serde_json::Value| {
        let mut request = descriptor.load.request.clone();
        for (key, value) in patch.as_object().unwrap() {
            request[key] = value.clone();
        }
        request
    };
    for (request, code) in [
        // No held data file is this manifest entry.
        (
            patched(json!({"entry": u32::MAX})),
            "paimonPhysicalFooterRefused",
        ),
        // A window off the grid, a Row Group and a Column Chunk past the footer.
        (
            patched(json!({"section": "schema", "offset": 1})),
            "paimonPhysicalFooterRefused",
        ),
        (
            patched(json!({"section": "rowGroup", "rowGroup": 99})),
            "paimonPhysicalFooterRefused",
        ),
        (
            patched(json!({"section": "columnChunk", "rowGroup": 0, "column": 99})),
            "paimonPhysicalFooterRefused",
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
            patched(json!({"path": "bucket-0/data.parquet"})),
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
    release(&hosted, &session, &source);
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
fn paimon_held_footer_refuses_a_changed_file_or_required_member_and_a_new_open_recovers() {
    use std::io::Write;
    let (hosted, observed) = hosted();
    let grown = Source::new("append");
    let (session, _) = open(&hosted, &grown, "footer-grown").unwrap();
    let (descriptor, _) = footers(&hosted, &session).remove(0);
    let title = load(&hosted, &session, &descriptor).title;
    std::fs::OpenOptions::new()
        .append(true)
        .open(grown.0.join("bucket-0").join(&title))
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
    release(&hosted, &session, &grown);

    let rewritten = Source::new("append");
    let (session, _) = open(&hosted, &rewritten, "footer-rewritten").unwrap();
    let (descriptor, _) = footers(&hosted, &session).remove(0);
    std::fs::write(
        rewritten.0.join("snapshot/snapshot-2"),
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
    release(&hosted, &session, &rewritten);

    let fresh = Source::new("append");
    let (session, _) = open(&hosted, &fresh, "footer-new-open").unwrap();
    let (descriptor, _) = footers(&hosted, &session).remove(0);
    assert_eq!(counters(&load(&hosted, &session, &descriptor))[1], 0);
    retired(&observed);
    release(&hosted, &session, &fresh);
    assert!(hosted.connection.is_live());
}

#[test]
fn paimon_held_footer_cancel_has_no_result_and_the_same_session_recovers() {
    let source = Source::new("append");
    let (hosted, observed) = hosted();
    let (session, _) = open(&hosted, &source, "footer-cancel").unwrap();
    let (descriptor, _) = footers(&hosted, &session).remove(0);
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
    release(&hosted, &session, &source);
    assert!(hosted.connection.is_live());
}
