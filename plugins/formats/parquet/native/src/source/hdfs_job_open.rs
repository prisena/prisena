//! Actual AdapterJob entry for the closed StageF default-request pipeline.
//! No fabricated Job/Task/account/Source, legacy Subject or fallback transport.
use super::hdfs_capture::{CompletedHdfsOpen, HdfsOpenFailure};
use super::hdfs_capture_inputs::{InputError, NativeCaptureInputs};
use super::hdfs_open_request::DefaultOpen;
use prisena_format_worker_runtime::{AdapterJob, JobExecutionContext};

pub(crate) struct CompletedNativeHdfsOpen {
    pub(crate) completed: CompletedHdfsOpen,
    pub(crate) projection_limit: usize,
}
/// All early failure values are inline static descriptors. Conversion to an
/// externally returned owned failure is deliberately NOT provided: its actual
/// framework/header/IPC keeper remains a separate original-funded gate.
pub(crate) fn capture_from_job(
    job: &mut AdapterJob,
    context: &JobExecutionContext,
) -> Result<CompletedNativeHdfsOpen, HdfsOpenFailure> {
    let execution = job
        .hdfs_execution
        .as_ref()
        .ok_or_else(|| HdfsOpenFailure::new("hdfsOriginalExecutionMissing", "open"))?
        .clone();
    let original = job
        .reader_input
        .as_ref()
        .ok_or_else(|| HdfsOpenFailure::new("hdfsOriginalInputMissing", "open"))?;
    if !execution.is_same_original(original.execution()) {
        return Err(HdfsOpenFailure::new("hdfsOriginalJobMismatch", "open"));
    }
    context
        .validate_original_hdfs_execution(&execution)
        .map_err(|_| HdfsOpenFailure::new("hdfsOriginalContextMismatch", "open"))?;
    execution
        .check_current()
        .map_err(|_| HdfsOpenFailure::new("hdfsSourceEnded", "open"))?;
    let request = DefaultOpen::parse(&job.private_request, job.read_policy)
        .map_err(|_| HdfsOpenFailure::new("hdfsDefaultRequestUnsupported", "open"))?;
    let source = job
        .source
        .as_ref()
        .ok_or_else(|| HdfsOpenFailure::new("hdfsOriginalSourceMissing", "open"))?;
    let inputs =
        NativeCaptureInputs::derive(source, &job.job_id, &execution, context).map_err(|error| {
            let code = match error {
                InputError::Execution(_) => "hdfsOriginalContextEnded",
                InputError::Source => "hdfsOriginalSourceInvalid",
                InputError::Time => "hdfsOriginalTimeInvalid",
                InputError::Arithmetic => "hdfsOriginalInputOverflow",
                InputError::Allocation => "hdfsOriginalInputAllocation",
            };
            HdfsOpenFailure::new(code, "open")
        })?;
    // Exact genuine move-only input is consumed once, after Context/current and
    // all allocation-free profile checks; its Source is the actual same Job's.
    let input = job
        .reader_input
        .take()
        .ok_or_else(|| HdfsOpenFailure::new("hdfsOriginalInputMissing", "open"))?;
    let completed = super::reader_range::hdfs::capture_open(
        input,
        execution,
        context,
        job.result_policy.payload_bytes,
        inputs.provenance(),
        inputs.session_id(),
        &request.budget,
    )?;
    Ok(CompletedNativeHdfsOpen {
        completed,
        projection_limit: request.projection_limit,
    })
}

pub(crate) fn job_capture_source_layouts() -> [std::alloc::Layout; 2] {
    [
        std::alloc::Layout::new::<CompletedNativeHdfsOpen>(),
        std::alloc::Layout::new::<DefaultOpen>(),
    ]
}
