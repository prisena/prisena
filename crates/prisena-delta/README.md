# prisena-delta: bounded log and checkpoint metadata

This pure leaf has no SDK, Host, filesystem, DataFusion or row-provider edge.
`DeltaInput` supplies a complete bounded immediate `_delta_log` listing,
immutable member bytes and the original cancellation/deadline error. The caller
must enforce listing/read limits before source allocation and retain source
witnesses. No ambient path or replacement-byte fallback exists here.

The native plugin enables the checkpoint mode described below. The default
JSON-only entry points remain available for isolated callers.
`inspect` selects the highest canonical JSON/checkpoint Version, including
`_last_checkpoint`; `inspect_at_version` explicitly selects history. Every JSON
commit from zero through that Version must exist. Complete JSON can bypass
checkpoint payloads. Missing history fails, never silently selects an older
Version. Single, multipart and V2 checkpoint names are selection hints only.
The optional pure checkpoint mode is P3b-3a; native source closure and Documents
use it in P3b-3b. The migration ledger distinguishes implementation from native
acceptance. Data-file Preview/SQL remain P4.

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
`prisena-json` before serde construction. Its decoded-key rejection list refuses
the exact `$serde_json::private::RawValue` and `$serde_json::private::Number`
object keys at every depth/position, including equivalent Unicode escapes,
before Value construction. These representation keys can change object shape
under downstream serde features; refusal is deterministic in every feature mode.
String values containing these names remain ordinary source values. Refusal is
`JsonError::KeyRejected`, not invalid JSON syntax, and carries only the original
key offset. Source/cancellation errors retain their original typed identity.
The neutral parser contains no serde rule. Each of Delta's two static list
entries is prepaid, then compared through the existing metered byte/length
comparison. That extra work is included in the original cumulative JSON work
limit; no second decode or new heap allocation is introduced. Lexical/Value
memory allowances are not widened. Value construction charges 2,048
bytes per syntax node plus four times encoded string bytes; lexical scratch
admits 256 bytes per source byte. serde_json defaults to std BTreeMap; the
native DataFusion graph unifies `preserve_order`, selecting IndexMap 2.14.0.
Compile-time slot-layout guards cover both backends. `DeltaJsonValue` exposes
retained trees read-only, preventing remove/clear/reserve from hiding excess
IndexMap capacity behind its private API. The allowance covers BTree nodes and
fresh IndexMap vector/hash growth. Default listing indexes charge 2,048/entry; the optional complete-instance index
charges 4,096/entry before collection.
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

Default coverage is `CompleteJsonActionReplay`, always metadata-only. This
entry reads no checkpoint, data-file or DV/CDF payload and admits no Preview
or SQL. The separate optional checkpoint API has the coverage described below. Errors distinguish
`Limit`/`InvalidBudget`/`Allocation`, JSON syntax/key-policy rejection, malformed semantic input,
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

The canonical JSON table `test-data/delta-json-v1` remains generated and
verified by the real Host test helper. The current Browser Mock uses the
reproducible `test-data/delta-checkpoint-v2` table: a V2 JSON base at Version 8,
an actual checked Parquet sidecar and JSON tail at Version 9. Base Add
versions stay unknown; the tail Add has Version 9. Data files are real,
but metadata Open does not read their payloads.

~~~sh
cargo test -p prisena-default-worker --locked --no-default-features --features plugin-delta,test-support --lib write_disposable_delta_checkpoint_fixture -- --ignored --nocapture
cargo test -p prisena-default-worker --locked --no-default-features --features plugin-delta,test-support --lib record_browser_mock_payloads -- --ignored
~~~

The first command writes/verifies the create-new checkpoint fixture and prints
a disposable native smoke copy. Existing fixture contents must match exactly;
no helper silently overwrites them. The older write_disposable_delta_fixture
still creates the separate JSON smoke source. Recording uses real Worker
projections, not hand-written replies.

An explicit interoperability gate runs the real Bun JSON parser/stringifier
on Worker-minted requests above JavaScript's safe-integer bound, then sends
the resulting original-log and Bytes requests through the actual Host:

~~~sh
cargo test -p prisena-default-worker --locked --no-default-features --features plugin-delta,test-support --lib delta_large_log_versions_survive_javascript -- --ignored
~~~
 Neither command changes the canonical
Parquet fixture or other formats' recordings.


## Optional checkpoint replay (P3b-3a)

The explicit checkpoints feature adds inspect_with_checkpoint_replay and
inspect_with_checkpoint_replay_at_version over DeltaCheckpointInput. Its
additional typed member-capture request identifies a validated checkpoint or
sidecar path, role, declared size and byte ceiling. Existing JSON-only inputs
need no new source method. The feature uses the existing locked Arrow/Parquet
59.3 cohort through the source-neutral prisena-parquet-admission/physical
helper; it imports no declared format leaf, SDK, Host, provider or filesystem.

This mode selects a fixed target Version and the highest complete checkpoint
base at or before it, followed by every exact JSON tail commit. Without a base
it requires JSON 0..V. Multipart instances require all parts of one version and
part count. Complete alternatives use the exact kernel's UUID / larger
multipart / classic ordering. Higher incomplete canonical heads and hints
beyond the actual observed head refuse; a stale Discovery hint cannot replace
actual manifest bytes or retarget a complete recipe. An unreadable selected
member never causes fallback to older state.

Classic files are classified by their actual contents. V1 multipart, V2 JSON
or Parquet manifests, inline file actions and exact Parquet sidecar closure
use the same state reducer. V2 requires both v2Checkpoint feature declarations
and the feature's minimum protocol versions. A V2 root uses all inline file
actions or all sidecars; mixed placement refuses. Multipart cannot declare
the V2 feature. These follow the primary
[checkpoint specification](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#v2-spec)
and [feature contract](https://github.com/delta-io/delta/blob/master/PROTOCOL.md#v2-checkpoint-table-feature).
Unknown future protocol versions/features remain metadata-only evidence with
explicit row-unadmitted reasons; they grant no row-reader support.

Sidecar spellings resolve once beneath the fixed _delta_log/_sidecars scope.
Absolute, foreign, traversing and aliased references refuse before capture;
sidecars admit only file actions and cannot introduce recursive sidecars or
non-file state. All selected roots, parts, sidecars and tail members are
captured in full within the aggregate limits. The caller still owns descriptor
witnesses and the final source fence; this pure helper cannot establish native
source closure.

Optional coverage is CompleteCheckpointReplay with its real base Version,
or CompleteJsonActionReplay when no base is selected. Both describe metadata
capture and replay, without granting data-row validity or execution authority.

Checkpoint state is unordered. Current Adds are unique by path, while Add/
Remove identity also includes the DV descriptor's storage/path/offset. Base
state never creates a historical DeltaCommit. JSON commits then update the
same reducer in order, with state validation at each completed commit. A
checkpoint Add has added_version=None and an actual member/row origin.
Checkpoint JSON row origins mean zero-based physical NDJSON line positions;
Parquet origins mean zero-based physical record ordinals. Member ordinals
index roots/parts followed by sidecars. Only real tail commitInfo supplies
timestamps and operations; an empty tail yields no invented history.

Transaction versions are signed application values; later commits may
decrease them. Duplicate transaction/application or domain keys within one
commit refuse. Base domains cannot be removed tombstones. The domains
collection retains the latest domain action, including explicit removals in
the tail, as inspection evidence; it is not an unfiltered active-domain list.
Required source fields refuse when missing or null instead of acquiring empty
collection defaults.

Parquet batches are produced only by the checked physical helper. Typed
borrowed-row validation and precharges precede owned String/Vec/map copies;
actual schemaString and stats JSON separately pass the shared JSON preflight.
No Arrow row is serialized into purported original JSON. The known standard
all-null CDC schema column can be present, but an actual CDC checkpoint row
refuses. Unprojected stats_parsed/partitionValues_parsed leaf paths remain
explicitly unread schema evidence; their values, structured statistics and
logical row totals are not fabricated. The helper guide owns the exact codec,
encoding, logical type and record-boundary restrictions.

Additional limits are independently narrowing:

| Axis | Ceiling |
| --- | --- |
| One checkpoint/manifest/sidecar member | 1 MiB |
| Parts per instance / referenced sidecars | 32 / 32 |
| All captured metadata members, including hint and JSON tail | 128 |
| All captured metadata bytes | 8 MiB |
| JSON tail commits, including an empty tail | 64 |
| All source actions/metadata records | 16,384 |

The inherited physical ceilings and the 64 MiB cumulative retained / joint
working policy still apply. Their cross-product is not promised to fit.
A stack WorkingLedger combines cumulative source/semantic allowances and
live RAII temporary permits. Metadata, Pages, Arrow batches and semantic
copies therefore overlap in one account. The current control reaches the
batch visitor directly; no old Job context, Rc/RefCell workaround, second
runtime or independent physical arena is retained. Every temporary permit
drains before final inspection publication or an error.

The legacy max_json_work budget also charges the optional typed-copy and
projection work. Physical preparation and visit work remain separately bounded
per member by the helper; visit statistics do not include preparation work.
Physical byte/Page/row counters describe captured metadata records and
decoding, not filesystem delivery or table data rows. Their helper peak
excludes caller copies; the Delta working peak includes its live shared
ledger. Final semantic audit excludes raw captured Arc bodies/control blocks,
which the native SDK owns once.

Tests use the inventoried 13-row V1 checkpoint and 5/7-row sidecars, plus
disposable reproducible Arrow-writer multipart and V2 Parquet fixtures.
The stock reference reader receives only the exact immutable trusted fixture;
generated and malformed inputs reach only the checked helper. Allocation
probes distinguish construction peak from final retained capacity, count
requested Layout sizes with conservative realloc overlap, and keep source
owners outside the measured closure. They establish neither RSS nor native
application acceptance.

~~~sh
cargo test -p prisena-delta --locked --no-default-features
cargo test -p prisena-delta --locked --features checkpoints
cargo test -p prisena-delta --locked --features checkpoints,serde_json/preserve_order
cargo clippy -p prisena-delta --all-targets --locked --features checkpoints,serde_json/preserve_order -- -D warnings
~~~

The native Delta plugin selects this feature for bounded metadata Open and
retains SDK-frozen checkpoint/sidecar/JSON members. Its generic Documents expose
complete base/tail scope, member Bytes and state; source-bound native acceptance
belongs to P3b-3b in the migration ledger. Data-file Preview/SQL and DV execution
remain P4. Workspace feature unification now enables this mode through the
native crate; the isolated no-default-features command above still checks the
legacy JSON-only API.


## Pure NoDV source-candidate classification

`classify_no_dv_source_candidate` inspects already bounded `DeltaInspection`
without allocation or source I/O, preserving the caller's typed interruption.
It recognizes only explicit legacy1/2 or selected v2Checkpoint3/7 protocols,
Parquet, flat Boolean/Int32/Int64/Utf8/Binary fields, exact string partition
keys, known disabled/neutral configuration and no active DV/row tracking/CDF
or unadmitted mapping/domain semantics. It returns a source candidate or a
small typed refusal; it does not change `rows_unadmitted`, normalize an
official Snapshot, construct Arrow schema/partitions or admit physical rows.
All original inspection coverage and feature-mode commands above remain.

The native internal strict strategy and original-capture/covered-Session
source binding are owned by
[ADR-0205](../../docs/decisions/0205-bind-gated-delta-active-data-source-closure-at-open.md)
and the [table ledger](../../docs/TABLE_FORMAT_PLUGIN_PLAN.md). Accepted native Open evidence remains metadata-only. The later [ordinary factory source candidate](../../docs/research/delta-ordinary-row-factory-source-20261026.md) selects the finite original native profile before data descriptor acquisition; its Preview/SQL/Document path remains uncompiled/unqualified. Explicit test-support factories retain their separate mechanism scope.
[Scoped verification at fa33a003](../../docs/research/delta-held-data-native-acceptance-20261024.md)
records those in-process source tests and the separate normal metadata binary's
native regression, retained Runs, source-FD release and normal Quit. This grants
no Delta Preview/SQL or actual strict confined/native row acceptance.


## Original Add presence and pre-tail checkpoint subset

The retained Add `tags` is now `Option<BTreeMap<String, Option<String>>>`:
missing/null is `None`; an actual `{}` is `Some(empty)`. JSON and typed Parquet
capture preserve this distinction before the existing reducer. Other tag maps
keep their existing contracts. Consumers must count/iterate the actual inner
map, not Option's0/1 shape. Documents label absence separately from count0.

`DeltaCheckpointRecipe.state` retains the original pre-tail Protocol and
id/schemaString/partition subset plus actual format provider/options and
configuration. It is not complete base Metadata. The same original capture
meter prepays the clone before the tail, and the semantic audit accounts for
its actual owned values. Raw members and true action origins remain retained;
this public evidence model alone grants no native source, seed or row authority.
The source-only [checkpoint row continuation](../../docs/research/delta-checkpoint-held-rows-source-20261026.md)
connects the immutable covered input to genuine base+tail seed geometry. New
source/tests are uncompiled/unrun; it does not complete P4 or activate Rows.


The source-only `classify_local_dv_source_candidate` additionally identifies
original supported DV-feature descriptors for private held-source inventory.
It reads no DV data and grants no official seed/decoder/row authority. The
original NoDV classifier keeps its rejection behavior. The native first DV
execution family and unrun tests are documented in the
[DV ledger](../../docs/research/delta-original-execution-dv-source-20261026.md);
none of these source declarations constitutes completed local row acceptance.


`classify_local_source_candidate` additionally recognizes a closed flat mapped NoDV inventory candidate while the old NoDV/DV classifiers retain their previous refusals. It checks original qualified protocols/id/physical-name metadata and physical partition keys; it grants no reader/row/source authority. The native [source continuation](../../docs/research/delta-flat-mapping-evolution-source-20261026.md) retains raw history-mode proof and current-schema interpretation. It remains uncompiled/unrun, and nested/DV intersections remain pending. The later ordinary factory candidate wires the finite family while keeping actual runtime/native qualification pending.
 ## P7-A original action and CDC inspection (source only)

The retained JSON commit model now records each admitted action's kind, original
physical one-based line and offset/length in its original captured log. Its
zero-based ordinal is its position in `DeltaCommit.actions`; the containing
commit supplies the real Version. Blank lines affect physical lines, never
action ordinals. `data_change` and `deletion_vector` are copied from the actual
Add/Remove before reduction, so later removal/replacement cannot rewrite
historical evidence. No raw action body is copied or decoded a second time.

`DeltaCommit.change_data` retains every actual CDC declaration, including
repeated paths, declared size, partition values and JSON origin. This moves the
already admitted typed value after the original reference invoice; the
deduplicated `referenced_files` collection keeps its separate meaning. These
declarations verify neither file existence nor CDC payloads. The capture still
rejects null configuration values; unknown non-null CDF strings are retained and
classified as unrecognized. The allocation-free
`DeltaCdfEnablement::from_configuration` helper can classify a manually supplied
null map value, which does not broaden the capture parser. Declaration Boolean
comparison is case-insensitive as in the archived local inspector; it does not
qualify the official CDF row reader.

Each original Metadata action supplies a configuration transition; the reducer
retains the effective post-commit CDF state. Checkpoint metadata can initialize
that state without inventing an earlier enabling JSON action or Add Version. The
new vectors prepay each actual bounded geometric requested block through the
original Meter before allocation; the enlarged typed commit slots and moved CDC
nested values are included separately in the final semantic audit. Original
source, action, JSON-work and aggregate retained limits still apply.

The native Actions and Change data feed pages are implemented source candidates.
They page100 action/member rows and8KiB original action bytes (UTF-8 JSON window
or labelled continuous hex up to16KiB). CDC rows link to their actual action
Version/ordinal, not to an unopened physical file. Readable CDF range is
explicitly absent: the historical member closure and paid checked official CDF
reader have not been restored. This is an explicit local unsupported boundary,
not an approved remote deferral or an implicit requirement to add a new CDF row
Function. No CDF SQL table, decoder or source permission is introduced. All new
Rust/Host tests are **UNCOMPILED_UNRUN**; source checks are not runtime or
native acceptance. See the P7-A appendix in `docs/TABLE_FORMAT_PLUGIN_PLAN.md`.
