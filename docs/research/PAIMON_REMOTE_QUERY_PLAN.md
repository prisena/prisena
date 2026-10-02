# Remote Paimon reads with local SQL execution

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

- Date: 2026-09-08
- Objective: make the existing S3-backed Paimon Session demonstrably usable for
  read-only SQL computed by DataFusion inside Prisena.
- Decisions preserved: ADR-0027, ADR-0028, ADR-0054 and ADR-0056. No catalog,
  remote SQL service, dependency change, new credential source or storage
  authority is introduced.

## Starting evidence

The current command already routes a remote Paimon Session through a fresh
purpose-budgeted closure Operator, reconstructs its pinned Snapshot/Schema,
registers `data`, executes locally and validates the closure before publishing
a Run. Connections and Mounted Roots already expose this path in the app.

The remaining gap in this work is executable query acceptance: the real Silo
Paimon case checks only `COUNT(*)` on `append_only`; the leaf's remote
PK/DV/schema-evolution/ORC matrix checks row counts. Neither establishes the
full logical values, non-key filtering after merge/deletion, bounded result
retention with full execution, or parity through the guarded HTTP and public
Workbench seams for all those fixtures.

## Implementation plan

1. [x] Trace the existing Connection, Mounted Root, Session and Query path and
   preserve its local-compute and read-only boundaries.
2. [x] Add shared reference-written fixture expectations for append-only, PK
   merge, completed DV, non-empty DV, additive schema evolution and ORC.
   Exercise exact rows, predicates and aggregates through the guarded HTTP
   adapter and public Query command. Assert target binding, independent Runs,
   full totals and bounded retained rows.
3. [x] Extend the pinned Silo controller and black-box test to upload and query
   that same fixture matrix, including querying the new Open Latest Session.
   Keep the image pin, isolated read-only application credentials, labelled
   temporary resources and ownership-checked cleanup.
4. [x] Prove rejected write SQL and changed remote objects cannot publish a
   successful Run. Repair any runtime defect exposed by these checks at its
   existing module boundary.
5. [x] Run the focused Rust cases, locked workspace tests, rustfmt and Clippy,
   the Silo controller contract and the exact external Silo lane. Record a
   blocked external gate separately from passing deterministic checks.
6. [x] Document the app's Connection → Mount → Open → Query workflow, local
   execution, exact Snapshot semantics, credential source choices and actual
   validation results.

## Scope and acceptance

Implementation is bounded to Paimon query acceptance helpers, the remote core
contract tests, the existing Silo controller/test, focused runtime fixes if a
test demonstrates a defect, and the matching user/acceptance documentation.
Tracked binary fixtures remain unchanged. Tests use their reference-writer
logical expectations, not a second Prisena query as an oracle.

A passing development acceptance means exact remote logical values are
computed locally, with the expected immutable target binding, and failures
return no successful Run. Signed native credential/WKWebView acceptance,
provider-specific deployment checks, notarization and final shipping-artifact
acceptance remain separate; this work does not assert a released remote
product capability.

## Results

This section records the original Query-only acceptance. The owner's later
report of the local-only Logical Preview error extends the implementation in
[ADR-0114](../decisions-archive/0114-preview-remote-paimon-logical-rows-through-the-frozen-closure.md).
That follow-up adds a seventh fixture and separate Preview acceptance; the
earlier Silo success below is not evidence for the new Preview command path.

The injected HTTP matrix passes for six reference-written fixture trees and
28 query cases. Each case starts with its Connection Revision's test cache
purged; the request ledger proves data-file range GETs inside the table prefix
and permits only GET/HEAD. It verifies full logical rows, bounded retained
results with complete totals, aggregate values, non-key filters after PK
merge/DV application, deleted-key filters, and additive-schema nulls.

The same test rejects four write statements for each fixture, successfully
queries the unchanged Session afterward, and rejects a changed data Object
Revision while retaining zero-I/O structure. The existing three remote leaf
tests also pass. These checks found no runtime Query defect; this change
extends executable acceptance over the existing implementation.

Fresh verification on 2026-09-08:

| Gate | Result |
| --- | --- |
| `cargo test --locked --offline -p prisena-paimon --lib remote::tests` | 3 passed |
| `cargo test --locked -p prisena-core --lib remote_paimon_local_sql_matches_reference_rows_through_guarded_http` | Passed; six fixtures, 28 query cases, write rejection and object-change cases |
| `cargo test --workspace --locked` | 773 passed, 0 failed, 8 ignored by their explicit opt-in gates |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed |
| `cargo fmt --all -- --check` and `git diff --check` | Passed |
| `bash -n scripts/ci/run-silo-integration.sh` | Passed |
| `bash tests/silo/run-silo-integration-script-contract.sh` | Passed |
| `scripts/ci/run-silo-integration.sh` | Exact reviewed arm64 Silo pin passed the expanded round trip, endpoint-unavailable probe and full post-restart round trip |
| Silo cleanup readback | No container or volume carrying `app.prisena.silo-run` remains |

The eight workspace ignores are one real Keychain gate, five explicit
generator-resource gates and the two external Silo tests. The Silo tests were
separately executed by their controller above. Keychain, native WKWebView,
provider-specific deployment and signed/notarized shipping acceptance were not
run or claimed by this work.
