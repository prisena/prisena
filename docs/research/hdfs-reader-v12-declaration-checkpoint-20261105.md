# Reader declaration v12 checkpoint

This internal HD-14 change adds the source-neutral readerRange declaration for
file Open. Parquet is the only current declaration. The Host derives a Reader
source mode from that exact Open authority and rejects directory targets,
undeclared selections and other operation classes. No format ID is hard-coded
in production admission. ReaderRangeRead grants no later live read or Query;
Stage G/H remain separate. Existing Local/S3/captured-copy authority is retained.

The generator rejects v11, preserves ordered unique source kinds, emits the
compiled optional backend hook, and defaults it to None. The real SDK and Worker
forward that hook only for a selected declared Reader Open. Actual original
funding, typed native metadata custody, completion and source qualification
remain independent: no declaration, callback or descriptive profile creates them.

The decisive generator regression failed before implementation. All twenty
generator tests then passed, including generic file-only validation, old-schema
refusal, separate backend delegation and the actual repository declaration set.
Initial full-generator failures were two exact old version-message expectations;
they were updated to v12 while preserving rejection. Initial native wrapper
compilation found a missing real SDK hook; the implementation now includes the
SDK and Worker interfaces rather than assuming a generated wrapper was wired.

Verification results and remaining native/cohort gates are recorded in the task
verification directory /private/tmp/prisena-storage-completion under
reader-v12-*. Focused authority/selection tests passed 1/2/1, and the Contract,
Host and SDK strict gate passed before the later forwarding addition. Formal
wire generation/check (122 schemas), frontend build, twenty generator tests and
CI-parser/plugin-import/selection gates passed. The real native Parquet wrapper
compiles and the Worker forwarding test passes. The Worker's full all-target
strict run currently fails on the unfinished Core native bridge's dead-code and
cleanup lints; that gate remains required at final integration. Production
forwarding strict verification is recorded separately. This is not native HDFS Open acceptance;
registered Some/backend/source qualification and complete Reader transport/caller
ownership remain unfinished and closed.


The final exact-source production check passed: Default Worker and SDK library
strict Clippy, generated funded Parquet native wrapper all-target compilation
and formatting. The forwarding regression passed1/0 and verified that an
undeclared/other-class selection never invokes the SDK hook, while a declared
Reader Open still returns None when no concrete backend is registered. Raw
records are reader-v12-native-wrapper-r2 and reader-v12-production-strict-20261105.
The all-target Core warning gate remains open as stated above; no warning
allowance or native qualification was added by this checkpoint.


Independent Sol Standards and Spec reviews of the exact5960c516-to-7903947b
component found no code findings. The complete frontend suite subsequently
passed2,764 tests with43,281 assertions on clean7903947b. Results are in
reader-v12-full-bun-20261106.json/log and
reader-v12-independent-review-20261106.json in the same verification directory.
These checks preserve the explicit unfinished native/source/caller gates above.
