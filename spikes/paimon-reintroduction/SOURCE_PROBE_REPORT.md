# P1a official source candidate check — 2026-10-26

Result: the unmodified official Paimon Rust 0.4.0 provider is unsuitable for
direct application adoption. This is source/lock and actual metadata evidence,
not a compiler rejection. The neutral leaf route remains available; this
negative candidate result does not block the Paimon plugin goal.

Scope: only the excluded `spikes/paimon-reintroduction/` experiment changes.
No application manifest, lock, source, build selection, plugin or native
authority changes. No compiler, Paimon test suite or native application was
started by this source probe.

## Executed source identity checks

Downloaded the complete Apache source distribution and the complete GitHub
archive of immutable commit `29727bfe9bffd4a8d775999bc35015547772280c`. Both
archives contain exactly 938 regular files, totaling 17,639,161 uncompressed
bytes, with no symlink/hardlink source entries. Every normalized relative file
path, content SHA256 and archive mode agrees; no file differs or is omitted.

| Artifact | Actual SHA256 |
| --- | --- |
| Apache `paimon-rust-0.4.0.tar.gz` (3,620,730 bytes) | `8c8c606d40bd92440d5a49db8be5f00427a3fbf22c5a22da81174278f856b214` |
| Immutable GitHub commit archive (3,629,271 bytes) | `25d5577093196f5f14ab5d5223a11a35291ee32b9a75d0ba96089c38610ed158` |
| Normalized regular-file content/mode inventory | `c6e3ae6640011dfb43009363937112d02c360e99923deb2e8bff3483217258a5` |

The release archive's computed SHA512 equals the published Apache `.sha512`.
GitHub's actual tag-reference and immutable tag-object responses confirm
`v0.4.0` → annotated tag `20dbf417a36ac4f44b7fc3e67eb07fd167422692` → the
commit above. The detached signature was downloaded; GPG verification was not
performed. Archive/source identity is not an application adoption or security
acceptance. Original manifests, lock, LICENSE, NOTICE and dependency inventory
are retained unchanged in the complete scratch source. Their individual
identities are in [source-identity.json](source-identity.json).

Sources: [Apache release directory](https://downloads.apache.org/paimon/paimon-rust-0.4.0/),
[immutable commit archive](https://codeload.github.com/apache/paimon-rust/tar.gz/29727bfe9bffd4a8d775999bc35015547772280c),
[tag object](https://api.github.com/repos/apache/paimon-rust/git/tags/20dbf417a36ac4f44b7fc3e67eb07fd167422692).

The machine has macOS/aarch64, Rust 1.98.1 and Cargo 1.98.1. Initial available
disk space was approximately 96 GiB. Archives/extracted source need tens of MiB;
the original lock contains 765 packages, not a small format reader. A full
dependency resolution did not complete, so there is no measured selected
compiler graph or build-size estimate. No extra Cargo compiler was launched.

## Actual metadata and lock evidence

The immutable upstream lock is SHA256
`5791194856cdf86231dd8978ecad5a5dc150daa0b1b1a83f3a77aa31c805ecc7` (765
package records). The compared application lock is
`a509ea38a4f6dd038407f01fad8ce56b01cee5bfc5399cdd47187b60a4cbae37` (751
records). Both locks remain byte-identical before and after the executed probe.

| Package | Original upstream lock | Application lock |
| --- | --- | --- |
| DataFusion | 54.0.0 | 55.1.0 |
| Arrow / Arrow Array / Arrow Schema / Parquet | 58.4.0 | 59.3.0 |
| ORC reader | crates.io `orc-rust` 0.8.0 | separate inventoried `orc-rust` 0.9.0 |
| OpenDAL core | 0.58.2 | absent |
| Paimon Mosaic / vector core | 0.2.0 / 0.5.0 | absent |

These are parsed exact lock identities, not a successful selected-feature graph.
Full command/exit/diagnostic/hash evidence is in
[metadata-evidence.json](metadata-evidence.json).

- Original workspace `cargo metadata --locked --offline --no-deps`: exit 0.
  This successfully reads the real original workspace manifests; it does not
  resolve dependencies, verify artifacts, or prove feature compatibility.
- Original workspace full `cargo metadata --locked --offline`: exit 101,
  `no matching package named datasketches found` in the local registry cache.
- Isolated harness full Darwin offline metadata: exit 101 for the same missing
  `datasketches` dependency. No harness lock was produced. The harness includes
  original core/provider plus exact application engine/Arrow/Parquet pins;
  application manifests remain untouched.
- Online isolated metadata was attempted twice. The first was terminated after
  repeated registry TLS errors; the second, with HTTP multiplexing disabled,
  exited 101 fetching crates.io `config.json` with a LibreSSL connection error.
  A direct curl of that public endpoint succeeded; the Cargo registry failure
  remains a real failure, not a dependency incompatibility diagnosis. Archives
  and GitHub tag metadata downloaded successfully. Raw temporary diagnostics
  remain under the scratch directory; they are not committed logs.

No `cargo check`, `cargo test`, source port, strict gate, reader artifact cohort
or native check passed. The optional harness public-type handoff is executable
future compiler work, not a substitute regex test or a compiler qualification.

## Why a small version bump is insufficient

The fixed official workspace declares DataFusion `54.0.0` and Arrow/Parquet
`58.0` ranges. Those public `TableProvider`, `RecordBatch` and schema types are
distinct from the application's 55.1/59.3 types. The independent harness
preserves both sides rather than rewriting the application pins.
[Original workspace manifest](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/Cargo.toml).

Core's storage features do not isolate physical-format engines: ORC and Mosaic
are unconditional dependencies and format modules. The Mosaic 0.2.0 package's
original published manifest depends on Arrow 58; Paimon directly consumes its
returned Arrow RecordBatch. Bumping Paimon's own Arrow requirements leaves that
incompatible return type. ORC 0.8.0 also belongs to the earlier graph. Removing
these formats or porting additional packages would be a larger source policy
and compatibility change. No attempted patch is described as a working port.
[Original core manifest](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/Cargo.toml),
[original Mosaic call site](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/arrow/format/mosaic.rs#L500-L518),
[published Mosaic 0.2.0 source](https://docs.rs/crate/paimon-mosaic-core/0.2.0/source/Cargo.toml).

## Source API findings and alternative route

Official `FileIOProvider` injects OpenDAL operators and relative paths; it does
not accept the SDK's already-admitted held member readers directly. A custom
closed operator adapter, per-access membership/revision checks, actual read
payments and cancellation/join proof would still be needed. Built-in FileIO
also exposes writes and broad filesystem/catalog paths. Using it without an
adapter would bypass the application's source boundary.
[Original FileIO seam](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/io/file_io.rs).

The official `ReadBudget` supports resource-context injection for Parquet
working reservations. It explicitly leaves retained result batches to callers
and supplies no extra shared memory limit without a context. It does not
itself establish the original SDK P/W ledger, metadata decompression payments,
alias/error ownership, account-zero, source quiescence or final Required fence.
[Original read budget](https://github.com/apache/paimon-rust/blob/29727bfe9bffd4a8d775999bc35015547772280c/crates/paimon/src/arrow/read_budget.rs).

| Route | Concrete benefit | Work still required |
| --- | --- | --- |
| Full official core/provider port | Existing broad Paimon merge/layout semantics | Multi-package engine/Arrow port; full source inventories; closed IO bridge; metadata and merge resource bounds; much broader graph and verification |
| New pure bounded Paimon leaf | Uses existing application pins, source ownership and neutral physical helpers; smaller admitted surface | Exact bounded JSON + complete OCF manifest interpretation; field/identity reconciliation; supported-profile gates; finite deduplicate/delete semantics checked against official Java oracles |

The second route is a viable design candidate and is recommended for the next
focused evaluation. It must not invent row semantics: active files come from
both manifest lists and full-identity ADD/DELETE reconciliation; ordinary
append Query precedes PK deduplicate MOR, sequence/row-kind handling and
post-merge filters. Deletion-vector support needs its own exact snapshot and
invalidated-position oracle. Unsupported engines/layouts remain explicit row
refusals while metadata may still be inspected. This report chooses neither
application dependency policy nor final implementation architecture.

One material gap applies to the neutral route: the archived compatibility
corpus's manifest OCF files use `zstandard`, while the existing **Complete** OCF
profile currently admits only null or separately qualified raw Deflate. The
legacy checked-record zstd decoder can test compatibility but cannot grant
Complete provenance or pre-constructor P/W. The ordinary official writer's
codec must be supported through a reviewed bounded proof; changing fixtures to
null/Deflate cannot substitute for supporting that target. The separate OCF
probe records its own actual decoder results. See the
[OCF leaf guide](../../crates/prisena-ocf/README.md) and
[initial research](../../docs/research/paimon-read-only-plugin-research-20261026.md).

Next proof should keep ordinary writer artifacts intact, expose the precise
manifest record family and compressed bounds, and compare finite table state
against Java-generated expected rows before native integration. Correct PK
MOR with update/delete remains part of the intended first endpoint. A physical
file union, a framing-only OCF check, or a decoder compatibility pass cannot
complete that endpoint.
