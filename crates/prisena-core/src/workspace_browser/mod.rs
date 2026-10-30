//! Storage Browser contract definitions only (accepted ADR-0235, WP0).
//!
//! Contract scope = `contract.rs`, `wire.rs` and the wire
//! roots registered in `prisena-schemas`. After WP0 merges, changes to this
//! scope require a contract change request (CR), including downstream impact
//! and migration, under the storage-browser execution plan §5.2.
//! Nothing here is wired into the application yet: WP7 adds the commands.
//! This module list is not frozen: each wave-1 WP adds its own declaration;
//! the coordinator merges declaration conflicts without a contract CR.

// Nothing below is reachable from the application until WP7 adds the
// commands, so each module keeps its own dead_code allowance until then.
#[allow(dead_code)]
pub(crate) mod authority;
#[allow(dead_code)]
pub(crate) mod browser;
#[allow(dead_code)]
pub(crate) mod contract;
#[cfg(test)]
mod core_tests;
#[allow(dead_code)]
pub(crate) mod delivery;
// The source Drivers (one module each) sit under driver/.
#[allow(dead_code)]
pub(crate) mod driver;
#[allow(dead_code)]
pub(crate) mod evidence;
#[allow(dead_code)]
pub(crate) mod navigation;
#[allow(dead_code)]
pub(crate) mod policy;
#[allow(dead_code)]
pub(crate) mod projection;
#[allow(dead_code)]
pub(crate) mod reconcile;
#[allow(dead_code)]
pub(crate) mod scheduler;
#[allow(dead_code)]
pub(crate) mod settle;
#[cfg(test)]
mod sim;
pub mod wire;
