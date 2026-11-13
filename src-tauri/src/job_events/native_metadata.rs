//! Projection of the ACTUAL Rust Job DTO into closed native metadata. No
//! owned DTO/String clone, arbitrary JSON, script or fabricated Reached guard.
use super::*;
use tauri::ipc::reader_test_job::{
    ReaderJobDiagnostic, ReaderJobEvent, ReaderJobFailure, ReaderJobProgress, ReaderJobStage,
    ReaderJobState, ReaderJobTiming,
};
fn timing(value: &FormatJobWorkerTiming) -> ReaderJobTiming {
    // Exhaustive source destructuring makes a new real field a compile error,
    // rather than silently omitting its evidence from native terminal output.
    let FormatJobWorkerTiming {
        execution_micros,
        finalization_micros,
        private_result_bytes,
        open_source_micros,
        open_read_micros,
        open_decode_micros,
        open_capture_micros,
        open_document_micros,
        query_queue_wait_micros,
        query_plan_micros,
        query_execute_micros,
        query_encode_micros,
        query_metrics_micros,
    } = value;
    ReaderJobTiming([
        *execution_micros,
        *finalization_micros,
        *private_result_bytes,
        *open_source_micros,
        *open_read_micros,
        *open_decode_micros,
        *open_capture_micros,
        *open_document_micros,
        *query_queue_wait_micros,
        *query_plan_micros,
        *query_execute_micros,
        *query_encode_micros,
        *query_metrics_micros,
    ])
}
fn diagnostic(
    value: &prisena_format_plugin_host::contract::OperationDiagnosticV1,
) -> ReaderJobDiagnostic<'_> {
    use prisena_format_plugin_host::contract::{OperationDiagnosticV1, OperationFailureStage};
    let OperationDiagnosticV1 {
        stage,
        message,
        truncated,
    } = value;
    ReaderJobDiagnostic {
        stage: match stage {
            OperationFailureStage::Planning => ReaderJobStage::Planning,
            OperationFailureStage::Execution => ReaderJobStage::Execution,
            OperationFailureStage::Projection => ReaderJobStage::Projection,
        },
        message,
        truncated: *truncated,
    }
}
pub(super) fn borrow_event(event: &FormatJobEvent) -> Option<ReaderJobEvent<'_>> {
    Some(match event {
        // Owned DTOs cannot bypass the actual original-paid evidence slot.
        FormatJobEvent::ReaderTestEvidence { .. } => return None,
        FormatJobEvent::ReaderTestReached {
            job_id: _,
            reached: _,
        } => return None,
        FormatJobEvent::Submitted { job_id } => ReaderJobEvent::Submitted { job: job_id },
        FormatJobEvent::Progress {
            job_id,
            state,
            phase,
            completed,
            total,
            current_table,
            current_format,
            acknowledged_rows,
            completed_outputs,
            total_outputs,
        } => ReaderJobEvent::Progress {
            job: job_id,
            progress: ReaderJobProgress {
                state: match state {
                    FormatJobProgressState::Queued => ReaderJobState::Queued,
                    FormatJobProgressState::AwaitingCredentials => {
                        ReaderJobState::AwaitingCredentials
                    }
                    FormatJobProgressState::CopyingSource => ReaderJobState::CopyingSource,
                    FormatJobProgressState::Running => ReaderJobState::Running,
                    FormatJobProgressState::Canceling => ReaderJobState::Canceling,
                },
                phase: phase.as_deref(),
                completed: completed.as_deref(),
                total: total.as_deref(),
                current_table: current_table.as_deref(),
                current_format: current_format.as_deref(),
                acknowledged_rows: *acknowledged_rows,
                completed_outputs: *completed_outputs,
                total_outputs: *total_outputs,
            },
        },
        FormatJobEvent::Completed {
            job_id,
            worker_timing,
        } => ReaderJobEvent::Completed {
            job: job_id,
            timing: worker_timing.as_ref().map(timing),
        },
        FormatJobEvent::Canceled {
            job_id,
            result_available,
        } => ReaderJobEvent::Canceled {
            job: job_id,
            result_available: *result_available,
        },
        FormatJobEvent::Failed {
            job_id,
            code,
            subject,
            diagnostic: detail,
            detail_omitted,
            worker_timing,
            result_available,
        } => ReaderJobEvent::Failed {
            job: job_id,
            failure: ReaderJobFailure {
                code,
                subject: subject.as_deref(),
                diagnostic: detail.as_ref().map(diagnostic),
                detail_omitted: *detail_omitted,
                timing: worker_timing.as_ref().map(timing),
                result_available: *result_available,
            },
        },
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use tauri::ipc::reader_test_job::ReaderJobScript;
    fn assert_same(event: FormatJobEvent) {
        assert_same_at(event, 77, 9);
    }
    fn assert_same_at(event: FormatJobEvent, callback: u32, index: usize) {
        let mut script = ReaderJobScript::empty();
        script
            .fill(callback, index, borrow_event(&event).unwrap())
            .unwrap();
        assert!(
            script.units().len() <= tauri::ipc::reader_test_job::READER_JOB_UNITS,
            "valid full Rust DTO never truncates"
        );
        let script = String::from_utf16(script.units()).unwrap();
        let prefix = format!("window.__TAURI_INTERNALS__.runCallback({callback},{{ message: ");
        let suffix = format!(", index: {index} }})");
        let json = script
            .strip_prefix(&prefix)
            .unwrap()
            .strip_suffix(&suffix)
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(json).unwrap(),
            serde_json::to_value(event).unwrap()
        );
    }
    #[test]
    fn actual_rust_failure_projection_preserves_every_timing_diagnostic_and_flag() {
        use prisena_format_plugin_host::contract::{OperationDiagnosticV1, OperationFailureStage};
        let timing = FormatJobWorkerTiming {
            execution_micros: Some(1),
            finalization_micros: Some(2),
            private_result_bytes: Some(3),
            open_source_micros: Some(4),
            open_read_micros: Some(5),
            open_decode_micros: Some(6),
            open_capture_micros: Some(7),
            open_document_micros: Some(8),
            query_queue_wait_micros: Some(9),
            query_plan_micros: Some(10),
            query_execute_micros: Some(11),
            query_encode_micros: Some(12),
            query_metrics_micros: Some(13),
        };
        assert_same(FormatJobEvent::Failed {
            job_id: "job-real".into(),
            code: "failure\"code".into(),
            subject: Some("public\nsubject".into()),
            diagnostic: OperationDiagnosticV1::public_message(
                OperationFailureStage::Projection,
                "public \"diagnostic\" \\ with\nnewline\u{2028}",
            ),
            detail_omitted: true,
            worker_timing: Some(timing.clone()),
            result_available: true,
        });
        assert_same(FormatJobEvent::Completed {
            job_id: "job-real".into(),
            worker_timing: Some(timing),
        });
        assert_same(FormatJobEvent::Canceled {
            job_id: "job-real".into(),
            result_available: false,
        });
        assert_same(FormatJobEvent::Canceled {
            job_id: "job-real".into(),
            result_available: true,
        });
    }
    #[test]
    fn actual_rust_progress_projection_preserves_all_optional_fields_and_large_exact_decimals() {
        assert_same(FormatJobEvent::Progress {
            job_id: "job-real".into(),
            state: FormatJobProgressState::CopyingSource,
            phase: Some("copy\tphase".into()),
            completed: Some("99999999999999999999".into()),
            total: Some("99999999999999999999".into()),
            current_table: Some("tbl-水".into()),
            current_format: Some("parquet".into()),
            acknowledged_rows: Some(u64::MAX),
            completed_outputs: Some(u32::MAX),
            total_outputs: Some(u32::MAX),
        });
        assert_same(FormatJobEvent::Progress {
            job_id: "job-real".into(),
            state: FormatJobProgressState::Running,
            phase: None,
            completed: None,
            total: None,
            current_table: None,
            current_format: None,
            acknowledged_rows: None,
            completed_outputs: None,
            total_outputs: None,
        });
        assert_same(FormatJobEvent::Submitted {
            job_id: "job-real".into(),
        });
    }
    #[test]
    fn actual_extreme_failed_dto_fits_without_losing_any_diagnostic_or_timing_byte() {
        use prisena_format_plugin_host::contract::{OperationDiagnosticV1, OperationFailureStage};
        let micros = 3_600_000_000;
        let timing = FormatJobWorkerTiming {
            execution_micros: Some(micros),
            finalization_micros: Some(micros),
            private_result_bytes: Some(1024 * 1024 * 1024),
            open_source_micros: Some(micros),
            open_read_micros: Some(micros),
            open_decode_micros: Some(micros),
            open_capture_micros: Some(micros),
            open_document_micros: Some(micros),
            query_queue_wait_micros: Some(micros),
            query_plan_micros: Some(micros),
            query_execute_micros: Some(micros),
            query_encode_micros: Some(micros),
            query_metrics_micros: Some(micros),
        };
        let diagnostic = OperationDiagnosticV1 {
            stage: OperationFailureStage::Projection,
            message: "\"\\".repeat(1024),
            truncated: true,
        };
        assert_eq!(diagnostic.message.len(), 2048);
        assert!(diagnostic.is_valid());
        let event = FormatJobEvent::Failed {
            job_id: "a".repeat(96),
            code: "\"".repeat(96),
            subject: Some("\u{1}".repeat(256)),
            diagnostic: Some(diagnostic),
            detail_omitted: true,
            worker_timing: Some(timing),
            result_available: true,
        };
        assert_same_at(event, u32::MAX, 9_007_199_254_740_991);
    }
}
