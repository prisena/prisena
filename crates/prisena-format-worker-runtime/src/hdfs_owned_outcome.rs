//! Native Stage-F outcomes before external header/codec conversion. No raw
//! String/AdapterFailure conversion exists here; those require their own paid
//! actual constructor/transport owners, separately from the body payload.
use crate::{
    AdapterPayload, HdfsExecutionError, JobExecutionContext, RetainedProjectionContext,
    RetainedProjectionRequest, source_range::HdfsCompletionFence,
};
use std::alloc::Layout;

/// Complete inline ID. It allocates no heap and is minted only for the actual
/// Runtime Job by its private original Context and genuine completion fence.
pub struct OwnedHdfsSessionId {
    bytes: [u8; 128],
    len: u8,
}
impl OwnedHdfsSessionId {
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)])
            .expect("validated native Session ID")
    }
}
#[derive(Clone, Copy)]
struct FailureLabel {
    code: &'static str,
    subject: &'static str,
}
impl FailureLabel {
    fn new(code: &'static str, subject: &'static str) -> Self {
        fn valid(value: &str) -> bool {
            !value.is_empty()
                && value.len() <= 96
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
        }
        if valid(code) && valid(subject) {
            Self { code, subject }
        } else {
            Self {
                code: "nativeFailureInvariant",
                subject: "reader",
            }
        }
    }
}
pub enum OwnedHdfsOpenOutcome {
    Success(OwnedHdfsOpenSuccess),
    Failure(OwnedHdfsOpenFailure),
}
impl OwnedHdfsOpenOutcome {
    pub(crate) fn validate_cleanup_identity(
        &self,
        actual: &crate::HdfsExecutionHandle,
    ) -> Result<(), HdfsExecutionError> {
        match self {
            Self::Success(success) => actual.validate_completion_identity(&success.completion),
            Self::Failure(failure) => {
                if failure
                    ._original
                    .as_ref()
                    .is_some_and(|original| original.is_same_original(actual))
                {
                    Ok(())
                } else {
                    Err(HdfsExecutionError::Authority)
                }
            }
        }
    }

    /// Identity validation only; this issues no late allocation/codec allowance.
    pub fn validate_for_original(
        &self,
        actual: &crate::HdfsExecutionHandle,
    ) -> Result<(), HdfsExecutionError> {
        match self {
            Self::Success(success) => actual.validate_completion_fence(&success.completion),
            Self::Failure(failure) => {
                if failure
                    ._original
                    .as_ref()
                    .is_some_and(|original| original.is_same_original(actual))
                {
                    Ok(())
                } else {
                    Err(HdfsExecutionError::Authority)
                }
            }
        }
    }
}
pub struct OwnedHdfsOpenSuccess {
    payload: AdapterPayload,
    id: OwnedHdfsSessionId,
    completion: HdfsCompletionFence,
}
impl std::fmt::Debug for OwnedHdfsOpenSuccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedHdfsOpenSuccess")
            .field("encoded_bytes", &self.payload.len())
            .finish_non_exhaustive()
    }
}
impl OwnedHdfsOpenSuccess {
    pub fn payload(&self) -> &AdapterPayload {
        &self.payload
    }
    pub fn session_id(&self) -> &str {
        self.id.as_str()
    }
    pub fn completion(&self) -> &HdfsCompletionFence {
        &self.completion
    }
    pub(crate) fn into_native_parts(
        self,
    ) -> (AdapterPayload, OwnedHdfsSessionId, HdfsCompletionFence) {
        (self.payload, self.id, self.completion)
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
pub struct OwnedHdfsOpenSuccessRefused {
    pub error: HdfsExecutionError,
    pub payload: AdapterPayload,
    pub completion: HdfsCompletionFence,
}
impl std::fmt::Debug for OwnedHdfsOpenSuccessRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedHdfsOpenSuccessRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
pub struct OwnedHdfsOpenFailure {
    label: FailureLabel,
    _original: Option<crate::HdfsExecutionHandle>,
}
impl OwnedHdfsOpenFailure {
    pub(crate) fn for_original(original: crate::HdfsExecutionHandle, code: &'static str) -> Self {
        Self {
            label: FailureLabel::new(code, "reader"),
            _original: Some(original),
        }
    }
    pub fn code(&self) -> &str {
        self.label.code
    }
    pub fn subject(&self) -> &str {
        self.label.subject
    }
}
impl JobExecutionContext {
    pub fn owned_hdfs_open_success(
        &self,
        payload: AdapterPayload,
        session_id: &str,
        completion: HdfsCompletionFence,
    ) -> Result<OwnedHdfsOpenSuccess, OwnedHdfsOpenSuccessRefused> {
        let validate = (|| {
            let execution = self
                .original_hdfs_execution()
                .ok_or(HdfsExecutionError::Authority)?;
            self.validate_original_hdfs_execution(execution)?;
            execution.validate_completion_fence(&completion)?;
            payload
                .validate_native_hdfs_open(self, execution)
                .map_err(|_| HdfsExecutionError::Authority)?;
            if session_id.len() > 128 || !execution.matches_actual_session_id(session_id) {
                return Err(HdfsExecutionError::Authority);
            }
            Ok(())
        })();
        if let Err(error) = validate {
            return Err(OwnedHdfsOpenSuccessRefused {
                error,
                payload,
                completion,
            });
        }
        let mut bytes = [0; 128];
        bytes[..session_id.len()].copy_from_slice(session_id.as_bytes());
        Ok(OwnedHdfsOpenSuccess {
            payload,
            id: OwnedHdfsSessionId {
                bytes,
                len: session_id.len() as u8,
            },
            completion,
        })
    }
    /// Failure identity survives cancellation/deadline. This creates no late
    /// allocation allowance, success fence, producer join or header byte copy.
    pub fn owned_hdfs_open_failure(
        &self,
        code: &'static str,
        subject: &'static str,
    ) -> OwnedHdfsOpenFailure {
        OwnedHdfsOpenFailure {
            label: FailureLabel::new(code, subject),
            _original: self.original_hdfs_execution().cloned(),
        }
    }
}
pub enum OwnedHdfsProjectionOutcome {
    Success(OwnedHdfsProjectionSuccess),
    Failure(OwnedHdfsProjectionFailure),
}
impl OwnedHdfsProjectionOutcome {
    /// Failures may outlive callback closure/cancellation, but cannot acquire a
    /// new issuer or allocate after closure without their prior concrete escrow.
    pub fn validate_current_issuer(
        &self,
        actual: &RetainedProjectionContext,
    ) -> Result<(), crate::PayloadMemoryError> {
        let original = match self {
            Self::Success(success) => Some(&success._current),
            Self::Failure(failure) => failure._current.as_ref(),
        };
        if original.is_some_and(|original| original.is_same_operation(actual)) {
            Ok(())
        } else {
            Err(crate::PayloadMemoryError::Foreign)
        }
    }
}
pub struct OwnedHdfsProjectionSuccess {
    payload: AdapterPayload,
    _current: RetainedProjectionContext,
}
impl std::fmt::Debug for OwnedHdfsProjectionSuccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedHdfsProjectionSuccess")
            .field("encoded_bytes", &self.payload.len())
            .finish_non_exhaustive()
    }
}
impl OwnedHdfsProjectionSuccess {
    pub fn payload(&self) -> &AdapterPayload {
        &self.payload
    }
    pub(crate) fn into_native_payload(self) -> AdapterPayload {
        self.payload
    }
}
pub struct OwnedHdfsProjectionSuccessRefused {
    pub error: crate::PayloadMemoryError,
    pub payload: AdapterPayload,
}
impl std::fmt::Debug for OwnedHdfsProjectionSuccessRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedHdfsProjectionSuccessRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
pub struct OwnedHdfsProjectionFailure {
    label: FailureLabel,
    _current: Option<RetainedProjectionContext>,
}
impl OwnedHdfsProjectionFailure {
    pub fn code(&self) -> &str {
        self.label.code
    }
    pub fn subject(&self) -> &str {
        self.label.subject
    }
}
impl RetainedProjectionRequest {
    pub fn owned_hdfs_projection_success(
        &self,
        payload: AdapterPayload,
    ) -> Result<OwnedHdfsProjectionSuccess, OwnedHdfsProjectionSuccessRefused> {
        let validate = (|| {
            self.hdfs_session
                .as_ref()
                .ok_or(crate::PayloadMemoryError::Foreign)?
                .validate(self)?;
            let current = self
                .memory
                .as_ref()
                .ok_or(crate::PayloadMemoryError::Foreign)?;
            payload.validate_owned_current_projection(current)?;
            Ok(current.clone())
        })();
        match validate {
            Ok(current) => Ok(OwnedHdfsProjectionSuccess {
                payload,
                _current: current,
            }),
            Err(error) => Err(OwnedHdfsProjectionSuccessRefused { error, payload }),
        }
    }
    pub fn owned_hdfs_projection_failure(
        &self,
        code: &'static str,
        subject: &'static str,
    ) -> OwnedHdfsProjectionFailure {
        let current = self
            .hdfs_session
            .as_ref()
            .filter(|marker| marker.matches_issuer(self))
            .and(self.memory.as_ref())
            .cloned();
        OwnedHdfsProjectionFailure {
            label: FailureLabel::new(code, subject),
            _current: current,
        }
    }
}
/// Exact new inline caller fields; not a new reserve/credit/qualifier.
pub struct HdfsOwnedOutcomeLayouts {
    pub open: Layout,
    pub open_refused: Layout,
    pub projection: Layout,
    pub projection_refused: Layout,
}
pub fn hdfs_owned_outcome_layouts() -> HdfsOwnedOutcomeLayouts {
    HdfsOwnedOutcomeLayouts {
        open: Layout::new::<OwnedHdfsOpenOutcome>(),
        open_refused: Layout::new::<OwnedHdfsOpenSuccessRefused>(),
        projection: Layout::new::<OwnedHdfsProjectionOutcome>(),
        projection_refused: Layout::new::<OwnedHdfsProjectionSuccessRefused>(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection_memory::PayloadMemoryLedger;
    use std::sync::Arc;
    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    #[test]
    fn projection_owned_success_requires_nominal_payload_and_exact_current_marker() {
        let ledger =
            PayloadMemoryLedger::new(4096, 2, CancellationToken::new(), Arc::new(Notify::new()));
        let owner = ledger.open(CancellationToken::new()).unwrap();
        let current = owner.context();
        let request = RetainedProjectionRequest {
            operation_key: "retained.metadata".into(),
            session_id: "session-actual".into(),
            private_request: Vec::new(),
            memory: Some(current.clone()),
            hdfs_session: Some(
                crate::RetainedHdfsProjection::for_actual_retained_session(
                    "session-actual",
                    current.clone(),
                )
                .unwrap(),
            ),
            native_base: None,
        };
        let raw: AdapterPayload = vec![7u8; 8].into();
        let pointer = raw.as_slice().as_ptr();
        let refused = request.owned_hdfs_projection_success(raw).unwrap_err();
        assert_eq!(refused.error, crate::PayloadMemoryError::Foreign);
        assert_eq!(refused.payload.as_slice().as_ptr(), pointer);
        struct Value {
            bytes: Vec<u8>,
            _payment: crate::RetainedProjectionPermit,
        }
        impl AsRef<[u8]> for Value {
            fn as_ref(&self) -> &[u8] {
                &self.bytes
            }
        }
        let value = Value {
            bytes: vec![1; 8],
            _payment: current.reserve(8).unwrap(),
        };
        let pointer = value.bytes.as_ptr();
        let payload = current.retain_owned_payload(value, 8).unwrap();
        let success = request.owned_hdfs_projection_success(payload).unwrap();
        assert_eq!(success.payload().as_slice().as_ptr(), pointer);
        assert!(ledger.usage().reserved > 8);
        drop(success);
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn canceled_projection_failure_keeps_current_identity_without_allocating_strings_or_credit() {
        let ledger =
            PayloadMemoryLedger::new(4096, 1, CancellationToken::new(), Arc::new(Notify::new()));
        let cancellation = CancellationToken::new();
        let owner = ledger.open(cancellation.clone()).unwrap();
        let current = owner.context();
        let request = RetainedProjectionRequest {
            operation_key: "retained.metadata".into(),
            session_id: "session-actual".into(),
            private_request: Vec::new(),
            memory: Some(current.clone()),
            hdfs_session: Some(
                crate::RetainedHdfsProjection::for_actual_retained_session(
                    "session-actual",
                    current.clone(),
                )
                .unwrap(),
            ),
            native_base: None,
        };
        cancellation.cancel();
        let before = ledger.usage();
        let failure = request.owned_hdfs_projection_failure("canceled", "reader");
        assert_eq!(failure.code(), "canceled");
        assert_eq!(failure.subject(), "reader");
        assert!(
            failure
                ._current
                .as_ref()
                .unwrap()
                .is_same_operation(&current)
        );
        assert_eq!(ledger.usage(), before);
    }
}
