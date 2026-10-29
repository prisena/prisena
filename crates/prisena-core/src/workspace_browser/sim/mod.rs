//! Deterministic observation simulator (WP1 stage one, test builds only).
//!
//! Complete design §15 ("确定性观察模拟器") and the execution plan's WP1 card.
//! The harness replaces network, filesystem and wall time, so every property
//! is reproducible from one seed:
//!
//! - `clock`: one virtual monotonic `SimClock` in the contract's `Tick`
//!   domain, moved only by the harness; every move or harness action pulses
//!   waiters. `exec` polls simulated futures by hand to stage interleavings.
//! - `rng`: hand-written seeded `SimRng`; `for_each_seed` prints a replay
//!   command (`PRISENA_SIM_SEED`) when a seeded body fails.
//! - `namespace`: the mutable "real namespace" (native order, volume lookup,
//!   object identity, journal) that fakes read and the oracle judges by.
//! - `profile`, `driver`, `source`: programmable fake Drivers for the five
//!   source classes (ordered token, ordered range, unordered handle,
//!   non-resumable stream, server-reported), implementing the frozen
//!   `NamespaceDriver`/`NamespaceOperation` contract over the namespace.
//! - `inject`: the await-point injector (mutations, clock, expiry, revoke,
//!   vault lock, cancel, attempt failure, holds for stale replies and blocked
//!   cleanup); `hints`: a `ChangeHintSource` over the journal.
//! - `authority`, `ledger`, `env`: test doubles for the authority seam and
//!   payment owners, holding the accounts properties read.
//! - `run`: a generic lifecycle runner and `SourceTraits` conformance check
//!   for any Driver, fake or real (WP-H1, WP10a, WP11a). With `RunAccounts`
//!   it judges by the authority's tickets and the ledger, not by what the
//!   Driver reports; `missing_names` judges a whole traversal from
//!   Beginning by the journal (a resumed run is not judged alone).
//! - `browser`: the stage-two `BrowserUnderTest` seam WP2 implements (its
//!   `drive` returns Ready once work waits on the harness and owns no Driver
//!   future), registry-event announcements, the `SimWebView` reference
//!   consumer, the count- and byte-bounded `ReceiptWindow`, and a minimal
//!   `ReferenceBrowser` oracle that only proves the seam is drivable.
//! - `self_check` and `rules`: the harness self-check and the rule-level
//!   properties (B25, B21, B30, B22, B09, B10) over contract functions only.
//!
//! Evidence class: design correctness only. Nothing here is protocol-library,
//! native-application or performance evidence, and no fake qualifies a source.

// Downstream work packages (WP2, WP-H1, WP10a, WP11a) consume parts of this
// API that the stage-one tests do not; keep the allowance inside `sim`.
#![allow(dead_code)]

pub(crate) mod authority;
pub(crate) mod browser;
pub(crate) mod clock;
pub(crate) mod driver;
pub(crate) mod env;
pub(crate) mod exec;
pub(crate) mod hints;
pub(crate) mod inject;
pub(crate) mod ledger;
pub(crate) mod namespace;
pub(crate) mod profile;
pub(crate) mod rng;
mod rules;
pub(crate) mod run;
mod self_check;
pub(crate) mod source;
