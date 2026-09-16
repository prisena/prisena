# ADR-0133: Run formats behind supervised worker interfaces

> [!WARNING]
> **Partially superseded on 2026-09-15/16 by ADR-0140, ADR-0141, ADR-0142
> and ADR-0146.** New work uses delegated Session source authority, Worker-local
> Session publication, tonic/prost gRPC Jobs with Worker policy/result ownership,
> and Worker-owned generation/helpers/output publication. Host source/helper
> ports, reservations/accounting, candidate commit and the long-running call
> contract below are historical. Supervised first-party Worker/package identity
> and format-native evidence remain.

- **Status:** Partially superseded by ADR-0140/0141/0142/0146 on
  2026-09-15/16. Historical status: accepted design on 2026-09-13; worker cardinality and local-read
  transport amended by ADR-0136 on 2026-09-14; common operation contract and
  runtime foundation implemented by #271 and format-neutral host composition
  implemented by #272 on 2026-09-15. Production adapters and native lifecycle
  gates remain open.
- **Decision ticket:** [Choose the host and native Format Plugin interfaces for inspection, Query, and generation](https://github.com/prisena/prisena/issues/246)
- **Map:** [Chart independently built format plugins loaded at Prisena startup](https://github.com/prisena/prisena/issues/242)
- **Design baseline:** `09411eb9da3aefc0f825c14f110efb1a6754b9ba`
- **Supersession intent:** ADR-0039's complete-kernel dependency composition,
  ADR-0070's static format dispatch, and ADR-0082's compiled sibling dispatch,
  when their routes migrate. Their implemented behavior remains current until
  the migration decision and native gates authorize cutover.
- **Preserves:** format-native evidence and exact revisions, host source
  authority, ADR-0051/0052 capture/accounting semantics, ADR-0117 Open scheduling,
  read-only Query and same-execution Plan evidence, ADR-0091/0089/0093 Generator
  output authority and admitted writer behavior.
- **Amended by:** ADR-0136's fixed startup inventory. One worker group may own
  one or more top-level formats; local read-only descriptors are permitted,
  while remote credentials and reads remain host-owned.
- **Implemented in sequence by:** ADR-0138's Compatibility Cohort, eight Format
  Cutovers and final Static Composition Retirement.

## Decision

Use long-lived supervised **Format Workers** for admitted first-party **Format
Plugins**, shared across their Windows and Sessions. A worker group may declare
one or more complete top-level format cohorts. Grouping is a packaging choice;
format and Function identities never encode a process count. Discover and admit
the selected set at application startup, and apply changes only after restart.
This is first-party code, not a security sandbox or a public extension SDK.

The seven native choices, with items 1 and 5 amended by ADR-0136, are:

1. Run supervised worker processes around one or more complete format cohorts,
   rather than a process per Session or a format dynamic library inside the
   host. One startup inventory maps every selected top-level format to exactly
   one worker group. A group is launched once even when it owns several formats.
2. Require an exact **Format Plugin Contract Identity**, derived from common
   protocol/schema/authority/accounting semantics, target platform and SDK
   contract inputs. Do not equate compatibility with a repository commit,
   whole-host binary hash or a compatible version range.
3. Keep the complete DataFusion context, RuntimeEnv, exact-revision provider,
   physical plan, execution, drain and original Plan evidence inside the worker.
   The host owns settings, the global execution permit and successful Run
   publication.
4. Statically include a table worker's actual file-format dependencies in that
   worker. Paimon captures and queries its Parquet/ORC/Avro children locally;
   it does not perform nested inspection through other workers.
5. Keep source authority in the host. It may transfer an already-opened,
   read-only local descriptor for the exact purpose-bound source; the worker
   cannot turn its display label into path authority. Remote reads stay behind
   host-owned purpose-scoped operations, and no credential, endpoint or
   unrestricted path crosses the process seam.
6. Use host-controlled candidate preparation and commitment. Host validation,
   independent audits and the cancellation/publication claim precede
   CommitCandidate; acknowledgement precedes atomic visible Session publication.
7. Put optional Generator capability in the owning format cohort. Excluding it
   must exclude its writers, TPC-H and helper requirements where no other
   selected capability needs them. The host retains output authority and
   publication; generation does not create writes to opened sources.

[The native interface contract](../FORMAT_PLUGIN_NATIVE_INTERFACE.md) specifies
ownership, calls, compatibility, source/accounting operations, candidate
publication, Query, generation and failure handling. Payloads stay bounded and
format-native; this decision does not create a universal Structure schema.

## Why this interface

The [measured baseline](../research/format-plugin-build-baseline.md) contains
621 normal/build package identities for the application and a second 481-package
Generator path. Separating compilation requires removing both unconditional
reader and writer dependencies and selecting frontend/helper inputs. A loader
alone would not do this.

Keeping each complete execution in one Rust image preserves the provider's
native semantics and exact executed-plan evidence without a foreign
RuntimeEnv or provider bridge. A supervised process also limits a native
worker-group fault to that worker's epoch. The host interface centers on complete
operations while the worker hides parser, arena, engine and writer details.

The comparison considered whole-operation dynamic libraries and a shared host
DataFusion with Arrow/FFI scans. Dynamic libraries retain shared-process faults;
shared-engine scans require a broader provider/scan interface and additional
runtime and original-plan evidence adapters. Neither is the selected route.

## Consequences and gates

Worker groups can duplicate DataFusion, Arrow, TPC-H and child-format code and
runtime memory. Paimon child implementation changes can require rebuilding
multiple groups. A multi-format group reduces duplicate images but expands its
failure and rebuild closure. There is no promise that an all-format build
becomes faster or that selecting Paimon builds only a single leaf crate.

Remote source brokering adds IPC and buffering costs. Local descriptor transfer
avoids those copies but requires separate descriptor/read accounting.
Cancellation, resource
remeasurement and publication now require an explicit cross-process protocol.
Only successfully delivered bounded Run evidence survives in existing Run Tabs
after a worker fault; an arena lost with the worker cannot be reconstructed or
relabelled as a new revision. Ordinary source drift still preserves the live
worker's retained structure exactly as today.

The native prototype must prove source authority and read cost, global
execution arbitration, independent arena and whole-Session audits, commit-ack
failure cases, per-Window isolation, helper drain, evidence fidelity, and
complete selected-build costs before migration. No new Query cancellation,
automatic Session recovery, remote acceptance or distribution claim follows.

Capability combinations, frontend registration, startup discovery/inventory
details, numeric performance gates and migration order remain with their
existing decision tickets. This record settles the native mechanism and
ownership; it does not implement them.
