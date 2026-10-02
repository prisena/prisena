# ADR-0114: Preview remote Paimon logical rows through the frozen closure

- **Status:** Accepted for implementation following the owner's 2026-09-08
  report that the running remote table shows the local-only Preview refusal
- **Amends:** ADR-0110, ADR-0112 and ADR-0113's local-only source scope
- **Preserves:** ADR-0054/ADR-0056's contained S3 authority, exact Snapshot,
  immutable structure, read budgets and typed failures; no-Run Preview ownership

The remote Query path already computes logical rows locally, but the table,
Partition and Bucket Preview command rejects a remote Session before reading.
Extend that same Preview command to the Session's frozen remote object closure.
Core creates a fresh `LiveRead` operation using the retained Access Lease and
Session cancellation, validates its admitted objects before and after the
window, and attaches the operation's bounded Remote Read Summary. The native
command and frontend adapter use the established typed remote error envelope.
Definitive source failure invalidates Live Reads while keeping retained
structure; a transient failure does not poison the Session.

The Paimon leaf rebuilds the exact pinned Snapshot/Schema using only the
caller-supplied Operator. Both local and remote Preview then share retained
coordinate resolution, complete split selection, stable split order and native
logical-row decoding. Merge, delete, DV and additive-schema semantics stay
with that reader. It receives no Connection, credential, endpoint or catalog.

Preview keeps the shared execution gate and its existing 30-second window,
maximum offset 500, default 50 / maximum 100 rows, 64 columns, 4,096-character
cells and 2 MiB serialized response bound, including remote evidence. It
creates no SQL draft, Plan, Run or Latest Run update. It does not call the
full-draining Query command to obtain a small preview. This does not introduce
a hard native-decoder memory or background-worker drain guarantee.

Acceptance requires the actual command reproducer, remote logical values and
paging, partition/bucket scope, typed source failures, strict frontend decoding,
the exact Silo lane, and the native application check. Record fresh results
separately from signed credential and distribution acceptance.

## Verification on 2026-09-08

The original public-command reproducer failed twice with the exact local-only
message, then passed after the remote reader was connected. The deterministic
HTTP lane verifies seven reference-written tables, table and exact
Partition/Bucket populations, stable bounded paging, no Run creation, changed
objects, and a typed Live Read budget failure that leaves Query usable. The
same fixture oracles now cover 31 Query cases alongside logical Preview.

The final locked Rust workspace unit/integration run passes 776 tests with
eight explicit opt-in ignores; `cargo test --workspace --doc --locked` passes
when run separately after native bundling. The frontend passes 1,416 tests
with 9,465 assertions. Workspace
all-target Clippy with warnings denied, rustfmt, the production frontend build
and the macOS debug `.app` build pass. The Silo controller syntax and lifecycle
contract pass; its fresh external run stopped at three public image-download
TLS handshake timeouts before creating its service. The prior Query-only
Silo pass remains historical and does not close this Preview gate.

The rebuilt native WKWebView opens the owner's existing saved Connection/Mount
and previews three logical rows from a real unpartitioned table, displaying
`0–2 of 3 · merged Paimon table rows` without creating a Run.

A second real partitioned table exposed a separate S3 request defect. Its data
files existed and both matching and mismatching ETag checks behaved correctly
through an independent HEAD, but Prisena's provider inventory reported
`PermissionDenied`. The common object URL builder left partition `=` and other
reserved characters literal. `AwsAuthorizer` uses an S3 URL's path verbatim as
CanonicalURI, so it requires AWS URI encoding before signing. HEAD and range
GET now share strict UTF-8 percent encoding, preserving `/` and RFC3986
unreserved bytes. This matches the locked `object_store` S3 client without
changing its signer, credentials, transport policy or revision guards.
`percent-encoding 2.3.2` was already locked transitively; it is now an explicit
core dependency and the lockfile adds only that dependency edge.

The URL regression first failed with a literal `=`/`+`/`@`, then passed with
`%3D`/`%2B`/`%40`. A temporary read-only diagnostic using the same saved static
profile and table, isolated settings and the ordinary public Workbench seam
then changed Open from disabled to enabled, completed local SQL against the
same bound Snapshot, and returned five logical Preview rows. It printed no
credentials or data rows and was removed after verification. Provider
inventory retains its first sanitized failure beside the unavailable count
for future diagnosis. This real-service read is separate from the still-blocked
Silo supply-chain gate and from distribution acceptance.

After the owner authorized restarting the final debug bundle, native WKWebView
reopened the same real partitioned table through the saved Connection/Mount.
Its bound Snapshot 72 / Schema 0 now reports Query `ENABLED` and Logical Preview
returns the first 50 rows, displaying `0–49 · more rows · merged Paimon table
rows`. Neither the local-only refusal nor the earlier provider-path rejection
reappears. The Window remains on that successful Preview. This closes the
focused native table-Preview and partition-URL follow-up; it does not claim a
complete native layout matrix, the blocked Silo gate, or distribution acceptance.
