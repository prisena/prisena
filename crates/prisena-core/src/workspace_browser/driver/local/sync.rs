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
    startup: tokio::sync::Mutex<bool>,
    control: Mutex<Option<watch::LocalHintControl>>,
    receiver: Mutex<mpsc::Receiver<ChangeHintBatch>>,
    sender: mpsc::Sender<ChangeHintBatch>,
    root: Mutex<Option<DirectoryBinding>>,
    fallback: Arc<Mutex<Option<InvalidationReason>>>,
    wake_detector: Mutex<WakeDetector>,
    scheduler: Scheduler,
    wake: Arc<Notify>,
}

impl LocalSync {
    pub(super) fn new(scheduler: Scheduler, wake: Arc<Notify>) -> Self {
        let (sender, receiver) = mpsc::channel(1);
        Self {
            startup: tokio::sync::Mutex::new(false),
            control: Mutex::new(None),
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
        let mut started = self.startup.lock().await;
        if *started {
            return;
        }
        // A failed watcher falls back to the same bounded core calibration;
        // it does not prevent the first screen, spin or silently restart a feed.
        *started = true;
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
        if !directory.0.handle.volume().local {
            *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(InvalidationReason::WatchUnavailable);
            return;
        }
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
            let sender = self.sender.clone();
            let wake = self.wake.clone();
            let fallback = self.fallback.clone();
            tokio::spawn(async move {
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
                            *fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                                Some(InvalidationReason::WatchUnavailable);
                            break;
                        }
                        ChangeHintStep::Stopped => break,
                    }
                }
                subscription.finish().await;
                wake.notify_one();
            });
            Ok::<_, BrowserFailure>(())
        }
        .await;
        if result.is_err() {
            *self.fallback.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(InvalidationReason::WatchUnavailable);
        }
        self.wake.notify_one();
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
