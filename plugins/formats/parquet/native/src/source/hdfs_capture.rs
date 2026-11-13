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

// Actual named Open consumer. This composes only the genuine imported execution
// with the sealed capture and its context-owned response, never a raw Schema,
// legacy Subject, replacement account or a caller-supplied price/qualified flag.
use crate::document::{
    OpenAccount,
    hdfs_funded::{self, EncodedOpen},
};
use prisena_format_worker_runtime::{
    AdapterPayload, JobExecutionContext, OpenResponseRetirement, OriginalValueRetirement,
};
use prisena_parquet::capture_funding::{FundedParquetSubject, ParquetCaptureRetirement};

pub(super) struct PendingHdfsOpen {
    capture: FundedParquetSubject<HdfsAllocationLoan>,
    payload: AdapterPayload,
}
pub(crate) struct CompletedHdfsOpen {
    capture: FundedParquetSubject<HdfsAllocationLoan>,
    payload: AdapterPayload,
    completion: prisena_format_worker_runtime::source_range::HdfsCompletionFence,
}
impl PendingHdfsOpen {
    // A real final fence must match the SAME actual original operation. Neither
    // a Context identity check nor a decoder/EOF result can establish this.
    pub(super) fn complete(
        self,
        execution: &HdfsExecutionHandle,
        completion: prisena_format_worker_runtime::source_range::HdfsCompletionFence,
    ) -> Result<CompletedHdfsOpen, OpenPreparationError> {
        execution
            .validate_completion_fence(&completion)
            .map_err(OpenPreparationError::Current)?;
        Ok(CompletedHdfsOpen {
            capture: self.capture,
            payload: self.payload,
            completion,
        })
    }
}
impl CompletedHdfsOpen {
    pub(crate) fn into_parts(
        self,
    ) -> (
        FundedParquetSubject<HdfsAllocationLoan>,
        AdapterPayload,
        prisena_format_worker_runtime::source_range::HdfsCompletionFence,
    ) {
        (self.capture, self.payload, self.completion)
    }
}
struct HdfsOpenValues {
    capture: ParquetCaptureRetirement<HdfsAllocationLoan>,
    response: OpenResponseRetirement<EncodedOpen<HdfsAllocationLoan>>,
}
impl OriginalValueRetirement for HdfsOpenValues {
    fn try_retire(&mut self) -> bool {
        let capture = self.capture.try_retire();
        let response = self.response.try_retire();
        capture && response
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum OpenPreparationError {
    Current(HdfsExecutionError),
    Model(hdfs_funded::Failure),
    MissingReceiver,
    Response,
    Registration(HdfsExecutionError),
    UnresolvedPrivateValues,
}

pub(super) fn prepare_open(
    capture: FundedParquetSubject<HdfsAllocationLoan>,
    funding: &HdfsCaptureFunding,
    context: &JobExecutionContext,
    payload_limit: u64,
) -> Result<PendingHdfsOpen, OpenPreparationError> {
    context
        .validate_original_hdfs_execution(funding.execution())
        .map_err(OpenPreparationError::Current)?;
    let account = OpenAccount {
        retained_bytes: capture.semantic_retained_bytes(),
        counts: capture.structure_counts(),
    };
    let model =
        hdfs_funded::build(&capture, funding, &account).map_err(OpenPreparationError::Model)?;
    let encoded = model
        .encode(payload_limit)
        .map_err(OpenPreparationError::Model)?;
    let capacity = encoded
        .owned_heap_capacity_bytes()
        .map_err(OpenPreparationError::Model)?;
    let receiver = context
        .open_result_receiver()
        .ok_or(OpenPreparationError::MissingReceiver)?;
    let (payload, response) =
        match receiver.retain_hdfs_owner(context, funding.execution(), encoded, capacity) {
            Ok(value) => value,
            Err(refused) => {
                drop(refused);
                return Err(OpenPreparationError::Response);
            }
        };
    let values = HdfsOpenValues {
        capture: capture.retirement(),
        response,
    };
    match funding.execution().retain_original_value(values) {
        Ok(()) => Ok(PendingHdfsOpen { capture, payload }),
        Err(mut refused) => {
            // Known non-publication refusal returns the exact observer. Private
            // aliases must physically die BEFORE it can retire their canonical
            // controls. Consuming/dropping a still-unresolved token here leaks
            // a real original debt; it cannot be treated as a normal refusal.
            drop(payload);
            drop(capture);
            if !refused.owner.try_retire() {
                std::mem::forget(refused.owner);
                return Err(OpenPreparationError::UnresolvedPrivateValues);
            }
            Err(OpenPreparationError::Registration(refused.error))
        }
    }
}

/// Native internal failure is inline and allocation-free on EVERY error path.
/// No AdapterFailure/String/JSON conversion is allowed here. Actual SDK result/
/// failure publication must attach its separately prepaid original output owner;
/// that framework seam is still a closed qualification gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HdfsOpenFailure {
    code: &'static str,
    subject: &'static str,
}
impl HdfsOpenFailure {
    pub(super) const fn new(code: &'static str, subject: &'static str) -> Self {
        Self { code, subject }
    }
    pub(crate) fn code(&self) -> &'static str {
        self.code
    }
    pub(crate) fn subject(&self) -> &'static str {
        self.subject
    }
}

pub(in crate::source) fn capture_owner_source_layouts() -> [Layout; 6] {
    [
        Layout::new::<HdfsCaptureFunding>(),
        Layout::new::<PendingHdfsOpen>(),
        Layout::new::<CompletedHdfsOpen>(),
        Layout::new::<HdfsOpenValues>(),
        Layout::new::<OpenResponseRetirement<EncodedOpen<HdfsAllocationLoan>>>(),
        Layout::new::<OpenPreparationError>(),
    ]
}
