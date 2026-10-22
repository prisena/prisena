# prisena-delta: bounded JSON metadata slice (P3a)

This pure leaf has no SDK, Host, filesystem, DataFusion or row-provider edge.
`DeltaInput` supplies a complete bounded immediate `_delta_log` listing,
immutable member bytes and the original cancellation/deadline error. The caller
must enforce listing/read limits before source allocation and retain source
witnesses. No ambient path or replacement-byte fallback exists here.

`inspect` selects the highest canonical JSON/checkpoint Version, including
`_last_checkpoint`; `inspect_at_version` explicitly selects history. Every JSON
commit from zero through that Version must exist. Complete JSON can bypass
checkpoint payloads. Missing history fails, never silently selects an older
Version. Single, multipart and V2 checkpoint names are selection hints only.
Checkpoint decoding remains required P3b work; P3 is not complete with this leaf.

The shipped ceilings below may be narrowed, including to zero, but not raised.
A narrower limit may reject an input before another nominal ceiling is reached.

| Axis | Ceiling |
| --- | --- |
| Immediate log entries / UTF-8 name | 1,024 / 255 bytes |
| Commits / each captured commit / all captured bytes | 64 / 1 MiB / 8 MiB |
| Actions / physical NDJSON action line | 16,384 / 64 KiB |
| JSON syntax nodes / container depth | 262,144 / 32 |
| Aggregate encoded JSON string bytes / lexical work | 8 MiB / 64 Mi steps |
| schemaString / semantic schema nodes / depth | 32 KiB / 512 including root / 16 with root at zero |
| Statistics JSON | 32 KiB |
| Distinct data/CDC references / active files | 256 / 256 |
| Relative path / components | 4,096 bytes / 32 |
| Cumulative retained / working policy allowance | 64 MiB / 64 MiB |

Each action, schemaString, statistics JSON and last-checkpoint JSON passes
`prisena-json` before serde construction. Value construction charges 2,048
bytes per syntax node plus four times encoded string bytes; lexical scratch
admits 256 bytes per source byte. serde_json defaults to std BTreeMap; the
native DataFusion graph unifies `preserve_order`, selecting IndexMap 2.14.0.
Compile-time slot-layout guards cover both backends. `DeltaJsonValue` exposes
retained trees read-only, preventing remove/clear/reserve from hiding excess
IndexMap capacity behind its private API. The allowance covers BTree nodes and
fresh IndexMap vector/hash growth. Initial listing indexes charge 2,048/entry.
Thread-local allocation tests exercise deep empty-key chains, wide escaped
arrays, object growth boundaries and cloning under both feature combinations.
Revalidate formulas/layout tests on dependency/toolchain changes.

`metadata_source_bytes` counts captured bytes delivered to this leaf; native
physical-read accounting belongs to the SDK. `retained_bytes_upper_bound` and
`peak_working_bytes_upper_bound` are cumulative/peak policy allowances, including
dropped or replaced parse state, not allocator, RSS or exact final-byte readings.
`inspection.semantic_retained_allowance()` independently walks the final DTOs:
actual String/Vec capacities, immutable recursive JSON ownership, and 2,048 per
map entry plus 2,048 per map for either admitted backend. It excludes captured-log/last-checkpoint raw Arc bodies
and control blocks, which the SDK frozen-input audit counts once. Inline handles,
paths and semantic JSON remain included. The adapter combines this final audit
with the SDK source audit and its Session shell before one seal/publication.

Known actions are `add`, `remove`, `metaData`, `protocol`, `commitInfo`, `txn`,
`cdc` and `domainMetadata`; an unknown action fails the entire capture. File
identity is raw path plus DV storage/path/optional offset, excluding size and
cardinality. Multiple file actions with one identity in a commit are refused.
Current/evolved schemas and partitions, optional real commitInfo, history counts,
active references and raw logs remain evidence. Missing timestamps remain absent;
declared statistics counts are not observed logical rows.

References are percent-decoded once and validated as bounded normal UTF-8
relative members. Absolute/URI/traversal/query/fragment/double-percent spellings,
foreign references and distinct spellings aliasing one member are refused.
Inline and UUID-relative DV descriptors are inspectable; no DV payload is read
or validated. Absolute DV references are refused. CDC paths are separate change
references, never active data rows. Unknown reader features remain inspectable
with explicit row-unadmitted reasons, without implying reader support.

Coverage is `CompleteJsonActionReplay`, always metadata-only. No checkpoint,
data-file, DV/CDF payload, Preview or SQL reading is admitted. Errors distinguish
`Limit`/`InvalidBudget`/`Allocation`, JSON syntax, malformed semantic input,
`UnsupportedAction`, `OutsideScope`/`AmbiguousPath`, `SourceChanged`, no/missing
Version, `MissingHistory` and `CheckpointRequired`. `into_input_error` preserves
original caller failures, including interrupted JSON preflight, without formatting.

```sh
cargo test -p prisena-delta --locked --offline
cargo test -p prisena-delta --locked --offline --features serde_json/preserve_order
cargo clippy -p prisena-delta --all-targets --locked --offline -- -D warnings
cargo clippy -p prisena-delta --all-targets --locked --offline --features serde_json/preserve_order -- -D warnings
```

Tests use deterministic logs and three existing immutable P1 JSON files under
`spikes/delta-plugin-reintroduction/fixtures`. They restore no archived adapter,
frontend or fixture tree and do not claim native acceptance.

The canonical native/recording table `test-data/delta-json-v1` is generated by
the Worker unit fixture in
`crates/prisena-default-worker/src/host_query_tests/delta_host_tests.rs`. It
contains deterministic JSON 0..1 and two small real Parquet files, including a
Remove/Add and schema evolution. Delta metadata admission does not read those
Parquet payloads. Generate/verify it and record the actual Worker replies with:

```sh
cargo test -p prisena-default-worker --locked --no-default-features --features plugin-delta --lib record_browser_mock_payloads -- --ignored
```

Existing fixture files must match; the helper never overwrites them. The
ignored `write_disposable_delta_fixture` test creates a separate native smoke
copy and prints its root. Neither command changes the canonical Parquet fixture
`test-data/prisena-demo.parquet` or the other formats' recordings.
