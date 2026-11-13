//! Thread pool for blocking operations

use crate::loom::sync::{Arc, Condvar, Mutex};
use crate::loom::thread;
use crate::runtime::blocking::schedule::BlockingSchedule;
use crate::runtime::blocking::{shutdown, BlockingTask};
use crate::runtime::builder::ThreadNameFn;
use crate::runtime::task::{self, JoinHandle};
use crate::runtime::{Builder, Callback, Handle, BOX_FUTURE_THRESHOLD};
use crate::util::metric_atomics::MetricAtomicUsize;
use crate::util::trace::{blocking_task, SpawnMeta};

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub(crate) struct BlockingPool {
    spawner: Spawner,
    shutdown_rx: shutdown::Receiver,
}

#[derive(Clone)]
pub(crate) struct Spawner {
    inner: InnerOwner,
}

#[derive(Default)]
pub(crate) struct SpawnerMetrics {
    num_threads: MetricAtomicUsize,
    num_idle_threads: MetricAtomicUsize,
    queue_depth: MetricAtomicUsize,
}

impl SpawnerMetrics {
    fn num_threads(&self) -> usize {
        self.num_threads.load(Ordering::Relaxed)
    }

    fn num_idle_threads(&self) -> usize {
        self.num_idle_threads.load(Ordering::Relaxed)
    }

    cfg_unstable_metrics! {
        fn queue_depth(&self) -> usize {
            self.queue_depth.load(Ordering::Relaxed)
        }
    }

    fn inc_num_threads(&self) {
        self.num_threads.increment();
    }

    fn dec_num_threads(&self) {
        self.num_threads.decrement();
    }

    fn inc_num_idle_threads(&self) {
        self.num_idle_threads.increment();
    }

    fn dec_num_idle_threads(&self) -> usize {
        self.num_idle_threads.decrement()
    }

    fn inc_queue_depth(&self) {
        self.queue_depth.increment();
    }

    fn dec_queue_depth(&self) {
        self.queue_depth.decrement();
    }
}

#[derive(Clone)]
struct InnerOwner {
    inner: Option<Arc<Inner>>,
}
impl std::ops::Deref for InnerOwner {
    type Target = Inner;
    fn deref(&self) -> &Inner {
        self.inner.as_deref().expect("live blocking pool")
    }
}
impl Drop for InnerOwner {
    fn drop(&mut self) {
        let Some(inner) = self.inner.take() else {
            return;
        };
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        if inner.native_invoice.is_some() && std::thread::panicking() {
            inner.native_invoice.as_ref().unwrap().fault();
        }
        // No Weak or raw Arc escapes this wrapper. Each clone uses it.
        // Arc shell is physically freed BEFORE any inner primitive destructor.
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        let observation = if inner.native_invoice.is_some() {
            let (layout, offset) = std::alloc::Layout::new::<[usize; 2]>()
                .extend(std::alloc::Layout::new::<Inner>())
                .expect("actual source Arc");
            Some((
                (Arc::as_ptr(&inner) as usize) - offset,
                layout.pad_to_align().size(),
            ))
        } else {
            None
        };
        #[cfg(not(loom))]
        if let Some(inner) = Arc::into_inner(inner) {
            #[cfg(feature = "native-current-funding")]
            if let Some((address, bytes)) = observation {
                crate::native_current_funding::observe_native_blocking_source(
                    24, address, bytes, 0, 0,
                );
            }
            #[cfg(feature = "native-current-funding")]
            let mut inner = inner;
            #[cfg(feature = "native-current-funding")]
            let invoice = inner.native_invoice.take();
            drop(inner);
            #[cfg(feature = "native-current-funding")]
            drop(invoice);
        }
        #[cfg(loom)]
        drop(inner);
    }
}

struct Inner {
    /// State shared between worker threads.
    shared: Mutex<Shared>,

    /// Pool threads wait on this.
    condvar: Condvar,

    /// Spawned threads use this name.
    thread_name: Option<ThreadNameFn>,

    /// Spawned thread stack size.
    stack_size: Option<usize>,

    /// Call after a thread starts.
    after_start: Option<Callback>,

    /// Call before a thread stops.
    before_stop: Option<Callback>,

    // Maximum number of threads.
    thread_cap: usize,

    // Customizable wait timeout.
    keep_alive: Duration,

    // Metrics about the pool.
    metrics: SpawnerMetrics,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_invoice: Option<super::native::Fee>,
}

struct Shared {
    queue: TaskQueue,
    num_notify: u32,
    shutdown: bool,
    shutdown_tx: Option<shutdown::Sender>,
    /// Prior to shutdown, we clean up `JoinHandles` by having each timed-out
    /// thread join on the previous timed-out thread. This is not strictly
    /// necessary but helps avoid Valgrind false positives, see
    /// <https://github.com/tokio-rs/tokio/commit/646fbae76535e397ef79dbcaacb945d4c829f666>
    /// for more information.
    last_exiting_thread: Option<WorkerHandle>,
    /// This holds the `JoinHandles` for all running threads; on shutdown, the thread
    /// calling shutdown handles joining on these.
    worker_threads: WorkerRegistry,
    /// This is a counter used to iterate `worker_threads` in a consistent order (for loom's
    /// benefit).
    worker_thread_index: usize,
}

pub(crate) struct Task {
    task: task::UnownedTask<BlockingSchedule>,
    mandatory: Mandatory,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Mandatory {
    #[cfg_attr(not(feature = "fs"), allow(dead_code))]
    Mandatory,
    NonMandatory,
}

pub(crate) enum SpawnError {
    /// Pool is shutting down and the task was not scheduled
    ShuttingDown,
    /// There are no worker threads available to take the task
    /// and the OS failed to spawn a new one
    NoThreads(io::Error),
}

impl From<SpawnError> for io::Error {
    fn from(e: SpawnError) -> Self {
        match e {
            SpawnError::ShuttingDown => {
                io::Error::new(io::ErrorKind::Other, "blocking pool shutting down")
            }
            SpawnError::NoThreads(e) => e,
        }
    }
}

impl Task {
    pub(crate) fn new(task: task::UnownedTask<BlockingSchedule>, mandatory: Mandatory) -> Task {
        Task { task, mandatory }
    }

    fn run(self) {
        self.task.run();
    }

    fn shutdown_or_run_if_mandatory(self) {
        match self.mandatory {
            Mandatory::NonMandatory => self.task.shutdown(),
            Mandatory::Mandatory => self.task.run(),
        }
    }
}

const KEEP_ALIVE: Duration = Duration::from_secs(10);

/// Runs the provided function on an executor dedicated to blocking operations.
/// Tasks will be scheduled as non-mandatory, meaning they may not get executed
/// in case of runtime shutdown.
#[track_caller]
#[cfg_attr(target_os = "wasi", allow(dead_code))]
pub(crate) fn spawn_blocking<F, R>(func: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let rt = Handle::current();
    rt.spawn_blocking(func)
}

cfg_fs! {
    #[cfg_attr(any(
        all(loom, not(test)), // the function is covered by loom tests
        test
    ), allow(dead_code))]
    /// Runs the provided function on an executor dedicated to blocking
    /// operations. Tasks will be scheduled as mandatory, meaning they are
    /// guaranteed to run unless a shutdown is already taking place. In case a
    /// shutdown is already taking place, `None` will be returned.
    pub(crate) fn spawn_mandatory_blocking<F, R>(func: F) -> Option<JoinHandle<R>>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let rt = Handle::current();
        rt.inner.blocking_spawner().spawn_mandatory_blocking(&rt, func)
    }
}

// ===== impl BlockingPool =====

impl BlockingPool {
    pub(crate) fn new(builder: &Builder, thread_cap: usize) -> BlockingPool {
        let (shutdown_tx, shutdown_rx) = shutdown::channel();
        let keep_alive = builder.keep_alive.unwrap_or(KEEP_ALIVE);

        BlockingPool {
            spawner: Spawner {
                inner: InnerOwner {
                    inner: Some(Arc::new(Inner {
                        shared: Mutex::new(Shared {
                            queue: TaskQueue::Ordinary(VecDeque::new()),
                            num_notify: 0,
                            shutdown: false,
                            shutdown_tx: Some(shutdown_tx),
                            last_exiting_thread: None,
                            worker_threads: WorkerRegistry::Ordinary(HashMap::new()),
                            worker_thread_index: 0,
                        }),
                        condvar: Condvar::new(),
                        thread_name: Some(builder.thread_name.clone()),
                        stack_size: builder.thread_stack_size,
                        after_start: builder.after_start.clone(),
                        before_stop: builder.before_stop.clone(),
                        thread_cap,
                        keep_alive,
                        metrics: SpawnerMetrics::default(),
                        #[cfg(all(feature = "native-current-funding", not(loom)))]
                        native_invoice: None,
                    })),
                },
            },
            shutdown_rx,
        }
    }

    pub(crate) fn spawner(&self) -> &Spawner {
        &self.spawner
    }

    pub(crate) fn shutdown(&mut self, timeout: Option<Duration>) {
        let mut shared = self.spawner.inner.shared.lock();

        // The function can be called multiple times. First, by explicitly
        // calling `shutdown` then by the drop handler calling `shutdown`. This
        // prevents shutting down twice.
        if shared.shutdown {
            return;
        }

        shared.shutdown = true;
        shared.shutdown_tx = None;
        self.spawner.inner.condvar.notify_all();

        let last_exited_thread = std::mem::take(&mut shared.last_exiting_thread);
        let workers = std::mem::take(&mut shared.worker_threads);

        drop(shared);

        if self.shutdown_rx.wait(timeout) {
            if let Some(handle) = last_exited_thread {
                handle.join();
            }

            // Loom requires that execution be deterministic, so sort by thread ID before joining.
            // (HashMaps use a randomly-seeded hash function, so the order is nondeterministic)
            workers.join_all();
        }
    }
}

impl Drop for BlockingPool {
    fn drop(&mut self) {
        self.shutdown(None);
    }
}

impl fmt::Debug for BlockingPool {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.debug_struct("BlockingPool").finish()
    }
}

// ===== impl Spawner =====

impl Spawner {
    #[track_caller]
    pub(crate) fn spawn_blocking<F, R>(&self, rt: &Handle, func: F) -> JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let fn_size = std::mem::size_of::<F>();
        let (join_handle, spawn_result) = if fn_size > BOX_FUTURE_THRESHOLD {
            self.spawn_blocking_inner(
                Box::new(func),
                Mandatory::NonMandatory,
                SpawnMeta::new_unnamed(fn_size),
                rt,
            )
        } else {
            self.spawn_blocking_inner(
                func,
                Mandatory::NonMandatory,
                SpawnMeta::new_unnamed(fn_size),
                rt,
            )
        };

        match spawn_result {
            Ok(()) => join_handle,
            // Compat: do not panic here, return the join_handle even though it will never resolve
            Err(SpawnError::ShuttingDown) => join_handle,
            Err(SpawnError::NoThreads(e)) => {
                panic!("OS can't spawn worker thread: {e}")
            }
        }
    }

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(crate) fn can_accept_native_without_growth(&self) -> bool {
        let shared = self.inner.shared.lock();
        !shared.shutdown
            && shared.queue.len() < shared.queue.capacity()
            && (self.inner.metrics.num_idle_threads() > 0
                || (self.inner.native_invoice.is_some()
                    && self.inner.metrics.num_threads() < self.inner.thread_cap))
    }

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    #[track_caller]
    pub(crate) fn spawn_blocking_native_prepaid<F, R>(
        &self,
        rt: &Handle,
        func: F,
        spawn_meta: SpawnMeta<'_>,
        prepaid: crate::native_current_funding::TaskPrepayment,
    ) -> Result<
        JoinHandle<R>,
        (
            bytes::native_funding::Error,
            F,
            crate::native_current_funding::TaskPrepayment,
        ),
    >
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        use bytes::native_funding::Error;
        // Genuine payer callbacks run OUTSIDE the SAME FIFO/native mutex.
        // If capacity changes before the lock, unused prepayment simply stays
        // unconstructed and is returned through its original source owner.
        let native_prepaid = if self.inner.metrics.num_idle_threads() == 0
            && self.inner.metrics.num_threads() < self.inner.thread_cap
        {
            if let Some(invoice) = self.inner.native_invoice.as_ref() {
                match super::native::prepay(invoice.scope()) {
                    Ok(prepaid) => Some(prepaid),
                    Err(error) => return Err((error, func, prepaid)),
                }
            } else {
                None
            }
        } else {
            None
        };
        // Payment happened outside this pool lock, so the real scope callback
        // cannot reenter the locked FIFO. Keep this existing guard until publish:
        // no other sender can fill/grow the checked backing in between.
        let mut shared = self.inner.shared.lock();
        if shared.shutdown {
            return Err((Error::Refused, func, prepaid));
        }
        if shared.queue.len() == shared.queue.capacity() {
            return Err((Error::Capacity, func, prepaid));
        }
        if self.inner.metrics.num_idle_threads() == 0 {
            // Start the SAME existing worker role, with source payment before
            // its first constructor. Keep FIFO locked until the Task is linked.
            if self.inner.native_invoice.is_none()
                || self.inner.metrics.num_threads() == self.inner.thread_cap
            {
                return Err((Error::Capacity, func, prepaid));
            }
            let id = shared.worker_thread_index;
            let Some(shutdown_tx) = shared.shutdown_tx.clone() else {
                return Err((Error::Refused, func, prepaid));
            };
            let worker = match self.spawn_thread(shutdown_tx, rt, id, native_prepaid) {
                Ok(worker) => worker,
                Err(_) => return Err((Error::Capacity, func, prepaid)),
            };
            self.inner.metrics.inc_num_threads();
            shared.worker_thread_index += 1;
            shared.worker_threads.insert(id, worker);
        }
        let (task, handle) = if std::mem::size_of::<F>() > BOX_FUTURE_THRESHOLD {
            self.new_native_blocking_task(rt, Box::new(func), spawn_meta, prepaid)
        } else {
            self.new_native_blocking_task(rt, func, spawn_meta, prepaid)
        };
        shared
            .queue
            .push_back(Task::new(task, Mandatory::NonMandatory));
        self.inner.metrics.inc_queue_depth();
        if self.inner.metrics.num_idle_threads() > 0 {
            self.inner.metrics.dec_num_idle_threads();
            shared.num_notify += 1;
            self.inner.condvar.notify_one();
        }
        // Existing busy workers also drain this SAME FIFO; no new OS thread,
        // native thread metadata or queue allocation is hidden behind a Cell.
        Ok(handle)
    }
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    #[track_caller]
    fn new_native_blocking_task<F, R>(
        &self,
        rt: &Handle,
        func: F,
        spawn_meta: SpawnMeta<'_>,
        prepaid: crate::native_current_funding::TaskPrepayment,
    ) -> (task::UnownedTask<BlockingSchedule>, JoinHandle<R>)
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let id = task::Id::next();
        let fut =
            blocking_task::<F, BlockingTask<F>>(BlockingTask::new(func), spawn_meta, id.as_u64());
        task::unowned_native_prepaid(
            fut,
            BlockingSchedule::new(rt),
            id,
            task::SpawnLocation::capture(),
            prepaid,
        )
    }

    cfg_fs! {
        #[track_caller]
        #[cfg_attr(any(
            all(loom, not(test)), // the function is covered by loom tests
            test
        ), allow(dead_code))]
        pub(crate) fn spawn_mandatory_blocking<F, R>(&self, rt: &Handle, func: F) -> Option<JoinHandle<R>>
        where
            F: FnOnce() -> R + Send + 'static,
            R: Send + 'static,
        {
            let fn_size = std::mem::size_of::<F>();
            let (join_handle, spawn_result) = if fn_size > BOX_FUTURE_THRESHOLD {
                self.spawn_blocking_inner(
                    Box::new(func),
                    Mandatory::Mandatory,
                    SpawnMeta::new_unnamed(fn_size),
                    rt,
                )
            } else {
                self.spawn_blocking_inner(
                    func,
                    Mandatory::Mandatory,
                    SpawnMeta::new_unnamed(fn_size),
                    rt,
                )
            };

            if spawn_result.is_ok() {
                Some(join_handle)
            } else {
                None
            }
        }
    }

    #[track_caller]
    pub(crate) fn spawn_blocking_inner<F, R>(
        &self,
        func: F,
        is_mandatory: Mandatory,
        spawn_meta: SpawnMeta<'_>,
        rt: &Handle,
    ) -> (JoinHandle<R>, Result<(), SpawnError>)
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let id = task::Id::next();
        let fut =
            blocking_task::<F, BlockingTask<F>>(BlockingTask::new(func), spawn_meta, id.as_u64());

        let (task, handle) = task::unowned(
            fut,
            BlockingSchedule::new(rt),
            id,
            task::SpawnLocation::capture(),
        );

        let spawned = self.spawn_task(Task::new(task, is_mandatory), rt);
        (handle, spawned)
    }

    fn spawn_task(&self, task: Task, rt: &Handle) -> Result<(), SpawnError> {
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        let native_prepaid = if self.inner.metrics.num_idle_threads() == 0
            && self.inner.metrics.num_threads() < self.inner.thread_cap
        {
            if let Some(invoice) = self.inner.native_invoice.as_ref() {
                match super::native::prepay(invoice.scope()) {
                    Ok(prepaid) => Some(prepaid),
                    Err(_) => {
                        task.task.shutdown();
                        return Err(SpawnError::NoThreads(io::ErrorKind::Other.into()));
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        let mut shared = self.inner.shared.lock();

        if shared.shutdown {
            // Shutdown the task: it's fine to shutdown this task (even if
            // mandatory) because it was scheduled after the shutdown of the
            // runtime began.
            task.task.shutdown();

            // no need to even push this task; it would never get picked up
            return Err(SpawnError::ShuttingDown);
        }

        if shared.queue.len() == shared.queue.capacity() && shared.queue.is_fixed() {
            task.task.shutdown();
            return Err(SpawnError::NoThreads(io::ErrorKind::WouldBlock.into()));
        }
        shared.queue.push_back(task);
        self.inner.metrics.inc_queue_depth();

        if self.inner.metrics.num_idle_threads() == 0 {
            // No threads are able to process the task.

            if self.inner.metrics.num_threads() == self.inner.thread_cap {
                // At max number of threads
            } else {
                assert!(shared.shutdown_tx.is_some());
                let shutdown_tx = shared.shutdown_tx.clone();

                if let Some(shutdown_tx) = shutdown_tx {
                    let id = shared.worker_thread_index;

                    match self.spawn_thread(
                        shutdown_tx,
                        rt,
                        id,
                        #[cfg(all(feature = "native-current-funding", not(loom)))]
                        native_prepaid,
                    ) {
                        Ok(handle) => {
                            self.inner.metrics.inc_num_threads();
                            shared.worker_thread_index += 1;
                            shared.worker_threads.insert(id, handle);
                        }
                        Err(ref e)
                            if is_temporary_os_thread_error(e)
                                && self.inner.metrics.num_threads() > 0 =>
                        {
                            // OS temporarily failed to spawn a new thread.
                            // The task will be picked up eventually by a currently
                            // busy thread.
                        }
                        Err(e) => {
                            // The OS refused to spawn the thread and there is no thread
                            // to pick up the task that has just been pushed to the queue.
                            return Err(SpawnError::NoThreads(e));
                        }
                    }
                }
            }
        } else {
            // Notify an idle worker thread. The notification counter
            // is used to count the needed amount of notifications
            // exactly. Thread libraries may generate spurious
            // wakeups, this counter is used to keep us in a
            // consistent state.
            self.inner.metrics.dec_num_idle_threads();
            shared.num_notify += 1;
            self.inner.condvar.notify_one();
        }

        Ok(())
    }

    fn spawn_thread(
        &self,
        shutdown_tx: shutdown::Sender,
        rt: &Handle,
        id: usize,
        #[cfg(all(feature = "native-current-funding", not(loom)))] native_prepaid: Option<
            super::native::ThreadPrepayment,
        >,
    ) -> io::Result<WorkerHandle> {
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        if self.inner.native_invoice.is_some() {
            let Some(prepaid) = native_prepaid else {
                return Err(io::ErrorKind::WouldBlock.into());
            };
            let worker = super::native::ThreadWork {
                rt: rt.clone(),
                shutdown_tx,
                id,
            };
            return super::native::spawn(worker, prepaid)
                .map(WorkerHandle::Native)
                .map_err(|_| io::ErrorKind::Other.into());
        }
        let mut builder =
            thread::Builder::new()
                .name((self.inner.thread_name.as_ref().expect("ordinary name"))());

        if let Some(stack_size) = self.inner.stack_size {
            builder = builder.stack_size(stack_size);
        }

        let rt = rt.clone();

        builder
            .spawn(move || {
                // Only the reference should be moved into the closure
                let _enter = rt.enter();
                rt.inner.blocking_spawner().inner.run(id);
                drop(shutdown_tx);
            })
            .map(WorkerHandle::Ordinary)
    }
}

cfg_unstable_metrics! {
    impl Spawner {
        pub(crate) fn num_threads(&self) -> usize {
            self.inner.metrics.num_threads()
        }

        pub(crate) fn num_idle_threads(&self) -> usize {
            self.inner.metrics.num_idle_threads()
        }

        pub(crate) fn queue_depth(&self) -> usize {
            self.inner.metrics.queue_depth()
        }
    }
}

// Tells whether the error when spawning a thread is temporary.
#[inline]
fn is_temporary_os_thread_error(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::WouldBlock)
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Spawner {
    pub(super) fn run_source_worker(&self, id: usize) {
        self.inner.run(id);
    }
}

impl Inner {
    fn run(&self, worker_thread_id: usize) {
        if let Some(f) = &self.after_start {
            f();
        }

        let mut shared = self.shared.lock();
        let mut join_on_thread = None;
        // is this thread currently counted in `num_idle_threads`?
        let mut is_counted_idle;

        'main: loop {
            // BUSY
            while let Some(task) = shared.queue.pop_front() {
                self.metrics.dec_queue_depth();
                drop(shared);
                task.run();

                shared = self.shared.lock();
            }

            // IDLE
            self.metrics.inc_num_idle_threads();
            // mark this thread as currently counted in `num_idle_threads`.
            is_counted_idle = true;

            while !shared.shutdown {
                let lock_result = self.condvar.wait_timeout(shared, self.keep_alive).unwrap();

                shared = lock_result.0;
                let timeout_result = lock_result.1;

                if shared.num_notify != 0 {
                    // We have received a legitimate wakeup,
                    // acknowledge it by decrementing the counter
                    // and transition to the BUSY state.
                    shared.num_notify -= 1;
                    // since this is a legitimate wakeup,
                    // the `Spawner::spawn_task` has already decremented `num_idle_threads`.
                    is_counted_idle = false;
                    break;
                }

                // Even if the condvar "timed out", if the pool is entering the
                // shutdown phase, we want to perform the cleanup logic.
                if !shared.shutdown && timeout_result.timed_out() {
                    // We'll join the prior timed-out thread's JoinHandle after dropping the lock.
                    // This isn't done when shutting down, because the thread calling shutdown will
                    // handle joining everything.
                    let my_handle = shared.worker_threads.remove(&worker_thread_id);
                    join_on_thread = std::mem::replace(&mut shared.last_exiting_thread, my_handle);

                    break 'main;
                }

                // Spurious wakeup detected, go back to sleep.
            }

            if shared.shutdown {
                // Drain the queue
                while let Some(task) = shared.queue.pop_front() {
                    self.metrics.dec_queue_depth();
                    drop(shared);

                    task.shutdown_or_run_if_mandatory();

                    shared = self.shared.lock();
                }

                break;
            }
        }

        // Thread exit
        self.metrics.dec_num_threads();

        // Is this thread currently counted in `num_idle_threads`?
        if is_counted_idle {
            // `num_idle_threads` should now be tracked exactly, panic
            // with a descriptive message if it is not the
            // case.
            let prev_idle = self.metrics.dec_num_idle_threads();
            assert_ne!(
                prev_idle, 0,
                "`num_idle_threads` underflowed on thread exit"
            );
        }

        if shared.shutdown && self.metrics.num_threads() == 0 {
            self.condvar.notify_one();
        }

        drop(shared);

        if let Some(f) = &self.before_stop {
            f();
        }

        if let Some(handle) = join_on_thread {
            handle.join();
        }
    }
}

impl fmt::Debug for Spawner {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.debug_struct("blocking::Spawner").finish()
    }
}

// The native variant REPLACES the same pool FIFO/registry. It creates no
// secondary queue/map/task role. Ordinary pools retain their original storage.
enum TaskQueue {
    Ordinary(VecDeque<Task>),
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    Native(super::native::TaskFifo),
}
impl TaskQueue {
    fn len(&self) -> usize {
        match self {
            Self::Ordinary(q) => q.len(),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(q) => q.len(),
        }
    }
    fn capacity(&self) -> usize {
        match self {
            Self::Ordinary(q) => q.capacity(),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(q) => q.capacity(),
        }
    }
    fn is_fixed(&self) -> bool {
        match self {
            Self::Ordinary(_) => false,
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(_) => true,
        }
    }
    fn push_back(&mut self, task: Task) {
        match self {
            Self::Ordinary(q) => q.push_back(task),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(q) => q.push_back(task),
        }
    }
    fn pop_front(&mut self) -> Option<Task> {
        match self {
            Self::Ordinary(q) => q.pop_front(),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(q) => q.pop_front(),
        }
    }
}

pub(super) enum WorkerHandle {
    Ordinary(thread::JoinHandle<()>),
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    Native(super::native::ThreadHandle),
}
impl WorkerHandle {
    fn join(self) {
        match self {
            Self::Ordinary(handle) => {
                let _ = handle.join();
            }
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(handle) => {
                // The real join helper returns only AFTER pthread/TLS/packet/
                // stack/altstack/Handle physical retirement. Fee is outside it.
                if let Ok(fee) = handle.join() {
                    drop(fee);
                }
            }
        }
    }
}

enum WorkerRegistry {
    Empty,
    Ordinary(HashMap<usize, WorkerHandle>),
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    Native(super::native::WorkerSlots),
}
impl Default for WorkerRegistry {
    fn default() -> Self {
        Self::Empty
    }
}
impl WorkerRegistry {
    fn insert(&mut self, id: usize, handle: WorkerHandle) {
        match self {
            Self::Empty => panic!("empty moved registry"),
            Self::Ordinary(map) => {
                map.insert(id, handle);
            }
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(map) => map.insert(id, handle),
        }
    }
    fn remove(&mut self, id: &usize) -> Option<WorkerHandle> {
        match self {
            Self::Empty => None,
            Self::Ordinary(map) => map.remove(id),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(map) => map.remove(*id),
        }
    }
    fn join_all(self) {
        match self {
            Self::Empty => {}
            Self::Ordinary(map) => {
                #[cfg(loom)]
                let map = {
                    let mut entries: Vec<_> = map.into_iter().collect();
                    entries.sort_by_key(|(id, _)| *id);
                    entries
                };
                for (_, handle) in map {
                    handle.join();
                }
            }
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            Self::Native(mut map) => {
                while let Some(handle) = map.take_next() {
                    handle.join();
                }
                // `map` (including its original invoice) remains the owner of
                // the SAME moved backing until its actual deallocator below.
                drop(map);
            }
        }
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl BlockingPool {
    /// Source-private Builder error path BEFORE either scheduler constructor or
    /// Launch. No Runtime/Handle has been published and no worker launch is
    /// possible at this call site. Structural checks remain conservative, and
    /// real channel closure is additionally required before normal dealloc.
    pub(crate) fn cleanup_unlaunched_native_builder(&mut self) -> bool {
        let Some(invoice) = self.spawner.inner.native_invoice.as_ref() else {
            return false;
        };
        let mut shared = self.spawner.inner.shared.lock();
        let empty_registry = matches!(&shared.worker_threads,
            WorkerRegistry::Native(workers) if workers.is_empty());
        if shared.shutdown
            || shared.worker_thread_index != 0
            || shared.last_exiting_thread.is_some()
            || !empty_registry
            || !shared.queue.is_fixed()
            || shared.queue.len() != 0
            || self.spawner.inner.metrics.num_threads() != 0
        {
            invoice.fault();
            return false;
        }
        shared.shutdown = true;
        let sender = shared.shutdown_tx.take();
        drop(shared);
        // The actual source Sender Arc/inner sender die before checking the
        // actual oneshot. This is an unlaunched constructor failure, never a
        // substitute for joining an existing worker or runtime.
        drop(sender);
        if !self.shutdown_rx.closed_unlaunched_native() {
            invoice.fault();
            return false;
        }
        // shutdown=true makes Drop avoid wait(); normal source field owners
        // still physically free every Arc/FIFO/registry/Parker before credit.
        true
    }

    pub(crate) fn new_native(
        builder: &Builder,
        thread_cap: usize,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<Self, bytes::native_funding::Error> {
        use super::native::{Fee, TaskFifo, WorkerSlots};
        use bytes::native_funding::{Error, RequestedLayout, Role};
        use std::alloc::Layout;
        if !native_backend_supported()
            || builder.native_blocking_custom_name
            || builder.after_start.is_some()
            || builder.before_stop.is_some()
            || builder.thread_stack_size.is_some()
        {
            return Err(Error::ScopeMismatch);
        }
        // Every quote precedes its corresponding constructor. The exact pool
        // owns mutex64/condvar48 backends on this selected Darwin std source.
        let arc = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Inner>())
            .map_err(|_| Error::Capacity)?
            .0
            .pad_to_align();
        let fixed = [
            RequestedLayout {
                role: Role::Shared,
                layout: arc,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::from_size_align(64, 8).map_err(|_| Error::Capacity)?,
            },
            RequestedLayout {
                role: Role::Backing,
                layout: Layout::from_size_align(48, 8).map_err(|_| Error::Capacity)?,
            },
        ];
        let invoice = Fee::pool(scope, &fixed)?;
        let queue = TaskFifo::new(scope)?;
        let workers = WorkerSlots::new(scope, thread_cap)?;
        let (shutdown_tx, shutdown_rx) = shutdown::channel_native(scope)?;
        Ok(Self {
            spawner: Spawner {
                inner: InnerOwner {
                    inner: Some(Arc::new(Inner {
                        shared: Mutex::new(Shared {
                            queue: TaskQueue::Native(queue),
                            num_notify: 0,
                            shutdown: false,
                            shutdown_tx: Some(shutdown_tx),
                            last_exiting_thread: None,
                            worker_threads: WorkerRegistry::Native(workers),
                            worker_thread_index: 0,
                        }),
                        condvar: Condvar::new(),
                        thread_name: None,
                        stack_size: None,
                        after_start: None,
                        before_stop: None,
                        thread_cap,
                        keep_alive: builder.keep_alive.unwrap_or(KEEP_ALIVE),
                        metrics: SpawnerMetrics::default(),
                        native_invoice: Some(invoice),
                    })),
                },
            },
            shutdown_rx,
        })
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
fn native_backend_supported() -> bool {
    cfg!(all(
        target_os = "macos",
        target_pointer_width = "64",
        not(feature = "parking_lot")
    ))
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(crate) fn source_layouts(
    thread_cap: usize,
) -> Result<
    crate::native_current_funding::NativeBlockingPoolSourceLayouts,
    bytes::native_funding::Error,
> {
    use bytes::native_funding::{Error, RequestedLayout, Role};
    use std::alloc::Layout;
    if !native_backend_supported() {
        return Err(Error::ScopeMismatch);
    }
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Inner>())
        .map_err(|_| Error::Capacity)?
        .0
        .pad_to_align();
    let storage = super::native::storage_layouts(thread_cap)?;
    Ok(
        crate::native_current_funding::NativeBlockingPoolSourceLayouts {
            inner: [
                RequestedLayout {
                    role: Role::Shared,
                    layout: arc,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: Layout::from_size_align(64, 8).map_err(|_| Error::Capacity)?,
                },
                RequestedLayout {
                    role: Role::Backing,
                    layout: Layout::from_size_align(48, 8).map_err(|_| Error::Capacity)?,
                },
            ],
            fifo: storage[0],
            registry: storage[1],
            shutdown_sender: RequestedLayout {
                role: Role::Shared,
                layout: shutdown::native_sender_layout()?,
            },
            shutdown_channel: RequestedLayout {
                role: Role::Shared,
                layout: crate::sync::oneshot::native_channel_layout::<()>()?,
            },
            shutdown_working:
                crate::sync::oneshot::native_channel_constructor_working_layouts::<()>().map(
                    |layout| RequestedLayout {
                        role: Role::Backing,
                        layout,
                    },
                ),
            worker: super::native::worker_layouts()?,
        },
    )
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Spawner {
    #[cfg(feature = "rt-multi-thread")]
    pub(crate) fn native_source_selected(&self) -> bool {
        self.inner.native_invoice.is_some()
    }
    pub(crate) fn native_source_observation(
        &self,
    ) -> Option<crate::native_current_funding::NativeBlockingPoolObservation> {
        use std::alloc::Layout;
        let _ = self.inner.native_invoice.as_ref()?;
        let shared = self.inner.shared.lock();
        let TaskQueue::Native(queue) = &shared.queue else {
            return None;
        };
        let registry = match &shared.worker_threads {
            WorkerRegistry::Native(registry) => Some(registry.observation()),
            _ => None,
        };
        let (arc, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Inner>())
            .ok()?;
        Some(
            crate::native_current_funding::NativeBlockingPoolObservation {
                inner_address: (Arc::as_ptr(self.inner.inner.as_ref()?) as usize)
                    .checked_sub(offset)?,
                inner_layout: arc.pad_to_align(),
                fifo: queue.observation(),
                registry,
                queue_len: queue.len(),
                queue_capacity: queue.capacity(),
                thread_cap: self.inner.thread_cap,
                threads: self.inner.metrics.num_threads(),
                idle_threads: self.inner.metrics.num_idle_threads(),
            },
        )
    }
    pub(crate) fn native_worker_observation(
        &self,
        slot: usize,
    ) -> Option<crate::native_current_funding::NativeBlockingWorkerObservation> {
        let _ = self.inner.native_invoice.as_ref()?;
        let shared = self.inner.shared.lock();
        if slot == self.inner.thread_cap {
            return shared
                .last_exiting_thread
                .as_ref()
                .and_then(WorkerHandle::observation);
        }
        match &shared.worker_threads {
            WorkerRegistry::Native(registry) => registry.worker_observation(slot),
            _ => None,
        }
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl WorkerHandle {
    pub(super) fn observation(
        &self,
    ) -> Option<crate::native_current_funding::NativeBlockingWorkerObservation> {
        match self {
            Self::Native(worker) => worker.observation(),
            Self::Ordinary(_) => None,
        }
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Spawner {
    // Source-private only: the fixed scheduler Launch ctor consumes this same
    // original structural source. No public arbitrary-F/source extractor.
    #[cfg(feature = "rt-multi-thread")]
    pub(crate) fn scheduler_source_scope(&self) -> Option<bytes::native_funding::ScopeRef> {
        self.inner
            .native_invoice
            .as_ref()
            .map(|invoice| invoice.scope().clone())
    }
}
