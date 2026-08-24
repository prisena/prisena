# Paimon Deep Inspection capture and projection costs

- **Status:** Wayfinder measurement asset, non-normative, 2026-08-22
- **Ticket:** [Measure deep Paimon capture and projection costs](https://github.com/prisena/prisena/issues/154)
- **Destination:** [Specify Paimon Deep Inspection](https://github.com/prisena/prisena/issues/147)
- **Source HEAD:** `9a969f6922ad02d826566ad0dc90317f9b91cf8d`
- **Dependency baseline:** `paimon` and `paimon-datafusion` `0.4.0` at
  `403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`; DataFusion `54.1.0`
- **Harness:**
  [`measure_deep_inspection_costs.rs`](../../crates/prisena-paimon/examples/measure_deep_inspection_costs.rs)
- **Fixture contract:**
  [`paimon-deep-inspection-fixture-matrix.md`](paimon-deep-inspection-fixture-matrix.md)

## Verdict

The proposed semantic state detail is cheap on the nine reference-written
fixtures, but three different scaling risks must not be collapsed into that
result:

1. The current production Paimon Structure Snapshot accounts **7,927–40,987
   bytes** and takes a warm-local median of about **0.60–1.79 ms** to open these
   tiny fixtures. A prototype Current Revision Account serializes to only
   **1,549–6,268 bytes**. Exposing retained Snapshot/Schema fields, occurrence
   provenance, membership, partition/bucket identities, and selected Index/DV
   metadata is not a capacity problem at this corpus scale.
2. History changes the admitted closure. Root-only Snapshot/Schema history is
   **824–4,762 serialized bytes** here, but the largest complete historical
   metadata union is 40,464 source bytes for eight `pk_dv` Snapshots. Count,
   encoded bytes, decoded bytes, witnessed objects, and time all need separate
   limits; a root count alone cannot bound distinct Manifest graphs.
3. Query Scan Account detail multiplies by Scan Instances and identity-bearing
   decisions. The one-scan prototype is **1,284–3,276 bytes** here, but its
   measured shape extrapolates to about **4.82 MiB for one full-population scan**
   at the current Open count ceilings and about **77 MiB for sixteen such scan
   instances**. It needs its own Run-evidence policy, not spare Open capacity.
4. ORC, Avro, DV, and HASH payloads in the semantic corpus are intentionally
   tiny. They prove representation shape and exact fixture counts, not safe
   production ceilings. Complete ORC/Avro structure needs independent
   file/type/Stripe/stream/block limits. DV positions and HASH values remain
   bounded Live detail; retaining complete payload-derived values at Open would
   be the wrong lifecycle.
5. The guarded-remote implementation retains a native positive/negative
   object map that the current `RetainedAccount.retained_bytes` does not charge.
   It counts positive objects as opaque handles and omits negative absence
   observations from `object_count`. The fixtures model 8–17 positive Object
   Revisions plus one negative next-Snapshot observation, already implying
   18–36 retry-free HEAD attempts across initial observation and freeze
   revalidation. The final budget must account the closure representation and
   both observation kinds explicitly.

These facts support candidate measurement bands below. They do **not** select
new defaults, change ADR-0052's current policy, implement an inspector, or
weaken zero-source-I/O Structure projection.

## Evidence classes

The report deliberately keeps four classes separate.

| Label | Meaning in this report |
| --- | --- |
| **Local production measurement** | Values obtained from the current `open_paimon_table` path and public `PaimonSession` accounting/projection methods. |
| **Fixture measurement** | Counts and source bytes read directly from the nine tracked fixture trees, plus decoder-native values produced by the exact pinned Paimon decoder. |
| **Prototype representation** | Serialized JSON for a decision-only shape selected by ADR-0060 through ADR-0062. It is not the future Rust layout, an IPC contract, or RSS. |
| **Model / extrapolation** | A stated formula applied to measured populations. It is not a measured production path and cannot prove a policy fits. |

Query Scan Account is not implemented because the pin lacks ADR-0061's
same-pass typed producer seam. ORC/Avro retained structure, DV detail, and HASH
detail are also not implemented. Their numbers below always carry the
prototype/model label; no result is presented as current product support.

## Method

### Source and fixture state

The production Rust sources measured are at Git HEAD
`9a969f6922ad02d826566ad0dc90317f9b91cf8d`. The four deep-inspection fixture
trees and the observer/harness are uncommitted Wayfinder decision assets in the
shared worktree. Their exact current tree digests, writer image, Paimon jar,
logical-row oracles, and pinned-reader boundary are recorded in the
[fixture matrix](paimon-deep-inspection-fixture-matrix.md#provenance-and-trust-boundaries).

The harness uses exactly these nine clean fixtures:

```text
append_only, pk_mor, pk_dv, orc_append, schema_evo,
partitioned_buckets, pk_changelog, avro_append, dynamic_pk
```

It neither regenerates nor modifies them.

### Timing

The release binary was invoked in three independent processes. Each process
opened each fixture sequentially with three unreported warmups followed by 25
samples. `std::time::Instant` surrounds
`prisena_paimon::open_paimon_table` and the returned Session is dropped after
each sample. The timer therefore includes canonicalization, revision binding,
Snapshot/Schema reads, selected Manifest and Index traversal, native-entry
interning, active-set resolution, provider inventory planning, active Parquet
child capture, final local witness validation, and current retained-byte
measurement.

It does **not** include `prisena-core`'s `CaptureRuntime` construction, process
admission lock, Session registry publication, frontend normalization, native
WKWebView work, Query, remote transport, or any proposed deep-inspection
capture. It is a warm local-filesystem lower bound, not an S3 or cold-storage
latency claim. The OS page cache was not flushed.

### Current retained and projection bytes

`PaimonSession::retained_bytes()` is the current deterministic policy account
computed by `measure_paimon_retained_bytes`. It measures serialized normalized
evidence, retained paths and witnesses, active identities, native retained
values, child Parquet accounts, and small live-state fields. It is neither heap
usage nor RSS; it omits allocator overhead, the pinned `Table` implementation,
and dependency-global state. Core seals the same value into its
`RetainedAccount` for a Paimon Session.

Projection bytes are exact compact-JSON lengths for one Overview, one complete
Manifest page, and every independently requested Manifest-entry page. Their
sum is diagnostic only: production sends them as separate bounded responses,
not one aggregate IPC payload. The largest entry page is reported separately.

### Decision-only prototype measurements

The harness builds these non-product values:

- a Current Revision Account linking Manifest occurrences, data identities,
  membership, partitions, buckets, selected Index entries, DV declarations,
  provider agreement, and retained-value references;
- a root-only Snapshot/Schema history array;
- one Query Scan Account *slot model* with no same-pass values: producer fields
  remain `notReported`, while Manifest, entry, split, and file-link slots match
  the actual fixture population;
- an Avro OCF envelope walk which reads header framing, block counts/sizes, and
  sync framing without decoding records;
- an ORC postscript envelope which reads declared footer/metadata lengths but
  does not decode Stripes, streams, indexes, or statistics;
- DV declaration slots with positions explicitly `notReported`; and
- the ADR-0062 flat big-endian `i32` HASH shape over the four real payloads.

The Avro and HASH helpers are decision-only parsers. Passing them is not an
implementation acceptance gate. The ORC helper is deliberately weaker than
the accepted physical-depth contract and therefore cannot set Stripe/stream
limits.

### Machine

- MacBook Pro `Mac16,8`, Apple M4 Pro, 12 cores, 24 GB memory
- arm64, macOS 26.5.2 build `25F84`
- Rust and Cargo `1.94.0`
- release profile, local warm OS cache

Machine serials, host identifiers, paths outside the repository, and remote
credentials are not measurement evidence and are not retained here.

## Local current-production results

### Capture time and noise

`median range` is the minimum and maximum of the three per-process medians;
`max p95` is the largest of the three per-process p95 values. Every underlying
run has 25 samples.

| Fixture | Median range (ms) | Max p95 (ms) |
| --- | ---: | ---: |
| `append_only` | 0.930–1.404 | 1.797 |
| `pk_mor` | 1.284–1.399 | 1.564 |
| `pk_dv` | 1.781–1.794 | 2.105 |
| `orc_append` | 0.601–0.629 | 0.728 |
| `schema_evo` | 0.867–0.888 | 0.955 |
| `partitioned_buckets` | 0.883–1.026 | 1.234 |
| `pk_changelog` | 1.211–1.223 | 1.430 |
| `avro_append` | 0.732–0.750 | 0.874 |
| `dynamic_pk` | 1.031–1.032 | 1.222 |

The first `append_only` process ran immediately after relinking the release
binary and is the visible warm-cache outlier. The other two medians are 0.930
and 0.938 ms. `partitioned_buckets` had the next largest between-process median
range. These fluctuations are why the report keeps ranges and p95 instead of
claiming sub-millisecond precision.

### Current account and bounded projection

All byte values are exact. `W/P` is unique witnessed subjects / provider paths.

| Fixture | Retained account B | Metadata-read B | W/P | Independent structure pages B | Largest entry page B | Complete native value B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `append_only` | 21,257 | 17,178 | 10 / 5 | 6,346 | 1,595 | 3,088 |
| `pk_mor` | 32,188 | 29,103 | 12 / 5 | 7,393 | 889 | 3,354 |
| `pk_dv` | 40,987 | 45,327 | 16 / 4 | 17,999 | 3,283 | 11,738 |
| `orc_append` | 7,927 | 9,886 | 7 / 3 | 4,714 | 1,721 | 1,534 |
| `schema_evo` | 18,065 | 17,079 | 10 / 5 | 5,835 | 1,595 | 2,349 |
| `partitioned_buckets` | 20,051 | 19,368 | 14 / 8 | 10,178 | 3,367 | 6,445 |
| `pk_changelog` | 27,708 | 29,758 | 12 / 4 | 7,746 | 969 | 3,353 |
| `avro_append` | 12,549 | 14,284 | 10 / 5 | 6,743 | 1,725 | 3,074 |
| `dynamic_pk` | 32,977 | 18,977 | 14 / 9 | 6,670 | 3,011 | 3,364 |

Every retained Manifest Entry value is unique in this small corpus, so current
byte interning saves zero bytes here. That is not evidence that interning has no
value at scale. The prior 60 MiB embedded-index stress result remains the
important counterexample: large native values can dominate the Session and
may appear in more than one semantic owner unless the final representation
shares them. See
[Open-time Structure Snapshot capture costs](open-time-structure-snapshot-capture-costs.md#paimon-results).

`pk_dv` is the largest current account and source-read case because its selected
Revision carries eight ordinary Manifest occurrences, fourteen entry
occurrences, an Index Manifest occurrence, inactive identities, and two active
Parquet children. `dynamic_pk` is the largest provider-path case because four
active data files and four active HASH payloads enter the provider inventory.

## Measured deep-evidence populations

### Current Revision populations and prototype sizes

Manifest occurrence/artifact counts exclude the separately reported Index
Manifest. `I/A` is all data identities / active ordinary identities. `P/B` is
Partition Identities / Bucket Coordinates. Prototype bytes are serialized
decision shapes, not retained Rust bytes.

| Fixture | Snapshots / Schemas | Manifest occurrences / artifacts / entries | I/A | P/B | Selected index entries | Current Revision prototype B | History-root prototype B | Query prototype B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `append_only` | 2 / 1 | 2 / 2 / 4 | 4 / 4 | 1 / 1 | 0 | 2,510 | 1,308 | 1,678 |
| `pk_mor` | 4 / 1 | 4 / 4 / 4 | 4 / 4 | 1 / 1 | 0 | 2,774 | 2,344 | 1,822 |
| `pk_dv` | 8 / 1 | 8 / 8 / 14 | 8 / 2 | 1 / 1 | 1 | 6,268 | 4,762 | 3,276 |
| `orc_append` | 1 / 1 | 1 / 1 / 2 | 2 / 2 | 1 / 1 | 0 | 1,549 | 824 | 1,284 |
| `schema_evo` | 2 / 2 | 2 / 2 / 3 | 3 / 3 | 1 / 1 | 0 | 2,099 | 1,564 | 1,517 |
| `partitioned_buckets` | 3 / 1 | 3 / 3 / 7 | 7 / 7 | 2 / 4 | 0 | 4,587 | 1,953 | 2,419 |
| `pk_changelog` | 3 / 1 | 4 / 4 / 4 | 4 / 3 | 1 / 1 | 0 | 2,791 | 2,139 | 1,589 |
| `avro_append` | 2 / 1 | 2 / 2 / 4 | 4 / 4 | 1 / 1 | 0 | 2,498 | 1,323 | 1,678 |
| `dynamic_pk` | 1 / 1 | 1 / 1 / 4 | 4 / 4 | 1 / 4 | 4 | 3,580 | 1,006 | 1,792 |

The state prototype links complete retained native values rather than copying
them. Its size therefore measures new account relationships and typed
projections, not the existing native-value pool again. A final normalized
arena must preserve that single-owner property and independently remeasure its
fixed records, strings, binary values, references, and maps.

### History bytes

`root JSON` is every Snapshot plus every Schema file. `metadata union` adds the
entire fixture `manifest/` directory across history, including Manifest Lists,
ordinary/changelog Manifests, and Index Manifests. It deliberately excludes
data, changelog payload, and index payload files.

| Fixture | Snapshot raw B | Schema raw B | Root JSON B | Root + all historical manifest metadata B |
| --- | ---: | ---: | ---: | ---: |
| `append_only` | 1,180 | 324 | 1,504 | 9,614 |
| `pk_mor` | 2,362 | 358 | 2,720 | 18,990 |
| `pk_dv` | 5,115 | 399 | 5,514 | 40,464 |
| `orc_append` | 590 | 351 | 941 | 4,943 |
| `schema_evo` | 1,180 | 708 | 1,888 | 9,966 |
| `partitioned_buckets` | 1,777 | 507 | 2,284 | 14,755 |
| `pk_changelog` | 2,032 | 426 | 2,458 | 23,872 |
| `avro_append` | 1,180 | 346 | 1,526 | 9,602 |
| `dynamic_pk` | 667 | 483 | 1,150 | 6,249 |

This table is a useful lower and upper fixture envelope for a history decision:
root-only history is very small, while independently admitted historical
Revision Accounts may need the Manifest union and referenced write Schemas.
It is not permission to retain the whole directory. A selected historical
Revision still needs exact graph closure, containment, witnesses, and atomic
admission.

### Index, DV, HASH, and changelog evidence

- `pk_dv` has two historical Index Manifests, two Index Entry occurrences, and
  1,885 encoded Index Manifest bytes. Snapshots 4/5 declare one DV range with
  cardinality one in a 31-byte payload; the selected head points at a separate
  one-byte empty payload. The all-history payload total is 32 bytes. The
  decision-only declaration/detail shape is 260 serialized bytes, but positions
  remain `notReported` because no product decoder ran.
- `dynamic_pk` has one 957-byte Index Manifest, four selected HASH entries,
  four payload files totalling 32 bytes, and eight aligned big-endian `i32`
  values. The decision-only detail shape is 657 serialized bytes. This proves
  the flat fixture shape, not query use or a universal key-to-bucket mapping.
- `pk_changelog` has one changelog Manifest/entry in the selected head and
  three historical Avro changelog payloads totalling 1,144 bytes. The physical
  files contain three OCF blocks and five records, matching the reference
  physical count; the `$audit_log` row-kind oracle remains a separate writer
  fact.

No fixture contains a per-data-file index container, Blob, Global Index,
primary-key vector/full-text index, or Vortex child. This task therefore records
no payload or structure size for those families. ADR-0062 correctly keeps them
`decoderAndFixtureMissing`, `productCut`, or feature-gated rather than assigning
numbers from unrelated artifacts.

## Physical structure prototype measurements

### ORC

`orc_append` contains two ORC files totalling 686 bytes. The decision-only tail
walk observes:

| Quantity | Bytes |
| --- | ---: |
| Postscript plus trailing length byte | 49 |
| Declared Footer bytes | 256 |
| Declared Metadata bytes | 90 |
| Total tail metadata envelope | 395 |
| Serialized two-file prototype envelope | 524 |

The 524-byte prototype contains file/tail facts only. It has **zero** Stripe,
type-node, stream, encoding, row-index, Bloom, or statistic records and cannot
stand in for ADR-0062's retained ORC arena. The eventual resource formula must
be explicit:

```text
ORC retained bytes = file records
                   + type nodes
                   + Stripes
                   + stream descriptors
                   + column encodings
                   + retained statistic/index/Bloom summaries
                   + uniquely owned strings and fixed samples
```

Every term needs a count and byte axis. Compressed footer length alone cannot
bound decoded Protobuf collections or strings. The two one-Stripe-scale fixture
files are a correctness seed, not a scale fixture.

### Avro ordinary and changelog files

The decision-only OCF walker skips block payload bytes after validating framing.

| Fixture | Files | Blocks | Records declared | File B | Header B | Stored block payload B | Framing + sync B | Prototype B |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `avro_append` | 4 | 4 | 4 | 1,148 | 1,020 | 56 | 72 | 869 |
| `pk_changelog` | 3 | 3 | 5 | 1,144 | 1,023 | 67 | 54 | 684 |

For these tiny files the header dominates, so range-aware payload skipping saves
little. That is not representative of real data blocks. The complete retained
structure formula is:

```text
Avro retained bytes = OCF file/header records
                    + writer Schema and metadata strings
                    + one block record per framing block
                    + warnings and terminal outcomes
```

Decoded records and decompressed payloads are not Open-retained structure.
Block Introspect and physical Preview remain separately bounded Live Source
Reads. A complete block inventory must refuse or become terminal as a whole;
it may not publish the first N blocks as complete.

### DV and HASH detail

The prototype's empty fixed envelopes are 88 bytes for DV detail and 76 bytes
for HASH detail. One DV declaration grows the envelope to 260 bytes, so the
measured declaration slot adds 172 serialized bytes before any decoded
position. Four HASH entries containing eight values grow the envelope to 657
bytes, about 73 serialized bytes per value in this intentionally verbose
diagnostic shape.

Those slopes demonstrate why payload-derived values stay Live and paged. A
one-million-position bitmap or HASH file must not become tens of MiB of JSON or
an Open-retained vector merely because its compressed payload fits a source-byte
limit. The native decoder may use compact internal iteration, but the result
surface still needs independent item, decoded-byte, response-byte, sample-byte,
and operation-time limits.

## Query Scan Account model

The Query prototype contains one Scan Instance; all producer values are
`notReported`. It measures slots and identity links only. With short fixture
references its compact serialized size follows this exact prototype formula:

```text
bytes = 828
      + 72 × Manifest decision slots
      + 124 × Entry decision slots
      + 37 × planned-file link slots
      + 62 × Split decision slots
```

The constants include JSON separators for this exact non-product shape. Larger
ordinals and reference strings add bytes logarithmically/linearly as expected.
Expressions, literals, warnings, exact counters, typed `DataSplit` values,
Plan-node links, runtime observations, and raw fallback text are absent, so this
is a lower-bound shape, not the proposed Account's complete cost.

Applying only that shape to ADR-0052's current Open ceilings—8,192 Manifest
occurrences and 20,000 each of entry decisions, planned-file links, and
Splits—produces 5,050,652 bytes (4.82 MiB) for one full-population Scan
Instance. Sixteen such instances produce 80,810,432 bytes (77.07 MiB), and 64
produce 323,241,728 bytes (308.27 MiB), before expressions or observations.

This extrapolation is deliberately adversarial. Most queries plan fewer files,
and the Run policy may truncate optional identity-bearing detail while retaining
exact aggregate counters and coverage. It nevertheless proves that:

- Scan Instance count must be independent from Open Session counts;
- decision and planned-file populations need per-collection and aggregate
  bounds;
- total Query Scan Account bytes need a Run-owned allowance; and
- Open's 256 MiB Session allowance is not a suitable implicit Run limit.

One complete Account may contain truncated or `notRetained` optional
collections exactly as ADR-0061 specifies. The Account's identity, producer
versions, applicability/reporting states, exact counters, and coverage records
remain required and untruncated.

## Guarded-remote model and accounting gap

This task did not stand up nine injected HTTP/S3 tables. The remote numbers are
therefore a source-derived model, not a remote timing or request measurement.
The model uses the exact pinned Snapshot-manager algorithm and current native
closure implementation:

1. `snapshot/LATEST` is read and retained as a positive Object Revision.
2. `snapshot/snapshot-(latest+1)` is observed missing and retained as one
   negative absence observation.
3. The selected Snapshot, exact Schema, selected Manifest Lists/Artifacts,
   active data/sidecar/index/DV inputs, and referenced write Schemas form the
   positive closure already represented by the local witness union.
4. `freeze()` HEAD-validates every positive revision and repeats the absence
   observation for every negative member.

| Fixture | Positive revisions | Negative observations | Retry-free minimum HEADs | Positive relative-path bytes (lower bound) |
| --- | ---: | ---: | ---: | ---: |
| `append_only` | 11 | 1 | 24 | 523 |
| `pk_mor` | 13 | 1 | 28 | 635 |
| `pk_dv` | 17 | 1 | 36 | 851 |
| `orc_append` | 8 | 1 | 18 | 339 |
| `schema_evo` | 11 | 1 | 24 | 478 |
| `partitioned_buckets` | 15 | 1 | 32 | 843 |
| `pk_changelog` | 13 | 1 | 28 | 636 |
| `avro_append` | 11 | 1 | 24 | 511 |
| `dynamic_pk` | 15 | 1 | 32 | 729 |

The HEAD formula is exactly
`2 × (positive Object Revisions + negative observations)`: once for initial
observation and once for freeze validation. It excludes retries, throttling,
GET/range attempts, cache joins, and provider-plan rereads. Those can only be
reported from an injected `RemoteReadSummary`; this report does not synthesize
them from local file operations.

The current remote `RetainedAudit` sets:

```text
retained_bytes      = PaimonSession.retained_bytes()
opaque_handles      = closure.object_count()
witnessed_subjects  = PaimonSession.witnessed_subjects()
provider_paths      = PaimonSession.provider_paths()
```

`closure.object_count()` filters to `Present` entries. The retained
`BTreeMap<String, PaimonCapturedObject>` also owns each relative key, every
`BoundS3Object`, its `ObjectRevision` strings/timestamps/size, and each
`Missing` entry, but none of those bytes enter `retained_bytes`. Positive
objects enter only the opaque count; negative observations enter neither that
count nor a byte account.

A planning model of 128–384 bytes per positive object (relative key, map
entry, bound object, guard strings, fixed fields; allocator overhead still
excluded) implies roughly 4–12 MiB at the existing 32,768-object ceiling. That
range is **not measured** and must not be copied into a policy. It shows why the
final native representation needs `size_of` plus exact owned payload accounting
and why positive and negative members require separate counts.

History and optional structure widen the same closure. Every newly admitted
positive or negative object adds initial observation, final validation, native
retention, and later validation work. Remote parity cannot be accepted merely
because the local decoded bytes fit.

## Linear extrapolations and worst cases

### Current Revision Account

The largest aggregate prototype ratio in the corpus is 895 bytes per unique
identity (`dynamic_pk`, including four Index entries and four buckets). Applying
that fixture ratio to 20,000 identities gives about 17.1 MiB. This is a useful
stress target, not a bound: long names, large partition rows, typed statistics,
extra-file relationships, conflict evidence, and more occurrences per identity
can increase it. Complete native values must stay referenced once rather than
copied into each account record.

### History

`pk_dv`'s complete historical root-plus-manifest union is 40,464 bytes over
eight Snapshots, or 5,058 bytes per Snapshot in this exact writer history.
Purely linear fixture extrapolation gives 647,424 bytes at 128 Snapshots and
5,179,392 bytes at 1,024. It is not a safety ceiling: a valid Snapshot can
introduce distinct Manifest Artifacts up to the selected encoded-artifact
allowances, and history may share almost everything or almost nothing.

The safe policy therefore needs both version counts and aggregate encoded/
decoded/retained/source-read bytes. A count-only history limit and a byte-only
limit each leave an unsafe cross-product.

### Current Open stress evidence still applies

This tiny semantic corpus does not supersede the existing scale spike:

- 20,000 small active Parquet files took 5.85 seconds and retained 111.80 MiB
  in the prior representation;
- 100,000 Pages retained 31.35 MiB and took 0.78 seconds; and
- a 60 MiB embedded index retained 120.03 MiB with a 186.04 MiB sampled peak.

Those measurements predate the current final representation and are not new
production guarantees, but they remain the only real high-cardinality/large-
value evidence. Deep Inspection must add its axes to that joint envelope; it
must not reason from the small fixture table alone.

## Parser-safety ceilings versus adjustable budgets

An adjustable budget answers “how much valid evidence will this attempt
admit?” A parser-safety ceiling answers “what malformed or adversarial input is
never allowed to make the decoder allocate, seek, or trust an unsafe value?”
The latter is not a larger user setting.

| Non-adjustable safety/semantic rule | Adjustable capacity candidate |
| --- | --- |
| Checked arithmetic; reject impossible offsets, lengths, counts, versions, and extent overlap before allocation/read | Count and aggregate bytes for valid Snapshot, Schema, Manifest, history, ORC, Avro, Index, DV, and HASH evidence |
| Exact containment and remote object closure; no caller path, key, offset, length, codec, or range authority | Number of admitted positive/negative objects and cumulative source/wire/read bytes |
| Complete required collection or terminal/refused outcome; never cap-truncate required state and call it complete | Optional collection retention/truncation limits with explicit coverage |
| Bounded IPC and opaque references; existing structure pages remain capped at 500 | Native default page/window size at or below fixed protocol ceilings |
| Family-specific magic/version/checksum and structural validation | Retained summaries, fixed samples, decoded item counts, and Live-detail time |
| No user setting may authorize dependency-hidden unbounded decompression/preallocation | Open deadline, concurrency, retained bytes, and source-read bytes after a bounded decoder exists |

The pinned Paimon Avro Manifest decoder can allocate from decoded declarations
before Prisena audits the final collection. ADR-0052 already records that
residual denial-of-service exposure. None of the candidate ranges below cures
it; release acceptance still requires a proven bounded decode path.

## Candidate ranges for the later policy decision

These are ranges to test, not selected defaults. The later decision must rerun
the final native representation, verify parser-safety first, and choose one
coherent cross-product.

| Axis | Evidence here | Candidate evaluation range |
| --- | --- | --- |
| Snapshot history | 1–8 versions; 590–5,115 raw bytes total | 128 / 512 / 1,024 versions, jointly with 8 / 16 / 32 MiB encoded+decoded history metadata |
| Schema history / referenced write Schemas | 1–2 versions; 324–708 raw bytes total | 64 / 128 / 256 versions, sharing the history byte envelope rather than gaining an independent unsafe product |
| Current Revision semantic delta | 1,549–6,268 prototype bytes; conservative fixture extrapolation 17.1 MiB at 20,000 identities | 8 / 16 / 32 MiB incremental retained-account stress, plus existing occurrence/identity counts |
| Index/Changelog/DV metadata | At most 4 Index entries, 1 selected changelog entry, and 1 historical DV declaration | 1,000 / 8,192 / 20,000 occurrences with 8 / 32 / 64 MiB aggregate native-value bytes |
| Query Scan Account | 1,284–3,276 prototype bytes; 4.82 MiB one-scan full-population model | 8 / 16 / 32 MiB total Account bytes; 8 / 16 / 32 Scan Instances; 20,000 / 50,000 / 100,000 optional decision items |
| ORC retained structure | 2 tiny files; no decoded Stripe/stream population | 1,000 / 10,000 / 100,000 aggregate type+Stripe+stream records, jointly with 16 / 64 / 192 MiB retained bytes and source-read limits |
| Avro retained structure | 3–4 files and 3–4 blocks | 1,000 / 10,000 / 100,000 blocks, jointly with 16 / 64 / 192 MiB retained bytes and source-read limits |
| DV/HASH Live detail | 1 declared DV position; 8 HASH values | 100 / 500 item response pages and 64 / 256 KiB decoded response ceilings; payload remains outside Open retention |
| Remote closure representation | 8–17 positive and 1 negative object here; current maximum 32,768 witnessed subjects | Independently audit 4 / 8 / 16 MiB closure retention and positive/negative count limits against the exact final map representation |

The slash-separated values are discrete evaluation points, not a request to
expose every value in settings. A selected default must still fit the current
256 MiB Session, 512 MiB Open high-water, 1 GiB process, 60-second deadline,
and bounded-parallelism relationships—or explicitly supersede them in a new
decision. Raising one count without the joint byte/time/object limits is not a
valid outcome.

## Decision inputs for the admission/parity ticket

1. Keep semantic Current Revision detail in the Open-retained arena, with
   single-owner complete native values. Its observed incremental shape is small
   and it serves a zero-I/O Structure workflow.
2. Treat history as an explicit additional admitted graph. Bound version
   counts, exact root bytes, unique Manifest/Index artifacts, decoded
   occurrences, referenced Schemas, witnesses, and total retention together.
3. Give Query Scan Account a separate frozen Run-evidence policy. Permit
   optional decision lists to be `truncated`/`notRetained` with exact coverage;
   do not spend Session Structure capacity or replan to refill them.
4. Add family-native ORC/Avro count and byte axes before accepting their
   retained arenas. The present corpus can validate correctness, not defaults;
   generated scale fixtures are required.
5. Keep DV positions, HASH values, file-index bodies, Blob values, and similar
   payload evidence behind explicit bounded Live detail. Open retains semantic
   declarations and complete navigable structure only.
6. Charge the actual guarded-remote closure representation, including negative
   absence observations. Preserve separate request/source/wire/time evidence;
   do not translate local opens into fake remote request counts.
7. Reuse ADR-0052's process admission and no-eviction semantics. Deep evidence
   does not justify prefix publication, spill/refetch, silent budget growth, or
   weakened containment/query correctness.

## Reproduce

From the repository root:

```bash
cargo build --release -p prisena-paimon --locked \
  --example measure_deep_inspection_costs

for run in 1 2 3; do
  PAIMON_COST_WARMUPS=3 \
  PAIMON_COST_SAMPLES=25 \
  target/release/examples/measure_deep_inspection_costs \
    > "/tmp/paimon-deep-inspection-costs-${run}.json"
done
```

The output is self-describing JSON. It labels production measurements,
fixture measurements, prototype representations, and the guarded-remote model
separately. A non-release invocation or a modified fixture root is not
comparable without recording that change.

Minimum checks for this decision asset:

```bash
cargo fmt --all -- --check
cargo check -p prisena-paimon --locked \
  --example measure_deep_inspection_costs
cargo clippy -p prisena-paimon --all-targets --locked -- -D warnings
git diff --check
```

## Interpretation limits

- The fixture corpus is semantic, not a scale corpus. It contains at most eight
  Snapshots, fourteen selected Manifest Entry occurrences, seven active data
  identities, four Index entries, four Avro blocks, and two tiny ORC files.
- Local timing uses a warm OS cache and direct `prisena-paimon` Open. It does
  not measure cold disk, remote service latency, core publication, or UI work.
- Current retained bytes are deterministic policy accounting, not allocator
  heap or RSS. Prototype serialized bytes are an even narrower representation
  measurement.
- The history metadata union counts bytes already present in trusted fixtures;
  it does not prove every historical file belongs in one future Session.
- The Query prototype contains no same-pass typed expressions, counters,
  decisions, splits, Plan-node links, or observations. It measures population
  slots only and cannot claim the Query Scan Account is implemented.
- The ORC tail parser does not decode the accepted physical structure. The Avro
  OCF parser validates framing but does not decompress or decode records. DV
  positions remain unreported. HASH decoding is a decision-only flat-i32 check.
- The remote table is modeled from source and local closure facts. Only an
  injected guarded transport can supply real `RemoteReadSummary` request,
  retry, source, wire, range, and cache counters.
- No result here changes the current prototype-only product status, proves
  local/remote release acceptance, or supports a production-readiness claim.
