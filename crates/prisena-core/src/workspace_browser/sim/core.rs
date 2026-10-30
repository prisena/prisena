//! Wire-command adapter to the real observation core. No projection rules live here.
//!
//! Use on a current-thread Tokio runtime: `drive` drains the runner's bounded
//! Ready/Step/Finished handoffs, yielding between polls. Pending Driver calls
//! remain in the core's owned tasks. Time and held I/O only move explicitly.

use std::sync::Arc;

use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
use crate::workspace_browser::contract::*;
use crate::workspace_browser::wire::*;

use super::browser::{BrowserFootprint, BrowserUnderTest, Quiescence};
use super::core_audit::{Audit, AuditedDriver};
use super::env::SimEnv;
use super::source::SimSource;

pub(crate) struct CoreBrowser {
    pub inner: StorageBrowser<AuditedDriver>,
    pub audit: Arc<Audit>,
    env: SimEnv,
    source: SimSource,
    views: Vec<(NativeOwner, BrowserViewRef)>,
    roots: Vec<(NativeOwner, BrowserRootId, MountAuthorityEpoch)>,
}

impl CoreBrowser {
    pub(crate) fn new(source: &SimSource, policy: BrowserPolicy) -> Self {
        let audit = Arc::new(Audit::default());
        let driver = Arc::new(AuditedDriver::new(source, audit.clone()));
        Self {
            inner: StorageBrowser::new(driver, Arc::new(source.env.clock().clone()), policy)
                .expect("runnable simulation policy"),
            audit,
            env: source.env.clone(),
            source: source.clone(),
            views: Vec::new(),
            roots: Vec::new(),
        }
    }

    fn registration(
        &self,
        owner: &NativeOwner,
        root: &BrowserRootId,
        epoch: MountAuthorityEpoch,
    ) -> RootRegistration {
        RootRegistration {
            window: owner.window,
            root: root.clone(),
            mount_epoch: epoch,
            locator: Vec::new(),
            binding: self.source.driver.profile().traits.binding.clone(),
            acquisition: self.source.driver.profile().acquisition,
            calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
            activated: true,
        }
    }

    pub(crate) fn register(&mut self, owner: &NativeOwner, root: &BrowserRootId) {
        self.inner.register_owner(owner.clone()).unwrap();
        self.inner
            .register_root(self.registration(owner, root, MountAuthorityEpoch(1)))
            .unwrap();
        self.roots
            .push((owner.clone(), root.clone(), MountAuthorityEpoch(1)));
    }

    fn command(&mut self, owner: &NativeOwner, command: Command) -> BrowserCommandReceipt {
        let release = match &command {
            Command::Release(request) => Some(request.view.lease.clone()),
            _ => None,
        };
        let receipt = self.inner.command(owner, command);
        if let BrowserCommandReceipt::Sequenced { outcome, .. } = &receipt {
            match outcome {
                BrowserReceiptOutcome::Observed { view }
                | BrowserReceiptOutcome::ResetAccepted { view } => {
                    if let Some((_, current)) =
                        self.views.iter_mut().find(|(_, v)| v.lease == view.lease)
                    {
                        // Retained receipt replay may describe an older epoch;
                        // it must not rewind native event routing after reset.
                        if view.epoch > current.epoch {
                            *current = view.clone();
                        }
                    } else {
                        self.views.push((owner.clone(), view.clone()));
                    }
                }
                BrowserReceiptOutcome::Released => self
                    .views
                    .retain(|(_, v)| Some(&v.lease) != release.as_ref()),
                _ => {}
            }
        }
        receipt
    }

    pub(crate) async fn close(&mut self) {
        self.env.injector().clear();
        self.env.injector().release_all();
        for (owner, _, _) in &self.roots {
            self.inner.retire_owner(owner);
        }
        self.views.clear();
        self.drive().await;
        assert_eq!(
            self.inner.stats().running,
            0,
            "runner still live at fixture shutdown"
        );
        assert_eq!(
            self.env.ledger().live(),
            LiveResources::default(),
            "{:?}",
            self.env.ledger().owners()
        );
        assert!(
            self.env.ledger().violations().is_empty(),
            "{:?}",
            self.env.ledger().violations()
        );
        assert_eq!(self.audit.outstanding(), (0, 0));
        assert_eq!(
            self.inner.total_cost,
            super::ledger::lock(&self.audit.state).cost,
            "core settlement differs from actual preparation/completion costs"
        );
        assert_eq!(self.inner.stats().resources, LiveResources::default());
    }
}

impl BrowserUnderTest for CoreBrowser {
    fn env(&self) -> &SimEnv {
        &self.env
    }
    fn observe(
        &mut self,
        owner: &NativeOwner,
        request: BrowserObserveRequest,
    ) -> BrowserCommandReceipt {
        self.command(owner, Command::Observe(Box::new(request)))
    }
    fn advance(
        &mut self,
        owner: &NativeOwner,
        request: BrowserAdvanceRequest,
    ) -> BrowserCommandReceipt {
        self.command(owner, Command::Advance(request))
    }
    fn release(
        &mut self,
        owner: &NativeOwner,
        request: BrowserReleaseRequest,
    ) -> BrowserCommandReceipt {
        self.command(owner, Command::Release(request))
    }
    fn ack(&mut self, owner: &NativeOwner, request: BrowserAckRequest) -> BrowserCommandReceipt {
        self.command(owner, Command::Ack(request))
    }
    fn reset(
        &mut self,
        owner: &NativeOwner,
        request: BrowserResetRequest,
    ) -> BrowserCommandReceipt {
        self.command(owner, Command::Reset(request))
    }
    fn retire_owner(&mut self, owner: &NativeOwner) {
        self.inner.retire_document(owner);
        self.views.retain(|(o, _)| o != owner);
    }
    async fn drive(&mut self) -> Quiescence {
        // Ready/Step/Finished handoffs are drained by the real pump. A return
        // requires both empty handoffs and an actually Pending fake I/O call
        // in each unfinished runner; no fixed sleep/yield count guesses this.
        for _ in 0..100_000 {
            tokio::task::yield_now().await;
            self.inner.poll().unwrap();
            if self
                .inner
                .test_driver_waits()
                .is_some_and(|waiting| waiting.iter().all(|id| self.audit.parked(*id)))
            {
                return Quiescence {
                    pending_operations: self.inner.stats().running,
                };
            }
        }
        panic!("core did not park within the simulation pump bound");
    }
    fn take_events(&mut self, owner: &NativeOwner) -> Vec<BrowserEvent> {
        let mut events = Vec::new();
        for (_, view) in self.views.iter().filter(|(o, _)| o == owner) {
            while let Some(event) = self
                .inner
                .next_event(owner, view)
                .expect("live registered view")
            {
                events.push(event);
            }
        }
        events
    }
    fn footprint(&self) -> BrowserFootprint {
        let stats = self.inner.stats();
        BrowserFootprint {
            leases: stats.leases,
            resident_entries: stats.resident,
            pinned_entries: stats.pinned,
            directories: stats.leases,
            cursors: stats.navigation_records,
            retained_bytes: stats.resources.bytes,
            unacknowledged_events: self
                .views
                .iter()
                .filter_map(|(owner, view)| self.inner.view(owner, view).ok())
                .map(|(_, _, w)| (w.last_sent - w.acknowledged) as usize)
                .sum(),
        }
    }
    fn on_revoked(&mut self, binding: &BindingRevision) {
        self.inner.revoke(binding);
    }
    fn on_vault_changed(&mut self, locked: bool) {
        self.inner.authority.set_vault_locked(locked);
    }
    fn on_root_edited(&mut self, root: &BrowserRootId) {
        for i in 0..self.roots.len() {
            if self.roots[i].1 == *root {
                self.roots[i].2.0 += 1;
                let (owner, root, epoch) = &self.roots[i];
                self.inner
                    .rebind_root(self.registration(owner, root, *epoch))
                    .unwrap();
            }
        }
    }
}
