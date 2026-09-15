//! Prisena's Tauri shell.
//!
//! The default `compatibility-all` feature preserves the current static
//! application. The opt-in `selected-worker` feature builds the format-neutral
//! host used by the ordered worker migration. Cargo rejects a process that
//! tries to combine both cohorts.

#[cfg(all(feature = "compatibility-all", feature = "selected-worker"))]
compile_error!("compatibility-all and selected-worker cannot be combined");

#[cfg(not(any(feature = "compatibility-all", feature = "selected-worker")))]
compile_error!("select exactly one of compatibility-all or selected-worker");

#[cfg(all(feature = "compatibility-all", not(feature = "selected-worker")))]
include!("compatibility_all.rs");

#[cfg(all(feature = "selected-worker", not(feature = "compatibility-all")))]
include!("selected_worker.rs");
