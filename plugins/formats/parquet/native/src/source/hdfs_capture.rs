//! Native mapping to the Runtime's ACTUAL original HDFS Open/Format account.
//! No TaskContext, Query/local/S3 owner, CaptureRuntime, account or allowance is
//! constructed here. Source/readiness/FD admission remains in the Runtime/SDK.
use prisena_format_worker_runtime::{HdfsAllocationLoan, HdfsExecutionError, HdfsExecutionHandle};
use prisena_parquet::capture_funding::ParquetCaptureFunding;
use std::alloc::Layout;

pub(super) struct HdfsCaptureFunding {
    execution: HdfsExecutionHandle,
}
impl HdfsCaptureFunding {
    /// The caller obtains this sealed handle only from the actual registered
    /// AdapterJob and checks it matches that Job's move-only Reader input.
    /// This wrapper creates no source grant or constructor qualification.
    pub(super) fn original(execution: HdfsExecutionHandle) -> Self {
        Self { execution }
    }
    pub(super) fn execution(&self) -> &HdfsExecutionHandle {
        &self.execution
    }
}
impl ParquetCaptureFunding for HdfsCaptureFunding {
    type Loan = HdfsAllocationLoan;
    type Error = HdfsExecutionError;
    fn check_live(&self) -> Result<(), Self::Error> {
        self.execution.check_current()
    }
    fn reserve_working(&self, layout: Layout) -> Result<Self::Loan, Self::Error> {
        self.execution.reserve_working(layout)
    }
    fn reserve_retained(&self, layout: Layout) -> Result<Self::Loan, Self::Error> {
        self.execution.reserve_retained(layout)
    }
}
