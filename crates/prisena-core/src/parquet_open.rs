//! Compose local Parquet capture with one Window's bounded Open attempt.

use std::path::PathBuf;
use std::sync::Arc;

use prisena_capture::{
    CaptureCheckpoint, CapturePhase, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_model::{CommandResult, OpenBudgetPolicy};
use prisena_parquet::{ParquetCaptureControl, inspect_parquet_file_with_control};

use crate::{
    FileOverview, LocalParquetOpenAttempt, ParquetSession, ParquetSessionSource, SourceAccess,
};

struct RuntimeControl {
    runtime: CaptureRuntime,
    process_retained_bytes_at_start: Option<u64>,
}

impl ParquetCaptureControl for RuntimeControl {
    fn check_live(&self) -> CommandResult<()> {
        self.runtime.check_live().map_err(|error| error.to_string())
    }

    fn checkpoint(&self, completed_units: u64, total_units: Option<u64>) -> CommandResult<()> {
        self.runtime
            .checkpoint(CaptureCheckpoint {
                phase: CapturePhase::CapturingMetadata,
                completed_units,
                total_units,
            })
            .map_err(|error| error.to_string())
    }

    fn before_metadata_read(&self, bytes: u64) -> CommandResult<()> {
        self.runtime
            .charge_metadata_source_read(bytes)
            .map_err(|error| error.to_string())
    }

    fn after_metadata_read(&self, requested: u64, delivered: u64) -> CommandResult<()> {
        self.runtime
            .finish_metadata_source_read(requested, delivered)
            .map_err(|error| error.to_string())
    }

    fn retained_byte_limit(&self) -> Option<u64> {
        self.process_retained_bytes_at_start
    }
}

/// Only an independent local Parquet Session consumes the process hint. A
/// table's physical children keep their table-owned admission and capture budget.
pub(super) async fn stage_standalone_parquet_session(
    path: PathBuf,
    session_number: u64,
    attempt: &LocalParquetOpenAttempt,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    stage_with_control(
        path,
        session_number,
        &attempt.policy,
        &attempt.runtime,
        Arc::new(RuntimeControl {
            runtime: attempt.runtime.clone(),
            process_retained_bytes_at_start: Some(attempt.process_retained_bytes_at_start),
        }),
    )
    .await
}

pub(super) async fn stage_parquet_session(
    path: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    stage_with_control(
        path,
        session_number,
        policy,
        runtime,
        Arc::new(RuntimeControl {
            runtime: runtime.clone(),
            process_retained_bytes_at_start: None,
        }),
    )
    .await
}

async fn stage_with_control(
    path: PathBuf,
    session_number: u64,
    policy: &OpenBudgetPolicy,
    runtime: &CaptureRuntime,
    control: Arc<dyn ParquetCaptureControl>,
) -> CommandResult<(ParquetSession, RetainedAudit)> {
    policy.validate()?;
    control.checkpoint(0, None)?;
    let subject_permit = runtime
        .open_subject()
        .await
        .map_err(|error| error.to_string())?;
    let identity = runtime
        .reserve(
            ResourceDelta::default()
                .witnessed_subjects(1)
                .provider_paths(1),
        )
        .map_err(|error| error.to_string())?;
    let parquet_policy = policy.parquet.clone();
    let (subject, overview) = runtime
        .run_blocking(move || {
            inspect_parquet_file_with_control(&path, session_number, &parquet_policy, control)
        })
        .await
        .map_err(|error| error.to_string())?;
    drop(subject_permit);

    // Reads were admitted at the reader, including dependency-owned footer and
    // index reads. The Subject's delivered-byte observation must not be charged
    // again here: every completed read already settled its unused allowance.
    runtime
        .checkpoint(CaptureCheckpoint {
            phase: CapturePhase::FinalValidation,
            completed_units: 1,
            total_units: Some(1),
        })
        .map_err(|error| error.to_string())?;
    let retained_bytes = subject.retained_bytes();
    let retention = runtime
        .reserve(ResourceDelta::default().retained_bytes(retained_bytes))
        .map_err(|error| error.to_string())?;
    retention.commit().map_err(|error| error.to_string())?;
    identity.commit().map_err(|error| error.to_string())?;

    Ok((
        ParquetSession {
            subject,
            overview: FileOverview::ParquetFile {
                overview: Box::new(overview),
                source_access: SourceAccess::Local,
                remote_read_summary: None,
            },
            source: ParquetSessionSource::Local,
        },
        RetainedAudit {
            retained_bytes,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 0,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[tokio::test]
    async fn metadata_budget_stops_local_capture_at_the_read_and_releases_its_work() {
        let policy = OpenBudgetPolicy::default();
        let mut limits = crate::capture_limits(&policy);
        // The trailer is admitted; the next footer read must fail at the
        // source, rather than finishing capture and charging it afterward.
        limits.metadata_source_read_bytes = 8;
        let runtime =
            CaptureRuntime::new(&policy.policy_version, limits).expect("a bounded capture runtime");
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        let error = stage_parquet_session(path, 1, &policy, &runtime)
            .await
            .err()
            .expect("capture cannot read a footer beyond its source budget");
        assert!(error.contains("MetadataSourceReadBytes"), "{error}");
        let progress = runtime.progress();
        assert_eq!(progress.metadata_source_read_bytes, 8);
        assert_eq!(progress.retained_bytes, 0);
        assert_eq!(progress.reserved_retained_bytes, 0);
        assert_eq!(progress.outstanding_reservations, 0);
        assert_eq!(progress.open_subjects, 0);
        assert_eq!(progress.in_flight_blocking_tasks, 0);
    }

    struct ObserveInitialHeaderReads {
        inner: RuntimeControl,
        reads: Mutex<Vec<(u64, u64)>>,
    }

    impl ParquetCaptureControl for ObserveInitialHeaderReads {
        fn check_live(&self) -> CommandResult<()> {
            self.inner.check_live()
        }

        fn checkpoint(&self, completed: u64, total: Option<u64>) -> CommandResult<()> {
            self.inner.checkpoint(completed, total)
        }

        fn before_metadata_read(&self, requested: u64) -> CommandResult<()> {
            let progress = self.inner.runtime.progress();
            if progress.total_units.is_some() {
                let mut reads = self.reads.lock().unwrap();
                if reads.len() < 2 {
                    reads.push((requested, progress.metadata_source_read_bytes));
                }
            }
            self.inner.before_metadata_read(requested)
        }

        fn after_metadata_read(&self, requested: u64, delivered: u64) -> CommandResult<()> {
            self.inner.after_metadata_read(requested, delivered)
        }
    }

    #[tokio::test]
    async fn metadata_budget_refusal_in_a_long_header_tail_preserves_the_runtime_failure() {
        use datafusion::arrow::array::StringArray;
        use datafusion::arrow::datatypes::{DataType, Field, Schema};
        use datafusion::arrow::record_batch::RecordBatch;
        use datafusion::parquet::arrow::ArrowWriter;
        use datafusion::parquet::basic::Compression;
        use datafusion::parquet::file::properties::{
            EnabledStatistics, WriterProperties, WriterVersion,
        };

        let directory = tempfile::tempdir().expect("isolated long-header fixture");
        let path = directory.path().join("wide-header-statistics.parquet");
        let schema = Arc::new(Schema::new(vec![Field::new("wide", DataType::Utf8, false)]));
        let values = StringArray::from_iter_values(["x".repeat(200), "y".repeat(200)]);
        let batch = RecordBatch::try_new(schema.clone(), vec![Arc::new(values)])
            .expect("two wide UTF8 rows");
        let properties = WriterProperties::builder()
            .set_writer_version(WriterVersion::PARQUET_2_0)
            .set_compression(Compression::UNCOMPRESSED)
            .set_dictionary_enabled(false)
            .set_statistics_enabled(EnabledStatistics::Page)
            .set_write_page_header_statistics(true)
            .set_statistics_truncate_length(None)
            .set_write_batch_size(1)
            .set_data_page_row_count_limit(1)
            .set_max_row_group_row_count(Some(2))
            .build();
        let mut writer = ArrowWriter::try_new(
            std::fs::File::create_new(&path).expect("create a new fixture"),
            schema,
            Some(properties),
        )
        .expect("writer with explicit Page-header statistics");
        writer.write(&batch).expect("write the two rows");
        writer.close().expect("finish the fixture before capture");

        let policy = OpenBudgetPolicy::default();
        let calibration =
            CaptureRuntime::new(&policy.policy_version, crate::capture_limits(&policy))
                .expect("real calibration runtime");
        let observer = Arc::new(ObserveInitialHeaderReads {
            inner: RuntimeControl {
                runtime: calibration.clone(),
                process_retained_bytes_at_start: None,
            },
            reads: Mutex::new(Vec::new()),
        });
        let (captured, _) =
            stage_with_control(path.clone(), 1, &policy, &calibration, observer.clone())
                .await
                .expect("calibrate actual source reads through the production adapter");
        let pages = serde_json::to_value(
            prisena_parquet::get_parquet_pages(&captured.subject, 0, 0, 0, 2)
                .expect("retained Page inventory"),
        )
        .expect("Page evidence serializes");
        assert_eq!(pages["total"].as_u64(), Some(2));
        let items = pages["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        assert!(
            items
                .iter()
                .all(|page| page["headerBytes"].as_u64().unwrap() > 64),
            "both actual headers extend past the stack prefix"
        );
        let (tail_requested, before_tail) = {
            let reads = observer.reads.lock().unwrap();
            assert_eq!(reads.len(), 2);
            assert_eq!(reads[0].0, 64, "Page scanning starts with the stack prefix");
            assert_eq!(
                reads[1].0, 256,
                "the long header requires a buffered tail read"
            );
            reads[1]
        };
        drop(captured);

        let mut limits = crate::capture_limits(&policy);
        limits.metadata_source_read_bytes = before_tail + tail_requested - 1;
        let runtime = CaptureRuntime::new(&policy.policy_version, limits)
            .expect("a runtime that admits the prefix but refuses its tail request");
        let error = stage_parquet_session(path, 2, &policy, &runtime)
            .await
            .err()
            .expect("the real metadata budget rejects capture inside the long header");
        assert!(error.contains("MetadataSourceReadBytes"), "{error}");
        assert!(
            !error.contains("Could not decode Parquet Page header"),
            "the source-budget failure survives Thrift's transport error: {error}"
        );
        let progress = runtime.progress();
        assert_eq!(progress.metadata_source_read_bytes, before_tail);
        assert_eq!(progress.retained_bytes, 0);
        assert_eq!(progress.reserved_retained_bytes, 0);
        assert_eq!(progress.working_bytes, 0);
        assert_eq!(progress.witnessed_subjects, 0);
        assert_eq!(progress.provider_paths, 0);
        assert_eq!(progress.outstanding_reservations, 0);
        assert_eq!(progress.open_subjects, 0);
        assert_eq!(progress.in_flight_blocking_tasks, 0);
    }

    /// Scheduling only: every liveness, progress and byte-accounting decision
    /// still runs through the production adapter and real CaptureRuntime.
    struct PauseInPageHeader {
        inner: RuntimeControl,
        paused_after_row_group: AtomicBool,
        reached: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
        resume: Mutex<std::sync::mpsc::Receiver<()>>,
    }

    impl ParquetCaptureControl for PauseInPageHeader {
        fn check_live(&self) -> CommandResult<()> {
            self.inner.check_live()
        }

        fn checkpoint(&self, completed: u64, total: Option<u64>) -> CommandResult<()> {
            self.inner.checkpoint(completed, total)
        }

        fn before_metadata_read(&self, bytes: u64) -> CommandResult<()> {
            self.inner.before_metadata_read(bytes)?;
            if self.inner.runtime.progress().completed_units > 0
                && !self.paused_after_row_group.swap(true, Ordering::Relaxed)
            {
                if let Some(reached) = self.reached.lock().unwrap().take() {
                    let _ = reached.send(());
                }
                let _ = self.resume.lock().unwrap().recv();
            }
            Ok(())
        }

        fn after_metadata_read(&self, requested: u64, delivered: u64) -> CommandResult<()> {
            self.inner.after_metadata_read(requested, delivered)
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn runtime_cancellation_during_page_scanning_drains_all_live_resources() {
        let policy = OpenBudgetPolicy::default();
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/prisena-demo.parquet");
        let fixture_path = path.clone();
        let fixture_policy = policy.parquet.clone();
        let expected_row_groups = tokio::task::spawn_blocking(move || {
            let (subject, _) = prisena_parquet::inspect_parquet_file_with_policy(
                &fixture_path,
                1,
                &fixture_policy,
            )
            .expect("inspect the fixture independently of the cancellation runtime");
            subject.structure_counts().row_groups as u64
        })
        .await
        .expect("fixture inspection completes");
        assert!(
            expected_row_groups > 1,
            "the fixture must allow mid-scan cancellation"
        );
        let runtime = CaptureRuntime::new(&policy.policy_version, crate::capture_limits(&policy))
            .expect("real capture runtime");
        let (reached, paused) = tokio::sync::oneshot::channel();
        let (resume, wait_for_resume) = std::sync::mpsc::channel();
        let control = Arc::new(PauseInPageHeader {
            inner: RuntimeControl {
                runtime: runtime.clone(),
                process_retained_bytes_at_start: None,
            },
            paused_after_row_group: AtomicBool::new(false),
            reached: Mutex::new(Some(reached)),
            resume: Mutex::new(wait_for_resume),
        });
        let worker_runtime = runtime.clone();
        let worker = tokio::spawn(async move {
            stage_with_control(path, 2, &policy, &worker_runtime, control).await
        });
        tokio::time::timeout(std::time::Duration::from_secs(10), paused)
            .await
            .expect("the worker reaches a Page header after completing a Row Group")
            .expect("the real capture reached the scheduling gate");
        let active = runtime.progress();
        assert!(active.completed_units > 0);
        assert_eq!(active.total_units, Some(expected_row_groups));
        assert_eq!(active.in_flight_blocking_tasks, 1);
        assert_eq!(active.open_subjects, 1);
        assert!(runtime.request_cancel());
        resume.send(()).expect("release the in-progress read");
        let error = worker
            .await
            .expect("capture task drains")
            .err()
            .expect("canceled capture produces no Session candidate");
        assert!(error.contains("canceled"), "{error}");
        let drained = runtime.cancel_and_drain().await;
        assert!(drained.cancel_requested);
        assert_eq!(drained.retained_bytes, 0);
        assert_eq!(drained.reserved_retained_bytes, 0);
        assert_eq!(drained.working_bytes, 0);
        assert_eq!(drained.witnessed_subjects, 0);
        assert_eq!(drained.provider_paths, 0);
        assert_eq!(drained.outstanding_reservations, 0);
        assert_eq!(drained.open_subjects, 0);
        assert_eq!(drained.in_flight_blocking_tasks, 0);
        // Completed work is evidence, not a live resource: retain it after drain.
        assert!(drained.metadata_source_read_bytes > 0);
        assert_eq!(drained.completed_units, active.completed_units);
    }
}
