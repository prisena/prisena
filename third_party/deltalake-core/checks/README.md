# Delta provider read-context checks

> EXCLUDED SEAM PROOF — NO APPLICATION READ AUTHORITY

This independent workspace tests the inventoried deltalake-core read-context
patch against DataFusion 55.1.0, Arrow/Parquet 59.3.0 and object_store 0.13.2.
Only this harness selects the local core source. It changes no application
manifest, lockfile, plugin capability, native permission or accepted workflow.

The trusted fixture/store helpers are a path dependency on the original P1
probe. Nine existing official-fixture/schema row-semantic tests are included as
unit-test modules without changing their source. New tests exercise the actual
provider's injectable engine, data reader, DV footer and pre-conversion DV
admission seams, exact executed plan ownership and serialized-provider refusal.

Positive routing controls may delegate the published handlers on the trusted
fixtures. That is not allocation admission, a confined directory adapter,
proof that every producer uses the Query runtime, or native Preview/SQL support.
Production bounded streaming readers, DV preflight/reservations and final source
revision/drain remain later P4 gates.

## Current verification state

The lock preserves all 433 other P1 registry identities, changes core to the
inventoried local source and adds this local harness package. The actual-lock
cohort verifier, locked offline 31-test suite (nine baseline/22 new), strict
all-target harness Clippy and format checks pass at clean source 2d9026e7.
The [proof record](../../../docs/research/delta-provider-read-context-proof-20261022.md)
labels actual facade/blocking ownership experiments and remaining production
admission/drain gates; no native acceptance is claimed.
No Cargo profile overrides are selected here.

Run from the repository root with the locked packages cached:

    python3 third_party/deltalake-core/checks/verify-cohort.py
    cargo test --manifest-path third_party/deltalake-core/checks/Cargo.toml --lib --locked --offline -j 2
    cargo fmt --manifest-path third_party/deltalake-core/checks/Cargo.toml -- --check
    cargo clippy --manifest-path third_party/deltalake-core/checks/Cargo.toml --all-targets --locked --offline -j 2 -- -D warnings

The harness owns its target directory. It must not replace native sidecars or
share a target between unrelated worktrees.
