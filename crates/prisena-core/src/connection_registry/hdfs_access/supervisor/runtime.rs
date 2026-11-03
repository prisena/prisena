//! Closed Host runtime constructor for the qualified HDFS process driver.
//! No caller-supplied Builder or callback is accepted. The current-thread
//! IO driver remains continuously driven; its separate Reader blocking pool has
//! a fixed four-thread bound. No application Reader entry is installed.
use super::super::{HdfsAccessFailure, ledger};
use crate::connection_registry::hdfs_access::reader_runner::{HdfsReaderRunners, RUNNER_SLOTS};
use std::alloc::Layout;
use std::future::Future;
use tokio::runtime::{Builder, Handle, Runtime};

pub struct HdfsHostRuntime {
    runtime: Option<Runtime>,
    readers: Option<HdfsReaderRunners>,
    payment: Option<ledger::PersistentReservation>,
}
impl HdfsHostRuntime {
    pub fn new() -> Result<Self, HdfsAccessFailure> {
        // Pay the actual Rust owner before construction. Tokio scheduler/I/O
        // internals retain the explicit D-H2 residual; this is no RSS quote.
        let mut payment = ledger::HdfsAggregate::global()
            .reserve_persistent_owned(Self::owner_layout()?)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let runtime = Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(RUNNER_SLOTS)
            .build();
        match runtime {
            Ok(runtime) => {
                // Even registry initialization failure must keep the Runtime
                // and its real payment together through context-safe Drop.
                let mut owner = Self {
                    runtime: Some(runtime),
                    readers: None,
                    payment: Some(payment),
                };
                owner.readers = Some(HdfsReaderRunners::new(owner.handle())?);
                Ok(owner)
            }
            Err(_) => {
                payment.retired_after_owned_drop();
                Err(HdfsAccessFailure::Funding)
            }
        }
    }
    fn owner_layout() -> Result<Layout, HdfsAccessFailure> {
        // Include our ready future, exact probe closure, catch result and the
        // backing of Tokio's fixed &'static str nested-entry panic payload.
        // The static message bytes are not copied. No panic hook is replaced.
        let shapes = [
            Layout::new::<Self>(),
            shutdown_future_layout(),
            Layout::new::<[usize; 2]>(),
            retirement_probe_layout(),
            Layout::new::<std::future::Ready<()>>(),
            Layout::new::<std::thread::Result<()>>(),
            Layout::new::<&'static str>(),
            Layout::new::<Result<Handle, tokio::runtime::TryCurrentError>>(),
            Layout::new::<Handle>(),
        ];
        let mut bytes = 0_usize;
        let mut align = 1;
        for shape in shapes {
            bytes = bytes
                .checked_add(shape.size())
                .ok_or(HdfsAccessFailure::Funding)?;
            align = align.max(shape.align());
        }
        Layout::from_size_align(bytes, align).map_err(|_| HdfsAccessFailure::Funding)
    }
    #[cfg(test)]
    pub(in crate::connection_registry::hdfs_access) fn test_owner_layout() -> Layout {
        Self::owner_layout().unwrap()
    }
    pub fn handle(&self) -> &Handle {
        self.runtime
            .as_ref()
            .expect("runtime owner is live")
            .handle()
    }
    pub fn reader_runners(&self) -> HdfsReaderRunners {
        self.readers
            .as_ref()
            .expect("live closed runner registry")
            .clone()
    }
    /// A native Host drives this on a synchronous owning thread. Refuse nested
    /// runtime entry rather than letting Tokio panic on a caller-controlled use.
    pub fn block_on<F: Future>(&self, future: F) -> Result<F::Output, HdfsAccessFailure> {
        if Handle::try_current().is_ok() {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(self
            .runtime
            .as_ref()
            .ok_or(HdfsAccessFailure::Authority)?
            .block_on(future))
    }
}
impl Drop for HdfsHostRuntime {
    fn drop(&mut self) {
        if let Some(readers) = &self.readers {
            readers.close();
        }
        // A current Handle also exists on valid spawn_blocking threads. Probe
        // actual nested runtime entry before taking ANY owned resource, even
        // for zero/already-joined runners and failed registry initialization.
        if self
            .runtime
            .as_ref()
            .is_some_and(|runtime| !blocking_retirement_allowed(runtime.handle()))
        {
            self.retain_unproven();
            return;
        }
        if let Some(readers) = &self.readers {
            if !readers.ready_for_runtime_shutdown() {
                // Last-owner cleanup still drives real IO while cancel/drain
                // completes. This is not a background detach or timeout refund.
                if let Some(runtime) = &self.runtime {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        runtime.block_on(readers.shutdown())
                    }));
                }
            }
            if !readers.ready_for_runtime_shutdown() {
                // shutdown_background is no join. Unknown live work keeps the
                // actual runtime/registry/payment instead of asserting zero.
                self.retain_unproven();
                return;
            }
        }
        drop(self.readers.take());
        if let Some(runtime) = self.runtime.take() {
            // The native owner is a blocking thread, all application captures
            // have stopped, and known handles joined. Actual Runtime Drop also
            // cancels queued handle-less stubs; it is not a task-join receipt.
            drop(runtime);
        }
        if let Some(mut payment) = self.payment.take() {
            payment.retired_after_owned_drop();
        }
    }
}

impl HdfsHostRuntime {
    fn retain_unproven(&mut self) {
        std::mem::forget(self.readers.take());
        std::mem::forget(self.runtime.take());
        std::mem::forget(self.payment.take());
    }
}

fn retirement_probe(handle: &Handle) -> impl FnOnce() + '_ {
    move || handle.block_on(std::future::ready(()))
}
fn retirement_probe_layout() -> Layout {
    fn of<C>(_: fn(&'static Handle) -> C) -> Layout {
        Layout::new::<C>()
    }
    of(retirement_probe)
}
fn blocking_retirement_allowed(handle: &Handle) -> bool {
    let Ok(current) = Handle::try_current() else {
        return true;
    };
    if current.id() == handle.id() {
        // A Runtime cannot synchronously wait for a blocking task in its own
        // pool to finish while that very task is dropping it. Public context
        // APIs cannot distinguish this from a manually entered own Handle;
        // both conservatively keep the intact original owners. The native
        // owning IO thread and external Tauri blocking pool do not match.
        return false;
    }
    drop(current);
    if std::thread::panicking() {
        // Do not raise a second nested-entry panic during an existing unwind.
        return false;
    }
    // Tokio's public entry check distinguishes an async task from an entered
    // Handle on a blocking thread. The ready future drives no IO/work and adds
    // no thread. A caught rejection only retains the real owners; success does
    // not replace any runner join, capture retirement or actual Runtime Drop.
    // The original panic hook may report the expected nested-entry rejection.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(retirement_probe(handle))).is_ok()
}

fn shutdown_future_layout() -> Layout {
    fn of<F>(_: fn(&'static HdfsReaderRunners) -> F) -> Layout {
        Layout::new::<F>()
    }
    of(HdfsReaderRunners::shutdown)
}
