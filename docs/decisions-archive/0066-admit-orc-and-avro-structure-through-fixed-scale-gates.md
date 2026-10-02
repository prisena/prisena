# ADR-0066: Admit ORC and Avro structure through fixed scale gates

> [!WARNING]
> **Retired by removal under [ADR-0155](0155-simplify-to-one-format-generic-plugin-path.md) on 2026-09-26:** the ORC and Avro development integrations and their scale gates left the source tree. The source is preserved on the Git branch `archive/v1-formats-20260926`. The body below is preserved verbatim as the historical record and is not a current instruction.

- **Status:** Accepted design on 2026-08-22; each family remains dormant and
  `notImplemented` for release claims until its complete gate passes;
  ADR-0071 separately permits bounded local-prototype exposure
- **Decision owner:** Repository owner
- **Amends:** ADR-0064's unresolved requirement for a later policy decision
  after ORC or Avro scale measurement
- **Relates to:** ADR-0050's atomic publication and terminal availability,
  ADR-0051's immutable format-native arenas and exact Retained Account,
  ADR-0052's common Open envelope, ADR-0059's explanation-first workflow
  staging, and ADR-0062's artifact-family capability contract
- **Evidence:** [capture and projection costs](../research/paimon-deep-inspection-capture-costs.md)
  and the [fixture and observation matrix](../research/paimon-deep-inspection-fixture-matrix.md)
- **Scope:** The deterministic activation gate and dormant non-zero policy for
  ORC and Avro structure reached through one Paimon Table Format Target. This
  record implements no reader, changes no dependency, adds no standalone ORC
  or Avro Target, and does not accept remote release readiness.

ADR-0071 later separates prototype visibility from release admission. Nothing
in that amendment weakens or marks this matrix complete.

## Context

ADR-0062 selects complete ORC and Avro container structure, bounded Live
detail, and Physical Preview as the target physical-artifact capabilities.
ADR-0064 correctly leaves those surfaces terminal because the measured corpus
contains only two tiny ORC files and three to four Avro blocks. It requires
final-layout generators at 1,000, 10,000, and 100,000 records, but then leaves
the non-zero default to another policy decision.

That last step is unnecessary product uncertainty. The implementation needs a
fixed target against which it can optimize, and a failed implementation needs
an unambiguous instruction other than raising the limit until it passes. At
the same time, adopting the earlier 16/64/192 MiB evaluation bands directly
would still be an extrapolation from tiny fixtures. The selected resolution is
therefore a dormant fixed policy and a measured activation rule: the numbers
are decided now, but no product capability or decoder runs until the final
production representation proves that it fits every one of them.

## Decision

### Activate each family independently, but never partially

ORC and Avro each have one independent **Family Admission Gate**. Passing the
ORC gate changes the ORC data and ORC changelog `retainedStructure`,
`liveDetail`, and `physicalPreview` cells selected by ADR-0062 to
`implemented / prisenaOwnedPinnedFormat`. Passing the Avro gate does the same
for Avro data and Avro changelog. The semantic cells and Paimon's whole-table
Query contract do not wait for this gate; `artifactQuery` remains
`notImplemented / pinnedDependency / wholeTableQueryOnly`.

The three selected cells for one family activate together with that family's
exact policy fixture. A structure-only implementation, a decoder prototype, a
tiny clean file, or a local-only result cannot activate one cell early. One
family may pass while the other remains terminal.

Before activation, production Open and Live code exposes the exhaustive
capability as `notImplemented / prisenaOwnedPinnedFormat` and does not
instantiate that family's inspector decoder on a product operation. The reason
is `decoderAndFixtureMissing` while the selected production decoder or an
accepted reference fixture is genuinely absent. Once both exist but this
family's final scale/safety gate is pending or has failed, the reason is
`familyAdmissionGateNotPassed`. The dormant numeric candidate is not an
adjustable setting and does not turn a capacity outcome into product support.

### Add one shared optional physical-structure sub-policy

Open Budget Policy V2 gains one typed, dormant
`PaimonPhysicalStructureBudgetV1`. It is frozen with the rest of the Open
policy before `bindingRevision`. These values are shared across every enabled
ORC and Avro family candidate in one Paimon Session:

| Shared optional physical-structure axis | Fixed V1 default |
| --- | ---: |
| Final retained representation | 64 MiB |
| Accounted capture/decode working high-water | 128 MiB |
| Cumulative metadata source-read bytes | 64 MiB |
| Cumulative contained-remote wire-body bytes | 128 MiB |
| Optional capture sub-deadline | 15 seconds |
| Required final-validation reserve | ADR-0064's existing 10 seconds |

The 64/128/64/128 MiB and 15-second values are both shared totals and per-family
ceilings. A family cannot claim the full values once a previously admitted
family has consumed part of the shared pool. One physical subject is also
bounded by the same remaining totals; it receives no per-file copy of the
allowance. All retained subject arenas, terminal structure slots, reference
indexes, owned strings, and family lookup state charge the 64 MiB total.
Working high-water includes source buffers, bounded decompression, parser
scratch, provisional normalized records, lookup construction, and the final
arena while they coexist. A reservation precedes every source-controlled
allocation and stays owned until the actual worker drains.

These values narrow, and never enlarge, ADR-0052's joint 256 MiB Session,
512 MiB Open high-water, 512 MiB metadata-read, 60-second deadline, 1 GiB
process, task, subject, witness, path, active-file, and Session-count limits.
The effective limit is the first applicable shared, family, subject, common,
remote, or parser-safety axis reached. There is no promise that all count
maxima coexist.

Local capture charges no synthetic wire, request, retry, cache, Version ID, or
ETag evidence. Contained-remote capture additionally stays inside the one
Paimon Open Remote Read Budget, Validated Object Closure, request/attempt/
object/list/deadline limits, response-buffer admission, and revision guards.
The 128 MiB wire value is a narrower physical-structure partition of that one
monotonic ledger, not a second remote operation or allowance.

Optional physical structure starts only after required selected-Revision,
Manifest/active-set, containment, provider-correctness work, the minimal
Current Revision Account, optional Current Revision sections, and optional
History have taken their already-decided priority. Before any physical-family
request is admitted, core reserves the same required final-freeze request,
attempt, wire, time, worker, and buffer lanes that ADR-0064 requires before
History. Let `remaining` be monotonic time until the Open deadline. Physical
capture starts only when `remaining > 10 seconds`, and its absolute deadline is
exactly:

```text
min(now + 15 seconds, openDeadline - 10 seconds)
```

Equality does not start optional work. ORC precedes Avro in the fixed family
allocation order; unique subjects inside a family use stable Paimon Data File
Identity order, then format-native ordinal order. A later implementation may
improve scheduling within those reservations, but completion order cannot
change allocation, references, projection order, or terminal outcomes.

### Fix the ORC count and shape envelope

One enabled ORC family uses these count/shape limits in addition to the shared
byte and time policy:

| ORC retained-structure axis | Fixed V1 default |
| --- | ---: |
| Normalized records across all unique ORC subjects in the Session | 100,000 |
| Normalized records in one ORC subject | 100,000 |
| Logical type nodes in one subject | 8,192 |
| User-metadata entries in one subject / family | 4,096 / 16,384 |
| One owned string | 1 MiB |
| Owned string bytes in one subject / family | 8 MiB / 16 MiB |

The one 100,000-record population is the checked sum of every normalized
retained ORC file/header-owner, type-node, Stripe, stream-descriptor,
column-encoding, statistic, row-index-coverage, and Bloom-coverage record.
Each kind is therefore also at most 100,000; it does not receive a second
independent 100,000-record pool. Terminal availability slots, opaque
references, and lookup/index entries are not format structure records; they
charge exact retained bytes and the existing reference/subject count axes.
File/header owners still consume the existing unique-active-file and subject
counts as well as the single ORC aggregate; no wider ORC file-count limit is
invented.

The retained arena contains structure and declared coverage selected by
ADR-0062. It does not retain data streams, complete row-index postings, Bloom
bitsets, or decoded Preview rows. Those payloads remain purpose-bound Live
operations under Physical Detail Budget V1. A separately accepted standalone
ORC policy may be broader, but it cannot raise this Paimon-family envelope or
substitute for the Paimon composition gate.

### Fix the Avro count and shape envelope

One enabled Avro family uses these count/shape limits in addition to the same
shared byte and time policy:

| Avro retained-structure axis | Fixed V1 default |
| --- | ---: |
| OCF Blocks across all unique Avro subjects in the Session | 100,000 |
| OCF Blocks in one Avro subject | 100,000 |
| Writer-Schema nodes in one subject / family | 8,192 / 65,536 |
| Container metadata entries in one subject / family | 4,096 / 16,384 |
| Decoder warnings in one subject / family | 256 / 1,024 |
| One owned string | 1 MiB |
| Owned string bytes in one subject / family | 8 MiB / 16 MiB |

Every OCF file/header record and terminal slot additionally charges exact
retained bytes and the existing unique-active-file/reference/subject counts.
Schema nodes, metadata entries, warnings, and strings remain separately
bounded so 100,000 Blocks cannot imply an unbounded header cross-product. The
writer Schema, container metadata, codec, sync evidence, and complete block
framing inventory are structure. Compressed/decompressed records and Preview
rows are not Open-retained.

Manifest Lists, ordinary/changelog Manifests, and Index Manifests remain the
Paimon-native decoded graph. Their Avro containers do not enter this budget,
gain a generic OCF route, or trigger a second read.

### Keep parser safety fixed below adjustable admission

Both family implementations must enforce these non-adjustable rules before
activation:

- validate magic, supported version, codec, framing, sync rules, every checksum
  the exact format carries, and every signed-to-unsigned conversion before
  trusting a value;
- use checked addition and multiplication for every count, offset, length,
  extent, reservation, and decoded-size calculation; reject wraparound,
  out-of-object, contradictory, and illegally overlapping extents before read
  or allocation;
- preflight length-delimited/repeated collections and declared block or record
  counts before allocating their ordinary decoder representation;
- cap logical type/Schema nesting at 64 and parser recursion at 64; depth 65 is
  a fixed safety rejection and no setting can raise it;
- reject a declared decompressed metadata value above 64 MiB before allocation,
  keep all simultaneously live decode/output/work state inside the 128 MiB
  working account, and never use an unbounded decompressor or dependency-hidden
  declared-count preallocation path;
- make every decode loop advance or terminate, bound varint/length-prefix work
  by the format, and checkpoint cancellation/deadline between bounded quanta;
  and
- expose no path, object key, source offset, length, range, codec override,
  checksum override, or arbitrary byte read through IPC.

The 1 MiB one-string, aggregate string, metadata-entry, warning, type/Schema,
and 100,000-record values are admission axes for valid input. Checked
arithmetic, depth 64, format framing, and the 64/128 MiB decode-safety ceilings
are hard parser rules. A user-adjusted outer Open policy cannot raise either
class for this V1 capability. If a third-party API allocates or decompresses
from an untrusted declaration before these checks, that path fails the gate;
post-allocation accounting is insufficient.

### Retain complete family outcomes, never prefixes

Each family is staged transactionally. Required selected-Revision and Query
correctness still follow ADR-0050. Optional physical structure follows these
rules:

- a count, retained, working, source, wire, common-envelope, or sub-deadline
  breach discards every staged available arena for that family and publishes a
  `notRetained` family-section status plus a terminal slot for every admitted
  subject, with policy version and exact limiting axis; no first-N subject or
  first-N record prefix survives;
- a stable malformed or unsupported subject produces that subject's complete
  typed `unavailable` outcome while peer subject slots remain represented; it
  cannot retain partially decoded descendants;
- cancellation cancels and drains the Open Attempt; it is never rewritten as
  `notRetained` or `unavailable`;
- source or Revision drift retains its existing higher-precedence outcome, and
  final required validation still runs after an optional breach when safe;
- family decoder failure never weakens containment, mints a reference from an
  unadmitted subject, or replaces the pinned provider's whole-table semantics;
  and
- a coherent ORC- or Avro-backed table may still Open and Query when its
  physical structure is `notRetained` or one inspector subject is
  `unavailable`.

For remote capture, request/attempt/source/wire work remains charged to the
monotonic ledger even when the transactional family candidate is discarded.
Only staged arenas, optional closure members, and references roll back. A
remote cost limit may therefore make structure terminal earlier than the
equivalent local capture without changing the semantic meaning of the
available/terminal DTO.

### Use one deterministic activation matrix

The production implementation of each family must pass the matrix below at
all three population points: 1,000, 10,000, and 100,000. ORC population is the
aggregate normalized-record sum defined above. Avro population is OCF Blocks.
The generator and measured report use this exact ORC formula:

```text
orcPopulation = fileAndHeaderOwnerRecords
              + typeNodeRecords
              + stripeRecords
              + streamDescriptorRecords
              + columnEncodingRecords
              + statisticRecords
              + rowIndexCoverageRecords
              + bloomCoverageRecords
```

Terminal availability slots, opaque references, and lookup/index entries are
measured and charged, but they do not change the generator's ORC population.

| Fixture class | Required layouts and result |
| --- | --- |
| Clean | Reference-written supported versions/codecs in one high-cardinality subject and many-small-subject layouts. The many-small remote layout stays within the existing 2,048-member closure; its exact outer-bound +1 companion must return the pre-existing typed closure outcome. Every in-policy fixture retains a complete arena and produces the same ordered format-owned semantic DTO locally and through the deterministic contained-remote adapter, apart from the explicitly source-owned Revision and cost evidence. |
| Worst legal | Maximum legal depth 64, long strings at the one/subject/family boundaries, compressed metadata, maximal legal category skew, duplicate Paimon occurrences of unique physical subjects, and exact count/retained/working/source/wire/deadline boundaries. An exact in-policy value succeeds; the smallest +1 variant produces the exact terminal axis with no prefix or leaked reservation. |
| Malformed/adversarial | Declared-count/preallocation bombs, depth 65, overflowing or negative lengths, out-of-bounds/overlapping extents, truncated framing, unknown version/codec, broken ORC framing, Avro sync mismatch, decompression bombs, late remote bytes, source drift, cancellation, and worker failure. Each case must reach its specified safe terminal outcome before unsafe allocation, publish no partial evidence, and drain every worker/reservation. |

The scale generator fixes its writer/reference version, codec set, generator
source SHA, fixture semantic oracle, layout, and digest. A 100,000 case is not
replaceable by a linear estimate from 1,000 or 10,000. The matrix also exercises
the ADR-0062/ADR-0064 Live Detail and Physical Preview boundaries for the same
family; retained structure alone cannot activate the three-cell bundle.

The gate runs the optimized production module and the actual Paimon
composition path, not a decision parser. It records:

- exact fixed-layout record sizes, indexes, terminal slots, references, and
  uniquely owned payload bytes, independently remeasured and equal to the
  sealed Retained Account;
- atomic reservation and observed high-water for every source buffer,
  decompressor, parser scratch, provisional arena, and final arena, with no
  unaccounted dependency allocation;
- cumulative local source and contained-remote source/wire/request/attempt/
  object work under the one real guarded ledger;
- parse, normalization, lookup, and projection work counters proving no loop
  takes the product of two independently bounded populations and every input
  byte or retained record has only a declared constant number of passes; and
- cancellation/deadline checkpoints, worker drain, stable ordering, terminal
  classification, and local/remote DTO equality.

For every clean and worst-legal layout, after subtracting the fixed empty-
subject baseline, the 10-times population step may increase each allocation,
parser-visit, normalization, and lookup work counter by at most 12 times. This
measured guard supplements code review for `O(source bytes + retained records)`
space and time, using stable source/native order plus pre-sized lookup indexes
rather than a population sort; it does not turn elapsed time into an
algorithmic proof.

Timing uses a recorded release-profile reference host and deterministic
contained-remote harness. One sample times exactly the complete family
physical-capture sub-attempt: it starts immediately before that family's first
reservation and includes source work, decode, normalization, lookup/index
construction, exact audit, and construction of the final staged family arena
or terminal slots. It excludes required Open work completed before the family
sub-attempt and the later required final validation, Session seal/admission,
and publication.

Run three fresh processes per layout, each with three unreported warmups and 25
measured samples. For one process, sort its 25 durations ascending as
`d[0]..d[24]` and select:

```text
p95Index = ceil((25 - 1) * 0.95) = 23
p95      = d[23]  // the twenty-fourth ordered sample
```

Every measured sample must be strictly less than 15,000 ms, and the largest of
the three per-process p95 values for every 100,000 clean and worst-legal layout
must also be strictly less than 15,000 ms. Record cold/local and real
digest-pinned Silo runs separately as compatibility evidence; their
environmental latency cannot be used to relax the policy or replace the
deterministic remote gate.

The gate passes for one family only when every expected-success and expected-
terminal case passes, exact accounting matches, the linear-safety guard holds,
both local and deterministic contained-remote paths remain within the fixed
budgets, every 100,000 p95 is strictly less than 15,000 ms, and the existing
workspace/module/native presentation gates for its three cells also pass.

### A failed gate changes implementation, not the decision

If any required case fails, that family and all of its selected cells remain
`notImplemented`; the fixed policy is not activated and the product decoder
does not run. An implementation may compact its arena, stream/preflight its
parser, reduce copies, improve lookup construction, or otherwise optimize and
then rerun the identical gate. Passing after such an optimization requires no
new product decision or ADR.

A new decision is required only to change a threshold, count definition,
family/cell bundle, lifecycle owner, source-parity requirement, parser-safety
rule, or no-prefix semantics. Removing a fixture class, accepting a tiny-file
substitute, measuring only local, treating an expected-success boundary as
terminal, or silently raising the common Open/remote envelope is a policy
change, not an optimization.

A dependency, enabled-feature, decoder-version, retained-layout, source-adapter,
or accounting change invalidates the corresponding recorded gate and requires
the same matrix to be rerun. It does not by itself authorize different
thresholds.

### Preserve semantic parity without claiming cost parity

For identical admitted bytes, local and contained-remote adapters expose the
same family capability, structure records, references, order, provenance,
coverage, terminal classifications, Live responses, and Preview semantics.
Source-specific evidence stays separate: local retains its Revision Witness;
remote retains guarded Object Revision/closure and safe cost summaries. No
local DTO fabricates remote facts and no remote DTO exposes locators or guards.

The same table is not promised to fit both sources. Remote closure, requests,
attempts, wire, service latency, or the shared Open deadline may produce an
honest terminal structure outcome where warm-local capture fits. That is cost
asymmetry, not capability drift. Activation nevertheless requires the selected
in-policy deterministic remote fixtures to pass, so `implemented` never means
“local decoder exists; remote behavior is unknown.” Real remote release
acceptance remains separately pending.

## Consequences

Implementation now has one concrete target rather than a second product
decision after benchmarking. The 100,000 count, 64 MiB retained, 128 MiB work,
64 MiB source, 128 MiB remote-wire, and 15-second values are deliberately hard:
an arena that does not fit must become more compact or remain terminal. This
keeps optional physical curiosity from growing the established Open envelope.

The shared family pool prevents ORC and Avro maxima from forming a hidden
cross-product. A mixed-format table may retain one family while another is
`notRetained`, with deterministic allocation and no prefix. The exact same
physical evidence remains reachable after Open with zero source I/O whenever
it was admitted.

The scale gate is expensive, and a valid high-cardinality table can remain
inspectable and queryable without physical structure. That cost is preferable
to shipping an unbounded parser or declaring support from tiny fixtures.

## Alternatives considered

### Choose defaults after seeing the scale result

Rejected. It would let implementation cost silently determine product policy
and leave the specification non-executable. Fixed dormant candidates let the
implementation optimize against a stable target and give failure one honest
outcome.

### Activate local support before contained remote

Rejected for this capability contract. The source adapters may reach different
terminal cost outcomes, but both must implement the same typed semantic
surface before a family cell says `implemented`.

### Give every subject or family an independent byte pool

Rejected because many active files or a mixed ORC/Avro table would multiply
the nominal limit. Per-subject and per-family counters remain explicit, but
all of them consume one shared Session physical-structure pool.

### Publish the successfully decoded prefix

Rejected because a prefix is not a complete Structure Snapshot and makes
navigation depend on scheduling order. Complete subject outcomes may differ,
but every admitted subject has one terminal slot and no collection claims that
an omitted suffix is complete.

### Infer acceptance from a tiny fixture or a linear model

Rejected. The current two-file/four-block corpus establishes format shape and
Query correctness only. The final 100,000 population, hostile parser cases,
exact representation account, actual Paimon composition, and local/remote
operation gates are mandatory.
