//! File revision properties shared by live reads and engine execution.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use prisena_format_plugin_contract::InspectionTargetShapeV1;

use super::*;
use crate::host_query_tests::test_directory::TestDirectory;

enum SessionRequest {
    LiveRead(Vec<u8>),
    Query(&'static str),
}

struct ReadCase<'a> {
    operation: &'a OperationDeclarationV1,
    request: SessionRequest,
}

#[derive(Debug, PartialEq)]
enum ReadEvidence {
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
    fn read(&self, hosted: &HostedPlugin, session: &str) -> Result<ReadEvidence, String> {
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
}

fn resolve_read_case<'a>(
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
        _ => unreachable!("file revision checks use only source-reading operations"),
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

fn replace_file(path: &Path, driver: &Driver, source: &str) {
    let original = fs::metadata(path).unwrap();
    let mut replacement_name = path.file_name().unwrap().to_os_string();
    replacement_name.push(".replacement");
    let replacement = path.with_file_name(replacement_name);
    let alternate = std::iter::once(driver.source)
        .chain(
            driver
                .cases
                .iter()
                .filter_map(OperationFixture::file_fixture),
        )
        .find(|candidate| *candidate != source);
    if let Some(alternate) = alternate {
        fs::copy(fixture(alternate), &replacement).unwrap();
    } else {
        fs::write(&replacement, b"replacement object").unwrap();
    }
    fs::rename(replacement, path).unwrap();
    assert_ne!(fs::metadata(path).unwrap().ino(), original.ino());
}

#[test]
fn file_reads_refuse_in_place_changes_and_keep_the_opened_object_after_replacement() {
    for PreparedDriver {
        plugin,
        driver,
        declarations,
    } in prepare_drivers(|plugin| plugin.manifest.target_shape == InspectionTargetShapeV1::File)
    {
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
            let before = read.read(&hosted, &session).unwrap_or_else(|error| {
                panic!("{} baseline failed: {error}", read.operation.operation_key)
            });
            replace_file(&renamed, &driver, source);
            if let Ok(actual) = read.read(&hosted, &session) {
                assert_eq!(
                    actual, before,
                    "{} returned different data after the rename",
                    read.operation.operation_key
                );
            }
            assert!(hosted.release_file(&session).unwrap());
        }
        assert!(hosted.connection.is_live());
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
