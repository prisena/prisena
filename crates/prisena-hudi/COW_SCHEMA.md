# Bounded latest-schema declarations

`cow_schema` is a source-neutral parser for the finite Avro schema declarations
used by the inventoried v6 COW fixtures. Its input is a validated `prisena_json::Text`
token containing the original encoded schema string. It returns an owned, ordered
type arena. It performs no filesystem I/O, Arrow construction, default filling,
schema evolution or source/payment admission.

The native adapter must select the actual latest completed commit's captured
span, preserve its source identity, pay the prior quote and compare the result
with checked physical fields. Equal Parquet schemas alone cannot establish that
they satisfy the latest declaration. A caller-supplied boolean or arena grants
no row authority.

The admitted declaration subset contains records, arrays, string-keyed maps,
boolean/int/long/float/double/bytes/string, date, timestamp-micros and fixed-size
decimal(10,5) with five physical bytes. Nullable values use a two-branch,
null-first union. Names/fullnames, namespaces, duplicate fields and duplicate
definitions are checked. The subset admits at most one repeated ancestor.
Missing defaults are allowed; an explicit null default requires a nullable field.
Other defaults, named references/recursion, aliases, doc/order attributes,
unrecognized attributes and other logical types refuse explicitly. No general
Avro reader or Avro schema compatibility is claimed.

| Axis | Ceiling |
| --- | --- |
| Outer encoded token / decoded UTF-8 | 256 KiB / 64 KiB |
| JSON nodes / semantic nodes | 8,192 / 1,024 |
| Aggregate record fields / semantic depth | 512 / 8 |
| Retained field/fullname bytes | 64 KiB |
| Semantic work | 16 Mi steps |

Every `Limits` field can only narrow its fixed ceiling. Semantic depth counts
type edges; the transparent nullable union adds no separate arena node.
`storage_quote(text, limits)` performs allocation-free checked Layout arithmetic
for all simultaneously live Vec families: decoded input, JSON index, scratch,
typed nodes, names and definitions. Reserve that same original payment before
calling `inspect`. Each family reserves once; guarded writes refuse growth.
`MAX_STORAGE_BYTES` sums the exact fixed family ceilings, with no allocator/RSS
claim. `allocation_quote` and `retained_heap_bytes` expose component construction
and surviving-capacity facts separately. Caller input and callback/error storage
remain outside this quote. Interrupted callbacks preserve their original error.

Six immutable latest commit/replace declarations bind to the existing COW fixture
inventory. The sixteen new semantic, bound, cancellation and requested-Layout
unit cases are source only and **uncompiled/unrun** at this preparation stage.
Their presence is not source, native, Arrow or Query acceptance.

```sh
cargo test -p prisena-hudi --locked --offline
cargo clippy -p prisena-hudi --all-targets --locked --offline -- -D warnings
python3 -B crates/prisena-hudi/checks/cow_selection/verify_sources.py
```

The [execution plan](../../docs/HUDI_PLUGIN_PLAN.md) records application gates
separately. The [native guide](../../plugins/formats/hudi/native/README.md) owns
actual captured-source, original P/W, physical comparison and row acceptance.
