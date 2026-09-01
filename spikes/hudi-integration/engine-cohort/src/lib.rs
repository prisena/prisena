//! This crate is expected not to resolve.
//!
//! If upstream dependency policy changes enough for Cargo to reach this file,
//! the next probe must test whether `HudiDataSource` implements the same
//! DataFusion 54 `TableProvider` trait rather than merely coexisting.

pub fn expected_to_be_unreachable_with_the_observed_dependency_graph() {}

