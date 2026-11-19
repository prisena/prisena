use std::time::{Duration, Instant};

use prisena_core::Workbench;
use prisena_format_plugin_contract::grpc_wire::JobSnapshot;
use prisena_format_plugin_host::{FormatCapabilitySupervisor, HostJobResult};
use prisena_plugin_harness::{ClaimedResult, HarnessError, HostedWorker, is_terminal};
use tokio::runtime::Runtime;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::{CliError, timing::StepTiming};

#[derive(Clone, Copy, Debug)]
pub enum Stop {
    Interrupted,
    TimedOut,
}

pub struct Control {
    runtime: Runtime,
    deadline: Instant,
    interrupted: CancellationToken,
    stopped: CancellationToken,
}

impl Control {
    pub fn new(timeout: Duration) -> Result<Self, CliError> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| CliError::usage("timeout is too large"))?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|error| CliError::message("runtimeUnavailable", "CLI", error.to_string()))?;
        let mut interrupt = {
            let _entered = runtime.enter();
            signal(SignalKind::interrupt())
                .map_err(|error| CliError::message("signalUnavailable", "CLI", error.to_string()))?
        };
        let interrupted = CancellationToken::new();
        let stopped = CancellationToken::new();
        let interrupt_flag = interrupted.clone();
        let stop_flag = stopped.clone();
        runtime.spawn(async move {
            tokio::select! {
                biased;
                _ = interrupt.recv() => interrupt_flag.cancel(),
                _ = tokio::time::sleep_until(deadline.into()) => {}
            }
            stop_flag.cancel();
        });
        Ok(Self {
            runtime,
            deadline,
            interrupted,
            stopped,
        })
    }

    pub fn cancellation(&self) -> &CancellationToken {
        &self.stopped
    }

    pub fn check(&self) -> Result<(), CliError> {
        if self.interrupted.is_cancelled() {
            return Err(CliError::Stopped(Stop::Interrupted));
        }
        if Instant::now() >= self.deadline {
            return Err(CliError::Stopped(Stop::TimedOut));
        }
        Ok(())
    }

    /// A synchronous Host call owns its regular protocol deadline. If this
    /// invocation stops first, shut down its one supervisor to unblock and
    /// drain the lanes, including the stream of a retained projection.
    pub fn rpc<T>(
        &self,
        supervisor: &FormatCapabilitySupervisor,
        call: impl FnOnce() -> Result<T, HarnessError>,
    ) -> Result<T, CliError> {
        self.check()?;
        let finished = CancellationToken::new();
        let finished_wait = finished.clone();
        let stopped = self.stopped.clone();
        let supervisor = supervisor.clone();
        let watch = self.runtime.spawn(async move {
            tokio::select! {
                biased;
                _ = finished_wait.cancelled() => {}
                _ = stopped.cancelled() => {
                    let _ = tokio::task::spawn_blocking(move || supervisor.shutdown()).await;
                }
            }
        });
        let guard = finished.drop_guard();
        let reply = call();
        drop(guard);
        let _ = self.runtime.block_on(watch);
        self.check()?;
        Ok(reply?)
    }

    pub fn await_job(
        &self,
        workbench: &Workbench,
        job: &str,
        timing: &mut StepTiming,
    ) -> Result<(), CliError> {
        let worker = workbench
            .job_worker(job)
            .ok_or(HarnessError::InvalidReply("Job Worker binding"))?;
        let mut events = workbench
            .worker_job_changes(&worker)
            .ok_or(HarnessError::InvalidReply("Job channel watch"))?;
        let result = self.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = self.stopped.cancelled() => self.check(),
                result = terminal(workbench, job, &mut events, |snapshot| timing.observe(snapshot)) => result,
            }
        });
        if matches!(result, Err(CliError::Stopped(_))) {
            let _ = workbench.cancel_job(job);
            let _ = self.runtime.block_on(async {
                tokio::time::timeout(
                    Duration::from_secs(2),
                    terminal(workbench, job, &mut events, |_| {}),
                )
                .await
            });
        }
        result
    }

    pub fn claim<T>(
        &self,
        hosted: &HostedWorker,
        job: &str,
        timing: &mut StepTiming,
        decode: impl FnOnce(HostJobResult) -> Result<T, HarnessError>,
    ) -> Result<ClaimedResult<T>, CliError> {
        let supervisor = &hosted.spawned().expect("supervised Worker").supervisor;
        self.rpc(supervisor, || {
            hosted.claim_terminal(job, |result| {
                let check = || {
                    if self.stopped.is_cancelled() {
                        return Err(HarnessError::InvalidReply("result settlement canceled"));
                    }
                    Ok(())
                };
                check()?;
                timing.record_result_bytes(result.private_result.len());
                let decoded = decode(result)?;
                check()?;
                Ok(decoded)
            })
        })
    }
}

async fn terminal(
    workbench: &Workbench,
    job: &str,
    events: &mut watch::Receiver<u64>,
    mut observe: impl FnMut(&JobSnapshot),
) -> Result<(), CliError> {
    loop {
        events.borrow_and_update();
        let snapshot = workbench
            .poll_job(job)
            .map_err(HarnessError::from)?
            .ok_or(HarnessError::InvalidReply("Job observation"))?;
        observe(&snapshot);
        if is_terminal(&snapshot) {
            return Ok(());
        }
        events.changed().await.map_err(|_| {
            CliError::message(
                "workerEpochFailed",
                "job-channel",
                "The Worker Job channel closed",
            )
        })?;
    }
}
