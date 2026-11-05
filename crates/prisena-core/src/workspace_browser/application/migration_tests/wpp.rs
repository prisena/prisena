//! WP-P: performance and parity evidence before the default switch
//! (`docs/research/storage-browser-performance-20261031.md`). Every test here
//! is ignored and repeatable. It drives the real application adapter, the
//! Local Driver with real FSEvents and the S3 Driver
//! over a loopback fake service. This is performance evidence, never native
//! application acceptance; WebView rendering is outside the Host.
//!
//! WP-L retires legacy execution. Historical dual-path source and result
//! identities remain in storage-browser-legacy-harness-retirement-20261105.md.
//! Current cohorts do not produce a fresh legacy comparison.
//!
//! Each Browser cohort runs in a fresh child process of this test
//! executable, so process CPU, wakeups, footprint and (with the
//! `storage-browser-measurements` feature) Rust heap and Local I/O counters
//! belong to one mode alone. The fake S3 service stays in the parent; raw
//! JSON lines go to `target/wpp-checks/raw/`.
use super::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

mod client;
mod compare;
mod fsevents;
mod idle;
mod local_scan;
mod reach;
mod s3_fake;
mod usage;

pub(super) const CHILD_TEST: &str =
    "workspace_browser::application::migration_tests::wpp::wpp_child";
const RESULT_PREFIX: &str = "WPP_RESULT ";

fn require_browser_mode(mode: &str) {
    assert_eq!(
        mode, "new",
        "WP-L retired legacy execution. Reproduce dual-path cohorts at Git \
         4671f7e157893caea2ba7e879b6092d8d5e0fd39; see \
         docs/research/storage-browser-legacy-harness-retirement-20261105.md"
    );
}

fn checks_dir() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wpp-checks");
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

fn heap_feature() -> bool {
    cfg!(feature = "storage-browser-measurements")
}

fn unix_us() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_micros() as u64
}

fn env_list(name: &str, default: &[usize]) -> Vec<usize> {
    std::env::var(name).map_or_else(
        |_| default.to_vec(),
        |v| v.split(',').map(|n| n.trim().parse().unwrap()).collect(),
    )
}

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name).map_or(default, |v| v.parse().unwrap())
}

/// Load average and other cargo/rustc processes, recorded beside each run:
/// the machine is shared, so every table states the load it was taken under.
fn machine_load() -> Value {
    let uptime = std::process::Command::new("/usr/bin/uptime")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let builds = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", "cargo"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count())
        .unwrap_or(0);
    let compilers = std::process::Command::new("/usr/bin/pgrep")
        .args(["-x", "rustc"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count())
        .unwrap_or(0);
    json!({"uptime": uptime, "cargo_processes": builds, "rustc_processes": compilers})
}

/// Run one isolated child and return its single result record.
async fn child(kind: &str, envs: Vec<(&'static str, String)>) -> Value {
    let executable = std::env::current_exe().unwrap();
    let kind = kind.to_owned();
    let output = tokio::task::spawn_blocking(move || {
        let mut command = std::process::Command::new(executable);
        command
            .args(["--exact", CHILD_TEST, "--ignored", "--nocapture"])
            .env("PRISENA_WPP_CHILD", &kind);
        for (key, value) in envs {
            command.env(key, value);
        }
        command.output().unwrap()
    })
    .await
    .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let tail = |text: &str| {
        text.chars()
            .rev()
            .take(2000)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<String>()
    };
    let record = stdout
        .lines()
        .find_map(|line| line.strip_prefix(RESULT_PREFIX))
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    match record {
        Some(record) if output.status.success() => record,
        // A failed cohort is recorded, never silently dropped or fatal to
        // the remaining cohorts of the run.
        _ => json!({"child_failed": true, "exit": output.status.code(),
            "stdout_tail": tail(&stdout),
            "stderr_tail": tail(&String::from_utf8_lossy(&output.stderr))}),
    }
}

fn emit(record: Value) {
    println!("{RESULT_PREFIX}{record}");
}

/// Write one JSON line per record; returns the file for the research note.
fn write_raw(name: &str, records: &[Value]) -> PathBuf {
    let directory = checks_dir().join("raw");
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join(format!(
        "{name}-{}-{}.jsonl",
        profile(),
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ")
    ));
    let mut text = String::new();
    for record in records {
        text.push_str(&record.to_string());
        text.push('\n');
    }
    std::fs::write(&path, text).unwrap();
    println!("WPP raw records: {}", path.display());
    path
}

/// n, min, median, p95 (nearest rank) and max of the finite samples.
fn stats(values: &[f64]) -> Value {
    let mut values: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if values.is_empty() {
        return Value::Null;
    }
    values.sort_by(f64::total_cmp);
    let rank = |p: usize| values[(values.len() * p).div_ceil(100).max(1) - 1];
    json!({"n": values.len(), "min": values[0], "median": rank(50), "p95": rank(95),
        "max": values[values.len() - 1]})
}

/// Summaries over records grouped by `keys`, for each numeric `metric` path.
fn summarize(records: &[Value], keys: &[&str], metrics: &[&str]) -> Vec<Value> {
    let mut groups: Vec<(Vec<Value>, Vec<&Value>)> = Vec::new();
    for record in records {
        let key: Vec<Value> = keys.iter().map(|k| record[*k].clone()).collect();
        match groups.iter_mut().find(|(existing, _)| *existing == key) {
            Some((_, members)) => members.push(record),
            None => groups.push((key, vec![record])),
        }
    }
    groups
        .into_iter()
        .map(|(key, members)| {
            let mut summary = serde_json::Map::new();
            for (name, value) in keys.iter().zip(key) {
                summary.insert((*name).to_owned(), value);
            }
            for metric in metrics {
                let samples: Vec<f64> = members
                    .iter()
                    .filter_map(|r| r.pointer(metric).and_then(Value::as_f64))
                    .collect();
                summary.insert((*metric).to_owned(), stats(&samples));
            }
            Value::Object(summary)
        })
        .collect()
}

/// A recognizer with the Parquet declaration's shape: `.parquet` plus the
/// `PAR1` magic at both ends. The real catalog needs a described Worker; this
/// keeps the per-candidate open/read work equal for the legacy relative-path
/// call and the Browser's held-candidate call (plus the catalog's re-open).
pub(super) struct MagicFormats;
pub(super) struct MagicBound(Arc<prisena_format_plugin_host::root_handle::RootHandle>);

fn magic(file: &std::fs::File) -> WorkspaceFormatRecognition {
    use std::os::unix::fs::FileExt;
    let length = file.metadata().map_or(0, |m| m.len());
    let mut head = [0; 4];
    let mut tail = [0; 4];
    if length >= 8
        && file.read_exact_at(&mut head, 0).is_ok()
        && file.read_exact_at(&mut tail, length - 4).is_ok()
        && &head == b"PAR1"
        && &tail == b"PAR1"
    {
        WorkspaceFormatRecognition::Candidate {
            format_id: "parquet".into(),
        }
    } else {
        WorkspaceFormatRecognition::NotTarget
    }
}

fn parquet_name(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("parquet"))
}

impl WorkspaceFormatRecognizer for MagicFormats {
    fn bind_shared_root(
        &self,
        root: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        Ok(Arc::new(MagicBound(root)))
    }
    fn bind_local_root(
        &self,
        root: &Path,
    ) -> Result<Arc<dyn BoundWorkspaceFormatRecognizer>, String> {
        let handle = prisena_format_plugin_host::root_handle::RootHandle::open(root)
            .map_err(|e| e.to_string())?;
        Ok(Arc::new(MagicBound(handle)))
    }
}

impl BoundWorkspaceFormatRecognizer for MagicBound {
    fn recognize(&self, relative: &Path) -> WorkspaceFormatRecognition {
        if !parquet_name(relative) {
            return WorkspaceFormatRecognition::NotTarget;
        }
        match std::fs::File::open(self.0.path().join(relative)) {
            Ok(file) => magic(&file),
            Err(_) => WorkspaceFormatRecognition::Unavailable {
                code: "localReadFailed".into(),
                retryable: true,
            },
        }
    }
    fn recognize_held(
        &self,
        candidate: &prisena_format_plugin_host::root_handle::HeldCandidate,
    ) -> WorkspaceFormatRecognition {
        if candidate.is_directory() || !parquet_name(&candidate.display_path()) {
            return WorkspaceFormatRecognition::NotTarget;
        }
        let result = match candidate.open() {
            Ok(file) => magic(&file),
            Err(_) => {
                return WorkspaceFormatRecognition::Unavailable {
                    code: "localReadFailed".into(),
                    retryable: true,
                };
            }
        };
        // The catalog re-opens the held candidate after reading its bytes.
        if candidate.open().is_err() {
            return WorkspaceFormatRecognition::Unavailable {
                code: "localReadFailed".into(),
                retryable: true,
            };
        }
        result
    }
}

pub(super) fn s3_recognition() -> RemoteRecognition {
    RemoteRecognition::new(
        [("parquet".to_owned(), ["parquet".to_owned()].into())]
            .into_iter()
            .collect(),
    )
}

/// Real directory entries for N regular files, created once and reused:
/// hard-link groups stay below APFS's per-inode link limit. Each fixture has
/// `items/` (N entries) inside its own parent, so Expand lists the same N.
pub(super) fn local_fixture(entries: usize) -> PathBuf {
    // `.noindex`: Spotlight (mds) must not index a million fixture names
    // (and drive fseventsd) while the measurements run.
    let parent = checks_dir()
        .join("fixtures.noindex")
        .join(format!("local-{entries}"));
    let items = parent.join("items");
    let marker = parent.join(".complete");
    if std::fs::read_to_string(&marker).is_ok_and(|n| n.trim() == entries.to_string()) {
        return parent.canonicalize().unwrap();
    }
    let _ = std::fs::remove_dir_all(&parent);
    std::fs::create_dir_all(&items).unwrap();
    let seeds = parent.join("seeds");
    std::fs::create_dir_all(&seeds).unwrap();
    let started = std::time::Instant::now();
    for n in 0..entries {
        let seed = seeds.join(format!("seed-{}", n / 10_000));
        if n % 10_000 == 0 {
            std::fs::write(&seed, b"PAR1PAR1").unwrap();
        }
        std::fs::hard_link(&seed, items.join(format!("item-{n:07}.parquet"))).unwrap();
    }
    std::fs::write(&marker, entries.to_string()).unwrap();
    println!(
        "WPP fixture local-{entries}: created in {:.1} s",
        started.elapsed().as_secs_f64()
    );
    parent.canonicalize().unwrap()
}

/// The single isolated child entry point; returns at once without a kind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "private isolated child of the wpp_* measurements"]
async fn wpp_child() {
    let Ok(kind) = std::env::var("PRISENA_WPP_CHILD") else {
        return;
    };
    let record = match kind.as_str() {
        "compare-local" => compare::local_child().await,
        "compare-s3" => compare::s3_child().await,
        "expand-local" => compare::expand_local_child().await,
        "expand-s3" => compare::expand_s3_child().await,
        "idle" => idle::idle_child().await,
        "load" => fsevents::load_child().await,
        "reach" => reach::reach_child().await,
        "traverse" => reach::traverse_child().await,
        "local-extended-scan" => local_scan::child().await,
        other => panic!("unknown child {other}"),
    };
    emit(record);
}
