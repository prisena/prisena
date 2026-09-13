//! A joinable native Query boundary; control and range RPC stay elsewhere.
//!
//! The dedicated thread owns the complete Tokio Runtime used by this Query.
//! Ordinary Runtime drop waits for spawned work, including blocking reads.
//! We never substitute a source counter, task abort, or shutdown timeout for
//! this boundary. This is a spike runner, not a general engine executor.

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SQLOptions, SessionConfig, SessionContext};
use format_worker_protocol::{ExperimentLimits, MAX_SQL, Reads, Result};
use serde_json::{Value, json};

use crate::cancellation::{Cancellation, Guard, Snapshot};
use crate::source::InputSource;
use crate::table::Target;

pub struct QueryOutcome {
    pub cancelled: bool,
    pub result: Option<Value>,
    pub failure: Option<String>,
    pub reads: Reads,
    pub elapsed_micros: u64,
    pub snapshot: Snapshot,
    pub runtime_dropped: bool,
    pub joined: bool,
}

pub struct RunningQuery {
    cancellation: Cancellation,
    thread: Option<JoinHandle<Result<QueryOutcome>>>,
}

impl RunningQuery {
    pub fn snapshot(&self) -> Snapshot {
        self.cancellation.snapshot()
    }

    pub fn cancel(&self) -> Snapshot {
        self.cancellation.cancel()
    }

    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn join(mut self) -> Result<QueryOutcome> {
        let thread = self.thread.take().ok_or("query runner already joined")?;
        let mut outcome = thread.join().map_err(|_| "query runner panicked")??;
        // Only the owner of the actual JoinHandle can mint this evidence.
        outcome.joined = true;
        Ok(outcome)
    }
}

impl Drop for RunningQuery {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.cancellation.cancel();
            // An early command-loop exit must not detach native Query work.
            // Bounded source RPC eventually returns; no timeout leaks a task.
            let _ = thread.join();
        }
    }
}

pub fn start<S: Into<InputSource>>(
    subject: Target,
    source: S,
    sql: String,
    request_id: u64,
    hold_after_bytes: Option<u64>,
    limits: ExperimentLimits,
) -> Result<RunningQuery> {
    if sql.len() > MAX_SQL {
        return Err("SQL exceeds 16 KiB".into());
    }
    if limits.operation_timeout_secs == 0 || limits.memory_bytes == 0 {
        return Err("query timeout and memory limits must be positive".into());
    }
    // Runtime construction belongs to request admission. The caller publishes
    // QueryStarted only after start returns. Once the thread is spawned, it
    // owns this actual Runtime and its complete drop boundary.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let started = Instant::now();
    let cancellation = Cancellation::new(hold_after_bytes.is_some());
    let source = source
        .into()
        .for_query(cancellation.clone(), hold_after_bytes)?;
    // Admit before dispatch so the accepted request already owns its runner.
    let runner = cancellation.admit_work()?;
    let token = cancellation.clone();
    let request = Request {
        subject,
        source,
        sql,
        request_id,
        limits,
    };
    let thread = thread::Builder::new()
        .name(format!("parquet-query-{request_id}"))
        .spawn(move || run(request, started, token, runner, runtime))?;
    Ok(RunningQuery {
        cancellation,
        thread: Some(thread),
    })
}

enum Execution {
    Complete(Result<Value>),
    Cancelled,
    Deadline,
}

struct Request {
    subject: Target,
    source: InputSource,
    sql: String,
    request_id: u64,
    limits: ExperimentLimits,
}

fn run(
    request: Request,
    started: Instant,
    cancellation: Cancellation,
    runner: Guard,
    runtime: tokio::runtime::Runtime,
) -> Result<QueryOutcome> {
    let Request {
        subject,
        source,
        sql,
        request_id,
        limits,
    } = request;
    let execution = runtime.block_on(async {
        tokio::select! {
            biased;
            () = cancellation.cancelled() => Execution::Cancelled,
            output = tokio::time::timeout(
                Duration::from_secs(limits.operation_timeout_secs),
                execute(subject, source.clone(), sql, request_id, limits.memory_bytes),
            ) => match output {
                Ok(output) => Execution::Complete(output),
                Err(_) => Execution::Deadline,
            },
        }
    });
    if matches!(execution, Execution::Deadline | Execution::Complete(Err(_))) {
        // A failed execution must also release any probe hold, close future
        // read admission, and let blocking closures retire.
        cancellation.stop_reads();
    }
    // The select's losing future is gone. Runtime drop now waits for all its
    // async and blocking work while the runner stays active.
    drop(runtime);
    // This one locked retirement orders normal completion against Cancel;
    // a Cancel accepted while Runtime drop waited still suppresses output.
    let canceled = runner.finish_unless_canceled();
    let snapshot = cancellation.wait_drained(Duration::ZERO)?;
    let (result, failure) = completed_or_failed(result_after_drain(execution, canceled));
    Ok(QueryOutcome {
        cancelled: canceled,
        result,
        failure,
        reads: source.reads()?,
        elapsed_micros: started.elapsed().as_micros() as u64,
        snapshot,
        runtime_dropped: true,
        joined: false,
    })
}

fn completed_or_failed(result: Result<Option<Value>>) -> (Option<Value>, Option<String>) {
    match result {
        Ok(value) => (value, None),
        Err(error) => (None, Some(error.to_string().chars().take(4096).collect())),
    }
}

fn result_after_drain(execution: Execution, canceled: bool) -> Result<Option<Value>> {
    if canceled {
        // Accepted host cancellation owns all unfinished outcomes, including
        // a source/SQL error or deadline whose Runtime was still draining.
        return Ok(None);
    }
    match execution {
        Execution::Complete(result) => result.map(Some),
        Execution::Cancelled => Err("query cancellation was not retained".into()),
        Execution::Deadline => Err("query operation deadline exceeded".into()),
    }
}

async fn execute(
    subject: Target,
    source: InputSource,
    sql: String,
    request_id: u64,
    memory_bytes: usize,
) -> Result<Value> {
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_limit(memory_bytes, 1.0)
        .with_disk_manager_builder(
            DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
        )
        .build_arc()?;
    let config = SessionConfig::new()
        .with_target_partitions(1)
        .with_batch_size(1024);
    let context = SessionContext::new_with_config_rt(config, runtime);
    context.register_table("data", subject.provider(source).await?)?;
    let options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    let dataframe = context.sql_with_options(&sql, options).await?;
    if dataframe.schema().fields().len() > 64 {
        return Err("query output exceeds 64 columns".into());
    }
    let output = prisena_query::execute_datafusion_run(
        &context,
        dataframe,
        &format!("prototype-run-{request_id}"),
        32,
    )
    .await?;
    Ok(json!({
        "planEvidence": output.plan_evidence,
        "columns": output.columns,
        "rows": output.rows,
        "totalRows": output.total_rows,
        "totalBatches": output.total_batches,
        "batches": output.batches,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_execution_retains_a_safe_terminal_without_a_result() {
        let (result, error) = completed_or_failed(result_after_drain(
            Execution::Complete(Err("read-only SQL rejected".into())),
            false,
        ));
        assert!(result.is_none());
        assert_eq!(error.as_deref(), Some("read-only SQL rejected"));
        let (result, error) = completed_or_failed(result_after_drain(
            Execution::Complete(Err("ignored after accepted cancel".into())),
            true,
        ));
        assert!(result.is_none() && error.is_none());
    }

    #[test]
    fn ordinary_sql_rejection_stays_an_error() {
        let execution = Execution::Complete(Err("SQL rejected".into()));
        let error = result_after_drain(execution, false).unwrap_err();
        assert_eq!(error.to_string(), "SQL rejected");
    }

    #[test]
    fn accepted_cancel_during_failure_drain_suppresses_error() {
        let token = Cancellation::new(false);
        let runner = token.admit_work().unwrap();
        let execution = Execution::Complete(Err("SQL rejected".into()));
        token.stop_reads();
        assert!(token.cancel().cancellation_requested);
        let canceled = runner.finish_unless_canceled();
        assert!(result_after_drain(execution, canceled).unwrap().is_none());
    }

    #[test]
    fn deadline_is_an_error_unless_host_cancel_won_during_drain() {
        assert!(result_after_drain(Execution::Deadline, false).is_err());
        assert!(
            result_after_drain(Execution::Deadline, true)
                .unwrap()
                .is_none()
        );
    }
}
