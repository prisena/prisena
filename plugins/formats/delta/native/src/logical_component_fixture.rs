//! Explicit test-support compatibility surface over the same checked row binder.
//! No inbox, trusted allowance, observer or fixture root selector is compiled
//! into the normal generated adapter. These aliases preserve existing probes.
pub use crate::checked_rows::{
    ConstructorAllocationEvent, ConstructorAllocationObserver, ConstructorCandidateLayoutWitness,
    ConstructorError as FixtureError, ConstructorPayment as FixturePayment,
    ConstructorRecipeErrorWitness, ConstructorSourceLayoutWitness,
    DirectConstructorQuote as CandidateConstructorC, FixtureInbox,
    HeldTableInput as HeldFixtureOpen, ReconciledProvider as HeldFixtureProvider,
    constructor_candidate_diagnostics_off, constructor_candidate_layout_witness,
    create_strict_fixture_probe, ordinary_query_probe, prepare_fixed_constructor_bootstrap,
    query_execution, range_reader, same_session_probe, source_funding,
};
