use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

const HOLD: &str = "/* prisena-test:hold */ SELECT 1";

struct Artifacts {
    cli: PathBuf,
    worker: PathBuf,
    fixture: PathBuf,
}

impl Artifacts {
    fn paired() -> Self {
        let test_binary = std::env::current_exe().unwrap();
        let profile = test_binary.parent().and_then(Path::parent).unwrap();
        let cli = std::env::var_os("PRISENA_PLUGIN_CLI")
            .map(PathBuf::from)
            .unwrap_or_else(|| profile.join("prisena-plugin"));
        let worker = std::env::var_os("PRISENA_SMOKE_WORKER")
            .map(PathBuf::from)
            .unwrap_or_else(|| profile.join("prisena-default-worker"));
        assert!(
            cli.is_file() && worker.is_file(),
            "build the CLI and the csv-development Worker first"
        );
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/prisena-demo.parquet")
            .canonicalize()
            .unwrap();
        Self {
            cli,
            worker,
            fixture,
        }
    }

    fn command(&self, path: &Path, worker: &Path) -> Command {
        let mut command = Command::new(&self.cli);
        command
            .arg("open")
            .arg(path)
            .arg("--worker")
            .arg(worker)
            .arg("--json")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    fn invoke(&self, args: &[&str], status: i32) -> Value {
        report(
            self.command(&self.fixture, &self.worker)
                .args(args)
                .output()
                .unwrap(),
            status,
        )
    }
}

fn report(output: Output, status: i32) -> Value {
    assert_eq!(
        output.status.code(),
        Some(status),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(output.stdout.len() <= super::payload::OUTPUT_BYTES + 1);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schemaVersion"], "prisena-plugin-cli-v1");
    report
}

#[test]
#[ignore = "requires a built prisena-plugin and parquet-development Worker"]
fn cli_native_session_and_failure_evidence() {
    let artifacts = Artifacts::paired();
    let original = std::fs::read(&artifacts.fixture).unwrap();
    let success = artifacts.invoke(
        &[
            "--page",
            "parquet.row-groups",
            r#"{"offset":0,"limit":1}"#,
            "--rows",
            "parquet.preview.v1",
            r#"{"scope":{"kind":"file"}}"#,
            "0",
            "3",
            "--sql",
            "SELECT COUNT(*) AS n FROM data",
        ],
        0,
    );
    assert_eq!(success["outcome"], "succeeded");
    let steps = success["steps"].as_array().unwrap();
    assert_eq!(
        steps
            .iter()
            .map(|step| step["kind"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["open", "page", "rows", "query"]
    );
    assert!(steps[0]["jobId"].is_string() && steps[1]["jobId"].is_null());
    assert_eq!(steps[2]["result"]["retainedRows"], 3);
    assert_eq!(
        steps[3]["result"]["sample"]["rows"],
        serde_json::json!([["6000"]])
    );
    assert!(steps[3]["result"]["evidenceBytes"].as_u64().unwrap() > 0);
    assert_eq!(
        success["worker"]["epochReference"],
        success["session"]["worker"]["epochReference"]
    );

    let projection = artifacts.invoke(&["--page", "parquet.schema", r#"{"offset":0}"#], 1);
    let failure = &projection["failure"];
    assert_eq!(failure["stage"], "projection");
    assert_eq!(failure["code"], "privateSchemaMismatch");
    assert!(failure["jobId"].is_null());
    assert_log(failure, "parquet.schema.v1");

    let refused = artifacts.invoke(&["--sql", "DROP TABLE data"], 1);
    assert_eq!(refused["failure"]["stage"], "query");
    assert_eq!(refused["failure"]["code"], "queryPlanningFailed");
    assert!(refused["failure"]["jobId"].is_string());
    assert_eq!(std::fs::read(&artifacts.fixture).unwrap(), original);

    let scratch = tempfile::tempdir().unwrap();
    let bad = scratch.path().join("truncated.parquet");
    std::fs::write(&bad, b"PAR1").unwrap();
    for detail in [true, false] {
        let mut command = artifacts.command(&bad, &artifacts.worker);
        command.args(["--plugin", "parquet"]);
        if detail {
            command.arg("--developer-detail");
        }
        let refused = report(command.output().unwrap(), 1);
        let failure = &refused["failure"];
        assert_eq!(failure["code"], "parquetCaptureFailed");
        assert_eq!(failure.get("developerDetail").is_some(), detail);
        assert_eq!(
            failure["workerLog"]["epochReference"],
            refused["worker"]["epochReference"]
        );
        assert_log(failure, "parquet.open.v1");
    }
    let missing = report(
        artifacts
            .command(&artifacts.fixture, &scratch.path().join("unbuilt"))
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(missing["failure"]["code"], "missingWorkerArtifact");
    let unselected = artifacts.invoke(&["--plugin", "avro"], 1);
    assert_eq!(unselected["failure"]["code"], "selectionMismatch");
    let shape = report(
        artifacts
            .command(scratch.path(), &artifacts.worker)
            .args(["--plugin", "parquet"])
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(shape["failure"]["subject"], "source-shape");
    let link = scratch.path().join("linked.parquet");
    std::os::unix::fs::symlink(&artifacts.fixture, &link).unwrap();
    let rejected = report(
        artifacts
            .command(&link, &artifacts.worker)
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(rejected["failure"]["code"], "invalidAuthority");
    assert_eq!(rejected["failure"]["stage"], "selection");
}

fn assert_log(failure: &Value, operation: &str) {
    assert!(failure["origin"].is_string());
    assert!(
        failure["workerLog"]["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| {
                row["operation"] == operation
                    && row["code"] == failure["code"]
                    && row["origin"] == failure["origin"]
                    && row["jobId"] == failure["jobId"]
            })
    );
}

#[test]
#[ignore = "requires paired CLI and CSV development Worker"]
fn cli_native_reports_csv_step_timing_and_failed_open() {
    let artifacts = Artifacts::paired();
    let fixture = artifacts.fixture.with_file_name("csv-standard-v1.csv");
    let options = [
        "--plugin",
        "csv",
        "--page",
        "csv.schema",
        "{}",
        "--rows",
        "csv.preview",
        "{}",
        "0",
        "2",
    ];
    let success = report(
        artifacts
            .command(&fixture, &artifacts.worker)
            .args(options)
            .output()
            .unwrap(),
        0,
    );
    let steps = success["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    for (step, kind) in steps.iter().zip(["open", "page", "rows"]) {
        assert_eq!(step["kind"], kind);
        assert!(step["wallMicros"].is_u64());
        assert!(
            step["encodedResultBytes"]
                .as_u64()
                .is_some_and(|bytes| bytes > 0)
        );
    }
    for phase in ["openSourceMicros", "openReadMicros", "openDocumentMicros"] {
        assert!(
            steps[0]["workerTiming"][phase].is_u64(),
            "{phase}: {}",
            steps[0]["workerTiming"]
        );
    }
    assert!(steps[1].get("workerTiming").is_none());

    let output = Command::new(&artifacts.cli)
        .arg("open")
        .arg(&fixture)
        .arg("--worker")
        .arg(&artifacts.worker)
        .args(options)
        .arg("--timeline")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = std::str::from_utf8(&output.stdout).unwrap();
    assert_eq!(
        text.lines()
            .filter(|line| !line.starts_with(' '))
            .map(|line| line.split_whitespace().next().unwrap())
            .collect::<Vec<_>>(),
        ["open", "page", "rows"]
    );
    assert!(text.contains("\n  open source ") && text.contains("\n  open document "));
    assert!(!text.contains("csv-standard-v1.csv"));

    let scratch = tempfile::tempdir().unwrap();
    let duplicate = scratch.path().join("duplicate-header.csv");
    std::fs::write(&duplicate, b"name,name\nAda,Lovelace\n").unwrap();
    let failure = report(
        artifacts
            .command(&duplicate, &artifacts.worker)
            .args(["--plugin", "csv"])
            .output()
            .unwrap(),
        1,
    );
    let failure = &failure["failure"];
    assert_eq!(failure["code"], "csvContractViolation");
    assert_eq!(failure["stage"], "open");
    assert!(failure["wallMicros"].is_u64());
    assert!(failure["workerTiming"]["openSourceMicros"].is_u64());
    assert!(failure["workerTiming"].get("openDocumentMicros").is_none());
    assert!(failure.get("encodedResultBytes").is_none());

    let refused = report(
        artifacts
            .command(&fixture, &artifacts.worker)
            .args(["--plugin", "avro"])
            .output()
            .unwrap(),
        1,
    );
    let failure = &refused["failure"];
    assert_eq!(failure["stage"], "selection");
    assert_eq!(failure["code"], "selectionMismatch");
    assert!(failure["wallMicros"].is_u64());
    assert!(failure.get("workerTiming").is_none());
}

#[test]
#[ignore = "requires paired CLI and Parquet development Worker with test controls"]
fn cli_native_inherits_only_the_explicit_stderr_descriptor() {
    let artifacts = Artifacts::paired();
    let stderr = tempfile::NamedTempFile::new().unwrap();
    let caller = stderr.path().canonicalize().unwrap();
    for inherit in [false, true] {
        let mut command = artifacts.command(&artifacts.fixture, &artifacts.worker);
        command
            .args(["--sql", HOLD, "--timeout-ms", "2500"])
            .stderr(stderr.reopen().unwrap());
        if inherit {
            command.arg("--inherit-stderr");
        }
        let child = command.spawn().unwrap();
        let (worker, scratch) =
            spawned_worker(&child.id().to_string()).expect("observe this CLI's Worker");
        let files = Command::new("/usr/sbin/lsof")
            .args(["-a", "-p", &worker, "-d", "0,1,2", "-Ffn"])
            .output()
            .unwrap();
        let value = report(child.wait_with_output().unwrap(), 124);
        assert_eq!(value["failure"]["stage"], "query");
        assert!(
            value["failure"]["workerLog"]["records"]
                .as_array()
                .unwrap()
                .iter()
                .any(|record| record["kind"] == "confined")
        );
        assert!(!scratch.exists());

        assert!(files.status.success());
        let lines = String::from_utf8_lossy(&files.stdout);
        let expected_stderr = if inherit {
            caller.as_path()
        } else {
            Path::new("/dev/null")
        };
        for (fd, path) in [
            (0, Path::new("/dev/null")),
            (1, Path::new("/dev/null")),
            (2, expected_stderr),
        ] {
            let fd = format!("f{fd}");
            let name = format!("n{}", path.display());
            assert!(
                lines
                    .lines()
                    .zip(lines.lines().skip(1))
                    .any(|(field, target)| field == fd && target == name),
                "{lines}"
            );
        }
    }
}

#[test]
#[ignore = "requires paired CLI and Parquet development Worker"]
fn cli_native_refuses_read_only_stderr_with_an_operation_exit_status() {
    let artifacts = Artifacts::paired();
    let stderr = tempfile::NamedTempFile::new().unwrap();
    let rejected = report(
        artifacts
            .command(&artifacts.fixture, &artifacts.worker)
            .arg("--inherit-stderr")
            .stderr(std::fs::File::open(stderr.path()).unwrap())
            .output()
            .unwrap(),
        1,
    );
    assert_eq!(rejected["failure"]["stage"], "startup");
    assert_eq!(rejected["failure"]["code"], "workerLaunchFailed");
    assert_eq!(rejected["failure"]["subject"], "worker-stderr");
    let text_status = Command::new(&artifacts.cli)
        .arg("open")
        .arg(&artifacts.fixture)
        .arg("--worker")
        .arg(&artifacts.worker)
        .arg("--inherit-stderr")
        .stderr(std::fs::File::open(stderr.path()).unwrap())
        .status()
        .unwrap();
    assert_eq!(text_status.code(), Some(1));
}

#[test]
#[ignore = "requires a built prisena-plugin and parquet-development Worker with test controls"]
fn cli_native_deadline_interrupt_and_worker_loss_reap_the_attempt() {
    let artifacts = Artifacts::paired();
    for (signal, timeout, status, code) in [
        (None, "2500", 124, "deadlineExceeded"),
        (Some("INT"), "15000", 130, "interrupted"),
        (Some("KILL"), "15000", 1, "workerEpochFailed"),
    ] {
        let child = artifacts
            .command(&artifacts.fixture, &artifacts.worker)
            .args(["--sql", HOLD, "--timeout-ms", timeout])
            .spawn()
            .unwrap();
        let owner = child.id().to_string();
        let observation = spawned_worker(&owner);
        let delivered = if let (Some(signal), Some((worker, _))) = (signal, &observation) {
            // The held statement stays pending. The report must name the
            // accepted Query Job, so interrupting during startup fails here.
            std::thread::sleep(Duration::from_millis(800));
            let target = if signal == "INT" { &owner } else { worker };
            Command::new("/bin/kill")
                .args(["-s", signal, target])
                .status()
                .is_ok_and(|status| status.success())
        } else {
            signal.is_none()
        };
        let output = child.wait_with_output().unwrap();
        assert!(delivered, "the test could not signal its own process");
        let value = report(output, status);
        let failure = &value["failure"];
        assert_eq!(failure["stage"], "query");
        assert_eq!(failure["code"], code);
        assert!(failure["jobId"].is_string());
        let (pid, scratch) = observation.expect("the CLI spawned its own Worker");
        assert!(
            !scratch.exists(),
            "the supervisor left the Worker's scratch directory"
        );
        let process = Command::new("/bin/ps")
            .args(["-p", &pid, "-o", "command="])
            .output()
            .unwrap();
        assert!(
            !String::from_utf8_lossy(&process.stdout)
                .contains("prisena-default-worker --plugin parquet ")
        );
        if signal == Some("KILL") {
            assert!(
                failure["workerLog"]["records"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|row| {
                        row["kind"] == "exited"
                            && row["subject"] == "signal-9"
                            && row["hostKillRequested"] == false
                    })
            );
        }
    }
}

fn spawned_worker(owner: &str) -> Option<(String, PathBuf)> {
    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        let output = Command::new("/bin/ps")
            .args(["-ax", "-o", "pid=,ppid=,command="])
            .output()
            .ok()?;
        let table = String::from_utf8_lossy(&output.stdout);
        for line in table.lines() {
            let line = line.trim_start();
            let Some((pid, rest)) = line.split_once(' ') else {
                continue;
            };
            let Some((parent, command)) = rest.trim_start().split_once(' ') else {
                continue;
            };
            if parent == owner
                && command.contains("prisena-default-worker --plugin parquet ")
                && let Some((_, scratch)) = command.split_once(" --scratch-path ")
            {
                let scratch = scratch.split(" --").next().unwrap();
                return Some((pid.to_owned(), PathBuf::from(scratch.trim_end())));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}
