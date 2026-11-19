//! Seeded robustness checks through the same Host, Worker and Session routes.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{RecvTimeoutError, SyncSender, sync_channel};

use super::cancellation::PausingAdapter;
use super::file_revision::{ReadCase, resolve_read_case};
use super::session_ownership::{release_session, wait_for_release};
use super::*;
use crate::host_query_tests::test_directory::TestDirectory;

const DEFAULT_CASES: u64 = 256;
const CASE_TIMEOUT: Duration = Duration::from_secs(20);

fn mutate(bytes: &mut Vec<u8>, seed: u64) -> &'static str {
    // One SplitMix64 word keeps the mutation reproducible from the seed
    // and fixture bytes, independent of iteration order or process state.
    let word = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let word = word ^ (word >> 31);
    let at = (word % bytes.len() as u64) as usize;
    let bit = 1 << ((word >> 56) & 7);
    match seed % 4 {
        0 => {
            bytes.extend_from_slice(&word.to_le_bytes());
            "append"
        }
        1 => {
            bytes[at] ^= bit;
            "bit flip"
        }
        2 => {
            bytes.truncate(at);
            "truncate"
        }
        _ => {
            let end = (at + 1 + ((word >> 40) as usize & 31)).min(bytes.len());
            for byte in &mut bytes[at..end] {
                *byte ^= bit;
            }
            "flip range"
        }
    }
}

enum Replay<'a> {
    Projection(&'static str, PrivateFormatPayload),
    Read(&'static str, ReadCase<'a>),
}

impl Replay<'_> {
    fn exercise(&self, hosted: &HostedPlugin, session: &str) {
        match self {
            Self::Projection(key, input) => {
                match hosted
                    .workbench
                    .project_retained(key, session, input.clone())
                {
                    Ok(payload) => {
                        serde_json::from_slice::<serde_json::Value>(payload.as_bytes()).unwrap();
                    }
                    Err(error) => {
                        let failure = error.operation_failure.unwrap_or_else(|| {
                            panic!(
                                "{key} did not return an operation refusal: {:?}",
                                error.code
                            )
                        });
                        assert_regular_refusal(key, &failure.code);
                    }
                }
            }
            Self::Read(key, operation) => {
                if let Err(code) = operation.read(hosted, session) {
                    assert_regular_refusal(key, &code);
                }
            }
        }
    }
}

fn assert_regular_refusal(operation: &str, code: &str) {
    assert!(
        !matches!(code, "adapterPanic" | "executionTimeout"),
        "{operation} returned {code}"
    );
}

fn replay_operations<'a>(
    hosted: &HostedPlugin,
    adapter: &PausingAdapter,
    driver: &Driver,
    declarations: &'a [OperationDeclarationV1],
    source: &'static str,
) -> Vec<Replay<'a>> {
    let (session, open) = open_file_fixture(hosted, driver, &fixture(source));
    let binding = hosted
        .workbench
        .session_presentation(&session)
        .unwrap()
        .worker;
    let operations = driver
        .cases
        .iter()
        .filter(|case| case.file_fixture().unwrap_or(driver.source) == source)
        .filter_map(|case| {
            match case.class {
                OperationClassV1::RetainedProjection => {
                    let declaration = declarations
                        .iter()
                        .find(|op| op.operation_key == case.key)
                        .unwrap();
                    let input = case.request.as_ref().unwrap().resolve_json(
                        hosted,
                        &session,
                        &open,
                        declaration,
                    );
                    let payload =
                        PrivateFormatPayload::new(serde_json::to_vec(&input.body).unwrap())
                            .unwrap();
                    Some(Replay::Projection(case.key, payload))
                }
                OperationClassV1::LiveRead | OperationClassV1::EngineExecution => {
                    Some(Replay::Read(
                        case.key,
                        resolve_read_case(hosted, &session, &open, declarations, case),
                    ))
                }
                // Generation accepts an output destination, not a Session.
                OperationClassV1::Generation => None,
                _ => unreachable!("the driver supplies Open and recognition separately"),
            }
        })
        .collect();
    let released = release_session(hosted, adapter, &session, open.overview.session_id);
    wait_for_release(released, driver.open);
    hosted.workbench.forget_settled_jobs(&binding).unwrap();
    operations
}

fn exercise_mutant(
    hosted: &HostedPlugin,
    adapter: &PausingAdapter,
    driver: &Driver,
    operations: &[Replay<'_>],
    input: &Path,
) -> bool {
    let id = "conformance-mutant";
    let job = submit_fixture_open(
        hosted,
        driver,
        id,
        LocalSourceSelection::StandaloneFile(input),
    );
    let binding = hosted
        .workbench
        .job_worker(&job)
        .expect("the accepted Open's Worker epoch");
    let accepted = match hosted.claim(&job, |result| decode_fixture_open(&result.private_result)) {
        Ok(result) => {
            let session = result.receipt.attachment.unwrap().session_handle;
            for operation in operations {
                operation.exercise(hosted, &session);
            }
            let released = release_session(
                hosted,
                adapter,
                &session,
                result.payload.overview.session_id,
            );
            wait_for_release(released, driver.open);
            true
        }
        Err(HarnessError::Terminal { snapshot, .. }) => {
            assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
            assert!(snapshot.result.is_none(), "{snapshot:?}");
            let code = failure_code(&snapshot).expect("a refused Open has a code");
            assert_regular_refusal(driver.open, &code);
            hosted.workbench.close_pending_opening(id).unwrap();
            false
        }
        Err(error) => panic!("{} did not complete its Open: {error:?}", driver.open),
    };
    hosted.workbench.forget_settled_jobs(&binding).unwrap();
    let ownership = hosted.workbench.ownership_snapshot();
    assert_eq!(ownership.jobs, 0);
    assert_eq!(ownership.sessions, 0);
    assert!(hosted.connection.is_live());
    accepted
}

#[derive(Clone, Copy, Debug)]
struct MutationProgress {
    source: &'static str,
    seed: u64,
    kind: &'static str,
}

fn run_corpus(prepared: PreparedDriver, cases: u64, progress: SyncSender<MutationProgress>) {
    let PreparedDriver {
        plugin,
        driver,
        declarations,
    } = prepared;
    let trace = std::env::var_os("PRISENA_MUTATION_TRACE").is_some();
    let directory = TestDirectory::new("conformance-mutations");
    let (hosted, adapter) = PausingAdapter::start(plugin);
    let sources = std::iter::once(driver.source)
        .chain(
            driver
                .cases
                .iter()
                .filter_map(OperationFixture::file_fixture),
        )
        .collect::<BTreeSet<_>>();
    for source in sources {
        // Requests needing retained evidence are resolved on this original
        // fixture. A mutation may remove that evidence. The same request then
        // exercises the mutant's actual success or refusal on its own Session.
        let operations = replay_operations(&hosted, &adapter, &driver, &declarations, source);
        let original = fixture(source);
        let bytes = fs::read(&original).unwrap();
        assert!(!bytes.is_empty(), "baseline fixture {source}");
        let mut accepted = 0;
        for seed in 0..cases {
            let mut mutant = bytes.clone();
            let kind = mutate(&mut mutant, seed);
            let start = MutationProgress { source, seed, kind };
            if trace {
                eprintln!(
                    "{} {} seed {} ({})",
                    plugin.manifest.id, start.source, start.seed, start.kind
                );
            }
            progress.send(start).unwrap();
            let input = directory.path().join(original.file_name().unwrap());
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&input)
                .unwrap();
            file.write_all(&mutant).unwrap();
            drop(file);
            accepted += u64::from(exercise_mutant(
                &hosted,
                &adapter,
                &driver,
                &operations,
                &input,
            ));
            fs::remove_file(input).unwrap();
        }
        if cases >= DEFAULT_CASES {
            assert!(accepted > 0, "{source} never exercised the post-Open cases");
        }
        eprintln!(
            "{} {source}: {cases} seeds, {accepted} Opened, {} Session operations per accepted Open",
            plugin.manifest.id,
            operations.len()
        );
    }
    drop(hosted);
}

#[test]
fn file_plugins_return_values_or_refusals_for_seeded_mutations() {
    let cases = std::env::var("PRISENA_MUTATION_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    for prepared in
        prepare_drivers(|plugin| plugin.manifest.target_shape == InspectionTargetShapeV1::File)
    {
        let plugin = prepared.plugin.manifest.id;
        // Keep the capacity lock on the watchdog thread. A stuck adapter must
        // not strand other native tests waiting on the same lock.
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = lock_duckdb_capacity(plugin);
        let (progress, observe) = sync_channel(0);
        let test = std::thread::spawn(move || run_corpus(prepared, cases, progress));
        let mut latest = None;
        loop {
            match observe.recv_timeout(CASE_TIMEOUT) {
                Ok(seed) => latest = Some(seed),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    panic!("{plugin} did not finish within {CASE_TIMEOUT:?}: {latest:?}");
                }
            }
        }
        assert!(test.join().is_ok(), "{plugin} failed in {latest:?}");
    }
}
