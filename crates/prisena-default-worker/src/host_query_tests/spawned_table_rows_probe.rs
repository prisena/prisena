//! Observes the real supervised Worker; never constructs a Task or account.
use super::*;
use std::os::unix::ffi::OsStrExt;

pub(crate) struct Probe {
    pid: libc::pid_t,
    scratch: PathBuf,
    reading: u64,
}
impl Probe {
    pub(crate) fn started(hosted: &HostedPlugin) -> Self {
        use sha2::{Digest, Sha256};
        use std::io::Read;
        assert!(
            std::env::var_os("PRISENA_SMOKE_WORKER").is_some(),
            "set the actual current selected Worker path explicitly"
        );
        let expected = std::env::var("PRISENA_SMOKE_WORKER_SHA256")
            .expect("bind the immutable current build's recorded Worker SHA256");
        assert!(
            expected.len() == 64
                && expected
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        );
        let binary = worker_binary();
        let mut input = std::fs::File::open(&binary).unwrap();
        let mut digest = Sha256::new();
        let mut buffer = [0_u8; 64 * 1024];
        loop {
            let n = input.read(&mut buffer).unwrap();
            if n == 0 {
                break;
            }
            digest.update(&buffer[..n]);
        }
        let actual = format!("{:x}", digest.finalize());
        assert_eq!(
            actual, expected,
            "the spawned path must match the recorded current artifact"
        );
        eprintln!(
            "PRISENA_SPAWNED_TABLE_WORKER {} {}",
            binary.display(),
            actual
        );
        let children = worker_children(&worker_binary());
        assert_eq!(
            children.len(),
            1,
            "the serialized test owns one actual Worker"
        );
        assert_eq!(
            directory_entry(hosted.spawned()).status,
            WorkerAvailabilityStatusV1::Ready
        );
        Self {
            pid: children[0],
            scratch: scratch_of(children[0]),
            reading: 0,
        }
    }
    fn member_fds(&self, root: &Path) -> usize {
        let output = std::process::Command::new("/usr/sbin/lsof")
            .args(["-a", "-p", &self.pid.to_string(), "-Fn"])
            .output()
            .expect("observe the exact spawned Worker's source descriptors");
        assert!(output.status.success(), "lsof failed: {:?}", output.stderr);
        output
            .stdout
            .split(|byte| *byte == b'\n')
            .filter_map(|line| line.strip_prefix(b"n"))
            .filter(|name| Path::new(OsStr::from_bytes(name)).starts_with(root))
            .count()
    }
    pub(crate) fn source_open(&self, root: &Path) {
        assert!(
            self.member_fds(root) > 0,
            "actual child holds the delivered table source"
        );
    }
    pub(crate) fn source_closed(&self, root: &Path) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if self.member_fds(root) == 0 {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "actual child retained source descriptors"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    pub(crate) fn query_idle(&mut self, hosted: &HostedPlugin) {
        let deadline = Instant::now() + Duration::from_secs(20);
        let registry = hosted._process.worker_registry();
        let frozen = HostedPlugin::policy();
        let settings = WorkerJobSettingsV1::default();
        assert_eq!(
            frozen,
            FrozenHostJobPolicy::new(
                frozen.document_revision(),
                settings,
                WorkerOpenReadPolicyV1::default()
            )
            .unwrap(),
            "refresh only the exact frozen settings used by these Jobs"
        );
        let policy = registry.worker_policy_status().unwrap();
        assert_eq!(policy.committed_revision, frozen.document_revision());
        assert_eq!(policy.applied_revision, Some(frozen.document_revision()));
        assert!(policy.constraint.is_none());
        loop {
            let before = registry.worker_query_resource_status().unwrap();
            assert_eq!(before.len(), 1);
            let previous = before[0].status.as_ref().unwrap().reading_sequence;
            // This actual same-revision/same-values RPC returns a new Worker
            // reading and updates the registry cache; cached reads alone do not.
            registry
                .apply_worker_job_settings(frozen.document_revision(), settings)
                .expect("refresh the existing policy without changing it");
            let unchanged = registry.worker_policy_status().unwrap();
            assert_eq!(unchanged.committed_revision, policy.committed_revision);
            assert_eq!(unchanged.applied_revision, policy.applied_revision);
            assert!(unchanged.constraint.is_none());
            let readings = registry.worker_query_resource_status().unwrap();
            assert_eq!(readings.len(), 1);
            let status = readings[0].status.as_ref().unwrap();
            assert!(
                status.reading_sequence > previous && status.reading_sequence > self.reading,
                "the result must come from this refresh, never registration's cached zero"
            );
            assert!(!status.accounting_fault, "{status:?}");
            if status.memory_reserved_bytes == 0
                && status.execution_units_in_use == 0
                && status.draining_queries == 0
            {
                self.reading = status.reading_sequence;
                assert!(hosted.connection.is_live());
                return;
            }
            assert!(
                Instant::now() < deadline,
                "actual refreshed Query resource reading stayed nonzero"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    pub(crate) fn finish(self, hosted: HostedPlugin) {
        // The existing connection verifies the real shutdown nonce and clean
        // reply. Reap alone could also follow the supervisor's kill fallback.
        hosted
            .connection
            .shutdown()
            .expect("correlated clean lane Shutdown acknowledgement");
        drop(hosted); // existing supervisor controls final process-group reap
        assert!(
            !process_exists(self.pid),
            "the actual Worker was not reaped"
        );
        assert!(
            !self.scratch.exists(),
            "scratch survives actual process reap"
        );
    }
}
pub(crate) fn assert_profile(query: &ClaimedQuery) {
    let phases = query.plan_phases();
    assert_eq!(phases.len(), 4);
    assert_eq!(phases[3]["phase"]["nativeId"], "physical.executed");
    assert_eq!(phases[3]["executionBinding"], "sameExecutionInstance");
    let records = query.records();
    let operators = records.iter().filter(|r| r["record"] == "operator").count() as u64;
    let observations = records
        .iter()
        .filter(|r| r["record"] == "observation")
        .count() as u64;
    assert!(
        operators > 0 && observations > 0,
        "real collected Profile is present"
    );
    assert_eq!(
        operators,
        u64::from(query.envelope.evidence_segment.operator_instances)
    );
    assert_eq!(observations, query.envelope.evidence_segment.observations);
}
pub(crate) fn assert_failed(snapshot: &JobSnapshot, code: &str) {
    assert_eq!(state(snapshot), JobState::Failed);
    assert!(snapshot.result.is_none());
    assert_eq!(
        snapshot.failure.as_ref().and_then(|f| f.code.as_deref()),
        Some(code)
    );
}
/// A held data file page from the shared footer builder (ADR-0233): its
/// declared rows, statistics not captured, and a metadata-only read.
pub(crate) fn assert_data_file_page(bytes: &[u8], rows: u64) {
    use prisena_model::document::{Block, BlockProvenance, DocumentPageResultV1, Value};
    let value: DocumentPageResultV1 = serde_json::from_slice(bytes).unwrap();
    value.validate().unwrap();
    let find = |name: &str| {
        value
            .page
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::KeyValues { rows, .. } => rows.iter().find(|r| r.label == name),
                _ => None,
            })
            .map(|r| &r.value)
            .unwrap()
    };
    assert_eq!(find("Rows"), &Value::count(rows));
    assert!(matches!(find("Statistics"), Value::Absent { .. }));
    let observed = value
        .page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues {
                rows,
                provenance: Some(BlockProvenance::ObservedRead),
                ..
            } => Some(rows),
            _ => None,
        })
        .unwrap();
    let counters = ["Metadata bytes read", "Data bytes read"].map(|name| {
        match &observed.iter().find(|r| r.label == name).unwrap().value {
            Value::Bytes { value, .. } => *value,
            _ => panic!("actual source counter"),
        }
    });
    assert!(counters[0] > 0);
    assert_eq!(counters[1], 0);
}
pub(crate) fn assert_footer(bytes: &[u8], rows: &str) {
    use prisena_model::document::{Block, BlockProvenance, DocumentPageResultV1, Value};
    let value: DocumentPageResultV1 = serde_json::from_slice(bytes).unwrap();
    value.validate().unwrap();
    let text = |name: &str| {
        value
            .page
            .blocks
            .iter()
            .find_map(|b| match b {
                Block::KeyValues { rows, .. } => rows.iter().find_map(|r| match &r.value {
                    Value::Text { value, .. } if r.label == name => Some(value.as_str()),
                    _ => None,
                }),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(text("Declared physical rows"), rows);
    assert_eq!(text("Statistics coverage"), "NotCaptured");
    let observed = value
        .page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues {
                rows,
                provenance: Some(BlockProvenance::ObservedRead),
                ..
            } => Some(rows),
            _ => None,
        })
        .unwrap();
    let counters = ["Metadata bytes returned", "Data bytes returned"].map(|name| {
        match &observed.iter().find(|r| r.label == name).unwrap().value {
            Value::Text { value, .. } => value.parse::<u64>().unwrap(),
            _ => panic!("actual source counter"),
        }
    });
    assert!(counters[0] > 0);
    assert_eq!(counters[1], 0);
}
