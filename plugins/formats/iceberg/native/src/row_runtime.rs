//! Finite local row source; the ordinary activation candidate reuses this path.
//! Checked decoding/deletes, original P/W and actual task/drain/final Required
//! qualification remain required before Preview/SQL can be admitted.
pub(super) mod members;
pub use members::{BoundMember, MemberRole};

pub mod ranges;

mod metadata;

pub mod physical;

pub mod planning_quote;

pub mod bootstrap;

pub mod reader;

pub mod expected_schema;

pub mod schema_escrow;

pub mod transform_quote;

pub mod inline_read;

pub mod funded_reader;

pub mod scan_future;

pub mod query_execution;

pub(crate) mod evolution_source;
pub(crate) mod projection_source;

pub(crate) mod equality_source;

pub(crate) mod partition_source;
