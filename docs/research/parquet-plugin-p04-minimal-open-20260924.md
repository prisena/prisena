# P04 minimum Open payload: local checkpoint (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The non-shipping
Open-only `parquet-basic` plugin now has its own native adapter factory and
a distinct response schema profile. It reuses the default Parquet Open
validation and retained Session internally, but publishes only seven
source identity/Revision fields: Session ID, name, path, Revision, file
size, modification time and warnings. It publishes no schema, row count,
structure coverage or full metadata Overview. The frontend's selected
Open decoder strictly admits those common fields, and its Overview and
private File page present only common Session facts. The Host's existing
Session union and reducer needed no edit for this payload.

The native `parquet_worker` integration target passed 9 tests with 2
previously ignored tests; the new test opened a real local Parquet file,
verified exactly those seven Overview keys and the absence of structure
coverage, and compared the Basic and full Open response schema digests.
Warnings-denied selected Parquet Worker Clippy and rustfmt passed. The
frontend production build, generated asset/import checks and all 15
selected frontend bundle profiles passed; the Bun suite passed 2,016
tests with 0 failures. The two-plugin development app built and verified
with receipt `d0efa16cd5889c39deabd45b34497ebe02256572872964005117f1884f19d311`.
The default app built and verified separately with receipt
`4ed05b613f3cec43b28b845429598fff78dcf6a95499fe8ad7750b3f18132cbd`;
its inventory contains only the full `plugin-parquet` package. The full
development-format Worker gate passed after this Rust change, including
feature closures, warnings-denied Clippy and 60 successful test-result groups.

The Basic adapter still performs the complete Parquet Open validation
internally, so this is a payload/interface proof rather than a parsing-cost
improvement or an independent implementation. The existing shared
`ParquetFileOverview` type still receives legacy placeholder values for
omitted metadata when this minimum payload is normalized; the Basic
renderer exposes only the validated common fields. Removing those
placeholders from shared format state remains P04 migration work.
The follow-up [Open evidence model](parquet-plugin-p04-open-evidence-model-20260924.md)
removes those placeholders from the retained Basic Session.
Native WKWebView navigation
and the final multi-Session/Editor matrix remain pending while macOS
accessibility is unavailable. The P05/P06 independent Run and plugin
conformance work is separate.
