//! Parser/results share their preparation reservation. Each checkpoint gets
//! its own small original-account reservation; it never pins the whole Slice.
//! Settlement watches the actual last Drop of transferred observation data.

use super::*;
use std::sync::{Mutex, atomic::AtomicUsize};

pub(crate) type Reserve =
    Arc<dyn Fn(u64) -> Result<Box<dyn RetainedOwnership>, BrowserFailure> + Send + Sync>;

struct Funding {
    original: Mutex<Option<Box<dyn RetainedOwnership>>>,
    aliases: AtomicUsize,
}

pub(super) struct Paid(Arc<Funding>);
pub(super) struct PaymentWatch(Arc<Funding>);

impl Paid {
    pub fn owner_bytes() -> usize {
        size_of::<Funding>() + 2 * size_of::<usize>() + size_of::<Paid>()
    }
    pub fn new(original: Box<dyn RetainedOwnership>) -> Self {
        Self(Arc::new(Funding {
            original: Mutex::new(Some(original)),
            aliases: AtomicUsize::new(1),
        }))
    }
    pub fn watch(&self) -> PaymentWatch {
        PaymentWatch(Arc::clone(&self.0))
    }
}

impl Clone for Paid {
    fn clone(&self) -> Self {
        self.0.aliases.fetch_add(1, Ordering::AcqRel);
        Self(Arc::clone(&self.0))
    }
}

impl Drop for Paid {
    fn drop(&mut self) {
        if self.0.aliases.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.0
                .original
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take();
        }
    }
}

impl RetainedOwnership for PaymentWatch {
    fn live_resources(&self) -> LiveResources {
        self.0
            .original
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map_or_else(LiveResources::default, |owner| owner.live_resources())
    }
}

impl RetainedOwnership for Paid {
    fn live_resources(&self) -> LiveResources {
        self.watch().live_resources()
    }
}

struct CombinedOwnership {
    driver: Box<dyn RetainedOwnership>,
    authority: Box<dyn RetainedOwnership>,
}

impl RetainedOwnership for CombinedOwnership {
    fn live_resources(&self) -> LiveResources {
        let a = self.driver.live_resources();
        let b = self.authority.live_resources();
        LiveResources {
            bytes: a.bytes.saturating_add(b.bytes),
            file_descriptors: a.file_descriptors.saturating_add(b.file_descriptors),
            sockets: a.sockets.saturating_add(b.sockets),
            tasks: a.tasks.saturating_add(b.tasks),
            permits: a.permits.saturating_add(b.permits),
        }
    }
}

pub(super) fn with_remaining(
    driver: Box<dyn RetainedOwnership>,
    authority: Option<Box<dyn RetainedOwnership>>,
) -> Box<dyn RetainedOwnership> {
    match authority {
        Some(authority) => Box::new(CombinedOwnership { driver, authority }),
        None => driver,
    }
}
