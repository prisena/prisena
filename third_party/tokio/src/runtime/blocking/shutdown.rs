//! A shutdown channel.
//!
//! Each worker holds the `Sender` half. When all the `Sender` halves are
//! dropped, the `Receiver` receives a notification.

use crate::loom::sync::Arc;
use crate::sync::oneshot;

use std::time::Duration;

#[derive(Debug, Clone)]
pub(super) struct Sender {
    _tx: SenderOwner,
}

pub(super) struct Receiver {
    rx: oneshot::Receiver<()>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_scope: Option<bytes::native_funding::ScopeRef>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_park: Option<crate::runtime::park::NativeParkThread>,
}

pub(super) fn channel() -> (Sender, Receiver) {
    let (tx, rx) = oneshot::channel();
    let tx = Sender {
        _tx: SenderOwner::Ordinary { _tx: Arc::new(tx) },
    };
    let rx = Receiver {
        rx,
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_scope: None,
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_park: None,
    };

    (tx, rx)
}

impl Receiver {
    /// Only the private Builder pre-launch cleanup may use this. Actual native
    /// oneshot Closed proves all sender aliases are destroyed; no poll/Parker,
    /// timeout, thread count or caller boolean manufactures a completion.
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(super) fn closed_unlaunched_native(&mut self) -> bool {
        self.native_scope.is_some()
            && self.native_park.is_some()
            && matches!(
                self.rx.try_recv(),
                Err(oneshot::error::TryRecvError::Closed)
            )
    }
    /// Blocks the current thread until all `Sender` handles drop.
    ///
    /// If `timeout` is `Some`, the thread is blocked for **at most** `timeout`
    /// duration. If `timeout` is `None`, then the thread is blocked until the
    /// shutdown signal is received.
    ///
    /// If the timeout has elapsed, it returns `false`, otherwise it returns `true`.
    pub(crate) fn wait(&mut self, timeout: Option<Duration>) -> bool {
        use crate::runtime::context::try_enter_blocking_region;

        if timeout == Some(Duration::from_nanos(0)) {
            return false;
        }

        let mut e = match try_enter_blocking_region() {
            Some(enter) => enter,
            _ => {
                if std::thread::panicking() {
                    // Don't panic in a panic
                    return false;
                } else {
                    panic!(
                        "Cannot drop a runtime in a context where blocking is not allowed. \
                        This happens when a runtime is dropped from within an asynchronous context."
                    );
                }
            }
        };

        #[cfg(all(feature = "native-current-funding", not(loom)))]
        if let Some(scope) = self.native_scope.as_ref() {
            // Native source uses its own exactly paid Parker. The ordinary TLS
            // Parker is never constructed as a hidden shutdown fallback.
            let Some(parker) = self.native_park.as_mut() else {
                let _ = scope.mark_source_fault();
                return false;
            };
            return parker.block_on_timeout(&mut self.rx, timeout).is_some();
        }

        // The oneshot completes with an Err
        //
        // If blocking fails to wait, this indicates a problem parking the
        // current thread (usually, shutting down a runtime stored in a
        // thread-local).
        if let Some(timeout) = timeout {
            e.block_on_timeout(&mut self.rx, timeout).is_ok()
        } else {
            let _ = e.block_on(&mut self.rx);
            true
        }
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
struct NativeState {
    sender: std::mem::ManuallyDrop<Option<oneshot::Sender<()>>>,
    fee: std::mem::ManuallyDrop<Option<super::native::Fee>>,
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
#[derive(Clone)]
struct NativeSender(Option<Arc<NativeState>>);
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl std::fmt::Debug for NativeSender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeShutdownSender")
            .finish_non_exhaustive()
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Drop for NativeSender {
    fn drop(&mut self) {
        let Some(owner) = self.0.take() else { return };
        let (layout, offset) = std::alloc::Layout::new::<[usize; 2]>()
            .extend(std::alloc::Layout::new::<NativeState>())
            .expect("actual source Arc");
        let address = (Arc::as_ptr(&owner) as usize) - offset;
        let Some(mut state) = Arc::into_inner(owner) else {
            return;
        };
        crate::native_current_funding::observe_native_blocking_source(
            25,
            address,
            layout.pad_to_align().size(),
            0,
            0,
        );
        // Actual shared Sender Arc is physically free before Sender destructor
        // sends shutdown or drops its independently owned native oneshot Cell.
        drop(unsafe { std::mem::ManuallyDrop::take(&mut state.sender) });
        drop(unsafe { std::mem::ManuallyDrop::take(&mut state.fee) });
    }
}
#[derive(Debug, Clone)]
enum SenderOwner {
    Ordinary {
        _tx: Arc<oneshot::Sender<()>>,
    },
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    Native {
        _tx: NativeSender,
    },
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(super) fn channel_native(
    scope: &bytes::native_funding::ScopeRef,
) -> Result<(Sender, Receiver), bytes::native_funding::Error> {
    use bytes::native_funding::{Error, IpcCharge, RequestedLayout, Role};
    use std::{alloc::Layout, mem::ManuallyDrop};
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<NativeState>())
        .map_err(|_| Error::Capacity)?
        .0
        .pad_to_align();
    let working = oneshot::native_channel_constructor_working_layouts::<()>();
    let fee = super::native::Fee::pool(
        scope,
        &[
            RequestedLayout {
                role: Role::Shared,
                layout: arc,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: working[0],
            },
            RequestedLayout {
                role: Role::Backing,
                layout: working[1],
            },
        ],
    )?;
    let park = crate::runtime::park::NativeParkThread::new(scope, None)?;
    // SAFETY: this actual closed pool owns a () shutdown channel. Its SAME
    // original just prepaid both exact constructor working values; the tagged
    // source entry independently prepays the real Cell before its Arc ctor.
    // Generic reserve_request is deliberately never enabled for shutdown.
    let (sender, receiver) = unsafe { oneshot::channel_source_native(scope, IpcCharge::Control) }?;
    let owner = NativeSender(Some(Arc::new(NativeState {
        sender: ManuallyDrop::new(Some(sender)),
        fee: ManuallyDrop::new(Some(fee)),
    })));
    Ok((
        Sender {
            _tx: SenderOwner::Native { _tx: owner },
        },
        Receiver {
            rx: receiver,
            native_scope: Some(scope.clone()),
            native_park: Some(park),
        },
    ))
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(super) fn native_sender_layout() -> Result<std::alloc::Layout, bytes::native_funding::Error> {
    use std::alloc::Layout;
    Ok(Layout::new::<[usize; 2]>()
        .extend(Layout::new::<NativeState>())
        .map_err(|_| bytes::native_funding::Error::Capacity)?
        .0
        .pad_to_align())
}

impl std::fmt::Debug for Receiver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShutdownReceiver").finish_non_exhaustive()
    }
}
