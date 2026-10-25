//! Finite local row-source implementation work. No factory installs this path.
//! Checked decoding/deletes, original P/W and actual task/drain/final Required
//! qualification remain required before Preview/SQL can be admitted.
pub(super) mod members;
pub use members::{BoundMember, MemberRole};

pub mod ranges;

mod metadata;

pub mod physical;

pub mod planning_quote;

pub mod bootstrap;
