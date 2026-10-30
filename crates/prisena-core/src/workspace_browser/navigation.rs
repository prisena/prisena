//! One-use navigation capabilities retained by bounded native window records.
//! These are projection positions, never provider continuation tokens.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::contract::BrowserFailure;
use super::policy::next_id;
use super::wire::*;

#[derive(Clone, Default, Eq, PartialEq)]
pub(crate) struct NavigationTargets {
    pub next: Option<BrowserDisplayId>,
    pub earlier: Option<BrowserDisplayId>,
}
struct Capability {
    id: String,
    target: BrowserDisplayId,
    consumed: AtomicBool,
}
pub(crate) struct NavigationRecord {
    epoch: u64,
    window: Option<BrowserDisplayId>,
    relocation: BrowserRelocation,
    next: Option<Capability>,
    earlier: Option<Capability>,
    pub bytes: usize,
}
#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Next,
    Earlier,
}
pub(crate) struct NavigationAction {
    record: Arc<NavigationRecord>,
    direction: Direction,
    target: BrowserDisplayId,
}
impl NavigationAction {
    pub fn target(&self) -> &BrowserDisplayId {
        &self.target
    }
    pub fn relocation(&self) -> BrowserRelocation {
        self.record.relocation
    }
    pub fn consume(self) -> Result<(), BrowserCommandRefusal> {
        self.record
            .capability(self.direction)
            .ok_or(BrowserCommandRefusal::InvalidCursor)?
            .consumed
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| BrowserCommandRefusal::InvalidCursor)
    }
}
impl NavigationRecord {
    pub fn quote(targets: &NavigationTargets, window: Option<&BrowserDisplayId>) -> usize {
        std::mem::size_of::<Self>()
            + std::mem::size_of::<Arc<Self>>()
            + window.map_or(0, |id| id.0.capacity())
            + targets
                .next
                .iter()
                .chain(targets.earlier.iter())
                .map(|target| {
                    target
                        .0
                        .capacity()
                        .saturating_add(MAX_BROWSER_REFERENCE_BYTES)
                })
                .sum::<usize>()
    }
    pub fn issue(
        epoch: u64,
        window: Option<BrowserDisplayId>,
        targets: NavigationTargets,
        relocation: BrowserRelocation,
    ) -> Result<Arc<Self>, BrowserFailure> {
        fn capability(
            target: Option<BrowserDisplayId>,
            prefix: &str,
        ) -> Result<Option<Capability>, BrowserFailure> {
            target
                .map(|target| {
                    Ok(Capability {
                        id: format!("{prefix}-{}", next_id()?),
                        target,
                        consumed: AtomicBool::new(false),
                    })
                })
                .transpose()
        }
        let bytes = Self::quote(&targets, window.as_ref());
        Ok(Arc::new(Self {
            epoch,
            window,
            relocation,
            bytes,
            next: capability(targets.next, "cursor")?,
            earlier: capability(targets.earlier, "anchor")?,
        }))
    }
    pub fn targets(&self) -> NavigationTargets {
        NavigationTargets {
            next: self.next.as_ref().map(|c| c.target.clone()),
            earlier: self.earlier.as_ref().map(|c| c.target.clone()),
        }
    }
    pub fn reusable(
        &self,
        epoch: u64,
        window: Option<&BrowserDisplayId>,
        targets: &NavigationTargets,
        relocation: BrowserRelocation,
    ) -> bool {
        self.epoch == epoch
            && self.window.as_ref() == window
            && self.relocation == relocation
            && self.targets() == *targets
            && self
                .next
                .iter()
                .chain(self.earlier.iter())
                .all(|c| !c.consumed.load(Ordering::Acquire))
    }
    fn capability(&self, direction: Direction) -> Option<&Capability> {
        match direction {
            Direction::Next => self.next.as_ref(),
            Direction::Earlier => self.earlier.as_ref(),
        }
    }
    pub fn matches(&self, id: &str, direction: Direction) -> bool {
        self.capability(direction).is_some_and(|c| c.id == id)
    }
    pub fn prepare(
        self: &Arc<Self>,
        direction: Direction,
    ) -> Result<NavigationAction, BrowserCommandRefusal> {
        let capability = self
            .capability(direction)
            .ok_or(BrowserCommandRefusal::InvalidCursor)?;
        if capability.consumed.load(Ordering::Acquire) {
            return Err(BrowserCommandRefusal::InvalidCursor);
        }
        Ok(NavigationAction {
            record: self.clone(),
            direction,
            target: capability.target.clone(),
        })
    }
    pub fn project(&self, navigation: &mut BrowserNavigation) {
        navigation.next = self
            .next
            .as_ref()
            .filter(|c| !c.consumed.load(Ordering::Acquire))
            .map(|c| BrowserViewCursor(c.id.clone()));
        navigation.anchor = self
            .earlier
            .as_ref()
            .filter(|c| !c.consumed.load(Ordering::Acquire))
            .map(|c| BrowserProjectionAnchor(c.id.clone()));
    }
}
