//! A native rejection retains its SAME original through raw JSON bytes and
//! every controlled UI/native alias; no String outcome loses current custody.
use super::PreparedRetainedProjectionIngress;
use crate::hdfs_account::{CurrentNativeLoan, NativeRetainedResponsePayer};
use prisena_format_plugin_host::{
    NativeRetainedCurrentFailure, NativeRetainedCurrentFunding, WorkerConnectionError,
};
use std::alloc::Layout;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeRetainedUiError {
    Cancelled,
    Deadline,
    Capacity,
    Unqualified,
    Transport(WorkerConnectionError),
}
enum Custody {
    Before(PreparedRetainedProjectionIngress),
    Host(NativeRetainedCurrentFailure<PreparedRetainedProjectionIngress>),
    Response(
        prisena_format_plugin_host::NativeRetainedCurrentResponse<
            PreparedRetainedProjectionIngress,
        >,
    ),
}
impl Custody {
    fn uri(&self) -> Option<&str> {
        match self {
            Self::Before(v) => v.native_uri(),
            Self::Host(v) => v.native_response_uri(),
            Self::Response(v) => v.native_response_uri(),
        }
    }
    fn reserve(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> Result<CurrentNativeLoan, WorkerConnectionError> {
        match self {
            Self::Before(v) => v.reserve_future_host(layout, ipc),
            Self::Host(v) => v.reserve_future(layout, ipc),
            Self::Response(v) => v.reserve_future(layout, ipc),
        }
    }
    fn poison(&self) {
        match self {
            Self::Before(v) => v.poison_original(),
            Self::Host(v) => v.poison_original(),
            Self::Response(v) => v.poison_original(),
        }
    }
}
pub struct NativeRetainedOwnedError {
    custody: Custody,
    bytes: Option<Vec<u8>>,
    payment: Option<CurrentNativeLoan>,
    payer: NativeRetainedResponsePayer,
}
/// Owning in-place construction state. A small encoding error leaves this
/// exact original custody in place; no Box is allocated just to return Err.
pub struct NativeErrorRefused {
    pub error: NativeRetainedUiError,
    custody: Option<Custody>,
    attempted: bool,
}
impl NativeErrorRefused {
    pub fn after_response(
        response: prisena_format_plugin_host::NativeRetainedCurrentResponse<
            PreparedRetainedProjectionIngress,
        >,
        error: NativeRetainedUiError,
    ) -> Self {
        Self {
            error,
            custody: Some(Custody::Response(response)),
            attempted: false,
        }
    }
    pub fn before_dispatch(
        mut current: PreparedRetainedProjectionIngress,
        error: NativeRetainedUiError,
    ) -> Self {
        current.seal_new_reservations();
        Self {
            error,
            custody: Some(Custody::Before(current)),
            attempted: false,
        }
    }
    pub fn from_host(
        failure: NativeRetainedCurrentFailure<PreparedRetainedProjectionIngress>,
    ) -> Self {
        let error = NativeRetainedUiError::Transport(failure.error());
        Self {
            error,
            custody: Some(Custody::Host(failure)),
            attempted: false,
        }
    }
    pub fn poison_and_retain(self) {
        if let Some(custody) = &self.custody {
            custody.poison();
        }
        std::mem::forget(self);
    }
    /// One encoding attempt. On failure every original owner remains here,
    /// including any unknown source controls; the Err contains no ownership.
    pub fn try_encode(&mut self) -> Result<NativeRetainedOwnedError, NativeRetainedUiError> {
        if self.attempted {
            return Err(self.error);
        }
        self.attempted = true;
        let error = self.error;
        let custody = self.custody.as_ref().ok_or(error)?;
        if custody.uri().is_none() {
            return Err(error);
        }
        let fields = fields(error);
        let total = encoded_len(fields);
        let layout = Layout::array::<u8>(total).map_err(|_| error)?;
        let payment = custody.reserve(layout, total).map_err(|_| error)?;
        let payer = payment.native_response_payer();
        let mut bytes = Vec::with_capacity(total);
        encode(&mut bytes, fields);
        if bytes.len() != total || bytes.capacity() != total {
            drop(bytes);
            drop(payment);
            return Err(error);
        }
        let custody = self.custody.take().ok_or(error)?;
        Ok(NativeRetainedOwnedError {
            custody,
            bytes: Some(bytes),
            payment: Some(payment),
            payer,
        })
    }
}
impl NativeRetainedOwnedError {
    pub fn retain_current_controls(
        &self,
    ) -> Option<prisena_format_plugin_host::NativeRetainedCurrentControlHold> {
        match &self.custody {
            Custody::Before(_) => None,
            Custody::Host(v) => v.retain_current_controls(),
            Custody::Response(v) => v.retain_current_controls(),
        }
    }
    pub fn borrow_bytes(&self) -> &[u8] {
        self.bytes
            .as_deref()
            .expect("actual original-paid error bytes")
    }
    pub fn native_response_uri(&self) -> &str {
        self.custody.uri().expect("owned original URI")
    }
    pub fn payer(&self) -> NativeRetainedResponsePayer {
        self.payer.clone()
    }
    pub fn poison_original(&self) {
        self.payer.poison_original();
    }
}
impl Drop for NativeRetainedOwnedError {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.payer.poison_original();
            std::mem::forget(self.bytes.take());
            std::mem::forget(self.payment.take());
            return;
        }
        drop(self.bytes.take());
        drop(self.payment.take());
    }
}
#[derive(Clone, Copy)]
struct Fields {
    code: &'static str,
    subject: &'static str,
    operation: Option<(&'static str, &'static str)>,
}
/// Same fixed native error encoder, measured without constructing an error
/// DTO, byte buffer, current or native owner. Every reachable static category
/// participates, including the source-owned file-lease codes.
pub(in crate::host) fn source_output_layout() -> Result<Layout, NativeRetainedUiError> {
    use prisena_format_plugin_host::FileReadLeaseErrorKind as File;
    let mut maximum = 0;
    let mut inspect = |error| maximum = maximum.max(encoded_len(fields(error)));
    for error in [
        NativeRetainedUiError::Cancelled,
        NativeRetainedUiError::Deadline,
        NativeRetainedUiError::Capacity,
        NativeRetainedUiError::Unqualified,
    ] {
        inspect(error);
    }
    for error in [
        WorkerConnectionError::InvalidConfiguration,
        WorkerConnectionError::InvalidRequest,
        WorkerConnectionError::HandshakeMismatch,
        WorkerConnectionError::Conflict,
        WorkerConnectionError::NotFound,
        WorkerConnectionError::FailedPrecondition,
        WorkerConnectionError::PermissionDenied,
        WorkerConnectionError::CapacityExceeded,
        WorkerConnectionError::QueryExecutionBudgetExceeded,
        WorkerConnectionError::QueryResourcePolicyDraining,
        WorkerConnectionError::QueryMemoryOvercommitted,
        WorkerConnectionError::RequestTooLarge,
        WorkerConnectionError::ControlTimeout,
        WorkerConnectionError::TransferTimeout,
        WorkerConnectionError::HandshakeTimeout,
        WorkerConnectionError::ProtocolFailure,
        WorkerConnectionError::WorkerLost,
    ] {
        inspect(NativeRetainedUiError::Transport(error));
    }
    for error in [
        File::InvalidPolicy,
        File::InvalidPath,
        File::WrongType,
        File::UnsupportedMultiLink,
        File::SourceTooLarge,
        File::DeadlineExceeded,
        File::SourceChanged,
        File::RequiredSiblingPresent,
        File::UnsupportedLock,
        File::LockUnavailable,
        File::Io,
    ] {
        inspect(NativeRetainedUiError::Transport(
            WorkerConnectionError::FileReadLease(error),
        ));
    }
    Layout::array::<u8>(maximum).map_err(|_| NativeRetainedUiError::Capacity)
}
fn fields(error: NativeRetainedUiError) -> Fields {
    let (code, subject, operation) = match error {
        NativeRetainedUiError::Cancelled => ("operationCancelled", "retained-projection", None),
        NativeRetainedUiError::Deadline => ("operationInFlight", "worker-deadline", None),
        NativeRetainedUiError::Capacity => ("capacityExceeded", "worker-capacity", None),
        NativeRetainedUiError::Unqualified => {
            ("invalidAuthority", "retained-current-unqualified", None)
        }
        NativeRetainedUiError::Transport(error) => match error {
            WorkerConnectionError::FileReadLease(kind) => {
                let code = match kind {
                    prisena_format_plugin_host::FileReadLeaseErrorKind::SourceChanged => {
                        "sourceChanged"
                    }
                    prisena_format_plugin_host::FileReadLeaseErrorKind::DeadlineExceeded => {
                        "openDeadlineExceeded"
                    }
                    _ => kind.code(),
                };
                ("invalidAuthority", "source", Some((code, "source")))
            }
            WorkerConnectionError::InvalidConfiguration
            | WorkerConnectionError::InvalidRequest
            | WorkerConnectionError::HandshakeMismatch => {
                ("invalidIdentity", "worker-request", None)
            }
            WorkerConnectionError::Conflict => ("requestConflict", "job-conflict", None),
            WorkerConnectionError::NotFound => ("referenceNotFound", "worker-reference", None),
            WorkerConnectionError::FailedPrecondition => ("invalidState", "worker-state", None),
            WorkerConnectionError::PermissionDenied => ("permissionDenied", "worker-owner", None),
            WorkerConnectionError::CapacityExceeded => {
                ("capacityExceeded", "worker-capacity", None)
            }
            WorkerConnectionError::QueryExecutionBudgetExceeded => (
                "capacityExceeded",
                "query-resource-policy",
                Some(("queryExecutionBudgetExceeded", "query-resource-policy")),
            ),
            WorkerConnectionError::QueryResourcePolicyDraining => (
                "capacityExceeded",
                "query-resource-policy",
                Some(("queryResourcePolicyDraining", "query-resource-policy")),
            ),
            WorkerConnectionError::QueryMemoryOvercommitted => (
                "capacityExceeded",
                "query-resource-policy",
                Some(("queryMemoryOvercommitted", "query-resource-policy")),
            ),
            WorkerConnectionError::RequestTooLarge => ("payloadTooLarge", "job-request", None),
            WorkerConnectionError::ControlTimeout | WorkerConnectionError::TransferTimeout => {
                ("operationInFlight", "worker-deadline", None)
            }
            WorkerConnectionError::HandshakeTimeout
            | WorkerConnectionError::ProtocolFailure
            | WorkerConnectionError::WorkerLost => ("workerEpochFailed", "worker-epoch", None),
        },
    };
    Fields {
        code,
        subject,
        operation,
    }
}
const A: &[u8] = b"{\"code\":\"";
const B: &[u8] = b"\",\"subject\":\"";
const C: &[u8] = b"\"";
const D: &[u8] = b",\"operationFailure\":{\"code\":\"";
const E: &[u8] = b"\",\"detailOmitted\":false}";
fn encoded_len(f: Fields) -> usize {
    let base = A.len() + f.code.len() + B.len() + f.subject.len() + C.len() + 1;
    if let Some((code, subject)) = f.operation {
        base + D.len() + code.len() + B.len() + subject.len() + E.len()
    } else {
        base
    }
}
fn encode(out: &mut Vec<u8>, f: Fields) {
    out.extend_from_slice(A);
    out.extend_from_slice(f.code.as_bytes());
    out.extend_from_slice(B);
    out.extend_from_slice(f.subject.as_bytes());
    out.extend_from_slice(C);
    if let Some((code, subject)) = f.operation {
        out.extend_from_slice(D);
        out.extend_from_slice(code.as_bytes());
        out.extend_from_slice(B);
        out.extend_from_slice(subject.as_bytes());
        out.extend_from_slice(E);
    }
    out.push(b'}');
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owned_error_encoding_matches_existing_selected_host_error_wire_semantics() {
        for error in [
            WorkerConnectionError::WorkerLost,
            WorkerConnectionError::InvalidRequest,
            WorkerConnectionError::ControlTimeout,
            WorkerConnectionError::CapacityExceeded,
            WorkerConnectionError::QueryExecutionBudgetExceeded,
            WorkerConnectionError::FileReadLease(
                prisena_format_plugin_host::FileReadLeaseErrorKind::SourceChanged,
            ),
        ] {
            let expected =
                serde_json::to_value(super::super::SelectedHostError::from(error)).unwrap();
            let f = fields(NativeRetainedUiError::Transport(error));
            let mut out = Vec::with_capacity(encoded_len(f));
            encode(&mut out, f);
            assert_eq!(out.len(), encoded_len(f));
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&out).unwrap(),
                expected
            );
        }
    }
}
