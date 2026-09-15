//! Prisena's native Workbench host.
//!
//! During the Format Worker migration this crate has two deliberately
//! incompatible compile-time compositions. `compatibility-all` retains the
//! complete static kernel as the parity oracle. `selected-worker` contains only
//! format-neutral ownership and dispatch; concrete formats remain in worker
//! binaries. A consumer must select exactly one composition.

#[cfg(all(feature = "compatibility-all", feature = "selected-worker"))]
compile_error!("compatibility-all and selected-worker cannot be combined");

#[cfg(not(any(feature = "compatibility-all", feature = "selected-worker")))]
compile_error!("select exactly one of compatibility-all or selected-worker");

#[cfg(all(feature = "compatibility-all", not(feature = "selected-worker")))]
include!("compatibility_all.rs");

#[cfg(all(feature = "selected-worker", not(feature = "compatibility-all")))]
include!("selected_worker.rs");
