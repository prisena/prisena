//! Abstracts out the APIs necessary to `Runtime` for integrating the blocking
//! pool. When the `blocking` feature flag is **not** enabled, these APIs are
//! shells. This isolates the complexity of dealing with conditional
//! compilation.

mod pool;
pub(crate) use pool::{BlockingPool, Spawner, spawn_blocking};

cfg_fs! {
    pub(crate) use pool::spawn_mandatory_blocking;
}

cfg_trace! {
    pub(crate) use pool::Mandatory;
}

mod schedule;
mod shutdown;
mod task;
pub(crate) use task::BlockingTask;

use crate::runtime::Builder;

pub(crate) fn create_blocking_pool(
    builder: &Builder,
    thread_cap: usize,
) -> std::io::Result<BlockingPool> {
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    if let Some(scope) = builder.native_blocking_scope.as_ref() {
        return pool::BlockingPool::new_native(builder, thread_cap, scope)
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::Other));
    }
    Ok(BlockingPool::new(builder, thread_cap))
}

// Source-only quotes for the SAME implementation used by Spawner::spawn_blocking.
// No construction, task registration, payer, structural family or credit occurs.
#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(crate) fn native_task_layout<F, R>() -> std::alloc::Layout
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    fn actual<F, R>() -> std::alloc::Layout
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        #[cfg(all(tokio_unstable, feature = "tracing"))]
        type Actual<F> = crate::util::trace::Instrumented<BlockingTask<F>>;
        #[cfg(not(all(tokio_unstable, feature = "tracing")))]
        type Actual<F> = BlockingTask<F>;
        crate::runtime::task::native_cell_layout::<Actual<F>, schedule::BlockingSchedule>()
    }
    if std::mem::size_of::<F>() > crate::runtime::BOX_FUTURE_THRESHOLD {
        actual::<Box<F>, R>()
    } else {
        actual::<F, R>()
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(crate) fn native_closure_box_layout<F>() -> Option<std::alloc::Layout> {
    (std::mem::size_of::<F>() > crate::runtime::BOX_FUTURE_THRESHOLD)
        .then(std::alloc::Layout::new::<F>)
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
mod native;

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(crate) use pool::source_layouts as native_source_layouts;
