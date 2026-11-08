//! SAME original sealed bootstrap, ONLY actual source PING cells/ACK stage.
//! Persistent epoch staging has its distinct Host prior loan, never this scope.
use crate::{HdfsBootstrapLoan, HdfsBootstrapScope, HdfsExecutionError, HdfsExecutionHandle};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, RequestedLayout, ScopeRef,
};
use std::{alloc::Layout, mem::ManuallyDrop, sync::Arc};
struct Bridge {
    escrow: HdfsBootstrapScope,
    arc_fee: Option<HdfsBootstrapLoan>,
    box_fee: Option<HdfsBootstrapLoan>,
}
struct Scope {
    bridge: ManuallyDrop<Option<Box<Bridge>>>,
}
struct Owner {
    payment: Option<HdfsBootstrapLoan>,
    scope: Arc<Scope>,
}
#[allow(clippy::boxed_local)]
#[inline(never)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
impl Scope {
    fn bridge(&self) -> Result<&Bridge, Error> {
        self.bridge.as_deref().ok_or(Error::UnknownOwnership)
    }
    fn after_actual_arc_free(mut self) {
        if let Some(bridge) = unsafe { ManuallyDrop::take(&mut self.bridge) } {
            let mut bridge = unbox(bridge);
            let arc = bridge.arc_fee.take();
            let boxed = bridge.box_fee.take();
            drop(bridge);
            drop(arc);
            drop(boxed);
        }
    }
}
// SAFETY: source physically frees backing first; this actual owner Box frees
// before its scope and original loan. Panic preserves WHOLE original owner.
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            std::mem::forget(self);
            return;
        }
        let mut owner = unbox(self);
        let payment = owner.payment.take();
        drop(owner.scope);
        drop(payment);
    }
}
// SAFETY: only the actual source's three fixed families and exact IPC17/8/8.
// No unknown layout/Role/F/T/received amount chooses or creates a payer.
unsafe impl AllocationScope for Scope {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        use bytes::native_funding::{IpcCharge, IpcSubshare, SourceOperation as Op};
        let index = match source.operation() {
            Op::H2PingWake => 0,
            Op::H2PingPayload => 1,
            Op::H2PingAckStage => 2,
            _ => return Err(Error::ScopeMismatch),
        };
        let request = source.request();
        let expected =
            tonic::transport::server::NativeConnectionOrigin::native_ping_source_requested_layouts(
            );
        let ipc = [17, 8, 8][index];
        if request.actual.len() != expected[index].len()
            || !request
                .actual
                .iter()
                .zip(expected[index])
                .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            || request.ipc
                != IpcCharge::Subshares(&[IpcSubshare {
                    layout_index: 0,
                    bytes: ipc,
                }])
        {
            return Err(Error::ScopeMismatch);
        }
        let bytes = request
            .actual
            .iter()
            .try_fold(size_of::<Owner>(), |n, part| {
                n.checked_add(part.layout.size()).ok_or(Error::Capacity)
            })?;
        let quote = Layout::from_size_align(bytes, 1).map_err(|_| Error::Capacity)?;
        let payment = self
            .bridge()?
            .escrow
            .reserve(quote, ipc)
            .map_err(|_| Error::Refused)?;
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                payment: Some(payment),
                scope: self,
            }))
        })
    }
}
pub(crate) struct CanonicalBootstrapPingScope {
    scope: Option<Arc<Scope>>,
}
impl CanonicalBootstrapPingScope {
    pub(crate) fn source_control_layouts() -> Result<[Layout; 2], HdfsExecutionError> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope>())
            .map_err(|_| HdfsExecutionError::Capacity)?
            .0
            .pad_to_align();
        Ok([arc, Layout::new::<Bridge>()])
    }
    pub(crate) fn charge_owner_layout() -> Layout {
        Layout::new::<Owner>()
    }
    pub(crate) fn new(escrow: &HdfsBootstrapScope) -> Result<Self, HdfsExecutionError> {
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Scope>())
            .map_err(|_| HdfsExecutionError::Capacity)?
            .0
            .pad_to_align();
        let arc_fee = escrow.reserve(arc, 0)?;
        let box_fee = escrow.reserve(Layout::new::<Bridge>(), 0)?;
        let bridge = Box::new(Bridge {
            escrow: escrow.clone(),
            arc_fee: Some(arc_fee),
            box_fee: Some(box_fee),
        });
        Ok(Self {
            scope: Some(Arc::new(Scope {
                bridge: ManuallyDrop::new(Some(bridge)),
            })),
        })
    }
    pub(crate) fn belongs_to_original(&self, original: &HdfsExecutionHandle) -> bool {
        self.scope
            .as_ref()
            .and_then(|scope| scope.bridge().ok())
            .is_some_and(|bridge| bridge.escrow.belongs_to_original(original))
    }
    pub(crate) fn source_ref(&self) -> Result<ScopeRef, HdfsExecutionError> {
        Ok(unsafe {
            ScopeRef::from_prepaid_scope(
                self.scope
                    .as_ref()
                    .ok_or(HdfsExecutionError::Invariant)?
                    .clone(),
            )
        })
    }
    pub(crate) fn try_retire(&mut self) -> bool {
        let Some(scope) = self.scope.take() else {
            return true;
        };
        match Arc::try_unwrap(scope) {
            Ok(scope) => {
                scope.after_actual_arc_free();
                true
            }
            Err(scope) => {
                self.scope = Some(scope);
                false
            }
        }
    }
}
impl Drop for CanonicalBootstrapPingScope {
    fn drop(&mut self) {
        if !self.try_retire() {
            std::mem::forget(self.scope.take());
        }
    }
}
