//! Nominal native handoffs from actual Runtime contexts; no amount/field creates
//! Source, profile admission, a payer or a second operation/account.
use crate::{
    HdfsExecutionError, JobExecutionContext, NativeHdfsBaseUse, NativeProjectionBaseUse,
    RetainedProjectionContext,
};
use std::alloc::Layout;

/// Three independent actual factory roots, all paid by this SAME original
/// execution. A native Session retains none of these operation contexts.
pub struct HdfsSessionNativeBases {
    _outer: NativeHdfsBaseUse,
    native: NativeHdfsBaseUse,
    admission: NativeHdfsBaseUse,
}
impl HdfsSessionNativeBases {
    pub fn native(&self) -> &NativeHdfsBaseUse {
        &self.native
    }
    pub fn admission(&self) -> &NativeHdfsBaseUse {
        &self.admission
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
    pub(crate) fn validate(&self, context: &JobExecutionContext) -> Result<(), HdfsExecutionError> {
        context.validate_bound_native_base(&self._outer)?;
        context.validate_bound_native_base(&self.native)?;
        context.validate_bound_native_base(&self.admission)
    }
}
pub struct HdfsSessionNativeBasesRefused {
    pub error: HdfsExecutionError,
    pub outer: NativeHdfsBaseUse,
    pub native: NativeHdfsBaseUse,
    pub admission: NativeHdfsBaseUse,
}
impl std::fmt::Debug for HdfsSessionNativeBasesRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HdfsSessionNativeBasesRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
impl JobExecutionContext {
    pub fn bind_hdfs_session_bases(
        &self,
        outer: NativeHdfsBaseUse,
        native: NativeHdfsBaseUse,
        admission: NativeHdfsBaseUse,
    ) -> Result<HdfsSessionNativeBases, HdfsSessionNativeBasesRefused> {
        let validate = (|| {
            if outer.is_same_root(&native)
                || outer.is_same_root(&admission)
                || native.is_same_root(&admission)
            {
                return Err(HdfsExecutionError::Authority);
            }
            self.validate_bound_native_base(&outer)?;
            self.validate_bound_native_base(&native)?;
            self.validate_bound_native_base(&admission)
        })();
        if let Err(error) = validate {
            return Err(HdfsSessionNativeBasesRefused {
                error,
                outer,
                native,
                admission,
            });
        }
        Ok(HdfsSessionNativeBases {
            _outer: outer,
            native,
            admission,
        })
    }
}
/// Private actual-Runtime retained Session identity plus the exact CURRENT
/// source-free issuer. It contains no Source/old Open execution or reader FD.
pub struct RetainedHdfsProjection {
    session: [u8; 128],
    len: u8,
    current: RetainedProjectionContext,
}
impl RetainedHdfsProjection {
    pub(crate) fn for_actual_retained_session(
        session: &str,
        current: RetainedProjectionContext,
    ) -> Result<Self, HdfsExecutionError> {
        if !prisena_format_plugin_contract::grpc::valid_wire_id(session, 128) {
            return Err(HdfsExecutionError::Authority);
        }
        let mut id = [0; 128];
        id[..session.len()].copy_from_slice(session.as_bytes());
        Ok(Self {
            session: id,
            len: session.len() as u8,
            current,
        })
    }
    pub(crate) fn matches_issuer(&self, request: &crate::RetainedProjectionRequest) -> bool {
        request.memory.as_ref().is_some_and(|current| {
            request.session_id.as_bytes() == &self.session[..usize::from(self.len)]
                && self.current.is_same_operation(current)
        })
    }
    pub fn validate(
        &self,
        request: &crate::RetainedProjectionRequest,
    ) -> Result<(), crate::PayloadMemoryError> {
        let current = request
            .memory
            .as_ref()
            .ok_or(crate::PayloadMemoryError::Foreign)?;
        if request.session_id.as_bytes() != &self.session[..usize::from(self.len)]
            || !self.current.is_same_operation(current)
        {
            return Err(crate::PayloadMemoryError::Foreign);
        }
        current.checkpoint()
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
/// Exact current-payer check for the native root supplied to a retained call.
pub(crate) fn validate_projection_base(
    request: &crate::RetainedProjectionRequest,
    base: &NativeProjectionBaseUse,
) -> Result<(), crate::PayloadMemoryError> {
    let current = request
        .memory
        .as_ref()
        .ok_or(crate::PayloadMemoryError::Foreign)?;
    base.validate_current_issuer(current)
}

/// Exact caller layouts for independent source/capacity qualification. These
/// named layouts neither sum themselves into credit nor create a native payer.
pub struct HdfsNativeHandoffLayouts {
    pub adapter_job: Layout,
    pub execution_context: Layout,
    pub session_bases: Layout,
    pub bind_refused: Layout,
    pub retained_request: Layout,
    pub retained_marker: Layout,
    pub session_commit_guard: Layout,
}
pub fn hdfs_native_handoff_layouts() -> HdfsNativeHandoffLayouts {
    HdfsNativeHandoffLayouts {
        adapter_job: Layout::new::<crate::AdapterJob>(),
        execution_context: Layout::new::<JobExecutionContext>(),
        session_bases: Layout::new::<HdfsSessionNativeBases>(),
        bind_refused: Layout::new::<HdfsSessionNativeBasesRefused>(),
        retained_request: Layout::new::<crate::RetainedProjectionRequest>(),
        retained_marker: Layout::new::<RetainedHdfsProjection>(),
        session_commit_guard: Layout::new::<crate::NativeHdfsSessionCommit<'static>>(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        native_hdfs_base::{
            NativeHdfsBaseCensus, NativeHdfsBaseOwner, NativeHdfsBaseRoot, NativeHdfsBaseTracker,
        },
        projection_memory::PayloadMemoryLedger,
    };
    use std::sync::{Arc, Mutex};
    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    struct Root {
        tracker: NativeHdfsBaseTracker,
        mutex: Mutex<()>,
    }
    impl NativeHdfsBaseRoot for Root {
        fn native_hdfs_tracker(&self) -> &NativeHdfsBaseTracker {
            &self.tracker
        }
        fn native_hdfs_tracker_mut(&mut self) -> &mut NativeHdfsBaseTracker {
            &mut self.tracker
        }
        fn native_hdfs_components(
            &self,
            census: &mut NativeHdfsBaseCensus,
        ) -> Result<(), HdfsExecutionError> {
            census.eager_or_lazy_native_mutex(&self.mutex)
        }
    }
    #[test]
    fn retained_marker_and_native_base_require_exact_current_issuer_and_session_echo() {
        // This source-free issuer fixture creates no HDFS Source, account,
        // imported FD, qualified profile or public marker constructor.
        let ledger = PayloadMemoryLedger::new(
            64 * 1024,
            3,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let owner = ledger.open(CancellationToken::new()).unwrap();
        let current = owner.context();
        let factory = NativeHdfsBaseOwner::new_non_hdfs(Root {
            tracker: NativeHdfsBaseTracker::default(),
            mutex: Mutex::new(()),
        })
        .unwrap();
        let root = factory.alias();
        let base = root.adopt_current_projection_base(&current).unwrap();
        let mut request = crate::RetainedProjectionRequest {
            operation_key: "retained.metadata".into(),
            session_id: "session-actual".into(),
            private_request: Vec::new(),
            memory: Some(current.clone()),
            hdfs_session: Some(
                RetainedHdfsProjection::for_actual_retained_session(
                    "session-actual",
                    current.clone(),
                )
                .unwrap(),
            ),
            native_base: Some(base),
        };
        request
            .hdfs_session
            .as_ref()
            .unwrap()
            .validate(&request)
            .unwrap();
        request.session_id = "session-other".into();
        assert_eq!(
            request.hdfs_session.as_ref().unwrap().validate(&request),
            Err(crate::PayloadMemoryError::Foreign)
        );
        assert!(request.native_base.is_some());
        request.session_id = "session-actual".into();
        let other = ledger.open(CancellationToken::new()).unwrap();
        request.memory = Some(other.context());
        assert!(request.take_native_hdfs_base().is_err());
        assert!(request.native_base.is_some());
        request.memory = Some(current);
        let base = request.take_native_hdfs_base().unwrap();
        assert!(request.native_base.is_none());
        drop(base);
        drop(request);
        drop(root);
        factory.into_retirement().retire_after_join().unwrap();
        assert_eq!(ledger.usage().reserved, 0);
    }
}
