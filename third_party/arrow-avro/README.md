# Audited Arrow Avro sync-marker repair

This is the checked Arrow Avro fork already selected by Prisena, retained as
one standalone dependency crate with a narrow transport-fragmentation fix.
It is not a new Arrow release and does not replace the separate crates.io
Arrow Avro dependency used elsewhere in the application graph. ADR-0090 owns
the dependency decision. The root `Cargo.lock` remains the application's
resolved graph; the vendored crate is outside the root workspace.

## Exact source

- Controlled fork: [hhhizzz/arrow-rs](https://github.com/hhhizzz/arrow-rs)
- Immutable commit: `279ffeceeae212a9d795b1a61cf1b20c5da65001`
- Crate version: `58.4.0`
- Original subtree: the complete `arrow-avro/` crate, including `src/`,
  colocated tests, fixture data, benches and examples.
- `UPSTREAM_README.md` is the original crate README. `LICENSE.txt` and
  `NOTICE.txt` materialize the original crate's two `../` links using the
  exact root license/notice bytes. `UPSTREAM_WORKSPACE_CARGO.toml` retains the
  original workspace declarations used for manifest inheritance.

`PROVENANCE.toml` records the immutable archive URL/checksum, transformations,
patch identity and both full source inventories. `UPSTREAM_SHA256SUMS` covers
the normalized original tree described above; `SOURCE_SHA256SUMS` covers the
same paths after applying the reviewed patch.

## Narrow changes

`patches/0001-fragmented-sync-markers.patch` changes exactly three files:

1. `Cargo.toml` expands inherited package/dependency values from the recorded
   upstream workspace and adds an empty standalone workspace using resolver
   2. Version, edition/MSRV, dependency versions and default features remain
   those of the selected fork.
2. `src/reader/header.rs` changes its 16-byte sync-marker destination offset
   from `16 - to_decode` to `16 - bytes_remaining`.
3. `src/reader/block.rs` makes the same offset correction and adds two
   crate-local regression tests. Each tests every marker split from 1 through
   15 bytes using the public Reader, checks the decoded row, and confirms that
   deliberately corrupted markers still fail.

The old offset used the current fragment's length, so a marker arriving as
5 + 11 bytes stored its first fragment at offset 11 instead of 0. This is
independent of compression. A Zstandard-compressed small-block dataset exposed
the buffer alignment; changing codecs, increasing a buffer, padding output or
disabling sync validation would not repair the reader contract.

No other production source is changed. The selected fork's existing bounded
stored/decompressed-block interfaces remain intact. Registry Arrow Avro is
not patched globally. Consumer handling after a terminal read error remains
the responsibility of the calling Prisena module and is a separate change.

## Reconstruct and verify

Requires Python 3.11+, macOS `curl` and `patch`; it does not run Cargo or modify
the vendored tree. With an already downloaded archive:

```sh
third_party/arrow-avro/verify.sh --offline /path/to/arrow-rs-279ffecee.tar.gz
```

Without an argument, the script downloads the exact checksum-pinned archive
to `.scratch/arrow-avro-provenance/`. `--offline` requires an existing cached
archive. The verifier reconstructs the original normalized tree in disposable
project scratch, checks every original hash, applies the patch without fuzz,
enforces the exact manifest adaptation and two production edits, then checks
every resulting file against both the checked-in inventory and vendored
source. Missing, extra or modified source files fail. Generated `target/` and
the standalone unit-test `Cargo.lock` are excluded; neither is source or an
application dependency-policy override.

Semantic verification runs the `prisena-avro` fragmentation/budget unit tests
(`crates/prisena-avro/src/fragmented_ocf_tests.rs`, through the public
`checked_arrow_reader_from_bufread`) and the Worker's terminal-error handling
unit regression (`fatal_reader_error_is_forwarded_once_and_stops_polling` in
`crates/prisena-default-worker/src/avro_source.rs`) under the application
lock. The leaf tests exercise this same ReaderBuilder at all Header/Block
interior sync boundaries and retain corruption and budget rejection checks.
The Worker Avro Open/Query integration gates
(`crates/prisena-default-worker/tests/avro_worker.rs`) were removed on
2026-09-26 with the other Rust integration-test targets; no Worker-level Avro
consumer gate currently runs. Cargo does not permit running this excluded
dependency's dev-tests through the root workspace; its duplicate crate-local
regressions have not been separately executed with another dependency graph.
Source provenance alone is not evidence that the application semantic gates
passed.

## Updating

Keep the commit, archive identity, source inventories and patch together.
Reconstruct from the immutable archive, make only a separately reviewed
manifest/production/test change, regenerate both source inventories and patch
checksum, and rerun this verifier plus the relevant Rust consumer gates.
Do not edit a global Cargo cache or the unrelated registry Arrow Avro copy.
