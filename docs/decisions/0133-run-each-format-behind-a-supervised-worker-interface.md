# ADR-0133: Run each format behind a supervised worker interface

- **Status:** Accepted design on 2026-09-13; not implemented. Native prototype and build gates remain open.
- **Later revision:** [ADR-0135](0135-prove-native-format-workers-before-extracting-plugins.md)
  revises worker cardinality, local descriptor transfer, recognition and the
  frontend build premise. The original decision below remains historical.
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

## Decision

Use one long-lived supervised **Format Worker** for each admitted **Format
Plugin**, shared across its Windows and Sessions. Discover and admit the
installed set at application startup; changed packages take effect on restart.
This is first-party code, not a security sandbox or a public extension SDK.

The owner accepted these seven choices in the decision conversation:

1. Run a supervised worker process per format, rather than a process per Session
   or a format dynamic library inside the host.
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
5. Route all inspection source reads, local and remote, through host-owned
   purpose-scoped source operations. Do not transfer inspection read descriptors
   or credentials to workers.
6. Use host-controlled candidate preparation and commitment. Host validation,
   independent audits and the cancellation/publication claim precede
   CommitCandidate; acknowledgement precedes atomic visible Session publication.
7. Put optional Generator capability in the same format worker. Excluding it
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
format fault to that worker's epoch. The host interface centers on complete
operations while the worker hides parser, arena, engine and writer details.

The comparison considered whole-operation dynamic libraries and a shared host
DataFusion with Arrow/FFI scans. Dynamic libraries retain shared-process faults;
shared-engine scans require a broader provider/scan interface and additional
runtime and original-plan evidence adapters. Neither is the selected route.

## Consequences and gates

Workers can duplicate DataFusion, Arrow, TPC-H and child-format code and runtime
memory. Paimon child implementation changes can require rebuilding multiple
workers. There is no promise that an all-format build becomes faster or that
selecting Paimon builds only a single leaf crate.

Source brokering adds IPC and buffering costs. Cancellation, resource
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
