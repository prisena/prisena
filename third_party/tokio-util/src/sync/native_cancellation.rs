//! Source-owned native root cancellation. Ordinary CancellationToken and its
//! child-token tree remain unchanged. This type has no infallible child API.
use std::{
    alloc::{Layout, LayoutError},
    fmt,
    future::Future,
    mem::ManuallyDrop,
    pin::Pin,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    task::{Context, Poll},
};
use tokio::sync::{futures::Notified, Notify};

/// Original prepaid external control owner, never stored in the token/node.
///
/// # Safety
/// Actual NativeRoot Arc and concrete owner Box are prepaid by ONE genuine
/// original CONTROL claim before constructors. No Account that owns this token
/// may be retained by the claim (use initial no-AccountRef control POD or the
/// same retained-current finite escrow). Destroy consuming-unboxes the actual
/// owner before settlement; panic/unknown keeps the original obligation.
pub unsafe trait NativeCancellationControlOwner: Send + Sync + 'static {
    /// Physically free actual owner Box before original settlement.
    fn destroy(self: Box<Self>);
}
struct NativeRoot {
    cancelled: AtomicBool,
    poisoned: AtomicBool,
    notify: Notify,
}
/// Same actual isolated native root; contains no account/loan/Scope/back-edge.
#[derive(Clone)]
pub struct NativeCancellationToken {
    root: Arc<NativeRoot>,
}
impl fmt::Debug for NativeCancellationToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCancellationToken")
            .field("cancelled", &self.is_cancelled())
            .finish_non_exhaustive()
    }
}
/// Checked native scope refusal; it never allocates an ordinary child.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCancellationError {
    /// Native root cancellation does not admit child allocation.
    ChildrenUnsupported,
}
impl fmt::Display for NativeCancellationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("native cancellation children are not source-admitted")
    }
}
impl std::error::Error for NativeCancellationError {}
impl NativeCancellationToken {
    /// Actual private full owning Arc/NativeRoot/inline Notify/gate layout.
    pub fn native_control_requested_layout() -> Result<Layout, LayoutError> {
        Ok(Layout::new::<[usize; 2]>()
            .extend(Layout::new::<NativeRoot>())?
            .0
            .pad_to_align())
    }
    /// Construct only after original payment for this exact layout and owner.
    ///
    /// # Safety
    /// `owner` is the genuine prepaid outside custodian described by its unsafe
    /// trait; descriptors/amounts alone never establish that obligation. This
    /// constructor creates no account/pool/Source/profile or native acceptance.
    pub unsafe fn from_prepaid_control(
        owner: Box<dyn NativeCancellationControlOwner>,
    ) -> (Self, NativeCancellationControlKeeper) {
        // SAFETY: exact enclosing NativeRoot Arc/owner were prepaid by caller.
        let notify = unsafe { Notify::from_prepaid_native_control() };
        let root = Arc::new(NativeRoot {
            cancelled: AtomicBool::new(false),
            poisoned: AtomicBool::new(false),
            notify,
        });
        (
            Self { root: root.clone() },
            NativeCancellationControlKeeper {
                root: Some(root),
                owner: ManuallyDrop::new(Some(owner)),
            },
        )
    }
    /// Compare actual root identity without pointer/Weak/raw Arc extraction.
    pub fn is_same_root(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.root, &other.root)
    }
    /// Cancellation is not physical retirement or account-zero evidence.
    pub fn is_cancelled(&self) -> bool {
        self.root.cancelled.load(Ordering::Acquire) || self.root.poisoned.load(Ordering::Acquire)
    }
    /// Cancel only this distinct native root; never a Worker shutdown token.
    pub fn cancel(&self) {
        if !self.root.cancelled.swap(true, Ordering::AcqRel) {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.root.notify.notify_waiters()
            }));
            if let Err(payload) = result {
                self.root.poisoned.store(true, Ordering::Release);
                std::panic::resume_unwind(payload);
            }
        }
    }
    /// Borrowed cancellation wait using the actual native Notify waiter list.
    pub fn cancelled(&self) -> NativeWaitForCancellation<'_> {
        NativeWaitForCancellation {
            token: self,
            notified: self.root.notify.notified(),
        }
    }
    /// Same root retained by the actual owned future; ready is not free.
    pub async fn cancelled_owned(self) {
        self.cancelled().await
    }
    /// Native children are deliberately closed; ordinary child_token unchanged.
    pub fn try_child_token(&self) -> Result<Self, NativeCancellationError> {
        Err(NativeCancellationError::ChildrenUnsupported)
    }
    /// Cancel on drop unless explicitly disarmed.
    pub fn drop_guard(self) -> NativeCancellationDropGuard {
        NativeCancellationDropGuard { token: Some(self) }
    }
}
pin_project_lite::pin_project! {
    /// Borrowed native waiter; its containing task/future has separate funding.
    #[derive(Debug)]
    pub struct NativeWaitForCancellation<'a> {
        token:&'a NativeCancellationToken,
        #[pin]
        notified:Notified<'a>,
    }
}
impl Future for NativeWaitForCancellation<'_> {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let mut this = self.project();
        loop {
            if this.token.is_cancelled() {
                return Poll::Ready(());
            }
            if this.notified.as_mut().poll(cx).is_pending() {
                return Poll::Pending;
            }
            this.notified.set(this.token.root.notify.notified());
        }
    }
}
/// Native drop guard owns only the same root, no financial or Worker handle.
#[derive(Debug)]
pub struct NativeCancellationDropGuard {
    token: Option<NativeCancellationToken>,
}
impl NativeCancellationDropGuard {
    /// Recover the SAME root without cancelling or issuing another owner.
    pub fn disarm(mut self) -> NativeCancellationToken {
        self.token.take().expect("live native drop guard")
    }
}
impl Drop for NativeCancellationDropGuard {
    fn drop(&mut self) {
        if let Some(token) = self.token.take() {
            token.cancel();
        }
    }
}
/// Independent concrete custodian; node itself has no financial back-edge.
pub struct NativeCancellationControlKeeper {
    root: Option<Arc<NativeRoot>>,
    owner: ManuallyDrop<Option<Box<dyn NativeCancellationControlOwner>>>,
}
impl fmt::Debug for NativeCancellationControlKeeper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NativeCancellationControlKeeper")
            .finish_non_exhaustive()
    }
}
impl NativeCancellationControlKeeper {
    /// Consume real Arc backing/shell, then inline Notify, then actual owner
    /// Box before original settlement. Live aliases/poison return SAME keeper.
    pub fn try_destroy(mut self) -> Result<(), Self> {
        if std::thread::panicking()
            || self
                .root
                .as_ref()
                .is_some_and(|r| r.poisoned.load(Ordering::Acquire))
        {
            return Err(self);
        }
        let Some(root) = self.root.take() else {
            return Ok(());
        };
        match Arc::try_unwrap(root) {
            Ok(root) => {
                // Arc::try_unwrap physically freed actual native Arc shell.
                drop(root);
                // SAFETY: move-only owner is taken once after actual node free.
                if let Some(owner) = unsafe { ManuallyDrop::take(&mut self.owner) } {
                    owner.destroy();
                }
                Ok(())
            }
            Err(root) => {
                self.root = Some(root);
                Err(self)
            }
        }
    }
}
impl Drop for NativeCancellationControlKeeper {
    fn drop(&mut self) {
        let Some(root) = self.root.take() else {
            return;
        };
        if std::thread::panicking() || root.poisoned.load(Ordering::Acquire) {
            std::mem::forget(root);
            return;
        }
        match Arc::try_unwrap(root) {
            Ok(root) => {
                drop(root);
                if let Some(owner) = unsafe { ManuallyDrop::take(&mut self.owner) } {
                    owner.destroy();
                }
            }
            Err(root) => std::mem::forget(root), // actual custodian/debt preserved, never false credit
        }
    }
}
