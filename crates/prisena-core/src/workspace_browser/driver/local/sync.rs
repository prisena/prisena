//! One lazy watcher per native owner/Root; no directory timers or source reads
//! in the application pump. The single-slot handoff preserves original owners.
//! FSEventStreamStart runs beside the first enumeration, never before it; a
//! Local view makes no tracking claim until the started stream's re-baseline
//! is in the core.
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
    wake_detector: Mutex<WakeDetector>,
    scheduler: Scheduler,
    wake: Arc<Notify>,
    /// Test seam: the next startup waits here before FSEventStreamStart.
    #[cfg(test)]
    startup_gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    #[cfg(test)]
    startup_result: Mutex<Option<Result<(), BrowserErrorCode>>>,
}

/// What the installed stream can support; the core alone decides Observed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Tracking {
    /// No stream has started since the latest attempt began.
    #[default]
    Unstarted,
    /// FSEventStreamStart returned true; its re-baseline is not in the core.
    Started,
    /// The core holds that Root invalidation: only a Pass begun after it can
    /// clear the observed views, so their dirty state now gates Observed.
    Handed,
}

/// One lock for the feed mode and its pending Root invalidation: the pump can
/// never see a started stream without also taking its re-baseline.
#[derive(Default)]
struct WatchStatus {
    attempted: bool,
    activation_retry: bool,
    polling: Option<BrowserQualificationReason>,
    tracking: Tracking,
    fallback: Option<InvalidationReason>,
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
        self.tracking = Tracking::Unstarted;
        if !local {
            self.polling = Some(BrowserQualificationReason::LocalNetworkVolumePolling);
            self.fallback = Some(InvalidationReason::WatchUnavailable);
        }
        local
    }
    fn completed_start(&mut self, succeeded: bool) {
        self.activation_retry = false;
        if succeeded {
            self.polling = None;
            self.tracking = Tracking::Started;
            // SinceNow replays nothing from before Start returned true, such
            // as a change after the first scan: one bounded re-baseline.
            self.fallback = Some(InvalidationReason::CheckpointExpired);
        } else {
            self.failed();
        }
    }
    fn failed(&mut self) {
        self.polling = Some(BrowserQualificationReason::LocalWatchUnavailablePolling);
        self.tracking = Tracking::Unstarted;
        self.fallback = Some(InvalidationReason::WatchUnavailable);
    }
    /// A disclosed polling mode makes no tracking claim; otherwise a view
    /// waits until the started stream's re-baseline is in the core.
    fn baseline_pending(&self) -> bool {
        self.polling.is_none() && self.tracking != Tracking::Handed
    }
    fn take_fallback(&mut self) -> Option<InvalidationReason> {
        let reason = self.fallback.take()?;
        if self.tracking == Tracking::Started {
            self.tracking = Tracking::Handed;
        }
        Some(reason)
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
            wake_detector: Mutex::new(WakeDetector::new()),
            scheduler,
            wake,
            #[cfg(test)]
            startup_gate: Mutex::new(None),
            #[cfg(test)]
            startup_result: Mutex::new(None),
        }
    }

    /// Paid admission in this prepare; FSEventStreamStart, the handoff and
    /// finish run in a task that owns the original payment until real exit.
    /// The prepare (and the first window) never waits for fseventsd.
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
        if !self
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .begin(directory.0.handle.volume().local)
        {
            // A network volume recorded its polling reason and Root fallback.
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
        let admitted = (|| {
            // D8 headroom adopted 2026-10-31 (revisable by measurement): three callback queue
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
            #[cfg(test)]
            if let Some(result) = self.startup_result.lock().unwrap().take() {
                control.test_start_result(result);
            }
            let startup = driver
                .admit_hints(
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
                .map_err(|failure| failure.failure)?;
            Ok::<_, BrowserFailure>((payment, control, startup))
        })();
        let Ok((payment, control, startup)) = admitted else {
            self.status
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .completed_start(false);
            self.wake.notify_one();
            return;
        };
        // Stop requests reach the starting stream: Drop or a later rebinding
        // refuses it before Start (no fseventsd round trip, prompt payment
        // release) or fences it after Start returns, before any handoff.
        *self.control.lock().unwrap_or_else(|p| p.into_inner()) = Some(control);
        #[cfg(test)]
        let gate = self
            .startup_gate
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        let sender = self.sender.clone();
        let wake = self.wake.clone();
        let status = self.status.clone();
        let runner = tokio::spawn(async move {
            let payment_until_finish = payment;
            #[cfg(test)]
            if let Some(gate) = gate {
                let _ = gate.await;
            }
            let Ok(mut subscription) = startup.start().await else {
                status
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .completed_start(false);
                wake.notify_one();
                return;
            };
            status
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .completed_start(true);
            wake.notify_one();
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
                        wake.notify_one();
                        break;
                    }
                    ChangeHintStep::Stopped => break,
                }
            }
            // An ended feed is polling before the last notification. The
            // pump can observe this before the JoinHandle reports completion.
            finish_feed(&status, &wake, subscription.finish()).await;
        });
        *self.runner.lock().unwrap_or_else(|p| p.into_inner()) = Some(runner);
    }

    pub fn polling_reason(&self) -> Option<BrowserQualificationReason> {
        self.status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .polling
    }

    /// CR-3's polling reason, and whether an ordinary view must still withhold
    /// a tracking claim. Read after `fallback_hint`: a started stream reports
    /// tracking only once its re-baseline invalidation is already in the core.
    pub fn tracking(&self) -> (Option<BrowserQualificationReason>, bool) {
        let status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        (status.polling, status.baseline_pending())
    }
    /// Both Started (CatchingUp) and Handed (Tracking) have a live watch.
    /// Unstarted and the two disclosed polling modes use the faster fallback.
    pub fn calibration_tracking(&self) -> bool {
        let status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        status.polling.is_none() && status.tracking != Tracking::Unstarted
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
                    // A stopped/panicked startup or subscription is not a live
                    // feed. Holding the runner lock excludes a replacement attempt.
                    status.failed();
                }
            }
        }
        if self
            .wake_detector
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .woke()
        {
            // A started stream coalesces Wake in its own queue. A starting,
            // failed or stopped one cannot, so the Root marker goes to the core.
            let started = self
                .status
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .tracking
                != Tracking::Unstarted;
            let queued = started
                && self
                    .control
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .as_ref()
                    .is_some_and(|control| {
                        control.invalidate(InvalidationReason::Wake);
                        true
                    });
            if !queued {
                self.status
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .fallback = Some(InvalidationReason::Wake);
            }
            self.wake.notify_one();
        }
        self.receiver
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .try_recv()
            .ok()
    }

    /// One Root invalidation for the core; taking a started stream's marker
    /// is what lets `tracking` stop withholding the tracking claim.
    pub fn fallback_hint(&self) -> Option<SubtreeHint> {
        let root = self
            .root
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()?;
        let relative_path = HintPath::new(Vec::new(), self.bounds()).ok()?;
        let reason = self
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take_fallback()?;
        Some(SubtreeHint {
            root,
            relative_path,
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
    /// A started, still running stream; a stored control alone may be starting.
    #[cfg(test)]
    pub fn watching(&self) -> bool {
        let tracking = self
            .status
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tracking;
        tracking != Tracking::Unstarted
            && self
                .control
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
    /// Holds the next FSEventStreamStart until the sender fires or drops,
    /// modelling a slow fseventsd IPC under load.
    #[cfg(test)]
    pub fn test_hold_startup(&self) -> tokio::sync::oneshot::Sender<()> {
        let (release, gate) = tokio::sync::oneshot::channel();
        *self.startup_gate.lock().unwrap_or_else(|p| p.into_inner()) = Some(gate);
        release
    }
    #[cfg(test)]
    pub fn test_start_result(&self, result: Result<(), BrowserErrorCode>) {
        *self.startup_result.lock().unwrap() = Some(result);
    }
    /// The admitted watch's control, to observe its native startup.
    #[cfg(test)]
    pub fn test_control(&self) -> Option<watch::LocalHintControl> {
        self.control
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    #[cfg(test)]
    pub fn test_started_watch(&self, handed: bool) {
        let mut status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        *status = WatchStatus::default();
        assert!(status.begin(true));
        status.completed_start(true);
        if handed {
            status.take_fallback();
        }
        status.fallback = None;
    }
    #[cfg(test)]
    pub fn test_system_wake(&self) {
        self.wake_detector.lock().unwrap().force_wake = true;
    }
    #[cfg(test)]
    pub fn test_freeze_wake_detector(&self) {
        let mut detector = self.wake_detector.lock().unwrap();
        detector.sample_override = Some((detector.offset, detector.offset));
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
        // A synthetic mode, not a source event: no Root marker for the core.
        status.fallback = None;
    }
}

async fn finish_feed(status: &Mutex<WatchStatus>, wake: &Notify, finish: impl std::future::Future) {
    status.lock().unwrap_or_else(|p| p.into_inner()).failed();
    wake.notify_one();
    let _ = finish.await;
    wake.notify_one();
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
    #[cfg(test)]
    force_wake: bool,
    #[cfg(test)]
    sample_override: Option<(u64, u64)>,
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
        // D8 noise tolerance adopted 2026-10-31 (revisable by measurement): 100 ms of suspended
        // time, well above paired-read jitter, below a human sleep/wake cycle.
        let threshold = if valid {
            100_000_000u64.saturating_mul(u64::from(info.denom)) / u64::from(info.numer)
        } else {
            0
        };
        Self {
            offset: Self::sample().1,
            threshold,
            #[cfg(test)]
            force_wake: false,
            #[cfg(test)]
            sample_override: None,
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
        #[cfg(test)]
        if std::mem::take(&mut self.force_wake) {
            return true;
        }
        // Compare the new lower bound with the previous upper bound. A long
        // deschedule between reads alone cannot manufacture suspended time.
        #[cfg(test)]
        let (lower, upper) = self.sample_override.unwrap_or_else(Self::sample);
        #[cfg(not(test))]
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
    fn ps_e_round2_controlled_wake_samples_change_only_on_injection() {
        let mut detector = WakeDetector::new();
        detector.offset = 100;
        detector.threshold = 10;
        detector.sample_override = Some((100, 100));
        assert!(!detector.woke());
        detector.sample_override = Some((111, 111));
        assert!(detector.woke());
        assert!(!detector.woke());
        detector.force_wake = true;
        assert!(detector.woke());
        assert!(!detector.woke());
    }
    fn sync_fixture() -> LocalSync {
        let policy = crate::workspace_browser::policy::Policy::resolve(
            &BrowserPolicy::proposed_v1(PolicyEpoch(1)),
        )
        .unwrap();
        LocalSync::new(Scheduler::new(policy, Tick(0)), Arc::new(Notify::new()))
    }
    #[test]
    fn review_local_sync_modes_choose_watch_and_polling_fallbacks() {
        let sync = sync_fixture();
        assert!(!sync.calibration_tracking());
        sync.status.lock().unwrap().begin(true);
        assert!(
            !sync.calibration_tracking(),
            "starting is not a running watch"
        );
        sync.status.lock().unwrap().completed_start(true);
        assert!(sync.calibration_tracking() && sync.tracking().1);
        sync.status.lock().unwrap().take_fallback();
        assert!(sync.calibration_tracking() && !sync.tracking().1);
        sync.status.lock().unwrap().failed();
        assert!(!sync.calibration_tracking());
        sync.test_polling(BrowserQualificationReason::LocalNetworkVolumePolling);
        assert!(!sync.calibration_tracking());
    }
    #[tokio::test]
    async fn review_local_feed_stops_tracking_before_finish_can_complete() {
        let sync = sync_fixture();
        sync.test_started_watch(true);
        let (release, gate) = tokio::sync::oneshot::channel();
        let finishing = finish_feed(&sync.status, &sync.wake, async {
            gate.await.unwrap();
        });
        tokio::pin!(finishing);
        tokio::select! {
            _ = &mut finishing => panic!("finish is held"),
            _ = sync.wake.notified() => {}
        }
        assert!(!sync.calibration_tracking());
        assert_eq!(
            sync.polling_reason(),
            Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
        );
        release.send(()).unwrap();
        finishing.await;
    }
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

    #[test]
    fn fake_started_stream_withholds_tracking_until_its_rebaseline_is_handed() {
        let mut status = WatchStatus::default();
        assert!(
            status.baseline_pending(),
            "nothing tracks before an attempt"
        );
        assert!(status.begin(true));
        assert!(status.baseline_pending() && status.take_fallback().is_none());
        status.completed_start(true);
        assert!(
            status.baseline_pending(),
            "started, but not yet in the core"
        );
        assert_eq!(
            status.take_fallback(),
            Some(InvalidationReason::CheckpointExpired)
        );
        assert!(!status.baseline_pending());
        // Runtime loss discloses polling and dirties the Root for calibration.
        status.failed();
        assert!(!status.baseline_pending());
        assert_eq!(
            status.take_fallback(),
            Some(InvalidationReason::WatchUnavailable)
        );
        // A retry keeps the disclosed reason until it succeeds, then waits for
        // its own SinceNow re-baseline before tracking is claimed again.
        status.activate();
        assert!(status.begin(true));
        assert_eq!(
            status.polling,
            Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
        );
        assert!(!status.baseline_pending());
        status.completed_start(true);
        assert!(status.baseline_pending());
        assert_eq!(
            status.take_fallback(),
            Some(InvalidationReason::CheckpointExpired)
        );
        assert!(!status.baseline_pending());
    }

    #[test]
    fn fake_cr3_failed_or_network_start_hands_the_core_one_root_fallback() {
        let mut failed = WatchStatus::default();
        assert!(failed.begin(true));
        failed.completed_start(false);
        assert!(!failed.baseline_pending());
        assert_eq!(
            failed.take_fallback(),
            Some(InvalidationReason::WatchUnavailable)
        );
        assert_eq!(failed.take_fallback(), None);
        let mut network = WatchStatus::default();
        assert!(!network.begin(false));
        assert!(!network.baseline_pending());
        assert_eq!(
            network.take_fallback(),
            Some(InvalidationReason::WatchUnavailable)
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
            force_wake: false,
            offset: 100,
            threshold: 10,
            sample_override: None,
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
