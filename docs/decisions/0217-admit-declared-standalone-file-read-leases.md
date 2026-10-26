# ADR-0217: Admit declared standalone file read leases in the selected namespace

- **Status:** Accepted on 2026-10-26 for the generic declared mechanism,
  after current workspace/strict checks, the complete Worker matrix and scoped
  native existing-caller/spawned-Worker gates. Synthetic declarations exercise
  the lease; all seven repository policies remain absent. Native DuckDB source,
  dependency, resource and application adoption remain separate gates in the
  [DuckDB plan](../DUCKDB_PLUGIN_PLAN.md).
- **Date:** 2026-10-26
- **Related:** [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md),
  [ADR-0216](0216-own-prepared-descriptors-and-worker-scratch.md), and proposed
  [ADR-0218](0218-select-bundled-duckdb-with-explicit-native-resource-boundary.md).

## Context

A standalone descriptor identifies one selected object, but its storage reader
may also depend on adjacent recovery files. A descriptor-derived reader cannot
discover those original names. Ignoring their presence can return a previous
checkpoint while committed changes remain in a journal. The unconfined Host can
observe a finite declared set of exact names without granting the Worker a
directory or allowing a renderer to choose extra paths.

The [excluded exact DuckDB experiment](../research/duckdb-descriptor-path-verification-20261026.md)
opens a held read-only descriptor after confinement under the unchanged local
profile. It supports evaluating a descriptor-derived reader without requiring a
whole-file copy. It does not qualify an application reader, native allocation
account, throughput, complete recovery or global sidecar discovery.

## Decision

1. A native Open declaration may optionally require a standalone local-file
   read lease. The only mode is a nonblocking whole-file shared OFD lock.
   Its policy freezes maximum source bytes and zero to four sorted, unique,
   literal suffixes, each nonempty, at most 32 UTF-8 bytes and containing no NUL
   or path separator. It requires local-file authority only. Current Parquet,
   CSV, ORC, Avro, Delta, Iceberg and Hudi declarations leave the policy absent.
2. The validated description owns this policy. Native operation selection and
   deferred Opening routes preserve it and reject a mismatch when binding to
   the live declaration. No format-ID switch, WebView policy flag, user FD
   number or independently supplied suffix list selects the behavior.
3. Preserve the selected final basename before normalization. The native picker
   and standalone core path canonicalize the parent only, then open the final
   component no-follow and check its identity. A whole-path canonicalization
   after an earlier symlink check can erase a raced leaf alias; a later lease
   check cannot reconstruct that original name. Directory/table contracts stand.
4. The Host opens the selected regular file read-only and close-on-exec, with
   a 4,096-byte path bound and the frozen source-byte cap. Admission requires
   nlink exactly one; an existing additional hard-link basename is unsupported.
   It acquires the real OFD lock, checks original descriptor and no-follow leaf
   identity around the exact negative sibling observations, and accepts absence
   only for ENOENT. Present regular/empty files, directories, links and special
   objects, unsupported locking and every other observation error refuse.
5. Preparation owns the actual FileReadLease and its Host-only parent FD.
   Only a lease acquired under the exact declaration policy and selected native
   path may satisfy that Open. An ordinary File cannot be marked or converted
   into proof. P2a's Weak connection binding, one Submit and shared 64-right
   retained quota stand. At most one additional Host parent FD is retained per
   leased source slot; this is separate from transient opens and total process
   FD or memory accounting.
6. Before any descriptor is sent, finish all local admission checks. Retain the
   full lease, parent and proof through delivery; revalidate its negative
   observations, original identity and original absolute admission deadline
   after taking the lane lock and before every attempted send, including retries.
   Each send attempt is nonblocking; the existing two-second send bound also
   applies. Neither staging nor later verification renews either deadline.
   A local checkpoint refusal follows only zero or more would-block attempts,
   so it has committed no right and drops prepared owners
   without poisoning a healthy Worker. A successful send preserves the same
   open file description across SCM_RIGHTS. Transport/partial-send ambiguity
   still fences the epoch for supervised cleanup. Never explicitly unlock on Host
   Drop: queued rights and issued aliases keep the lock through their last close.
7. The current private SourceAuthority shape can remain unchanged. The trusted
   Host owns the namespace observations and typed acquisition proof. The Worker
   independently checks received read-only regular-file kind and the static
   declaration's byte cap, then uses its existing source and Session ownership.
   Host admission metadata and the Worker's later observed Revision are distinct
   moments; this contract does not pretend the wire carries the earlier witness.
   A future requirement for that exact transfer-window witness needs an explicit
   bounded private field and its own tests.
8. The deadline limits admission checks, not a successful lease's duration.
   The original read-only owner survives every Session/native handle/scan and
   cancellation/drain alias. Source release denies new acquisition, while
   already-issued owners retire through actual last Drop. Existing selected-
   object semantics survive rename-over after delivery. Open Latest acquires
   a fresh lease and negative observations at the retained native path;
   it neither revives nor reuses the old source lease.

## Namespace boundary and consequences

The policy proves only the selected no-follow parent/basename's declared
negative observations plus exclusion of cooperating writers to its held inode.
It is not object-global WAL absence, a content hash, an atomic filesystem
snapshot, or Complete crash-recovery provenance. Synchronous filesystem calls
can outlast a deadline; checks between/after them provide a cooperative fence.

The pinned DuckDB source normally canonicalizes an existing leaf before
deriving WAL names. The exact experiment also demonstrates a historical/new
dangling-leaf-alias case whose target main file has nlink one while a WAL exists
under the alias basename outside the selected namespace. Such recovery is
unsupported. Neither nlink one nor these exact negative observations can claim
that no historical/out-of-namespace recovery file exists. Do not scan globally,
grant the Worker a parent, silently claim global completeness or introduce an
original-path fallback to work around that limit.

This generic policy grants no DuckDB dependency, declaration, format selection,
catalog/row authority or C++ resource accounting. The seven current plugins remain
unchanged in scope. Source-based synthetic declarations prove mechanism only;
the accepting native artifact/feature cohort and real application workflow
remain required before adopting a reader.

## Required evidence

Test policy closure and all bounds; ordinary versus leased preparation, exact
policy/path binding and one-shot/cross-connection refusal; expired preparation
and final source/sibling change before any right is sent; selected leaf races
and parent-only normalization; nlink refusal; real POSIX-writer/OFD conflicts,
queued/received rights, unrelated closes and last-alias release. The Worker must
reject writable/wrong-kind/oversized received sources. Preserve existing plain
file, table, Session and Generate behavior, generated schema/registration
agreement and the engine-free Host graph.

Record paired native Open/Query/Generate, loss/Retry and FD/scratch/Quit results
separately. This decision does not accept a Some native resource profile,
object-global recovery, Host-crash orphan cleanup or a production DuckDB reader.
