//! One linked Silo test binary for the two table formats already composed in
//! the default Worker. Keeping the format suites as modules preserves their
//! exact black-box cases while avoiding a second DataFusion-heavy link on the
//! bounded GitHub runner.

#[path = "iceberg_worker.rs"]
mod iceberg_worker;
#[path = "paimon_worker.rs"]
mod paimon_worker;
