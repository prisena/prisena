//! Offline test-data creation, independent of the inspection and desktop shells.
//!
//! Writers receive only one newly owned output tree. Runtime ownership, bounded
//! status, cancellation and publication stay behind a separate small interface.

mod dataset;
mod generation;
pub mod options;
pub mod runtime;
pub mod types;
mod writers;

pub use generation::generate;
pub use options::*;
pub use types::*;
