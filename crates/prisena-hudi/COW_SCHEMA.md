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
boolean/int/long/float/double/bytes/string, date, timestamp-micros and a fixed
Avro decimal(10,5) declaration of size five. This is a declaration constraint;
the native comparator and checked helper separately admit the actual physical
representation. Nullable values use a two-branch,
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
inventory. These sixteen semantic/bound/cancellation/requested-Layout cases and
the inner-declaration cases below are included in the later source-labelled
Hudi275/0 component result. That leaf result admits no native source, Arrow,
Some profile or Query rows; later native/helper extensions need fresh gates.

```sh
cargo test -p prisena-hudi --locked --offline
cargo clippy -p prisena-hudi --all-targets --locked --offline -- -D warnings
python3 -B crates/prisena-hudi/checks/cow_selection/verify_sources.py
```

The [execution plan](../../docs/HUDI_PLUGIN_PLAN.md) records application gates
separately. The [native guide](../../plugins/formats/hudi/native/README.md) owns
actual captured-source, original P/W, physical comparison and row acceptance.

## Borrowed inner declarations

An additive entry `inspect_inner(bytes, form, limits, checkpoint)`
borrows ORIGINAL inner Avro JSON bytes. `inner_storage_quote(input_bytes, limits)`
is an independent prior quote: decoded-source copy0, plus the same bounded JSON
index/nodes/names/definitions/scratch. No outer token is manufactured and no user
schema substitutes for a log writer schema. All global ceilings and admitted
Avro types/unions/defaults are unchanged; caller source/errors/accounts remain
outside the quote. `Stats.outer_encoded_bytes=0` denotes absence of an outer
source token, while decoded_bytes and semantic errors name original inner bytes.

The caller MUST explicitly select `InnerSchemaForm::UserFields` or
`FullStoredMetadata`; there is no Default. UserFields rejects top-level reserved
Hudi fields with original strict attrs. FullStoredMetadata requires the exact
five root-prefix names `_hoodie_commit_time`, `_hoodie_commit_seqno`,
`_hoodie_record_key`, `_hoodie_partition_path`, `_hoodie_file_name`, in that order,
each nullable String. Only those five positions additionally permit an absent
or empty-string doc; defaults retain original absent/null nullable restrictions.
All other docs/unknown attrs, nonempty/nonstring doc, wrong prefix/type/order,
missing prefix and extra reserved root fields refuse. Fields are retained, never
stripped, synthesized or normalized. Original outer behavior remains strict.

The exact2906B official v6 type5 header contains those five empty docs and21 root
fields. Its original raw log span[59,2965) and source/license identity are bound in
checks/cow_schema_inner/FIXTURE_PROVENANCE.json. The14 new semantic, form, quote,
limit, error/checkpoint and single-observer Layout cases are included in the
same Hudi275/0 leaf component result; original16 outer cases remain unchanged. Neither source/fixture inspection nor a
returned arena admits native capture, original C/P/W, physical schema or rows.
