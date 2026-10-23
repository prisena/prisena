# ADR-0197: Admit an explicit checked column-range source profile

- **Date:** 2026-10-23
- **Status:** Accepted on 2026-10-23; helper/excluded-caller proof and affected
  existing-caller native regression verified at `c0857a62`.
- **Scope:** The optional shared physical helper and its excluded Delta caller.
  Application source authority, provider adoption and Delta rows remain later work.
- **Related:** ADR-0192, ADR-0194 and ADR-0195 retain their accepted bodies.

## Context

The finite owned reader admits complete captured files of at most 8 MiB. A
larger source extent needs explicit acquisition limits without quietly widening
that captured profile, allocating holes before absolute offsets, or introducing
a second Page/Arrow decoder. Producer EOF also cannot release storage still
referenced by an output array.

## Decision

Add the named `RangeLimits::bounded_columns()` profile and an explicit
`prepare_ranges` entry under the existing optional `physical` feature. It has
no implicit Default. Its source axes may only be narrowed:

| Axis | Ceiling |
| --- | --- |
| Exact source extent | 64 GiB |
| One callback request | 64 KiB |
| One complete raw column chunk | 8 MiB |
| Overlapping callback buffer, control and scratch | Request bytes + 4096 B; at most 68 KiB |
| Cumulative requested bytes / requests | 32 MiB / 1024 |

These source axes do not reinterpret `PhysicalLimits::max_file_bytes` or widen
any decoder ceiling. Existing captured entry points keep their 8 MiB fence.
The range entry fixes the existing decoder defaults, including the 256 KiB
footer, 16,384 rows, 256-row batches and joint 64 MiB working/retained allowance.
The exact supported types, codecs, Page/level/schema rules and other ceilings
remain in the helper guide. This is an initial bounded profile, not a general
large-table or unrestricted Parquet reader.

A trusted `ExactRangeSource` supplies cached exact length and complete requested
intervals, with separate framing/footer and column purposes. It receives the
same current `PhysicalControl` for checkpoints and prior storage admission.
All returned Bytes, owner/control and overlapping scratch fit the supplied
request-specific allowance. Every returned alias retains the original permit;
the source retains no hidden returned alias. Cloning creates neither a fresh
allowance nor source authority. Source/control failures retain their original
typed cause; incomplete or overlong responses refuse. The helper does not infer
partial syscall delivery from an error returning no Bytes.

Read and validate exact magic/trailer/footer ranges before metadata construction.
A complete selected column is assembled by bounded requests into its own
prior-paid raw buffer, at the actual absolute u64 origin. No full-file copy,
zero-padding, offset rewrite, raw serialized reader or stock fallback is used.
Reuse one checked Page scanner, RowGroups/Arrow handoff and owned cursor with
the finite captured reader. Repeated scans have fresh decoder state, while
clones of a prepared source share one cumulative request ledger.

Raw footer/column storage, callback overlap, checked metadata, owner storage,
Pages, Arrow work and outstanding output leases must fit the same original
ledger before their constructors run. Source-derived native synchronization
allocations also need prior coverage. Initialize the shared meter lock before
publishing its owner, avoiding competing lazy first-use allocations. Each
returned batch has its real global file-order physical row base and a separate
lease; preserve that lease until every corresponding buffer alias dies.
A source must not retain a strong reference to a Query owner that retains its
leases. Producer drain alone is insufficient consumer quiescence.

## Excluded caller and authority

Extend the existing independent official-Delta FileSource proof with an explicit
captured-versus-ranges choice. The range source uses finite immutable fixture
storage and the same prior actual-Query reservation, shared subledger, SDK
blocking producer and explicit retained leases. Keep the official DeltaScanExec,
execution-context binding, mapping/evolution, physical positions and DV/filter/
limit semantics. Both modes share the adaptation loop and have no stock fallback.
The independent test source copies real bounded intervals and records actual
callback delivery; it establishes neither held-FD authority nor avoided I/O.

Application manifests/locks, root source selection and Rust floor, vendor core
patch/inventory, wire, plugin capabilities, build selection and native permissions
remain unchanged. This does not adopt core into the app or grant Delta rows.
Production planning/execution funding, descriptor/revision closure, checked
metadata/DV construction, consumer quiescence and native Preview/SQL remain
required. Iceberg and P7/P8 remain required.

## Alternatives and acceptance

Raising the captured-source limit would require holding the entire file and
would obscure its existing policy. Padding offsets or adding another decoder
would duplicate authority and resource proofs. The explicit narrow profile
keeps source acquisition and the single checked decoder independently reviewable.

Require real multi-Row-Group equivalence and global positions, dictionary/CRC
ranges above u32, bounded delivery/cumulative clone limits, exact/one-smaller
admission, original typed failures, every observed cancellation checkpoint,
independent requested-Layout overlap including native lock initialization and
retained aliases, actual official-Delta plans/DVs/filter-limit/count/self-join,
context/pool refusal and final release. Run both helper feature modes, the
independent provider baseline/checked suites, strict Clippy, source/cohort and
format gates; verify affected existing native callers separately. Record exact
source and executable identities. No memory test is a claim about RSS or new
native Delta row support. Widening source/decoder policy or adopting application
source/provider authority requires a separate decision and fresh acceptance.
