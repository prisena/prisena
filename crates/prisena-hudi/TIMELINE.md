# H2c: bounded active-timeline name declarations

This is a pure `prisena-hudi` prerequisite. It preserves caller-owned active
directory basenames, their original source ordinals, requested/completion
identifiers, declared actions and requested/inflight/completed states. It has
no filesystem, SDK, provider, JSON/Avro decoder or engine dependency. Names
alone grant no Hudi snapshot, complete timeline, file-slice, Preview or Query
authority. The application remains properties-only until native capture and
the later semantic stages are implemented and accepted.

The version/layout pairs are exactly 6/1, 8/2 and 9/2, matching the investigated
[Rust validation](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/table/validation.rs).
This is an API profile check, not full properties or table validation. The
same source's [loader](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/timeline/loader.rs)
locates active entries directly under `.hoodie` for layout 1, and under the
properties-configured timeline path for layout 2. This parser receives names
after capture; it resolves no property-directed path.

## Naming and time policy

The source of filename semantics is official Apache Hudi Java 1.0.2 at exact
commit `2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3` (the resolved
`release-1.0.2` tag), checked beside the pinned Rust source. The Java generators
and scanners have different acceptance surfaces; the parser preserves that
distinction:

| Evidence | Declaration behavior |
| --- | --- |
| `<requested>.<action>.requested` / `.inflight` | Distinct pending states; no completion declaration |
| `<requested>.inflight` | Legacy Commit/Inflight spelling, retained exactly |
| Layout 1 `<requested>.<action>` | Completed; completion is explicitly absent from the name |
| Layout 2 `<requested>_<completion>.<action>` | Both distinct original identifiers, completed state |
| Layout 2 legacy `<requested>.<action>` | Completed; completion requires separately captured modification-time evidence |
| Generic `.completed` or differently cased state suffix | Parsed declaration; false active-extension match |
| Unknown ASCII word action | Preserved as `Unknown(raw)`; false active-extension match |
| Unknown state, including `.nil` | Typed unsupported-state error with original entry/byte offset |
| Noncandidate or `.crc` sidecar | Retained as `Other`; no claim it is safe to ignore for snapshot admission |

[V1 generator](https://github.com/apache/hudi/blob/2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3/hudi-common/src/main/java/org/apache/hudi/common/table/timeline/versioning/v1/InstantGeneratorV1.java),
[V2 generator](https://github.com/apache/hudi/blob/2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3/hudi-common/src/main/java/org/apache/hudi/common/table/timeline/versioning/v2/InstantGeneratorV2.java),
[V1 active extensions](https://github.com/apache/hudi/blob/2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3/hudi-common/src/main/java/org/apache/hudi/common/table/timeline/versioning/v1/ActiveTimelineV1.java),
[V2 active extensions](https://github.com/apache/hudi/blob/2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3/hudi-common/src/main/java/org/apache/hudi/common/table/timeline/versioning/v2/ActiveTimelineV2.java).

`matches_active_extension` models only those scanner action/state/spelling
combinations, independently of the filename's timestamp prefix. In particular,
savepoint has no requested extension; compaction/logcompaction have no completed
extension; clustering is pending-only in layout 2; Commit inflight uses the
bare legacy spelling. `schemacommit` is scanner-recognized even though it is
absent from Java's general `VALID_ACTIONS_IN_TIMELINE` array. An extension
match is no payload or snapshot admission.

Instant identifiers are original ASCII digit strings of 1–32 bytes. Java's
grammar itself has no 14/17-byte restriction. They are compared lexicographically,
preserving zeros, widths and sentinel values; no calendar validation, numeric
conversion, epoch fallback, timezone or invented wall-clock time occurs.
[Official comparator](https://github.com/apache/hudi/blob/2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3/hudi-common/src/main/java/org/apache/hudi/common/table/timeline/versioning/common/InstantComparators.java)
compares requested strings, then comparable action, then state. The separate
`comparable_action` helper models compaction→commit and logcompaction→deltacommit,
and layout-2 clustering→replacecommit; it never rewrites original declarations
or combines occurrences.

Java layout-2 legacy completion uses source mtime and
[system-timezone date formatting](https://github.com/apache/hudi/blob/2abfbc14032ccf4aeb1dea34ed3a05cb1f9f00b3/hudi-common/src/main/java/org/apache/hudi/common/table/timeline/HoodieInstantTimeGenerator.java).
The parser returns `LegacyLayoutTwoModificationTimeRequired`; requested time
is never substituted. Layout-1 state-transition mtime is likewise separate
source evidence. A future adapter must freeze original mtime/witness and the
qualified interpretation if it uses this compatibility path.

Two deliberately stricter rules refuse rather than reproduce Java's lossy
generic parsing: an underscore completion on a pending filename, and any
additional state on the bare `.inflight` alias. Layout 1 completion underscores
also refuse. ASCII word actions, scalar UTF-8 basenames and 32-byte instant
identifiers are explicit bounded-profile limits. Original arbitrary filesystem
bytes must remain retained by a future capture layer; invalid UTF-8 requires
an explicit capture refusal, not lossy decoding into this API.

## Bounds and storage

| Axis | Fixed ceiling |
| --- | --- |
| Directory entry occurrences, including other/duplicate names | 4,096 |
| Individual / aggregate basename UTF-8 bytes | 256 / 1 MiB |
| Each requested or completion digit string | 32 bytes |
| Metered work units | 4 Mi units |

Every ceiling may narrow to zero. Count, individual/aggregate bytes, basename
syntax (empty, dot, parent, NUL, slash or backslash), complete filename/time
validation and the entire work allowance are checked before output allocation.
One `Vec` reserves the exact entry count once; every output string borrows the
immutable caller source. Timestamp/action/state parsing adds no allocation.
There is no sorting, de-duplication, map or hidden growth buffer.

The work policy charges one unit per input entry and each preflight byte. It
then validates all names without output allocation, measuring candidate scan
bytes and timestamp/action-validation bytes plus 64 units per entry for bounded
token comparisons. Construction deterministically replays that parser over the
same immutable names; its complete measured work is admitted before reserving
the output, and both passes contribute to reported work units. Thus neither an
invalid later name nor insufficient remaining replay work can allocate output.
Checkpoints run before preflight, before allocation, before each bounded
filename, every 256 charged units and before success. Caller cancellation or
deadline errors survive unchanged, including after construction has begun.
This is a deterministic work allowance, not CPU instructions or wall-clock proof.

`timeline_name_declaration` re-reads one name a listing already admitted: the
same per-name checks and parser under the caller's limits, with no
allocation and no listing-wide check (entry count or aggregate bytes). An
error names source ordinal 0. The Hudi plugin's `timeline` SQL table uses it
to re-read each retained name while a scan prices and fills its batch
(ADR-0234).

`timeline_storage_quote` validates allocation-free and quotes the single entry
reservation and returned shell using the actual Rust types. Caller sources,
source witnesses, checkpoint/error ownership and allocator overhead remain
separate. `retained_storage_bytes` audits surviving capacities. This quote is
not an application funding or Complete admission claim; later native capture
must pay its original source/parser/control/error ownership separately.

## Source-bound tests and remaining H2 work

Seventeen units use all 48 actual filename occurrences from three official
fixture ZIPs at Rust commit `cc5365b59a4fc84051718fbb40abe2dd444ce0ba`: table-6 COW,
table-8 COW and table-9 COW with both clustering and genuine replacecommit.
[`FIXTURE_PROVENANCE.json`](checks/timeline/FIXTURE_PROVENANCE.json) records ZIP hashes and exact expected basenames;
`timeline_fixture_names.rs` contains only these source-coded names. Tests also
cover state/extension exceptions, raw textual order/sentinels, unknown evidence,
source ordinals/borrowing, duplicates, malformed/aliased names, exact and
one-below limits, zero/raised limits, and caller interruption at every reached
checkpoint. These are name-declaration tests, not independent row oracles.
The shared requested-Layout observer verifies zero allocations on invalid
instant allowance, exhausted preflight/replay work and malformed/unsupported
later-name prefixes; valid captures make exactly one quoted allocation and no
reallocations. Every reached cancellation checkpoint preserves the original
error and leaves zero live observed bytes after any bounded output prefix drops.
The [fixture verifier](checks/timeline/verify_fixture_names.py) independently
checks each ZIP hash, its original directory names and the Rust constants
without extraction, network or invoking this parser; all three fixtures pass.

| Required for full H2 table Open | Still missing after this prerequisite |
| --- | --- |
| Complete source capture | Descriptor-relative no-follow active-directory listing, configured path admission, finite recursion/member/FD budgets, negative observations, source witnesses/final fences and original C funding |
| Actual frozen completed instant | Payload-qualified transition reduction and ties, action-aware requested/completion policy, incomplete/pending history handling; no maximum-filename shortcut |
| Commit payloads/schema | Bounded v6 JSON and v8/9 Avro/OCF/datum decoding plus exact official normalization; schema/key/partition/merge declarations with provenance |
| File groups/slices | Complete bounded partition/data/log inventory, base/log grammar and ordering, committed/uncommitted visibility, compaction/logcompaction and selected member recipe |
| Replace/clustering | Decode replaced file-group declarations and operation semantics; a completed replacecommit name is insufficient to exclude older groups |
| Rollback/restore | Decode targets and restore's rollback chain; preserve log rollback commands and distinguish completed/pending/rolled-back visibility |
| Clean/savepoint/archive | Prove selected-file/history closure and explicit unsupported/missing-history failures; archive files contain records, not one instant per filename; cleaner names do not prove deleted-file availability |
| Session/revision/Open | Bind original properties, captured witnesses/bytes, actual frozen instant and selected recipe into Revision; retained projections paid separately; real Worker/confined/native Open and lifecycle gates |

H3 still requires the controlled official/checked-reader dependency seam,
original Query P/W, Parquet admission, exact independent COW result oracles,
source-change/cancel/drain/last-alias evidence and native Preview/Query/Run.
H4 separately supplies MOR log merge/delete/rollback semantics. This slice
implements none of those capabilities and does not change the plugin or wire.


## Verification

From the repository root:

```sh
cargo fmt --all -- --check
cargo test -p prisena-hudi --locked
cargo clippy -p prisena-hudi --all-targets --locked -- -D warnings
python3 crates/prisena-hudi/checks/timeline/verify_fixture_names.py \
  --upstream-root <exact-inventoried-upstream-tree>
```

The verifier receives the official `cc5365b5` tree bound above, not a live
application source. It checks exact ZIP hashes before comparing the 48 names
with source-coded constants. No Java runtime or fixture extraction is needed.
The optional properties Java oracle in the main leaf guide remains separate.

Properties and timeline tests share one requested-Layout observer; the
properties observer was moved unchanged, apart from test visibility, to avoid
a second global allocator. Independent review found an initial reservation
before instant-width/remaining-work validation. Complete prevalidation and
replay-work admission now precede it; the error-prefix/zero/cancellation
regressions and final independent review cover that correction.

The [integrated verification record](../../docs/research/hudi-timeline-names-verification-20261026.md)
owns the actual tested source and results. The preceding properties Open has
separate native acceptance. This module changes no native plugin capability,
source capture, wire payload or application dependency graph.
