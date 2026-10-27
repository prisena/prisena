# Hudi active-metadata native plugin

This is the H2e local active-metadata Open source, selected by
`build-configs/hudi-development.json`; the default application remains Parquet.
The [Hudi execution plan](../../../../docs/HUDI_PLUGIN_PLAN.md) separates
implementation, exact-source automated/native acceptance and unfinished COW/MOR
row stages. This crate currently supplies no Hudi Preview, Query or Generate.

Open starts from the literal `.hoodie/hoodie.properties` below one
Host-delivered local TableRoot. Property values never select paths or grant
access. For exact declared version/layout pairs 6/1, 8/2 and 9/2, it also
captures a complete bounded immediate active namespace: fixed `.hoodie` for
layout 1, or fixed `.hoodie/timeline` for layout 2 with an absent/default
`hoodie.timeline.path`. Other declarations remain labelled properties-only.
Layout-2 absence is proven by the successful parent listing before capture;
actual SDK I/O failures propagate without an alternate path.

The SDK owns descriptor-relative no-follow opening, source observations and
final verification. Every original name, listing ordinal, native kind and
observed length is retained; basename UTF-8 hex preserves exact spelling.
Requested/completion/action/state labels describe filenames. They do not reduce
transitions, infer completion from modification time or admit a snapshot.
Canonical instant-file payloads are captured as raw bytes. Unknown noncanonical
payloads, archived history and data/log contents remain unread.

Finite capture bounds are 64 KiB properties, 128 retained active entries,
255 UTF-8 bytes per name and 32,640 aggregate name bytes, 32 KiB per canonical
payload and 128 KiB aggregate payload bytes. SDK raw-listing work additionally
counts `.` and `..`. At most two Discovery listings, 129 held members and
134 descriptor slots including temporary traversal fit the declared source
policy; metadata-source reads are at most 192 KiB. The combined retained
allowance is 2 MiB. Joint limits can refuse an input before its individual
maximum; none of these allowances is an RSS or whole-process bound.

Only Open/recognize Functions are declared. The declaration contract requires
a metadata Function before `metadataPreview` can be declared; this inline slice
has no deferred metadata callback. Its Inspection Document carries Overview,
16-occurrence Properties windows, 16-entry active-namespace windows and at most
8 KiB original bytes per raw window. Each raw window includes complete hex Code
and Bytes with its original file offset, without a later source read. Empty
canonical members retain a zero-byte window. Long/control decoded property
values use Code or labelled decoded UTF-8 hex; duplicate occurrences, original
source intervals and last-key precedence remain visible. Original lengths beyond
the model's exact numeric display range remain explicitly labelled with their
exact decimal value. No checksum, payload/schema semantics, valid table,
snapshot, active-file inventory or logical row count is established.

Completed canonical payloads are Required; pending payloads and namespace
observations are Discovery. The original final capture fence verifies both;
following publication only Required members are rechecked. The metadata Revision
binds properties, namespace/member witnesses and exact selected bytes; it is not
a snapshot identity. All retained inspection pages stay unchanged after source
mutation. Open Latest captures a separate Session and new witness-bound Revision.

The original Open CaptureRuntime prepays leaf parsing, source/listing work,
owned names/raw payloads, bounded errors and Document construction/validation/
encoding before those constructors. The error quote covers the returned and
SDK-cached first-failure owners, their protocol-bounded strings and the finite
Unicode-offset temporary. Capacity audit, covered-session preparation, Required
source verification, capture seal and Session publication retain the SDK's
ordering. Source components and result storage remain separate accounts.

The framework reserves the Job's finite result allowance before adapter entry.
Before publication, the producer checks that allowance and converts the encoded
Vec through a boxed slice, removing spare capacity under the original Document
working admission. The entire returned allocation fits that existing reservation
and moves into PreparedResult. The inline Document has dropped before its
working admission closes for seal. No Open Job/runtime is retained in the
Session or response merely to extend a payment.

Registration comes from the ordinary plugin generator and one Worker feature/
dependency; generated declarations are never hand-written. Run native/leaf units,
strict checks, registration/wire/selection gates, Host conformance and actual
confined/native Open, refusal, source-change, cancel/recovery and retirement
checks. Record source/artifact-bound results in the plan; parser tests and older
properties-only acceptance do not qualify a changed native source. Keep ordinary
Parquet regression checks and canonical fixtures intact.
