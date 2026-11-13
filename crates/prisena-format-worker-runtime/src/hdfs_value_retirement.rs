//! Original Format VALUES ownership for a producer-sealed canonical value.
//! This interface observes actual private aliases; it never qualifies a source,
//! creates an account, accepts a payer/amount or makes a raw Arrow alias safe.
use crate::{HdfsAllocationLoan, HdfsExecutionError};

pub trait OriginalValueRetirement: Send + Sync + 'static {
    /// True only after this concrete original owner physically destroyed every
    /// enclosed canonical backing and its journal. Remaining raw consumers must
    /// be represented by the producer's sealed owning views, never a sidecar.
    fn try_retire(&mut self) -> bool;
}
/// Known pre-registration refusal preserves the concrete unpublished owner.
/// No dynamic Box or pending remote obligation was constructed for this value.
pub struct OriginalValueRegistrationRefused<T> {
    pub error: HdfsExecutionError,
    pub owner: T,
}
impl<T> std::fmt::Debug for OriginalValueRegistrationRefused<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OriginalValueRegistrationRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

pub(crate) struct ValueKeeper {
    value: Option<Box<dyn OriginalValueRetirement>>,
    backing: Option<HdfsAllocationLoan>,
    poisoned: bool,
}
impl ValueKeeper {
    pub(crate) fn new<T: OriginalValueRetirement>(value: T, backing: HdfsAllocationLoan) -> Self {
        Self {
            value: Some(Box::new(value)),
            backing: Some(backing),
            poisoned: false,
        }
    }
    pub(crate) fn reap(&mut self) -> Result<bool, HdfsExecutionError> {
        if self.poisoned {
            return Err(HdfsExecutionError::Invariant);
        }
        let Some(value) = self.value.as_mut() else {
            return Ok(true);
        };
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| value.try_retire())) {
            Ok(false) => Ok(false),
            Ok(true) => {
                // A producer may panic while destroying its actual Box. The
                // selected original backing obligation survives that unknown
                // result even though normal value Drop has already begun.
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    drop(self.value.take())
                }))
                .is_err()
                {
                    self.poisoned = true;
                    if let Some(backing) = &self.backing {
                        backing.poison_account();
                    }
                    std::mem::forget(self.backing.take());
                    return Err(HdfsExecutionError::Invariant);
                }
                drop(self.backing.take()); // SAME original VALUES loan last
                Ok(true)
            }
            Err(_) => {
                self.poisoned = true;
                if let Some(backing) = &self.backing {
                    backing.poison_account();
                }
                Err(HdfsExecutionError::Invariant)
            }
        }
    }
}
impl Drop for ValueKeeper {
    fn drop(&mut self) {
        // A lost/poisoned reaper cannot infer last-alias retirement. Retain the
        // actual owner + original backing loan for genuine epoch-reap handling.
        if self.value.is_some() {
            std::mem::forget(self.value.take());
            std::mem::forget(self.backing.take());
        }
    }
}
