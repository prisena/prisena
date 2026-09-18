//! One linked Silo test binary for the table formats already composed in the
//! default Worker. Keeping the format suites as modules preserves their exact
//! black-box cases while avoiding another DataFusion-heavy link on the bounded
//! GitHub runner.

#[path = "delta_worker.rs"]
mod delta_worker;
#[path = "hudi_worker.rs"]
mod hudi_worker;
#[path = "iceberg_worker.rs"]
mod iceberg_worker;
#[path = "paimon_worker.rs"]
mod paimon_worker;
