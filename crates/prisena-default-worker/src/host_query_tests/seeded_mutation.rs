//! Seeded robustness checks through the same Host, Worker and Session routes.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::cancellation::PausingAdapter;
use super::file_revision::{ReadCase, resolve_read_case};
use super::session_ownership::{release_session, wait_for_release};
use super::*;
use crate::host_query_tests::test_directory::TestDirectory;

const DEFAULT_CASES: u64 = 256;
const CASE_TIMEOUT: Duration = Duration::from_secs(20);
const CHILD_PLUGIN: &str = "PRISENA_MUTATION_CHILD_PLUGIN";
const CHILD_DIRECTORY: &str = "PRISENA_MUTATION_CHILD_DIRECTORY";
const PROGRESS_FILE: &str = "seed-progress";
const COMPLETE: &str = "complete";
static RUST_PANICS: AtomicUsize = AtomicUsize::new(0);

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
        !matches!(
            code,
            "adapterPanic" | "executionTimeout" | "workerSessionLimit"
        ),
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
        .attachment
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
    id: &str,
    input: &Path,
) -> bool {
    let selected_path = input.canonicalize().unwrap();
    let job = submit_open_with_one_slot(
        hosted,
        driver,
        id,
        LocalSourceSelection::StandaloneFile(input),
    );
    let binding = hosted
        .workbench
        .job_worker(&job)
        .expect("the accepted Open's Worker epoch");
    let accepted = match hosted.claim(&job, |result| {
        decode_fixture_open_for_source(&result.private_result, &selected_path)
    }) {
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
            assert!(hosted.workbench.close_opening(id).unwrap());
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

fn write_progress(directory: &Path, progress: &str) {
    let next = directory.join("seed-progress.next");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&next)
        .unwrap();
    file.write_all(progress.as_bytes()).unwrap();
    drop(file);
    fs::rename(next, directory.join(PROGRESS_FILE)).unwrap();
}

fn run_corpus(prepared: PreparedDriver, cases: u64, directory: &Path) {
    let PreparedDriver {
        plugin,
        driver,
        declarations,
    } = prepared;
    let trace = std::env::var_os("PRISENA_MUTATION_TRACE").is_some();
    let (hosted, adapter) = PausingAdapter::start(plugin);
    let sources = std::iter::once(driver.source)
        .chain(
            driver
                .cases
                .iter()
                .filter_map(OperationFixture::file_fixture),
        )
        .collect::<BTreeSet<_>>();
    // Resolve each request on its successful original fixture. Replay all
    // Session operations on every accepted mutant, including companion files.
    let operations = sources
        .iter()
        .copied()
        .flat_map(|source| replay_operations(&hosted, &adapter, &driver, &declarations, source))
        .collect::<Vec<_>>();
    let inputs = directory.join("inputs");
    fs::create_dir(&inputs).unwrap();
    for (fixture_index, source) in sources.into_iter().enumerate() {
        let original = fixture(source);
        let bytes = fs::read(&original).unwrap();
        assert!(!bytes.is_empty(), "baseline fixture {source}");
        let mut accepted = 0;
        for seed in 0..cases {
            let mut mutant = bytes.clone();
            let kind = mutate(&mut mutant, seed);
            let progress = format!("{source} seed {seed} ({kind})");
            write_progress(directory, &progress);
            if trace {
                eprintln!("{} {progress}", plugin.manifest.id);
            }
            let input = inputs.join(original.file_name().unwrap());
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&input)
                .unwrap();
            file.write_all(&mutant).unwrap();
            drop(file);
            let panics = RUST_PANICS.load(Ordering::Relaxed);
            let id = format!("conformance-mutant-{fixture_index}-{seed}");
            accepted += u64::from(exercise_mutant(
                &hosted,
                &adapter,
                &driver,
                &operations,
                &id,
                &input,
            ));
            assert_eq!(
                RUST_PANICS.load(Ordering::Relaxed),
                panics,
                "{progress} panicked inside the Worker"
            );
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
    write_progress(directory, "final valid Open after releasing all mutants");
    assert!(exercise_mutant(
        &hosted,
        &adapter,
        &driver,
        &[],
        "conformance-recovery",
        &fixture(driver.source)
    ));
    drop(hosted);
}

#[test]
#[ignore = "the seeded corpus parent runs this case in an isolated process"]
fn seeded_mutation_child() {
    let Ok(plugin_id) = std::env::var(CHILD_PLUGIN) else {
        return;
    };
    let directory = PathBuf::from(std::env::var_os(CHILD_DIRECTORY).unwrap())
        .canonicalize()
        .unwrap();
    assert!(directory.starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert!(
        directory
            .file_name()
            .unwrap()
            .as_encoded_bytes()
            .starts_with(b"prisena-conformance-mutations-")
    );
    let original_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        RUST_PANICS.fetch_add(1, Ordering::Relaxed);
        original_hook(panic);
    }));
    let cases = std::env::var("PRISENA_MUTATION_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_CASES);
    let mut selected = prepare_drivers(|plugin| {
        plugin.manifest.id == plugin_id
            && plugin.manifest.target_shape == InspectionTargetShapeV1::File
    });
    assert_eq!(selected.len(), 1, "{plugin_id}");
    run_corpus(selected.pop().unwrap(), cases, &directory);
    assert_eq!(
        RUST_PANICS.load(Ordering::Relaxed),
        0,
        "{plugin_id} panicked"
    );
    write_progress(&directory, COMPLETE);
}

struct MutationChild(Child);

impl Drop for MutationChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn supervise_corpus(plugin: &str) -> Result<(), String> {
    // The parent owns the directory, so even a killed child leaves no
    // fixture or native Session behind.
    let directory = TestDirectory::new("conformance-mutations");
    let (_, module) = module_path!().split_once("::").unwrap();
    let name = format!("{module}::seeded_mutation_child");
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut child = MutationChild(
        Command::new(executable)
            .args([
                "--ignored",
                "--exact",
                &name,
                "--test-threads=1",
                "--nocapture",
            ])
            .env(CHILD_PLUGIN, plugin)
            .env(CHILD_DIRECTORY, directory.path())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?,
    );
    let progress = directory.path().join(PROGRESS_FILE);
    let mut latest = String::from("before the first seed");
    let mut deadline = Instant::now() + CASE_TIMEOUT;
    loop {
        match fs::read_to_string(&progress) {
            Ok(current) if current != latest => {
                latest = current;
                deadline = Instant::now() + CASE_TIMEOUT;
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        if let Some(status) = child.0.try_wait().map_err(|error| error.to_string())? {
            let last = fs::read_to_string(&progress).unwrap_or(latest);
            return if status.success() && last == COMPLETE {
                Ok(())
            } else {
                Err(format!("exited with {status} at {last}"))
            };
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "did not finish within {CASE_TIMEOUT:?} at {latest}"
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn file_plugins_return_values_or_refusals_for_seeded_mutations() {
    for prepared in drivers_for(ConformanceCheck::SeededMutations, |plugin| {
        plugin.manifest.target_shape == InspectionTargetShapeV1::File
    }) {
        let plugin = prepared.plugin.manifest.id;
        supervise_corpus(plugin).unwrap_or_else(|error| panic!("{plugin}: {error}"));
    }
}
