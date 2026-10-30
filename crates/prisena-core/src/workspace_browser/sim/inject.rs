//! Await-point injector.
//!
//! Every fake Driver await and batch boundary is an `AwaitPoint`. At each
//! point the injector returns the scripted injections whose matcher fits,
//! then (optionally) seeded background mutations. The fake applies them in
//! order: namespace changes, clock moves, Generation expiry, revocation, vault
//! lock, stop requests, attempt failures and holds. A held point parks until
//! the test releases it, the operation is stopped, or the wait's own deadline
//! passes (an attempt timeout or cleanup deadline). A hold abandoned that way
//! may leave a simulated task stuck; releasing the hold later is that task's
//! actual exit. Real Drivers' test transports may call `reach` at their own
//! await points to reuse the same scripts.

use std::sync::Mutex;
use std::time::Duration;

use crate::workspace_browser::contract::{BrowserFailure, OperationId, StopReason, Tick};

use super::clock::SimClock;
use super::ledger::{SimTask, lock};
use super::namespace::{Mutation, SimNamespace};
use super::rng::{SimRng, fnv1a};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum PointKind {
    /// Pre-Slice reservation wait (HDFS NN channel), before `started_at`.
    Reserve,
    /// Credential acquisition inside preparation (KDC, AccessLease).
    Acquire,
    /// Immediately before one physical dispatch is admitted.
    Dispatch,
    /// The dispatch is in flight: the server answers and the reply travels.
    Reply,
    /// A batch or probe result is ready; `next` has not returned it yet.
    Deliver,
    /// One cleanup action (CLOSE, ABOR, final reply, channel close) in flight.
    Cleanup,
    /// Change-hint stream startup.
    Hint,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct AwaitPoint {
    pub operation: OperationId,
    pub kind: PointKind,
    /// Per-operation ordinal of this kind, from zero (request, batch, step).
    pub ordinal: u64,
    pub at: Tick,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Injection {
    Mutate(Mutation),
    /// Seeded random changes of the operation's own directory.
    RandomMutations(u32),
    Advance(Duration),
    /// Moves the clock just past the operation's Generation expiry.
    ExpireGeneration,
    /// Revokes the operation's original Binding.
    Revoke,
    LockVault,
    /// The operation's own stop handle is signalled here.
    Cancel(StopReason),
    /// This attempt (or preparation stage) fails with the given failure.
    Fail(BrowserFailure),
    /// A preparation failure whose KDC/connect task has not exited.
    FailRetaining(BrowserFailure),
    /// Park until released, stopped, or the wait's deadline.
    Hold,
}

/// Selects points; None fields match anything.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct PointMatch {
    pub operation: Option<OperationId>,
    pub kind: Option<PointKind>,
    pub ordinal: Option<u64>,
}

impl PointMatch {
    pub(crate) fn any() -> Self {
        Self::default()
    }

    pub(crate) fn kind(kind: PointKind) -> Self {
        Self {
            kind: Some(kind),
            ..Self::default()
        }
    }

    pub(crate) fn operation(mut self, operation: OperationId) -> Self {
        self.operation = Some(operation);
        self
    }

    pub(crate) fn ordinal(mut self, ordinal: u64) -> Self {
        self.ordinal = Some(ordinal);
        self
    }

    pub(crate) fn matches(&self, point: &AwaitPoint) -> bool {
        self.operation
            .is_none_or(|operation| operation == point.operation)
            && self.kind.is_none_or(|kind| kind == point.kind)
            && self.ordinal.is_none_or(|ordinal| ordinal == point.ordinal)
    }
}

/// Seeded background changes at every matching point.
#[derive(Clone, Debug)]
pub(crate) struct RandomPlan {
    pub kinds: Vec<PointKind>,
    /// Chance per point, per mille.
    pub per_mille: u64,
    pub max_mutations: u32,
    /// Each firing also advances the clock by up to this much.
    pub max_advance: Duration,
}

impl RandomPlan {
    /// Mutations and small time steps at dispatch, reply and delivery.
    pub(crate) fn churn(per_mille: u64) -> Self {
        Self {
            kinds: vec![PointKind::Dispatch, PointKind::Reply, PointKind::Deliver],
            per_mille,
            max_mutations: 3,
            max_advance: Duration::from_millis(5),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub(crate) struct HoldId(u64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TraceRecord {
    pub point: AwaitPoint,
    pub injections: Vec<Injection>,
}

struct Rule {
    matcher: PointMatch,
    injections: Vec<Injection>,
    remaining: Option<u32>,
}

#[derive(Debug)]
struct HoldRecord {
    id: HoldId,
    point: AwaitPoint,
    released: bool,
    abandoned: bool,
    stuck: Option<SimTask>,
}

struct InjectorState {
    rules: Vec<Rule>,
    plan: Option<(RandomPlan, SimRng)>,
    mutations: SimRng,
    holds: Vec<HoldRecord>,
    next_hold: u64,
    trace: Vec<TraceRecord>,
}

pub(crate) struct Injector {
    clock: SimClock,
    state: Mutex<InjectorState>,
}

impl Injector {
    pub(crate) fn new(clock: &SimClock, seed: u64) -> Self {
        Self {
            clock: clock.clone(),
            state: Mutex::new(InjectorState {
                rules: Vec::new(),
                plan: None,
                mutations: SimRng::seeded(seed ^ 0x6D75_7461_7465),
                holds: Vec::new(),
                next_hold: 0,
                trace: Vec::new(),
            }),
        }
    }

    /// Fires `injections` at every matching point.
    pub(crate) fn on(&self, matcher: PointMatch, injections: Vec<Injection>) {
        self.push(matcher, injections, None);
    }

    /// Fires `injections` at the first matching point only.
    pub(crate) fn once(&self, matcher: PointMatch, injections: Vec<Injection>) {
        self.push(matcher, injections, Some(1));
    }

    #[allow(
        dead_code,
        reason = "Bounded repeat scripting for other Driver harness cohorts"
    )]
    pub(crate) fn times(&self, matcher: PointMatch, count: u32, injections: Vec<Injection>) {
        self.push(matcher, injections, Some(count));
    }

    fn push(&self, matcher: PointMatch, injections: Vec<Injection>, remaining: Option<u32>) {
        lock(&self.state).rules.push(Rule {
            matcher,
            injections,
            remaining,
        });
    }

    pub(crate) fn randomize(&self, plan: RandomPlan, seed: u64) {
        lock(&self.state).plan = Some((plan, SimRng::seeded(seed)));
    }

    pub(crate) fn clear(&self) {
        let mut state = lock(&self.state);
        state.rules.clear();
        state.plan = None;
    }

    /// Called by a fake at each await point; returns what to apply, in order.
    pub(crate) fn reach(&self, point: AwaitPoint) -> Vec<Injection> {
        let mut state = lock(&self.state);
        let mut injections = Vec::new();
        for rule in &mut state.rules {
            if rule.remaining == Some(0) || !rule.matcher.matches(&point) {
                continue;
            }
            if let Some(remaining) = &mut rule.remaining {
                *remaining -= 1;
            }
            injections.extend(rule.injections.iter().cloned());
        }
        if let Some((plan, rng)) = &mut state.plan
            && plan.kinds.contains(&point.kind)
            && rng.chance(plan.per_mille, 1_000)
        {
            let advance = rng.below(plan.max_advance.as_millis() as u64 + 1);
            if advance > 0 {
                injections.push(Injection::Advance(Duration::from_millis(advance)));
            }
            let count = rng.between(1, u64::from(plan.max_mutations.max(1))) as u32;
            injections.push(Injection::RandomMutations(count));
        }
        state.trace.push(TraceRecord {
            point,
            injections: injections.clone(),
        });
        injections
    }

    /// Draws up to `count` applicable random changes of `parent`.
    pub(crate) fn random_mutations(
        &self,
        namespace: &SimNamespace,
        parent: &[Vec<u8>],
        count: u32,
    ) -> Vec<Mutation> {
        let mut state = lock(&self.state);
        (0..count)
            .filter_map(|_| namespace.random_mutation(&mut state.mutations, parent))
            .collect()
    }

    /// Registers a parked point; the fake then waits for `is_released`.
    pub(crate) fn park(&self, point: AwaitPoint) -> HoldId {
        let mut state = lock(&self.state);
        state.next_hold += 1;
        let id = HoldId(state.next_hold);
        state.holds.push(HoldRecord {
            id,
            point,
            released: false,
            abandoned: false,
            stuck: None,
        });
        id
    }

    pub(crate) fn is_released(&self, id: HoldId) -> bool {
        lock(&self.state)
            .holds
            .iter()
            .any(|hold| hold.id == id && hold.released)
    }

    /// The fake stopped waiting (stop or deadline). A `stuck` task stays
    /// running until a later `release` of this hold exits it.
    pub(crate) fn abandon(&self, id: HoldId, stuck: Option<SimTask>) {
        let mut state = lock(&self.state);
        if let Some(hold) = state.holds.iter_mut().find(|hold| hold.id == id) {
            hold.abandoned = true;
            if !hold.released {
                hold.stuck = stuck;
            }
        }
    }

    /// Releases matching holds (parked or abandoned) and exits their stuck tasks.
    pub(crate) fn release(&self, matcher: &PointMatch) -> usize {
        let exited: Vec<SimTask>;
        let count;
        {
            let mut state = lock(&self.state);
            let mut released = Vec::new();
            let mut total = 0;
            for hold in &mut state.holds {
                if !hold.released && matcher.matches(&hold.point) {
                    hold.released = true;
                    total += 1;
                    released.extend(hold.stuck.take());
                }
            }
            exited = released;
            count = total;
        }
        drop(exited);
        self.clock.pulse();
        count
    }

    pub(crate) fn release_all(&self) -> usize {
        self.release(&PointMatch::any())
    }

    /// Points a fake is currently waiting at.
    pub(crate) fn parked(&self) -> Vec<AwaitPoint> {
        lock(&self.state)
            .holds
            .iter()
            .filter(|hold| !hold.released && !hold.abandoned)
            .map(|hold| hold.point.clone())
            .collect()
    }

    /// Abandoned holds whose simulated task has not exited.
    pub(crate) fn stuck(&self) -> Vec<AwaitPoint> {
        lock(&self.state)
            .holds
            .iter()
            .filter(|hold| hold.stuck.is_some())
            .map(|hold| hold.point.clone())
            .collect()
    }

    pub(crate) fn trace(&self) -> Vec<TraceRecord> {
        lock(&self.state).trace.clone()
    }

    /// A stable digest of the trace, for same-seed reproducibility checks.
    pub(crate) fn trace_digest(&self) -> u64 {
        fnv1a(format!("{:?}", lock(&self.state).trace).as_bytes())
    }
}
