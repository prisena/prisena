# HDFS Parquet Document checkpoint

Date: 2026-11-05. This is an internal, unregistered caller implementation;
it does not qualify a native HDFS Source, a Some profile, readerRange or HD-15.

The Parquet adapter now has a separate funded Document producer. Its named
journal reserves the actual model, sanitized bounded text, serialization and
journal-growth backing from the same original HDFS execution owner before
construction. The exact-sized JSON output retains those original loans through
its owning encoded value. Ordinary Local and S3 builders are unchanged. The
shared static metadata descriptors permit allocation-free field-name discovery.

Parity tests compare the funded model and encoded result with the ordinary
builder, including compression evidence, codec levels and long Unicode text.
The first parity failure exposed a fabricated compressed-size coverage field;
the implementation was corrected while preserving the ordinary oracle. This
was a behavior failure, separate from an earlier test-helper compile setup fix.

Verification on the three-file NativeDoc3 source snapshot: four focused tests
passed, the complete funded native Parquet suite passed 47 tests, and strict
all-target Clippy plus workspace formatting passed. The source files are
`crates/prisena-parquet/src/metadata_tables.rs`,
`plugins/formats/parquet/native/src/document.rs` and
`plugins/formats/parquet/native/src/document/hdfs_funded.rs`. Their SHA-256
bindings, including the then-untracked new module, are recorded in
`/private/tmp/prisena-storage-completion/reader-parquet-document-source-binding-20261105.json`;
command results are in `reader-parquet-document-gates-20261105-status.json`.

The actual original-funded receiver, combined capture/result keeper,
SessionStore and persistent result transport remain separate caller obligations.
This checkpoint does not infer their destruction from an ACK, a flush or an
encoded-value alias count. Application profile registration and native acceptance
remain closed until those obligations and the complete Reader pipeline pass.
