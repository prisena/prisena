# Paimon finite append Query component verification — 2026-10-26

This is a component checkpoint for P4 in the [Paimon plan](../PAIMON_PLUGIN_PLAN.md),
not spawned Worker, native GUI, Preview or PK row acceptance. The input parent
is `29dc8ae4f13ecdb34414f8f5131d6af03245aa35`; this change saves the measured
source. The execution record contains actual command/feature/compiler-artifact
JSON, before/after source hashes, original lock records and final artifact hashes.

- Record: `/private/tmp/prisena-paimon-append-qualification-20261026-v7sliynp/summary.json`
- Record SHA256: `5e2298c0a76c1e645c4fd478f39cbea4877256c475eb1ebfdd052940ace76d70`
- Sorted relative-path/NUL/source-SHA/newline digest over its 19 final source inputs:
  `137d81436bea4d78c63b694833e2dd83019fcc6a181e6ac6c112973e4862459e`.
- Root lock SHA256: `5a9fcd7a3c684d61571f66abee9af83049156b89c017162a83ba0bee2081c734`.
  All 718 complete external package records and lock bytes remain unchanged.

The [adapter guide](../../plugins/formats/paimon/native/README.md) owns the finite
profile, original source/Session/Task authority and numeric ceilings. Its
`file.compression=uncompressed` gate checks the writer-option declaration; actual
selected chunk codecs are checked independently by the helper's bounded
UNCOMPRESSED/SNAPPY route. Metadata option strings are not physical-byte proof.

## Executed checks

| Scope | Result |
| --- | --- |
| Native package, no-default / test-support | 56 / 57 passed; zero ignored |
| Native all-target Clippy, both modes | Passed with warnings denied |
| Actual in-process selected Worker (`plugin-paimon,query`) | 51 passed, 8 explicitly ignored |
| Selected Worker all-target strict / workspace formatting / diff | Passed |
| SDK selected source fences, test-support without remote | 10 passed |
| Existing native Required-namespace/listing caller | 1 passed, including success/invalidation/panic and shared-slot busy/reuse |

The initial new allocation-test JSON-macro syntax failure is retained alongside
its corrected run. No production financial defect was found or repaired in this
qualification step. The preceding actual Host semantic suite remains in
`/private/tmp/prisena-paimon-query-host-validation-20261026-bzqfqz0h/summary.json`;
its 9 Query cases are included in the expanded selected Worker suite above.
The new physical-error case corrupts magic before ordinary Open, so fresh real
witnesses pass and the actual decoder creates its owning error. It verifies
`paimonPhysicalReadFailed`, no successful Results, retained metadata, original
Task/runtime/pool retirement and terminal account-zero, then valid new-Open
recovery. This is distinct from pre-read Required-source failure.

Frontend build and all 2405 Bun tests pass. The old metadata-only selection
assertion failed before being corrected to the new Query declaration. The full
bundle gate passes 20 actual rendered-module profiles, including standalone
Paimon with Query on/off, with unselected plugin roots, Generator, mock recordings
and development diagnostics excluded as required. Logs and source fences:
`/private/tmp/prisena-paimon-append-frontend-20261026/{green,selection}/summary.json`.

## Source payment and allocation scope

Original P precedes native schema/read/declaration/guard construction. Original
W comes from the real funded producer on that same Task/pool. The source-derived
composition includes exact typed native Arc/Box/Vec/future terms, SDK control and
read quotes, physical-helper permits, partition constants and forwarded Arrow
buffer owners. It is not a new allowance or a fixture-based heap multiplier.

The selected non-parking native working quote is **75,615,730 bytes**. It includes
the original SDK execution controls, 64 MiB checked helper, 68 KiB callback,
8 MiB constants, bounded partition scratch, Scan/error/column slots and maximum
forwarder wrappers. The getter selects the actual allowed backend control shape.
Schema/fallback quotes include all fields/names, temporary slots and final Arcs;
ScopePayment covers the ReadScope allocation through its final Weak drop.

The single fixed TLS requested-Layout meter observes fresh synchronous native
allocations, address/free and live/peak storage. Schema cases cover 1/4/32 fields
with 255-byte names and exact/one-less P. Constants cover all four scalar kinds,
null/empty/Unicode/8 KiB strings, 0/1/256 rows and raw last aliases. The native
StreamingTable declaration requests exactly three allocations, 296 bytes peak,
then zero live. Actual W exact/one-less forwarding observes zero new wrapper
allocations on refusal; all five constructor unwind stages free their measured
containers while original aliases retain payment. These are scoped constructor
witnesses, not other-thread, pre-existing-input, allocator-metadata, stack,
kernel or RSS measurements. Generic DF plan/Task/scheduler infrastructure keeps
its existing engine boundary; source-owned schema/value/error payloads are never
excluded from source payment. Full original ownership terms and pinned-source
anchors are in the execution record's `source-bound-inventory.md`.

## Kernel descriptors and failures

The source contract stays at 128 captured members and 133 input descriptors,
with the existing input-wide temporary-FD slot. Paimon directory observations
are Discovery. Query Required-member verification uses held fstat, and ranges
use held reads; it does not reopen paths or list namespaces.

A caller-paid, source-free test observer reuses the unchanged native source
checks/open/list loops. The prior listing-only helper retains its semantics and
Layout. The actual partitioned fixture holds **12** FDs, reaches Open peak **15**,
and Query peak **12** across **1392** real access checkpoints. Required-gate
cancellation and trusted panic return to the held baseline, retry in the same
Session and reach zero source FDs after the final Session reference. This does
not claim that the fixture reached the 133 ceiling or measured blocked OS I/O.
The older generic Required-namespace caller separately observes baseline 2,
peaks 5/5/3 for success/invalidation/panic, return to 2 and slot reuse.

## Remaining acceptance

The ignored source-matched spawned Query test is still unrun. A matching normal
Worker/app, complete selected application cohort and native Query/Plan/Profile,
source-change/cancel/lifetime and Parquet regressions remain gates. P3 metadata
acceptance does not qualify this reader. Preview and P5 PK/MOR/sequence/delete/DV/
evolution remain required; this checkpoint does not complete the read-only goal.
