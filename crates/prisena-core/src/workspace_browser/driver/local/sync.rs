//! One lazy watcher per native owner/Root; no directory timers or source reads
//! in the application pump. The single-slot handoff preserves original owners.
use super::*;
use crate::workspace_browser::policy::next_id;
use crate::workspace_browser::scheduler::{Account, Reservation, Scheduler};
use tokio::sync::{Notify, mpsc};

struct HandoffOwner {
    original: Box<dyn RetainedOwnership>,
    _watch: Reservation,
}
impl RetainedOwnership for HandoffOwner {
    fn live_resources(&self) -> LiveResources {
        self.original.live_resources()
    }
}

pub(crate) struct LocalSync {
    startup: tokio::sync::Mutex<()>,
    status: Arc<Mutex<WatchStatus>>,
    control: Mutex<Option<watch::LocalHintControl>>,
    runner: Mutex<Option<tokio::task::JoinHandle<()>>>,
    receiver: Mutex<mpsc::Receiver<ChangeHintBatch>>,
    sender: mpsc::Sender<ChangeHintBatch>,
    root: Mutex<Option<DirectoryBinding>>,
    fallback: Arc<Mutex<Option<InvalidationReason>>>,
    wake_detector: Mutex<WakeDetector>,
    scheduler: Scheduler,
    wake: Arc<Notify>,
}

#[derive(Default)]
struct WatchStatus {
    attempted: bool,
    activation_retry: bool,
    polling: Option<BrowserQualificationReason>,
}
impl WatchStatus {
    fn may_start(&self) -> bool {
        !self.attempted || self.activation_retry
    }
    fn activate(&mut self) {
        if self.polling.is_some() {
            self.activation_retry = true;
        }
    }
    fn begin(&mut self, local: bool) -> bool {
        if !self.may_start() {
            return false;
        }
        self.attempted = true;
        self.activation_retry = false;
        if !local {
            self.polling = Some(BrowserQualificationReason::LocalNetworkVolumePolling);
        }
        local
    }
    fn completed_start(&mut self, succeeded: bool) {
        self.activation_retry = false;
        self.polling =
            (!succeeded).then_some(BrowserQualificationReason::LocalWatchUnavailablePolling);
    }
    fn failed(&mut self) {
        self.polling = Some(BrowserQualificationReason::LocalWatchUnavailablePolling);
    }
}

impl LocalSync {
    pub(super) fn new(scheduler: Scheduler, wake: Arc<Notify>) -> Self {
        let (sender, receiver) = mpsc::channel(1);
        Self {
            startup: tokio::sync::Mutex::new(()),
            status: Arc::new(Mutex::new(WatchStatus::default())),
            control: Mutex::new(None),
            runner: Mutex::new(None),
            receiver: Mutex::new(receiver),
            sender,
            root: Mutex::new(None),
            fallback: Arc::new(Mutex::new(None)),
            wake_detector: Mutex::new(WakeDetector::new()),
            scheduler,
            wake,
        }
    }

    pub(super) async fn start(&self, driver: &LocalDriver, request: &PreparationRequest) {
        let _starting = self.startup.lock().await;
        if !self
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .may_start()
        {
            return;
        }
        // A failed watcher falls back to the same bounded core calibration;
        // it does not prevent the first screen, spin or silently restart a feed.
        let directory = if request.directory.locator.is_empty() {
            driver.lookup(&request.directory).map(LocalDirectory)
        } else {
            driver.bind_directory(b"").await
        };
        let Ok(directory) = directory else {
            return;
        };
        let root = directory.binding().clone();
        *self.root.lock().unwrap_or_else(|p| p.into_inner()) = Some(root.clone());
        let policy = self.scheduler.policy();
        let retrying = self
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .attempted;
        if !self
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin(directory.0.handle.volume().local)
        {
            *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(InvalidationReason::WatchUnavailable);
            return;
        }
        // A native activation permits one new attempt. Stop/unblock and join
        // the old subscription under this paid prepare, never inside the pump.
        // It retains its original resources until finish has really exited.
        if let Some(control) = self
            .control
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            control.request_stop(StopReason::Rebinding);
        }
        while self
            .receiver
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .try_recv()
            .is_ok()
        {}
        let runner = self.runner.lock().unwrap_or_else(|p| p.into_inner()).take();
        if let Some(runner) = runner {
            let _ = runner.await;
        }
        while self
            .receiver
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .try_recv()
            .is_ok()
        {}
        let result = async {
            // Proposed D8 headroom, pending owner review: three callback queue
            // copies, two paid handoff batches, one spare + bounded binding and
            // startup/cleanup work. This is a reservation, not opaque CF heap.
            let payment = self.scheduler.reserve(
                Account::observation(&root, None),
                LiveResources {
                    bytes: (policy.hints.batch.bytes as u64)
                        .saturating_mul(6)
                        .saturating_add(driver.limits.binding_bytes()? as u64)
                        .saturating_add(16 * 1024)
                        .saturating_add(
                            (policy.projection.directories.count as u64).saturating_mul(
                                (policy.locators.locator_bytes * 2
                                    + policy.locators.depth * 64
                                    + 1024) as u64,
                            ),
                        ),
                    file_descriptors: 8,
                    tasks: 2,
                    ..Default::default()
                },
            )?;
            let control = driver.new_control(OperationId(next_id()?));
            control.wake_application(self.wake.clone());
            let subscription = driver
                .subscribe(
                    ChangeHintRequest {
                        watch: control.shared_operation(),
                        scope: ChangeHintScope::Subtree {
                            root: root.clone(),
                            bounds: self.bounds(),
                        },
                        capability_epoch: directory.0.traits.epoch,
                        limits: policy.hints,
                        startup_deadline: request.reservation_deadline,
                    },
                    control.clone(),
                )
                .await
                .map_err(|failure| failure.failure)?;
            *self.control.lock().unwrap_or_else(|p| p.into_inner()) = Some(control);
            self.status
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .completed_start(true);
            if retrying {
                *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(InvalidationReason::CheckpointExpired);
            }
            let sender = self.sender.clone();
            let wake = self.wake.clone();
            let fallback = self.fallback.clone();
            let status = self.status.clone();
            let runner = tokio::spawn(async move {
                let payment_until_finish = payment;
                let mut subscription = subscription;
                loop {
                    match subscription.next().await {
                        ChangeHintStep::Batch(mut batch) => {
                            batch.ownership = Box::new(HandoffOwner {
                                original: batch.ownership,
                                _watch: payment_until_finish.clone(),
                            });
                            // At most one queued and one blocked paid batch.
                            // A stalled application then overflows the bounded
                            // callback queue into one Root invalidation.
                            if sender.send(batch).await.is_err() {
                                break;
                            }
                            wake.notify_one();
                        }
                        ChangeHintStep::FlushCompleted { .. } => {
                            // Receipt only; never advance applied coverage.
                        }
                        ChangeHintStep::Failed(_) => {
                            status.lock().unwrap_or_else(|p| p.into_inner()).failed();
                            *fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                                Some(InvalidationReason::WatchUnavailable);
                            wake.notify_one();
                            break;
                        }
                        ChangeHintStep::Stopped => break,
                    }
                }
                subscription.finish().await;
                wake.notify_one();
            });
            *self.runner.lock().unwrap_or_else(|p| p.into_inner()) = Some(runner);
            Ok::<_, BrowserFailure>(())
        }
        .await;
        if result.is_err() {
            self.status
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .completed_start(false);
            *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(InvalidationReason::WatchUnavailable);
        }
        self.wake.notify_one();
    }

    pub fn polling_reason(&self) -> Option<BrowserQualificationReason> {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .polling
    }

    /// Native accepted activation only; passive observations and calibration
    /// do not acquire this retry credit. The subsequent paid prepare consumes it.
    pub fn activate(&self) {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .activate();
    }

    pub fn bounds(&self) -> SubtreeHintBounds {
        let policy = self.scheduler.policy();
        SubtreeHintBounds {
            max_depth: policy.locators.depth,
            max_relative_path_bytes: policy.locators.locator_bytes,
            max_observed_directories: policy.projection.directories.count,
        }
    }

    /// Memory-only, one bounded batch per application turn.
    pub fn drain(&self) -> Option<ChangeHintBatch> {
        {
            let runner = self.runner.lock().unwrap_or_else(|p| p.into_inner());
            if runner.as_ref().is_some_and(|runner| runner.is_finished()) {
                let mut status = self.status.lock().unwrap_or_else(|p| p.into_inner());
                if status.polling.is_none() {
                    // A stopped/panicked subscription is not a live feed.
                    // Holding the runner lock excludes a replacement attempt.
                    status.failed();
                    *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(InvalidationReason::WatchUnavailable);
                }
            }
        }
        if self
            .wake_detector
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .woke()
        {
            if let Some(control) = &*self.control.lock().unwrap_or_else(|p| p.into_inner()) {
                control.invalidate(InvalidationReason::Wake);
            } else {
                *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                    Some(InvalidationReason::Wake);
            }
        }
        self.receiver
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .try_recv()
            .ok()
    }

    pub fn fallback_hint(&self) -> Option<SubtreeHint> {
        let root = self
            .root
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()?;
        let reason = self
            .fallback
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()?;
        Some(SubtreeHint {
            root,
            relative_path: HintPath::new(Vec::new(), self.bounds()).ok()?,
            extent: HintInvalidationExtent::ObservedSubtree,
            reason,
            checkpoint: SourceCheckpoint::None,
        })
    }

    pub fn flush(&self) {
        if let Some(control) = &*self.control.lock().unwrap_or_else(|p| p.into_inner())
            && let Ok(id) = next_id()
        {
            let _ = control.request_flush(FlushId(id));
        }
    }
    #[cfg(test)]
    pub fn watching(&self) -> bool {
        self.control
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .is_some_and(watch::LocalHintControl::running)
    }
    /// Synthetic paid source packets enter the production one-slot handoff;
    /// the application still has to drain, route, reconcile and deliver them.
    #[cfg(test)]
    pub async fn test_hint_handoff(
        &self,
        root: &DirectoryBinding,
        reason: InvalidationReason,
        event_id: u64,
    ) {
        let policy = self.scheduler.policy();
        let payment = self
            .scheduler
            .reserve(
                Account::observation(root, None),
                LiveResources {
                    bytes: policy.hints.batch.bytes as u64,
                    ..Default::default()
                },
            )
            .unwrap();
        let batch = ChangeHintBatch {
            hints: vec![ChangeHint::Subtree(SubtreeHint {
                root: root.clone(),
                relative_path: HintPath::new(Vec::new(), self.bounds()).unwrap(),
                extent: HintInvalidationExtent::ObservedSubtree,
                reason,
                checkpoint: SourceCheckpoint::Fsevents {
                    stream_incarnation: u64::MAX,
                    event_id,
                },
            })],
            ownership: Box::new(payment),
        };
        batch.validate(policy.hints).unwrap();
        assert!(self.sender.send(batch).await.is_ok());
        self.wake.notify_one();
    }
    #[cfg(test)]
    pub fn test_polling(&self, reason: BrowserQualificationReason) {
        let mut status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        *status = WatchStatus::default();
        if reason == BrowserQualificationReason::LocalNetworkVolumePolling {
            assert!(!status.begin(false));
        } else {
            assert_eq!(
                reason,
                BrowserQualificationReason::LocalWatchUnavailablePolling
            );
            assert!(status.begin(true));
            status.completed_start(false);
        }
    }
}

impl Drop for LocalSync {
    fn drop(&mut self) {
        // Close the handoff before stopping next(): a blocked sender must also
        // exit. The task keeps subscription/payment until native finish joins.
        self.receiver
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .close();
        if let Some(control) = &*self.control.lock().unwrap_or_else(|p| p.into_inner()) {
            control.request_stop(StopReason::OwnerReleased);
        }
    }
}

// Darwin's continuous clock includes sleep; absolute time excludes it. Use
// their difference instead of UTC/ordinary timer delay (which can mean load).
// No UI thread, notification observer, process feed checkpoint or new dependency.
unsafe extern "C" {
    fn mach_continuous_time() -> u64;
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut Timebase) -> i32;
}
#[repr(C)]
struct Timebase {
    numer: u32,
    denom: u32,
}
struct WakeDetector {
    offset: u64,
    threshold: u64,
}
impl WakeDetector {
    fn sample() -> (u64, u64) {
        // SAFETY: these libSystem clock functions take no pointers.
        unsafe {
            let before = mach_absolute_time();
            let continuous = mach_continuous_time();
            let after = mach_absolute_time();
            (
                continuous.saturating_sub(after),
                continuous.saturating_sub(before),
            )
        }
    }
    fn new() -> Self {
        let mut info = Timebase { numer: 0, denom: 0 };
        // SAFETY: writable repr(C) mach_timebase_info_data_t layout.
        let valid = unsafe { mach_timebase_info(&mut info) } == 0 && info.numer > 0;
        // Proposed D8 noise tolerance pending owner review: 100 ms of suspended
        // time, well above paired-read jitter, below a human sleep/wake cycle.
        let threshold = if valid {
            100_000_000u64.saturating_mul(u64::from(info.denom)) / u64::from(info.numer)
        } else {
            0
        };
        Self {
            offset: Self::sample().1,
            threshold,
        }
    }
    fn observe(&mut self, offset: u64) -> bool {
        if offset.saturating_sub(self.offset) <= self.threshold {
            return false;
        }
        self.offset = offset;
        true
    }
    fn woke(&mut self) -> bool {
        // Compare the new lower bound with the previous upper bound. A long
        // deschedule between reads alone cannot manufacture suspended time.
        let (lower, upper) = Self::sample();
        let woke = self.observe(lower);
        self.offset = if woke { upper } else { self.offset.min(upper) };
        woke
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fake_cr3_network_volume_keeps_polling_without_starting_a_watch() {
        let mut status = WatchStatus::default();
        assert!(!status.begin(false));
        for _ in 0..10 {
            assert_eq!(
                status.polling,
                Some(BrowserQualificationReason::LocalNetworkVolumePolling)
            );
            assert!(!status.may_start());
            status.activate();
            assert!(!status.begin(false));
        }
    }

    #[test]
    fn fake_cr3_failure_retries_only_on_activation_and_clears_only_on_success() {
        let mut status = WatchStatus::default();
        assert!(status.begin(true));
        status.completed_start(false);
        for _ in 0..10 {
            assert!(!status.begin(true), "calibration is not another activation");
            assert_eq!(
                status.polling,
                Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
            );
        }
        status.activate();
        assert!(status.begin(true));
        status.completed_start(true);
        assert_eq!(status.polling, None);
        status.activate();
        assert!(!status.begin(true), "do not restart a healthy watcher");
        status.failed();
        assert_eq!(
            status.polling,
            Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
        );
        assert!(!status.begin(true), "runtime failure does not self-retry");
        status.activate();
        assert!(status.begin(true));
        status.completed_start(false);
        assert_eq!(
            status.polling,
            Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
        );
    }

    #[tokio::test]
    async fn fake_cr3_ended_watch_runner_discloses_loss_without_automatic_restart() {
        use crate::workspace_browser::policy::Policy;
        let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
        let sync = LocalSync::new(Scheduler::new(policy, Tick(0)), Arc::new(Notify::new()));
        {
            let mut status = sync.status.lock().unwrap();
            assert!(status.begin(true));
            status.completed_start(true);
        }
        let runner = tokio::spawn(async {});
        while !runner.is_finished() {
            tokio::task::yield_now().await;
        }
        *sync.runner.lock().unwrap() = Some(runner);
        assert!(sync.drain().is_none());
        assert_eq!(
            sync.polling_reason(),
            Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
        );
        assert!(!sync.status.lock().unwrap().may_start());
        sync.activate();
        assert!(sync.status.lock().unwrap().may_start());
    }

    #[test]
    fn fake_sleep_offset_ignores_timer_delay_and_coalesces_one_wake() {
        let mut detector = WakeDetector {
            offset: 100,
            threshold: 10,
        };
        assert!(!detector.observe(105));
        assert!(detector.observe(120));
        assert!(!detector.observe(120));
        assert!(!detector.observe(119));
        assert!(detector.observe(150));
    }

    #[test]
    fn fake_handoff_keeps_process_fd_payment_after_watch_task_exit() {
        use crate::workspace_browser::policy::{Policy, directory_epoch};
        let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
        let scheduler = Scheduler::new(policy, Tick(0));
        let binding = DirectoryBinding {
            owner: NativeOwner {
                window: OwnerId(1),
                document: OwnerDocumentEpoch(1),
            },
            root: BrowserRootId("handoff".into()),
            mount_epoch: MountAuthorityEpoch(1),
            directory_epoch: directory_epoch().unwrap(),
            locator: Vec::new(),
            expected_identity: None,
        };
        let watch = scheduler
            .reserve(
                Account::observation(&binding, None),
                LiveResources {
                    bytes: 4096,
                    file_descriptors: 8,
                    tasks: 2,
                    ..Default::default()
                },
            )
            .unwrap();
        let budget = LocalBudget::new(policy.scheduler.per_root);
        let original = budget
            .reserve(LiveResources {
                bytes: 512,
                ..Default::default()
            })
            .unwrap();
        let handoff = HandoffOwner {
            original: Box::new(original),
            _watch: watch.clone(),
        };
        drop(watch);
        assert_eq!(scheduler.usage().file_descriptors, 8);
        assert_eq!(handoff.live_resources().bytes, 512);
        drop(handoff);
        assert_eq!(scheduler.usage(), LiveResources::default());
        assert_eq!(budget.snapshot().0, LiveResources::default());
    }
}
