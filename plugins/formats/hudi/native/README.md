# Hudi properties-only native plugin

This is the H2b properties-only implementation source. It is selected by
`build-configs/hudi-development.json`; the default application remains Parquet.
Automated and native acceptance are recorded separately in the Hudi execution
plan. This crate grants no Hudi row support.

The plugin opens only the literal `.hoodie/hoodie.properties` below
one Host-delivered local TableRoot. Property values never select paths or grant
access. The SDK performs descriptor-relative no-follow opening and final source
verification. Missing, symlinked or special members are subject to the existing
SDK/native refusal; this source has not independently run those native gates.

The preparation declares only Open, with Open/recognize Functions. The current
declaration contract requires a metadata Function before `metadataPreview` can
be declared; this inline slice supplies no such deferred callback. Its Open
Document still carries every properties inspection page. All pages are inline:
an Overview, 16-occurrence Properties windows and 8 KiB original-byte windows. Every original window carries its complete
hex Code and Bytes view without a later read. Long/control decoded values are
retained as Code or explicitly labelled decoded UTF-8 hex on their Properties
page. Duplicate occurrences, original source intervals and last-key precedence
remain visible. No checksum, timeline, schema, snapshot, active-file inventory
or table row count is validated; Preview, Query and Generate are unavailable.

The original Open CaptureRuntime prepays the leaf's source-derived requested
storage quote, a pure source-error quote and the closed Document's bounded
construction/validation/encoding quote. Final capacity audit, Required source
verification, capture seal and covered Session publication follow the existing
SDK sequence. These component allowances are not RSS or a complete native-C
proof. The error quote names two bounded AdapterFailure owners (the returned
error and the SDK's cached first-failure clone), their protocol-bounded
code/subject/diagnostic buffers, and one fixed-capacity Unicode-offset temporary.
The source-error allowance is derived from these families rather than a fixed
KiB margin. This avoids inventing a retained-projection context absent from
current main's API.

Current main reserves the Job's finite result allowance before invoking its
adapter. Before publication, the producer checks that allowance and converts the
encoded Vec through a boxed slice, removing spare capacity under original
Document working admission. Its complete returned allocation then fits the
framework's existing reservation and moves into PreparedResult. The inline model
has already dropped when Document working admission closes for capture seal.
No Open Job/runtime is retained in the Session or response. Source components
and the framework result pool remain separate accounts; neither claims RSS or
total native C. Actual Host/result settlement/lifetime tests remain required.

No generated declaration is hand-written. Registration comes from the normal
plugin generator and the one Worker feature/dependency. Run the parser/native
units, standard affected repository checks, conformance and real confined/native
Open/retirement tests. Record actual results in the Hudi execution plan rather
than treating implementation or parser tests as native evidence. Default
Parquet and the canonical Parquet fixture are unaffected.
