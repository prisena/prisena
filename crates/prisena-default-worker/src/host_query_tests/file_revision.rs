//! Revision properties of standalone files and held table members.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::parquet::arrow::{ArrowWriter, arrow_reader::ParquetRecordBatchReaderBuilder};
use prisena_format_plugin_contract::InspectionTargetShapeV1;

use super::*;
use crate::host_query_tests::test_directory::TestDirectory;

enum SessionRequest {
    LiveRead(Vec<u8>),
    Query(&'static str),
}

pub(super) struct ReadCase<'a> {
    operation: &'a OperationDeclarationV1,
    request: SessionRequest,
}

#[derive(Debug, PartialEq)]
pub(super) enum ReadEvidence {
    Json(serde_json::Value),
    Arrow {
        header: serde_json::Value,
        schema: SchemaRef,
        batches: Vec<RecordBatch>,
    },
}

fn arrow_evidence(frame: &[u8], query: bool) -> ReadEvidence {
    let (mut header, schema, batches) = decode_frame(frame);
    if query {
        header.as_object_mut().unwrap().remove("runId").unwrap();
        // Batch identifiers are scoped to the Run as well.
        for batch in header["batches"].as_array_mut().unwrap() {
            batch.as_object_mut().unwrap().remove("id").unwrap();
        }
    }
    ReadEvidence::Arrow {
        header,
        schema,
        batches,
    }
}

impl ReadCase<'_> {
    pub(super) fn read(
        &self,
        hosted: &HostedPlugin,
        session: &str,
    ) -> Result<ReadEvidence, String> {
        let job = match &self.request {
            SessionRequest::LiveRead(bytes) => hosted
                .submit_live_read(&self.operation.operation_key, session, bytes)
                .unwrap(),
            SessionRequest::Query(sql) => {
                hosted.submit_function_query(&self.operation.function_id, session, sql)
            }
        };
        let snapshot = hosted.wait_terminal(&job);
        if state(&snapshot) != JobState::Succeeded {
            assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
            let code = failure_code(&snapshot).expect("a refused read has a stable code");
            if let Some(reference) = snapshot.result {
                assert!(matches!(self.request, SessionRequest::Query(_)));
                assert_eq!(reference.encoded_bytes, 0, "a refused Query returned rows");
                assert!(reference.evidence_segment.is_some());
                hosted.workbench.discard_result(&job, reference).unwrap();
            }
            return Err(code);
        }
        Ok(match self.request {
            SessionRequest::Query(_) => {
                HostedWorker::claim_query(hosted, &job, |frame| Ok(arrow_evidence(&frame, true)))
                    .unwrap()
                    .frame
            }
            SessionRequest::LiveRead(_) => {
                claim(hosted, &job, |result| {
                    match serde_json::from_slice(&result.private_result) {
                        Ok(json) => ReadEvidence::Json(json),
                        Err(_) => arrow_evidence(&result.private_result, false),
                    }
                })
                .0
            }
        })
    }

    fn assert_changed(&self, hosted: &HostedPlugin, session: &str) {
        match self.read(hosted, session) {
            Ok(evidence) => panic!(
                "{} accepted the in-place change: {evidence:?}",
                self.operation.operation_key
            ),
            Err(code) => assert_eq!(
                code, "sourceChanged",
                "{} refused with an unexpected code",
                self.operation.operation_key
            ),
        }
    }

    fn assert_rename(&self, hosted: &HostedPlugin, session: &str, replace: impl FnOnce()) {
        let before = self.read(hosted, session).unwrap_or_else(|error| {
            panic!("{} baseline failed: {error}", self.operation.operation_key)
        });
        replace();
        if let Ok(actual) = self.read(hosted, session) {
            assert_eq!(
                actual, before,
                "{} returned different data after the rename",
                self.operation.operation_key
            );
        }
    }
}

pub(super) fn resolve_read_case<'a>(
    hosted: &HostedPlugin,
    session: &str,
    open: &OpenDocumentResultV1,
    declarations: &'a [OperationDeclarationV1],
    case: &OperationFixture,
) -> ReadCase<'a> {
    let operation = declarations
        .iter()
        .find(|operation| operation.operation_key == case.key)
        .unwrap();
    let input = case
        .request
        .as_ref()
        .expect("preflight checked request data");
    let request = match case.class {
        OperationClassV1::LiveRead => SessionRequest::LiveRead(
            serde_json::to_vec(&input.resolve_json(hosted, session, open, operation).body).unwrap(),
        ),
        OperationClassV1::EngineExecution => SessionRequest::Query(input.sql()),
        _ => unreachable!("revision checks use only source-reading operations"),
    };
    ReadCase { operation, request }
}

fn copy_fixture(parent: &Path, folder: &str, source: &Path) -> PathBuf {
    let directory = parent.join(folder);
    fs::create_dir(&directory).unwrap();
    let path = directory.join(source.file_name().unwrap());
    fs::copy(source, &path).unwrap();
    path.canonicalize().unwrap()
}

fn change_in_place(path: &Path) {
    let original = fs::metadata(path).unwrap();
    OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(&[0xff])
        .unwrap();
    let modified = fs::metadata(path).unwrap();
    assert_eq!(original.ino(), modified.ino());
    assert_eq!(original.len() + 1, modified.len());
}

fn replace_file(path: &Path, write: impl FnOnce(&mut File)) {
    let original = fs::metadata(path).unwrap();
    let mut replacement_name = path.file_name().unwrap().to_os_string();
    replacement_name.push(".replacement");
    let replacement = path.with_file_name(replacement_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&replacement)
        .unwrap();
    write(&mut file);
    drop(file);
    fs::rename(replacement, path).unwrap();
    assert_ne!(fs::metadata(path).unwrap().ino(), original.ino());
}

fn alternate_file(driver: &Driver, source: &str) -> Option<PathBuf> {
    std::iter::once(driver.source)
        .chain(
            driver
                .cases
                .iter()
                .filter_map(OperationFixture::file_fixture),
        )
        .find(|candidate| *candidate != source)
        .map(fixture)
}

#[test]
fn file_reads_refuse_in_place_changes_and_keep_the_opened_object_after_replacement() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in drivers_for(ConformanceCheck::SourceRevision, |plugin| {
        plugin.manifest.target_shape == InspectionTargetShapeV1::File
    }) {
        let cases = driver
            .cases
            .iter()
            .filter(|case| {
                matches!(
                    case.class,
                    OperationClassV1::LiveRead | OperationClassV1::EngineExecution
                )
            })
            .collect::<Vec<_>>();
        if cases.is_empty() {
            continue;
        }
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin.manifest.id);
        let directory = TestDirectory::new("conformance-file-revision");
        let hosted = HostedPlugin::start(plugin.manifest.id);
        for (index, case) in cases.into_iter().enumerate() {
            // Each operation is the first to observe the change on its Session.
            let source = case.file_fixture().unwrap_or(driver.source);
            let original = fixture(source);
            let changed = copy_fixture(directory.path(), &format!("changed-{index}"), &original);
            let (session, open) = open_file_fixture(&hosted, &driver, &changed);
            let read = resolve_read_case(&hosted, &session, &open, &declarations, case);
            change_in_place(&changed);
            read.assert_changed(&hosted, &session);
            assert!(hosted.release_file(&session).unwrap());

            let renamed = copy_fixture(directory.path(), &format!("renamed-{index}"), &original);
            let (session, open) = open_file_fixture(&hosted, &driver, &renamed);
            let read = resolve_read_case(&hosted, &session, &open, &declarations, case);
            read.assert_rename(&hosted, &session, || {
                replace_file(&renamed, |file| {
                    if let Some(alternate) = alternate_file(&driver, source) {
                        io::copy(&mut File::open(alternate).unwrap(), file).unwrap();
                    } else {
                        file.write_all(b"replacement object").unwrap();
                    }
                });
            });
            assert!(hosted.release_file(&session).unwrap());
        }
        assert!(hosted.connection.is_live());
    }
}

fn table_root(source: LocalSourceSelection<'_>) -> &Path {
    match source {
        LocalSourceSelection::TableRoot(root)
        | LocalSourceSelection::TableRootWithMetadata { root, .. } => root,
        LocalSourceSelection::StandaloneFile(_) => panic!("table member requires a directory"),
    }
}

fn copy_table(source: &Path, target: &Path) {
    fs::create_dir(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let destination = target.join(entry.file_name());
        if kind.is_dir() {
            copy_table(&entry.path(), &destination);
        } else {
            assert!(
                kind.is_file(),
                "fixture contains only ordinary directories and files"
            );
            fs::copy(entry.path(), destination).unwrap();
        }
    }
}

fn with_mutable_table(
    case: &OperationFixture,
    primary: LocalSourceSelection<'_>,
    exercise: impl FnOnce(LocalSourceSelection<'_>),
) {
    case.with_source(primary, |source| {
        let root = table_root(source).canonicalize().unwrap();
        if matches!(case.companion, Some(CompanionFixture::Table(_))) {
            // A writer has already created a disposable table. Its metadata
            // can reference the generated root, so keep it at its own path.
            let temp = std::env::temp_dir().canonicalize().unwrap();
            let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .canonicalize()
                .unwrap();
            assert!(root.starts_with(temp) && !root.starts_with(repo));
            exercise(source);
            return;
        }
        let directory = TestDirectory::new("conformance-table-revision");
        let copy = directory.path().join(root.file_name().unwrap());
        copy_table(&root, &copy);
        match source {
            LocalSourceSelection::TableRootWithMetadata { metadata, .. } => {
                let relative = metadata
                    .canonicalize()
                    .unwrap()
                    .strip_prefix(&root)
                    .unwrap()
                    .to_owned();
                exercise(LocalSourceSelection::TableRootWithMetadata {
                    root: &copy,
                    metadata: &copy.join(relative),
                });
            }
            _ => exercise(LocalSourceSelection::TableRoot(&copy)),
        }
    });
}

fn mutable_member(root: &Path, relative: &Path) -> PathBuf {
    assert!(!relative.as_os_str().is_empty());
    assert!(
        relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
    );
    let root = root.canonicalize().unwrap();
    let member = root.join(relative);
    let metadata = fs::symlink_metadata(&member)
        .unwrap_or_else(|error| panic!("fixture member {}: {error}", member.display()));
    assert!(
        metadata.is_file() && metadata.nlink() == 1,
        "fixture member belongs only to this test"
    );
    assert_eq!(
        member,
        member.canonicalize().unwrap(),
        "held member stays inside its fixture"
    );
    member
}

pub(super) fn write_smaller_parquet(original: &Path, replacement: &mut File) {
    // A reader that reopens the name must encounter valid data with a
    // different population. A malformed sentinel would hide that error.
    let input = ParquetRecordBatchReaderBuilder::try_new(File::open(original).unwrap()).unwrap();
    let original_rows = input.metadata().file_metadata().num_rows();
    assert!(original_rows > 0, "revision fixture has data rows");
    let mut writer = ArrowWriter::try_new(replacement, input.schema().clone(), None).unwrap();
    if original_rows > 1 {
        let first = input
            .with_batch_size(1)
            .build()
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        writer.write(&first).unwrap();
    }
    let written = writer.close().unwrap();
    assert!(written.file_metadata().num_rows() < original_rows);
}

#[test]
fn table_reads_check_in_place_changes_and_replaced_members() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in drivers_for(ConformanceCheck::SourceRevision, |plugin| {
        plugin.manifest.target_shape == InspectionTargetShapeV1::Directory
    }) {
        let cases = driver
            .cases
            .iter()
            .filter(|case| {
                matches!(
                    case.class,
                    OperationClassV1::LiveRead | OperationClassV1::EngineExecution
                )
            })
            .map(|case| {
                let revision = case.table_revision.unwrap_or_else(|| {
                    panic!(
                        "{} must identify the held fixture member read by the case",
                        case.key
                    )
                });
                (case, revision)
            })
            .collect::<Vec<_>>();
        with_primary_source(plugin, &driver, |primary| {
            let hosted = HostedPlugin::start(plugin.manifest.id);
            for (case, revision) in cases {
                for rename in [false, true] {
                    with_mutable_table(case, primary, |source| {
                        let (session, open) =
                            open_fixture(&hosted, &driver, "conformance-member", source);
                        let relative = match revision.member {
                            RevisionMember::Path(path) => PathBuf::from(path),
                            RevisionMember::Resolve(resolve) => resolve(&hosted, &session, &open),
                        };
                        let path = mutable_member(table_root(source), &relative);
                        let read = resolve_read_case(&hosted, &session, &open, &declarations, case);
                        if rename {
                            read.assert_rename(&hosted, &session, || {
                                replace_file(&path, |file| {
                                    (revision.write_replacement)(&path, file)
                                });
                            });
                        } else {
                            change_in_place(&path);
                            read.assert_changed(&hosted, &session);
                        }
                        assert!(hosted.release_file(&session).unwrap());
                    });
                }
            }
            assert!(hosted.connection.is_live());
        });
    }
}

#[cfg(feature = "plugin-csv")]
mod violation {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::OwnerReference;
    use prisena_format_worker_runtime::{
        AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    };
    use std::sync::{Arc, Mutex};

    struct ReplayingPreview {
        inner: Arc<dyn FormatWorkerAdapter>,
        captured: Mutex<Option<Vec<u8>>>,
    }

    impl FormatWorkerAdapter for ReplayingPreview {
        fn execute(
            &self,
            job: AdapterJob,
            context: JobExecutionContext,
        ) -> Result<AdapterResult, AdapterFailure> {
            if job.operation_key != "csv.preview.v1" {
                return self.inner.execute(job, context);
            }
            if let Some(bytes) = self.captured.lock().unwrap().clone() {
                return Ok(AdapterResult {
                    private_result: bytes.into(),
                    published_session_id: None,
                    query_run: None,
                    generation_result: None,
                });
            }
            let result = self.inner.execute(job, context)?;
            *self.captured.lock().unwrap() = Some(result.private_result.as_slice().to_vec());
            Ok(result)
        }

        fn release_session(&self, session: &str) {
            self.inner.release_session(session);
        }

        fn release_owner(&self, owner: &OwnerReference) {
            self.inner.release_owner(owner);
        }
    }

    #[test]
    #[should_panic(expected = "csv.preview.v1 accepted the in-place change")]
    fn a_worker_that_replays_rows_after_mutation_fails_conformance() {
        let PreparedDriver {
            plugin,
            driver,
            declarations,
        } = prepare_drivers(|plugin| plugin.manifest.id == "csv")
            .pop()
            .unwrap();
        let directory = TestDirectory::new("conformance-replayed-preview");
        let source = copy_fixture(directory.path(), "source", &fixture(driver.source));
        let assembly = crate::ServedPlugin::Declared(plugin)
            .assemble(&native_platform())
            .unwrap();
        let adapter = Arc::new(ReplayingPreview {
            inner: assembly.runtime_adapter(),
            captured: Mutex::new(None),
        });
        let hosted = HostedPlugin::serve_runtime_adapter(
            "csv",
            plugin.manifest.provider_id(),
            assembly,
            None,
            adapter,
        );
        let (session, open) = open_file_fixture(&hosted, &driver, &source);
        let case = driver
            .cases
            .iter()
            .find(|case| case.key == "csv.preview.v1")
            .unwrap();
        let read = resolve_read_case(&hosted, &session, &open, &declarations, case);
        read.read(&hosted, &session).unwrap();
        change_in_place(&source);
        read.assert_changed(&hosted, &session);
    }
}
