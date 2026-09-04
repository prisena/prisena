# Native ORC Generator writer

This private Apache ORC 2.3.1 C++ executable replaces the Generator's Java ORC
writer. Rust owns rows, output authority, bounded input, progress,
cancellation/drain and publication. ORC generation requires only this resource;
the separate Hudi generator still uses the bundled Java runtime.

The helper retains int/long/string, calendar date and exact `decimal(15,2)`
columns; none/zlib/snappy/zstd compression; Stripe and compression-buffer
targets; optional Row Index stride; no/key/all-column Bloom selection and FPP;
and format-native statistics. This is a Rust-owned native adapter, with a C++
dependency rather than a complete Rust ORC encoder. The pure-Rust gaps remain
tracked in [#228](https://github.com/prisena/prisena/issues/228).

## Build and resources

From the repository root:

```sh
python3 scripts/prepare-orc-generator.py
python3 scripts/prepare-orc-generator.py --verify
python3 scripts/prepare-orc-generator.py --verify-copy <copied-orc-generator-directory>
python3 tools/orc-generator/tests/test_prepare.py
```

Preparation requires Python 3.12+, CMake 3.25+ and the native Xcode compiler on
macOS arm64 or x86_64. Missing source archives require network access; each
source is checked against `sources.lock.json`. CMake receives only those local
sources and builds no Java, HDFS, upstream tests or command-line tools. All
third-party libraries link statically; only macOS libc++ and libSystem are
admitted dynamic dependencies. The output architecture is checked before
publication. Only the current host architecture is built.

The native Tauri dev/build hooks prepare both ORC and Hudi resources, and the
separate bundle hook verifies both. Ordinary Rust checks create empty resource
directories without building helpers; bundle verification rejects placeholders.
Prepared resources are ignored under `src-tauri/resources/orc-generator/` and
contain the executable, source lock, notices, individual licenses and a complete
hash/directory manifest. Source/build caches remain in `.scratch/orc-generator/`.
An installed application uses its exact resource executable; only an unbundled
debug process can use the fixed repository resource path. There is no PATH or
installed-library fallback.

Preparation replaces a verified directory after building it, retains the prior
copy until the switch succeeds, and restores it if the switch fails. This is a
build-time replacement, not a concurrent resource-reader transaction. Prepare
resources while generation is stopped. A remaining `orc-generator-previous`
directory requires inspection before another replacement.

## Private protocol and bounds

```text
prisena-orc-writer orc <new-output-path> <table-name> --protocol=2
```

The protocol matches the existing private NDJSON transport: one exact
`{schema, primaryKey, options}` header followed by arrays of typed row values.
Integers are JSON integers; dates are ISO calendar strings; decimals are exact
two-place strings. Nulls, unknown kinds/options, duplicate object keys, invalid
ranges and unsupported combinations fail. Header validation precedes output
creation. Lines are bounded to 65,536 UTF-8 bytes, nesting to eight levels,
schemas to 32 columns and total input to 6,100,000 rows. The helper batches at
most 8,192 rows or approximately 8 MiB of text (plus one bounded row), releases
completed text storage, and leaves ORC's configured Stripe/codec buffers to the
native library. These component bounds are not a hard process-memory ceiling.

The output opens with exclusive creation and no-follow semantics. The owning
staging-directory lifecycle remains Rust's responsibility. The child receives
a cleared environment, an owned working/temp directory and an unusable PATH.
It emits bounded `rowsWritten` progress lines, and the Rust owner bounds retained
diagnostics, kills/reaps canceled children and drains input/output workers
before cleanup. These execution choices are not an OS sandbox claim.

## Verification

The Java readback harness in `tools/generator-runtime/src/test` now launches this
helper for ORC and reads its output through the independent Apache ORC Java
reader. It checks all four codecs, dates/decimals/duplicate occurrences,
Stripe/buffer controls, Row Index disable/stride, selected Bloom columns/FPP,
and rejected protocol headers. Hudi uses the original Java writer in the same
harness.

`crates/prisena-core/tests/generator_roundtrip.rs` additionally contains an
eight-table ORC Open/Query gate with no Java runtime configured and a real ORC
cancellation/drain gate. The complete default/advanced all-format matrix and
Hudi cancellation remain required. See [Generator verification](../../docs/DATA_GENERATOR.md#verification-and-limits)
for actual results; the existence of a harness is not a passing result.
