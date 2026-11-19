use std::io::{self, Write};
use std::time::Instant;

use prisena_core::host_api::FormatJobWorkerTiming;
use prisena_format_plugin_contract::grpc_wire::{JobProgress, JobSnapshot};
use serde::Serialize;

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepTiming {
    #[serde(skip_serializing_if = "Option::is_none")]
    wall_micros: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    worker_timing: Option<FormatJobWorkerTiming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    progress: Option<ProgressSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encoded_result_bytes: Option<u64>,
    #[serde(skip)]
    started: Option<Instant>,
    #[serde(skip)]
    last_progress: Option<JobProgress>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressSummary {
    observed_updates: u64,
    completed: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<String>,
}

impl StepTiming {
    pub fn start() -> Self {
        Self {
            started: Some(Instant::now()),
            ..Self::default()
        }
    }

    pub fn finish(&mut self) {
        if let Some(started) = self.started.take() {
            self.wall_micros =
                Some(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
        self.last_progress = None;
    }

    pub fn observe(&mut self, snapshot: &JobSnapshot) {
        if let Some(timing) = snapshot
            .worker_timing
            .as_ref()
            .and_then(FormatJobWorkerTiming::from_worker)
        {
            self.worker_timing = Some(timing);
        }
        if let Some(progress) = snapshot.progress.as_ref()
            && self.last_progress.as_ref() != Some(progress)
            && let Some(completed) = decimal(progress.completed.as_deref())
        {
            self.last_progress = Some(progress.clone());
            let observed_updates = self
                .progress
                .as_ref()
                .map_or(1, |last| last.observed_updates.saturating_add(1));
            self.progress = Some(ProgressSummary {
                observed_updates,
                completed,
                total: decimal(progress.total.as_deref()),
            });
        }
    }

    pub fn record_result_bytes(&mut self, length: usize) {
        self.encoded_result_bytes = u64::try_from(length).ok();
    }

    pub fn write_timeline(
        &self,
        output: &mut impl Write,
        step: &str,
        failed: bool,
    ) -> io::Result<()> {
        let Some(micros) = self.wall_micros else {
            return Ok(());
        };
        let outcome = if failed { " failed" } else { "" };
        write!(output, "{step}{outcome} {micros} us")?;
        if let Some(bytes) = self.encoded_result_bytes {
            write!(output, "  {bytes} result bytes")?;
        }
        if let Some(progress) = &self.progress {
            write!(
                output,
                "  {} progress updates, {}",
                progress.observed_updates, progress.completed
            )?;
            if let Some(total) = &progress.total {
                write!(output, "/{total}")?;
            }
        }
        writeln!(output)?;
        if let Some(timing) = &self.worker_timing {
            for (phase, micros) in [
                ("query queue wait", timing.query_queue_wait_micros),
                ("execution", timing.execution_micros),
                ("open source", timing.open_source_micros),
                ("open read", timing.open_read_micros),
                ("open decode", timing.open_decode_micros),
                ("open capture", timing.open_capture_micros),
                ("open document", timing.open_document_micros),
                ("query plan", timing.query_plan_micros),
                ("query execute", timing.query_execute_micros),
                ("query encode", timing.query_encode_micros),
                ("query metrics", timing.query_metrics_micros),
                ("finalization", timing.finalization_micros),
            ] {
                if let Some(micros) = micros {
                    writeln!(output, "  {phase} {micros} us")?;
                }
            }
        }
        Ok(())
    }
}

fn decimal(value: Option<&str>) -> Option<String> {
    Some(value?.parse::<u64>().ok()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::grpc_wire::WorkerJobTiming;
    use serde_json::json;

    #[test]
    fn keeps_bounded_timing_and_distinct_numeric_progress_observations() {
        let mut timing = StepTiming::start();
        let mut snapshot = JobSnapshot {
            progress: Some(JobProgress {
                phase: Some("private/path".into()),
                completed: Some("1".into()),
                total: Some("2".into()),
                ..Default::default()
            }),
            worker_timing: Some(WorkerJobTiming {
                execution_micros: Some(u64::MAX),
                open_source_micros: Some(4),
                open_read_micros: Some(0),
                ..Default::default()
            }),
            ..Default::default()
        };
        timing.observe(&snapshot);
        timing.observe(&snapshot);
        snapshot.progress.as_mut().unwrap().completed = Some("2".into());
        timing.observe(&snapshot);
        timing.record_result_bytes(23);
        timing.finish();
        let value = serde_json::to_value(&timing).unwrap();
        assert!(value["wallMicros"].is_u64());
        assert_eq!(
            value["workerTiming"],
            json!({"openSourceMicros": 4, "openReadMicros": 0})
        );
        assert_eq!(
            value["progress"],
            json!({"observedUpdates": 2, "completed": "2", "total": "2"})
        );
        assert_eq!(value["encodedResultBytes"], 23);
        assert!(!value.to_string().contains("private/path"));
        let mut output = Vec::new();
        timing.write_timeline(&mut output, "open", true).unwrap();
        let output = std::str::from_utf8(&output).unwrap();
        assert!(output.starts_with("open failed "));
        assert!(output.ends_with("  open source 4 us\n  open read 0 us\n"));
        assert!(!output.contains("private/path"));
    }
}
