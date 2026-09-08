# Remote Paimon Open source accounting — 2026-09-08

The remote Open of `ods_spider_sina_futures_minute_kline` failed at final native
admission after its guarded reads had succeeded. The provider inventory added
the complete lengths returned by `stat` for active data files to metadata-source
reads. Its 977,351,175-byte observation plus 137,363 bytes already charged by
child capture attempted 977,488,538 bytes against the unchanged 536,870,912-byte
common limit. This contradicted ADR-0052: a witness retains an object's length,
but a Stat does not read that payload.

The Paimon leaf now wraps only its caller-owned Open Operator with one shared
read counter. It counts buffers actually delivered by range reads and streamed
reads, including revision selection, both metadata traversals and Parquet child
capture. Clones share the counter; failed reads add no invented bytes, and
overflow prevents publication. The complete lengths remain in revision
witnesses. ORC and Avro capture still belongs to core and uses its existing
reader accounting; it is not charged again by the leaf.

The observed leaf total is settled at the existing final Open admission seam.
This change does not migrate remote capture to the standalone local Parquet
per-read reservation adapter. The contained transport still applies its own
frozen request, source, wire and object budgets. Those counters have different
meanings: internal range coalescing and cache traffic are not the bytes delivered
to metadata decoders. No limit, credential source, dependency identity, storage
authority, Query semantics or remote mutation policy changes.

At that admission seam, a common capture limit failure now carries its native
axis, attempted value and limit in the existing bounded safe error message.
Worker/source error strings are not included. Both the command rejection and
Open Attempt terminal text retain the same safe message.

## Validation

The regression uses the injected ORC fixture with a 1 MiB stat-only payload
and 64 KiB remaining in the unchanged common budget. Before the fix it fails
with `MetadataSourceReadBytes`, attempted 537,864,530 against 536,870,912.
After the fix it opens, keeps the full object-length witness, and still rejects
an allowance one byte below its actual metadata observation. The Operator test
covers bounded ranges, streamed reads, clones, Stat, failed reads and overflow.
The existing injected remote PK, DV, schema-evolution, ORC and adversarial
matrix also passes. Safe native error serialization and frontend rejection
decoding retain the budget detail without exposing worker text.

The final locked workspace run passes 779 tests with eight explicit opt-in
ignores, including doc tests. Workspace all-target Clippy with warnings denied
and rustfmt pass. The frontend passes 1,420 tests with 9,487 assertions.

Two real read-only public Workbench Opens through the saved static profile
bind Snapshot 707 / Schema 0 successfully in 7,818 ms and 7,314 ms. Each settles
299,933 metadata-source bytes (about 293 KiB), retains 7,168,212 bytes and closes
63 object observations. The second run also previews five physical ORC member
rows and executes local `SELECT * FROM data LIMIT 5` successfully. Temporary
diagnostic settings and source files were removed; no remote table was written.

A separate whole-table logical Preview reaches its independent 256 MiB
admitted-source budget before producing a window. Its ordered reader already
opens complete splits lazily; preserving PK merge inputs can still require
substantial reads. This is an observed Preview limit, not a failed Open or a
claim that all Preview populations fit. The limit is unchanged.

The production frontend and macOS debug `.app` builds pass. After the authorized
restart, the native WKWebView uses the existing Lakehouse mount to open this
exact table and shows Snapshot 707 / Schema 0. Drilling through Data file
membership into an active ORC member displays its retained 288,810-row, one-Stripe
structure and a native Preview window of rows 0–49. Dismissing the Physical File
Rows note removes the entire note without leaving a collapsed strip; the
duplicated Preview scope header is also absent. The application is left on that
member Preview. This focused native acceptance does not close the broader
remote distribution or required-size presentation matrix gates.
