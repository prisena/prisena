//! Storage Browser contract definitions only (proposed ADR-0235, WP0).
//!
//! Contract scope = `mod.rs` exports, `contract.rs`, `wire.rs` and the wire
//! roots registered in `prisena-schemas`. After WP0 merges, changes to this
//! scope require a contract change request (CR), including downstream impact
//! and migration, under the storage-browser execution plan §5.2.
//! No Driver, scheduler, command or application path is installed here.

// WP1/WP2 and the source Drivers consume these crate-private definitions in
// later work packages. Keep this allowance confined to the inactive contract.
#[allow(dead_code)]
pub(crate) mod contract;
pub mod wire;
