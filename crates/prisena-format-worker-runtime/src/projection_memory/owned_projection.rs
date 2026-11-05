//! Canonical current-request projection owner. The concrete native producer
//! already holds this SAME request's data/journal permits. Only new ownership
//! shells are paid here; copied IPC/library backing is separately invoiced.
use super::{PayloadMemoryError, RetainedProjectionContext, RetainedProjectionPermit};
use crate::AdapterPayload;
use std::{alloc::Layout, sync::Arc};

pub struct ProjectionPayloadRefused<T> {
    pub error: PayloadMemoryError,
    pub owner: T,
}
impl<T> std::fmt::Debug for ProjectionPayloadRefused<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProjectionPayloadRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}
trait ErasedProjection: Send + Sync {
    fn bytes(&self) -> &[u8];
    fn destroy(self: Box<Self>);
}
impl<T: AsRef<[u8]> + Send + Sync + 'static> ErasedProjection for T {
    fn bytes(&self) -> &[u8] {
        self.as_ref()
    }
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox<T>(value: Box<T>) -> T {
            *value
        }
        // The real concrete Box shell is free before its original data/journal fees.
        drop(unbox(self));
    }
}
struct ProjectionOwner {
    value: Box<dyn ErasedProjection>,
    backing: RetainedProjectionPermit,
}
/// Strong clones only; no Arc, Weak, mutable slice or owner/permit extraction.
pub(crate) struct ProjectionOwned(Option<Arc<ProjectionOwner>>);
impl Clone for ProjectionOwned {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl ProjectionOwned {
    pub(crate) fn validate_current(
        &self,
        context: &RetainedProjectionContext,
    ) -> Result<(), PayloadMemoryError> {
        context.validate_permit(
            &self
                .0
                .as_ref()
                .ok_or(PayloadMemoryError::Invariant)?
                .backing,
        )
    }
}
impl AsRef<[u8]> for ProjectionOwned {
    fn as_ref(&self) -> &[u8] {
        self.0
            .as_ref()
            .expect("live current projection")
            .value
            .bytes()
    }
}
impl Drop for ProjectionOwned {
    fn drop(&mut self) {
        let Some(arc) = self.0.take() else {
            return;
        };
        let Some(owner) = Arc::into_inner(arc) else {
            return;
        };
        // Private Arc shell is physically gone before concrete Box/data destruction.
        let ProjectionOwner { value, backing } = owner;
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| value.destroy())).is_err() {
            // Unknown producer destruction cannot mint current request/global credit.
            let _ = backing
                .inner
                .ledger
                .update::<()>(|_| Err(PayloadMemoryError::Invariant));
            std::mem::forget(backing);
            return;
        }
        drop(backing);
    }
}
impl RetainedProjectionContext {
    /// Caller must validate every actual original data/journal permit against
    /// this current issuer before handing off its already-funded immutable T.
    /// The heap invoice is descriptive, never a new reservation or Source right.
    pub fn retain_owned_payload<T>(
        &self,
        owner: T,
        owned_heap_capacity_bytes: usize,
    ) -> Result<AdapterPayload, ProjectionPayloadRefused<T>>
    where
        T: AsRef<[u8]> + Send + Sync + 'static,
    {
        self.retain_owned(owner, owned_heap_capacity_bytes)
            .map(AdapterPayload::from_current_projection)
    }
    fn retain_owned<T>(
        &self,
        owner: T,
        owned_heap_capacity_bytes: usize,
    ) -> Result<ProjectionOwned, ProjectionPayloadRefused<T>>
    where
        T: AsRef<[u8]> + Send + Sync + 'static,
    {
        let prepared = (|| {
            self.checkpoint()?;
            if owner.as_ref().len() > owned_heap_capacity_bytes
                || owned_heap_capacity_bytes > isize::MAX as usize
            {
                return Err(PayloadMemoryError::Capacity);
            }
            let arc = Layout::new::<[usize; 2]>()
                .extend(Layout::new::<ProjectionOwner>())
                .map_err(|_| PayloadMemoryError::Invariant)?
                .0
                .pad_to_align();
            let shells = Layout::new::<T>()
                .size()
                .checked_add(arc.size())
                .and_then(|n| u64::try_from(n).ok())
                .ok_or(PayloadMemoryError::Capacity)?;
            self.reserve(shells)
        })();
        let backing = match prepared {
            Ok(backing) => backing,
            Err(error) => return Err(ProjectionPayloadRefused { error, owner }),
        };
        let value: Box<dyn ErasedProjection> = Box::new(owner);
        let owned = ProjectionOwned(Some(Arc::new(ProjectionOwner { value, backing })));
        Ok(owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projection_memory::PayloadMemoryLedger;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::sync::Notify;
    use tokio_util::sync::CancellationToken;
    struct Owner {
        bytes: Vec<u8>,
        original: RetainedProjectionPermit,
        seen: Arc<AtomicBool>,
    }
    impl AsRef<[u8]> for Owner {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            // Original data and the new ownership shells are simultaneously
            // charged while the concrete producer is being destroyed.
            assert!(self.original.inner.ledger.usage().reserved > self.original.bytes());
            self.seen.store(true, Ordering::Release);
        }
    }
    #[test]
    fn exact_original_bytes_survive_result_and_transfer_until_final_alias() {
        let ledger =
            PayloadMemoryLedger::new(4096, 2, CancellationToken::new(), Arc::new(Notify::new()));
        let operation = ledger.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let bytes = b"exact-current".to_vec();
        let pointer = bytes.as_ptr();
        let invoice = bytes.capacity();
        let seen = Arc::new(AtomicBool::new(false));
        let payload = current
            .retain_owned_payload(
                Owner {
                    bytes,
                    original: current.reserve(invoice as u64).unwrap(),
                    seen: seen.clone(),
                },
                invoice,
            )
            .unwrap();
        payload.validate_current_projection(&current).unwrap();
        let other = ledger.open(CancellationToken::new()).unwrap();
        assert_eq!(
            payload.validate_current_projection(&other.context()),
            Err(PayloadMemoryError::Foreign)
        );
        let result = payload.into_shared();
        let transfer = result.clone();
        let charged = ledger.usage().reserved;
        assert!(charged > invoice as u64);
        drop(operation);
        assert_eq!(transfer.as_slice().as_ptr(), pointer);
        drop(result);
        assert!(!seen.load(Ordering::Acquire));
        assert_eq!(ledger.usage().reserved, charged);
        drop(transfer);
        assert!(seen.load(Ordering::Acquire));
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().leases, 0);
    }
    #[test]
    fn actual_arc_and_box_shells_free_before_concrete_original_owner_and_fees() {
        use crate::hdfs_execution::tests::sender_deallocation as observed;
        struct Observe {
            bytes: Vec<u8>,
            original: RetainedProjectionPermit,
            dropped: Arc<AtomicBool>,
        }
        impl AsRef<[u8]> for Observe {
            fn as_ref(&self) -> &[u8] {
                &self.bytes
            }
        }
        impl Drop for Observe {
            fn drop(&mut self) {
                assert!(
                    observed::both_freed(),
                    "actual System Arc and Box dealloc precede original fees"
                );
                assert!(self.original.inner.ledger.usage().reserved > self.original.bytes());
                self.dropped.store(true, Ordering::Release);
            }
        }
        let ledger =
            PayloadMemoryLedger::new(4096, 1, CancellationToken::new(), Arc::new(Notify::new()));
        let operation = ledger.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let dropped = Arc::new(AtomicBool::new(false));
        let value = current
            .retain_owned(
                Observe {
                    bytes: vec![1; 16],
                    original: current.reserve(16).unwrap(),
                    dropped: dropped.clone(),
                },
                16,
            )
            .unwrap();
        let arc = value.0.as_ref().unwrap();
        let offset = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<ProjectionOwner>())
            .unwrap()
            .1;
        let arc_pointer = (Arc::as_ptr(arc) as usize).checked_sub(offset).unwrap();
        let box_pointer = arc.value.as_ref() as *const dyn ErasedProjection as *const () as usize;
        let _watch = observed::watch_two(arc_pointer, box_pointer);
        let result = AdapterPayload::from_current_projection(value).into_shared();
        let transfer = result.clone();
        drop(result);
        assert!(!observed::both_freed());
        assert!(!dropped.load(Ordering::Acquire));
        drop(transfer);
        assert!(observed::both_freed());
        assert!(dropped.load(Ordering::Acquire));
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn interrupted_concrete_owner_retains_original_data_and_shell_debt_and_faults() {
        struct Panics {
            bytes: Vec<u8>,
            _original: RetainedProjectionPermit,
        }
        impl AsRef<[u8]> for Panics {
            fn as_ref(&self) -> &[u8] {
                &self.bytes
            }
        }
        impl Drop for Panics {
            fn drop(&mut self) {
                panic!("injected producer destruction panic");
            }
        }
        let ledger =
            PayloadMemoryLedger::new(4096, 1, CancellationToken::new(), Arc::new(Notify::new()));
        let operation = ledger.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let payload = current
            .retain_owned_payload(
                Panics {
                    bytes: vec![1; 16],
                    _original: current.reserve(16).unwrap(),
                },
                16,
            )
            .unwrap();
        let debt = ledger.usage();
        drop(payload); // carrier catches the panic; it cannot manufacture credit
        assert_eq!(ledger.usage().reserved, debt.reserved);
        assert_eq!(ledger.usage().leases, debt.leases);
        assert!(ledger.usage().fault);
        assert_eq!(current.checkpoint(), Err(PayloadMemoryError::Invariant));
    }
    #[test]
    fn shell_capacity_and_closed_issuer_refusals_return_exact_owner_inline() {
        let ledger =
            PayloadMemoryLedger::new(1, 1, CancellationToken::new(), Arc::new(Notify::new()));
        let operation = ledger.open(CancellationToken::new()).unwrap();
        let current = operation.context();
        let value = vec![7u8];
        let pointer = value.as_ptr();
        let refused = current.retain_owned_payload(value, 1).unwrap_err();
        assert_eq!(refused.error, PayloadMemoryError::Capacity);
        assert_eq!(refused.owner.as_ptr(), pointer);
        assert_eq!(ledger.usage().reserved, 0);
        drop(operation);
        let refused = current.retain_owned_payload(refused.owner, 1).unwrap_err();
        assert_eq!(refused.error, PayloadMemoryError::Closed);
        assert_eq!(refused.owner.as_ptr(), pointer);
        assert_eq!(ledger.usage().reserved, 0);
    }
}
