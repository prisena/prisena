//! Component-only actual Host current and existing owning error encoder.
//! No Source/Session/Reader/Ready/accepted Job or native retirement fact.
use super::*;
use crate::hdfs_account::{OperationSnapshot, RetainedFuturePlan};

/// A readonly alias to the SAME genuine root-free Host operation used by the
/// actual before-dispatch error below. Not a payer, ingress or source factory.
#[doc(hidden)]
pub struct NativeRetainedUiFinancialOriginal {
    original: OperationAccount,
}
impl NativeRetainedUiFinancialOriginal {
    /// Only a component financial insufficiency input. `capacity` and `ipc`
    /// never enter the production qualifier, a Some profile or actual ingress.
    /// The returned owner is the existing real before-dispatch error custody;
    /// no fabricated success outcome or replacement freeing protocol is used.
    pub fn before_dispatch_error(
        capacity: Layout,
        ipc: usize,
    ) -> Result<(Self, super::super::NativeErrorRefused), SelectedHostError> {
        let uri: http::Uri = "ipc://localhost/project_retained_format_evidence?financial=component"
            .parse()
            .map_err(|_| current_error(SelectedHostErrorCode::InvalidState))?;
        let object = crate::host_api::PrivatePayloadObject::new();
        let mut ingress = PreparedRetainedProjectionIngress::encode_native(
            [
                "financial-window",
                "parquet.document",
                "financial-handle",
                "financial-session",
                "financial-epoch",
            ],
            &object,
            Some(&uri),
        )?;
        // This component never traverses production source selection/dispatch.
        // Do not expose the ingress or its independently selected plan.
        ingress.source_future = None;
        ingress
            .original
            .install_retained_ui_future(RetainedFuturePlan {
                capacity,
                ipc_bytes: ipc,
            })
            .map_err(|_| current_error(SelectedHostErrorCode::CapacityExceeded))?;
        let observer = Self {
            original: ingress.original.clone(),
        };
        let refusal = super::super::NativeErrorRefused::before_dispatch(
            ingress,
            super::super::NativeRetainedUiError::Capacity,
        );
        Ok((observer, refusal))
    }
    pub fn snapshot(&self) -> OperationSnapshot {
        self.original.snapshot()
    }
    /// Actual used byte/IPC debt, loan count, control-gone and parent-retired
    /// state. None is unavailable and must never be counted as a passed check.
    /// No mutation, receipt, raw account/payer export or Drop callback exists.
    pub fn future_state(&self) -> Option<(usize, usize, usize, bool, bool)> {
        self.original.retained_financial_state()
    }
}
