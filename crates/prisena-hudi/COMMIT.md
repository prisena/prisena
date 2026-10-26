# Bounded v6 commit and replacecommit declarations

`prisena_hudi::commit` projects one caller-identified completed v6/layout-1 JSON
commit or replacecommit. It is a pure H2 prerequisite, with no filesystem, SDK,
provider, Arrow, engine, native or row dependency. A caller-supplied version,
action/state and instant are not established by this decoder. It proves no
complete timeline/history closure, active file set, schema compatibility or
snapshot. Empty declarations do not establish an empty table. COW and MOR remain
the overall plugin targets; this first declaration profile refuses explicit
non-null MOR `baseFile`/`logFiles`, without authorizing base-only MOR snapshots.

The exact official fixture identity is `apache/hudi-rs`
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba`. Seven v6 COW archives bind twelve
completed metadata payloads and original archive physical inventories in
[FIXTURE_PROVENANCE.json](checks/commit/FIXTURE_PROVENANCE.json). Only the twelve
exercised original JSON metadata files are copied under `checks/commit/testdata`,
with original LICENSE/NOTICE. There are no copied Parquet datasets or fabricated
empty commits. Source-coded Rust fixtures include exact metadata bytes and
archive-declared path/size inventory evidence; they are not row or native oracles.

## API, order and provenance

`storage_quote(source_bytes, &Limits)` is an allocation-free prior component
quote. `decode(bytes, Action, instant, Limits, checkpoint)` returns borrowed
`CommitDeclarations`, with complete ordered writes and replacement IDs. Repeated
groups/IDs remain ordered declarations; no reduction, sorting or last-wins
semantics occurs. `original: Index` retains every original JSON node/key,
including all unknown metadata. Each typed write retains its exact object range;
each replacement retains its original ID range. Optional operation, path,
partition, file ID, previous commit and `schema_json` are validated borrowed
`Text` tokens from the single neutral JSON parser, not allocated String copies.

`Text::range`, `encoded`, `decoded_len` and `copy_into` expose original evidence
and bounded caller-buffer decoding. The immutable caller source must outlive all
views. An owning Session must retain source-bound offsets/arena under its actual
payment rather than constructing a self-borrowing Session or unquoted copies.
There is no source I/O, source-identity token or publication/payment authority.

Every decoded duplicate key, including unknown fields, refuses. Unicode escapes
compare by scalar without normalization. Unknown numbers retain exact lexical
ranges, so `1e9999` need not become a numeric materializer error. Only the optional
`fileSizeInBytes` declaration is parsed as unsigned u64; negative, fractional,
exponent, non-number and overflowing forms refuse. It is not a measured size.

Literal relative paths reject absolute/URI, backslash, traversal, empty-component
and control spellings; percent sequences remain literal. Partition/path and file
ID/base/instant agreement precede typed output reservations. Basenames have
exactly three left-delimited underscore fields: ID, nonempty write token and
exact instant plus `.parquet`. Decoded underscores in IDs are an explicit staged
profile refusal in both writes and replacements, including escaped spellings.
This prevents disagreement with the
[exact official left-splitting parser](https://github.com/apache/hudi-rs/blob/cc5365b59a4fc84051718fbb40abe2dd444ce0ba/crates/core/src/file_group/base_file/mod.rs).
It does not claim every Hudi profile globally prohibits underscore IDs.
Instant and non-sentinel previous identifiers retain one-to-thirty-two original
ASCII digits, including leading zeros; this module neither converts nor orders
them. `prevCommit` string `null` is preserved as a declared sentinel.

`schema_json` is the optional outer string declaration. Its content is not
parsed as inner JSON, Avro schema/types/defaults or Arrow construction. Malformed
inner text remains raw declared evidence. Any later inner syntax, expansion,
normalization or compatibility admission needs separate bounds and provenance.

## Limits and requested storage

All limits only narrow, including zero; widening refuses before checkpoints.

| Axis | Fixed ceiling |
| --- | --- |
| Source / container depth | 1 MiB / 32 |
| JSON nodes / aggregate items | 32,768 / 32,768 |
| Items per container / number lexeme | 8,192 / 64 bytes |
| Encoded string / aggregate encoded strings | 256 KiB / 1 MiB |
| JSON work / aggregate projection work | 32 Mi / 64 Mi steps |
| Aggregate partition-map entries | 256 |
| Writes / replacement IDs | 1,024 / 1,024 |
| Decoded path/partition / file ID | 4 KiB / 256 bytes |
| Decoded operation / raw schema declaration | 128 bytes / 256 KiB |
| Total requested heap Layout | 4 MiB |

The prior quote sums checked actual Rust Layouts for at most
`min(source bytes, max_nodes)` node slots, `min(source bytes, writes)` write
slots and `min(source bytes, replacements)` replaced-group slots. Each node
consumes at least one source byte. Caller source/control/E storage, stack,
allocator overhead and RSS are separate. A quote may exceed a narrowed requested
cap; decode checks exact cumulative measured families before reserving them.

There are no heap strings, DOM, maps or growth buffers. Prior JSON measurement
checks the exact index Layout cap. The index's measurement/construction reuse
one shared complete grammar with metered allocation-free duplicate-key rescans.
Decode charges all three outer passes against its aggregate work ceiling;
semantic measurement precedes the sole typed-vector reservations, then a second
walk fills guarded capacities. Standard-library scans/comparisons have separate
conservative work precharges. Successful output and failure/cancel prefixes use
at most three reservations and zero reallocations. Original E values survive
unchanged; generated errors have fixed classifications and original offsets,
with zero used for whole-input/storage or caller instant failures.

## Integrated verification and remaining gates

The reviewed staged decoder `752a06cb5b5e7fec9c857bd9e25f32df37b65d5efc19f0e181f8ffc7cd983027`
and shared grammar `c6dfc8865146a2003e45701cdc7c213e11a74a81eaceae2b94d74cf3e12fd186`
were adapted into the existing leaves: no permanent second JSON parser exists.
The pre-fix reverse-split regression was reproduced before correction; literal
and escaped underscore IDs now refuse consistently for writes/replacements.
Original baseline test files remain byte-identical: properties21, timeline17
and JSON18. The integrated focused runs pass Hudi56 (eighteen new declaration/
Layout tests), JSON21 and unchanged Paimon51, plus strict selected Clippy/format.
No external pin/version changes; Cargo.lock adds only the local Hudi→JSON edge.
The shared test allocator observes real requested Layouts, allocation-failure
positions, every deterministic original cancellation prefix, malformed/semantic
errors and source mutations. Existing `measure` behavior is preserved; explicit
failure injection is test-only. Actual official metadata successes/failures use
the same observer. The JSON frozen original-source oracle checks 10,070 cases;
source and fixture verification is independent of native acceptance. The
[historical integrated source record](checks/commit/SOURCE_PROVENANCE.json) binds
the accepted `384af331` files and those recorded56 results. Its bytes are
preserved; it is not a current-runtime qualification. The additive
[COW selection guide](COW_SELECTION.md) owns fresh84-test evidence and the
[complete current source record](checks/cow_selection/SOURCE_PROVENANCE.json). The direct-rustc properties harness
also passes all 14,394 Java cases (zero differences; 151 matching explicit
surrogate refusals) after linking the local JSON dependency; the unchanged
timeline check verifies 48 names across its three official archives.

```sh
cargo test -p prisena-json -p prisena-hudi -p prisena-paimon --locked --offline -j 2
cargo clippy -p prisena-json -p prisena-hudi -p prisena-paimon --all-targets --locked --offline -j 2 -- -D warnings
cargo fmt -p prisena-json -p prisena-hudi -- --check
python3 crates/prisena-hudi/checks/commit/verify_fixtures.py
python3 crates/prisena-json/checks/index/verify_original_api.py --rustc "$(rustup which rustc)"
```

The fixture verifier defaults to current source mode. It checks every current
Hudi/JSON crate input plus root manifest/lock/toolchain using the new current
record, then checks the original12 metadata copies. It never falls back to Git
objects on a current mismatch. Explicit `--source-mode historical` instead
checks only the accepted `384af331` source against recorded56 and prints
`HISTORICAL ONLY / NO CURRENT-RUNTIME QUALIFICATION`. This historical mode
does not validate the current runtime.

`verify_fixtures.py --upstream-root <inventoried hudi-rs checkout>` additionally
checks all seven exact ZIP hashes, original metadata and physical size entries.
This component still requires real paid native capture, complete timeline/
member/history closure, held descriptor/revision comparison, a frozen actual
instant/file-slice recipe and final source fences. Schema reconciliation,
control/archive actions, checked physical readers, original P/W/lifecycle
qualification and COW/MOR row/Preview/Query acceptance remain separate gates.
