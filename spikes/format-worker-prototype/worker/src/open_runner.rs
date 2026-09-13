//! One absolute Open deadline, including blocking capture and final drain.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use crate::cancellation::{Cancellation, Guard, Snapshot};
use format_worker_protocol::Result;

#[derive(Clone)]
pub struct OpenContext(Arc<State>);
struct State {
    started: Instant,
    timeout: Duration,
    expired: AtomicBool,
    ownership: Cancellation,
}

impl OpenContext {
    fn new(started: Instant, timeout: Duration) -> Self {
        Self(Arc::new(State {
            started,
            timeout,
            expired: AtomicBool::new(false),
            ownership: Cancellation::new(false),
        }))
    }
    pub fn check_live(&self) -> Result<()> {
        if self.0.started.elapsed() >= self.0.timeout {
            self.expire();
        }
        if self.0.expired.load(Ordering::Acquire) {
            return Err("Open operation deadline exceeded".into());
        }
        Ok(())
    }
    fn expire(&self) {
        self.0.expired.store(true, Ordering::Release);
        self.0.ownership.stop_reads();
    }
    pub fn remaining(&self) -> Result<Duration> {
        self.check_live()?;
        Ok(self
            .0
            .timeout
            .saturating_sub(self.0.started.elapsed())
            .max(Duration::from_millis(1)))
    }
    pub fn admit_read(&self) -> Result<Guard> {
        self.check_live()?;
        Ok(self.0.ownership.admit_read()?)
    }
    pub fn snapshot(&self) -> Snapshot {
        self.0.ownership.snapshot()
    }
}

#[derive(Debug)]
pub struct OpenEvidence {
    pub elapsed_micros: u64,
    pub deadline_exceeded: bool,
    pub ownership: Snapshot,
    pub runtime_dropped: bool,
    pub joined: bool,
}
pub struct OpenCompleted<T> {
    pub value: T,
    pub evidence: OpenEvidence,
}
#[derive(Debug)]
pub struct OpenFailure {
    pub message: String,
    pub evidence: Box<OpenEvidence>,
}
impl std::fmt::Display for OpenFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}; Open drained: activeReads={}, activeWork={}, runtimeDropped={}, joined={}",
            self.message,
            self.evidence.ownership.reads.active,
            self.evidence.ownership.work.active,
            self.evidence.runtime_dropped,
            self.evidence.joined
        )
    }
}
impl std::error::Error for OpenFailure {}

/// The closure runs as blocking work owned by this thread's private Runtime.
/// Any nested format runtime remains owned by that closure and drains before
/// it returns. The outer Runtime drop waits for the closure even after timeout.
pub fn run<T, Work>(
    started: Instant,
    timeout: Duration,
    work: Work,
) -> std::result::Result<OpenCompleted<T>, OpenFailure>
where
    T: Send + 'static,
    Work: FnOnce(OpenContext) -> Result<T> + Send + 'static,
{
    let context = OpenContext::new(started, timeout);
    let owner = context
        .0
        .ownership
        .admit_work()
        .expect("new Open owns one runner");
    let work_context = context.clone();
    let thread = std::thread::Builder::new()
        .name("format-open".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    drop(owner);
                    return (
                        Err(Box::new(error) as Box<dyn std::error::Error + Send + Sync>),
                        false,
                    );
                }
            };
            let task_context = work_context.clone();
            let mut task = runtime.spawn_blocking(move || {
                task_context.check_live()?;
                work(task_context)
            });
            let result = runtime.block_on(async {
                tokio::select! {
                    biased;
                    () = tokio::time::sleep(timeout.saturating_sub(started.elapsed())) => {
                        work_context.expire();
                        None
                    }
                    result = &mut task => Some(result),
                }
            });
            drop(task);
            drop(runtime);
            work_context.0.ownership.stop_reads();
            owner.finish();
            let _ = work_context.check_live();
            let result = match result {
                Some(Ok(result)) => result,
                Some(Err(error)) => Err(format!("Open capture task failed: {error}").into()),
                None => Err("Open operation deadline exceeded".into()),
            };
            (result, true)
        });
    let (result, runtime_dropped, joined) = match thread {
        Ok(thread) => match thread.join() {
            Ok((result, runtime_dropped)) => (result, runtime_dropped, true),
            Err(_) => (Err("Open runner panicked".into()), false, true),
        },
        Err(error) => (
            Err(Box::new(error) as Box<dyn std::error::Error + Send + Sync>),
            false,
            false,
        ),
    };
    // Publication is not allowed merely because capture finished before the
    // deadline: joining and retiring all owned work is part of this operation.
    let _ = context.check_live();
    let drained = context.0.ownership.wait_drained(Duration::ZERO);
    let (ownership, drain_failure) = match drained {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (context.snapshot(), Some(error)),
    };
    let evidence = OpenEvidence {
        elapsed_micros: started.elapsed().as_micros() as u64,
        deadline_exceeded: context.0.expired.load(Ordering::Acquire),
        ownership,
        runtime_dropped,
        joined,
    };
    if let Some(error) = drain_failure {
        return Err(OpenFailure {
            message: format!("Internal Open drain failure: {error}"),
            evidence: Box::new(evidence),
        });
    }
    debug_assert_eq!(evidence.ownership.work.active, 0);
    debug_assert_eq!(evidence.ownership.reads.active, 0);
    if evidence.deadline_exceeded {
        return Err(OpenFailure {
            message: "Open operation deadline exceeded".into(),
            evidence: Box::new(evidence),
        });
    }
    match result {
        Ok(value) => Ok(OpenCompleted { value, evidence }),
        Err(error) => Err(OpenFailure {
            message: error.to_string(),
            evidence: Box::new(evidence),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::Source;
    use format_worker_protocol::{
        ExperimentLimits, HostMessage, WorkerMessage, read_bound, receive, revision, send,
    };
    use prisena_model::OpenBudgetPolicy;
    use prisena_parquet::{
        RemoteParquetOverviewProvenance, inspect_parquet_file_from_file_with_control,
        inspect_parquet_file_from_random_access,
    };
    use std::fs::File;
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    use std::path::{Path, PathBuf};

    const WHOLE_DEADLINE: Duration = Duration::from_millis(200);
    const SUCCESS_DELAY: Duration = Duration::from_millis(20);
    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../test-data/prisena-demo.parquet")
    }
    fn proxy() -> (Source, std::thread::JoinHandle<()>) {
        let file = File::open(fixture()).unwrap();
        let bound = revision(&file).unwrap();
        let (client, mut server) = UnixStream::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        server
            .set_write_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let expected = bound.clone();
        let broker = std::thread::spawn(move || {
            while let Ok(WorkerMessage::Read { offset, length }) = receive(&mut server) {
                let bytes = read_bound(&file, &expected, offset, length).unwrap();
                // Each successful request remains well inside the socket limit.
                std::thread::sleep(SUCCESS_DELAY);
                if send(&mut server, &HostMessage::Range { length }).is_err() {
                    break;
                }
                if server.write_all(&bytes).is_err() {
                    break;
                }
            }
        });
        (
            Source::proxy(bound, client, ExperimentLimits::SMALL),
            broker,
        )
    }
    fn remote_capture(source: Source) -> Result<()> {
        let runtime = tokio::runtime::Runtime::new()?;
        let (_, overview) = runtime.block_on(inspect_parquet_file_from_random_access(
            &source,
            RemoteParquetOverviewProvenance {
                source_name: "deadline-fixture.parquet".into(),
                source_path: "capability://deadline-fixture".into(),
                source_revision: "deadline-test".into(),
                modified_at: "2026-09-13T00:00:00Z".into(),
            },
            1,
            &OpenBudgetPolicy::default().parquet,
        ))?;
        assert_eq!(overview.row_count, 6000);
        drop(runtime);
        Ok(())
    }
    fn deadline_failure<T>(
        result: std::result::Result<OpenCompleted<T>, OpenFailure>,
    ) -> OpenFailure {
        let failure = result.err().expect("the complete operation must time out");
        assert!(failure.evidence.deadline_exceeded);
        assert!(failure.evidence.runtime_dropped && failure.evidence.joined);
        assert_eq!(failure.evidence.ownership.work.active, 0);
        assert_eq!(failure.evidence.ownership.reads.active, 0);
        failure
    }

    #[test]
    fn slow_success_proxy_reproduces_old_cumulative_timeout_and_new_scope_drains() {
        let (legacy, broker) = proxy();
        let started = Instant::now();
        remote_capture(legacy.clone()).unwrap();
        assert!(started.elapsed() > WHOLE_DEADLINE);
        let full_reads = legacy.reads().unwrap();
        drop(legacy);
        broker.join().unwrap();
        let (source, broker) = proxy();
        let input = source.clone();
        let failure = deadline_failure(run(Instant::now(), WHOLE_DEADLINE, move |context| {
            remote_capture(input.for_open(context))
        }));
        let terminal = source.reads().unwrap();
        assert!(terminal.calls > 0 && terminal.calls < full_reads.calls);
        assert!(failure.evidence.ownership.reads.admitted > 0);
        std::thread::sleep(SUCCESS_DELAY * 2);
        assert_eq!(
            source.reads().unwrap(),
            terminal,
            "no reads after terminal drain"
        );
        drop(source);
        broker.join().unwrap();
    }

    #[test]
    fn local_file_uses_the_same_whole_operation_deadline() {
        let file = File::open(fixture()).unwrap();
        let source = Source::descriptor(revision(&file).unwrap(), file, ExperimentLimits::SMALL)
            .with_read_delay(SUCCESS_DELAY);
        let input = source.clone();
        deadline_failure(run(Instant::now(), WHOLE_DEADLINE, move |context| {
            let input = input.for_open(context);
            inspect_parquet_file_from_file_with_control(
                input.file_for_capture()?,
                Path::new("local-deadline"),
                2,
                &OpenBudgetPolicy::default().parquet,
                input.local_control(),
            )?;
            Ok(())
        }));
        let reads = source.reads().unwrap();
        assert!(reads.calls > 0);
        assert!(
            reads.calls <= (WHOLE_DEADLINE.as_millis() / SUCCESS_DELAY.as_millis()) as u64 + 2,
            "File capture must stop admitting reads after the shared deadline"
        );
        std::thread::sleep(SUCCESS_DELAY * 2);
        assert_eq!(source.reads().unwrap(), reads);
    }

    #[test]
    fn csv_uses_the_same_whole_operation_deadline() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        let path = Scratch(
            std::env::temp_dir().join(format!("prisena-open-deadline-{}.csv", std::process::id())),
        );
        let mut output = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path.0)
            .unwrap();
        output.write_all(b"vendor_id,trip_id\n").unwrap();
        for row in 0..100_000 {
            writeln!(output, "1,{row}").unwrap();
        }
        drop(output);
        let file = File::open(&path.0).unwrap();
        let source = Source::descriptor(revision(&file).unwrap(), file, ExperimentLimits::SMALL)
            .with_read_delay(SUCCESS_DELAY);
        let input = source.clone();
        deadline_failure(run(Instant::now(), WHOLE_DEADLINE, move |context| {
            crate::csv_target::open(&input.for_open(context), ExperimentLimits::SMALL)?;
            Ok(())
        }));
        let reads = source.reads().unwrap();
        assert!(reads.calls > 0);
        assert!(
            reads.calls <= (WHOLE_DEADLINE.as_millis() / SUCCESS_DELAY.as_millis()) as u64 + 2,
            "CSV capture must stop admitting reads after the shared deadline"
        );
        std::thread::sleep(SUCCESS_DELAY * 2);
        assert_eq!(source.reads().unwrap(), reads);
    }

    #[test]
    fn provided_start_is_not_reset_and_late_success_is_not_published() {
        let called = Arc::new(AtomicBool::new(false));
        let work_called = called.clone();
        deadline_failure(run(
            Instant::now() - Duration::from_secs(1),
            WHOLE_DEADLINE,
            move |_| {
                work_called.store(true, Ordering::Release);
                Ok(())
            },
        ));
        assert!(!called.load(Ordering::Acquire));
        deadline_failure(run(Instant::now(), Duration::from_millis(20), |_| {
            std::thread::sleep(Duration::from_millis(60));
            Ok("late candidate")
        }));
    }

    #[test]
    fn success_is_joined_and_does_not_keep_an_open_deadline_on_live_source() {
        let file = File::open(fixture()).unwrap();
        let source = Source::descriptor(revision(&file).unwrap(), file, ExperimentLimits::SMALL);
        let complete = run(Instant::now(), Duration::from_millis(100), move |context| {
            Ok(source.for_open(context).after_open())
        })
        .unwrap();
        assert!(complete.evidence.runtime_dropped && complete.evidence.joined);
        assert_eq!(complete.evidence.ownership.work.active, 0);
        assert_eq!(complete.evidence.ownership.reads.active, 0);
        std::thread::sleep(Duration::from_millis(120));
        let mut reader = complete.value.blocking_reader(0);
        let mut bytes = [0u8; 4];
        std::io::Read::read_exact(&mut reader, &mut bytes).unwrap();
        assert_eq!(&bytes, b"PAR1");
    }
}
