# ADR-0216: Own prepared descriptors and Worker scratch through their lifetimes

- **Status:** Accepted on 2026-10-26 under the owner's authorization to
  implement and merge completed DuckDB prerequisites. Integrated workspace,
  frontend/generated, all 30 Worker selections and scoped paired native
  Query/final-Exit checks pass. Exact source cohorts and limitations are in the
  [DuckDB plan](../DUCKDB_PLUGIN_PLAN.md) and
  [native record](../research/prepared-descriptor-native-acceptance-20261026.md).
- **Date:** 2026-10-26
- **Related:** [ADR-0165](0165-deliver-local-sources-to-workers-as-opened-descriptors.md),
  [ADR-0166](0166-deliver-generation-output-parents-as-opened-descriptors.md),
  [ADR-0167](0167-confine-each-worker-process-with-a-seatbelt-profile.md),
  [ADR-0168](0168-carry-each-connections-jobs-on-one-ordered-channel.md).

## Context

A descriptor can own more than read access: a transferable OFD read lease
continues excluding writers while any local, queued or received owner remains.
Sending a descriptor during preparation, then relying on a later inbox claim
or eviction, lets a rejected or unsubmitted Open retain that lease. Worker-only
scratch destructors likewise cannot reclaim database snapshots after SIGKILL.
The [excluded DuckDB probe](../../spikes/duckdb-readonly/README.md) demonstrates
these ownership requirements; it grants no application read lease or rows.

## Decision

1. A prepared Job has a weak binding to its original Worker connection
   allocation and is consumed by one Submit attempt. Preparation mints bounded
   wire tickets but retains source/output descriptors locally. Consuming builders
   attach the opened descriptors. Missing or foreign-connection rights fail before any
   delivery; a foreign attempt does not consume the original preparation.
   Dropping an unsubmitted preparation closes only local owners.
   One connection admits at most 64 retained prepared source/output rights
   across all preparations, matching the existing inbox ceiling. Capacity
   returns after the local physical descriptor closes; this pure counter is
   separate from transient opens and whole-process FD or memory accounting.
2. Submit completes local policy/control-message validation, staged-input
   refresh and channel setup before sending any descriptor. It sends the
   prepared rights immediately before the corresponding ordered Submit and
   drops its local copies. A delivery or transport failure with an uncertain
   remote owner fences the epoch; existing supervision must actually terminate
   and reap it. A negative admission acknowledgement is an ordinary per-Job
   refusal, with the Worker's claimed rights already closed.
3. The Worker authenticates a Submit and claims both source/output tickets into
   a move-only guard before request-order or functional admission checks.
   Every early refusal drops those guards. Duplicate pending datagrams do not
   create additional retained owners. A configured descriptor-lane I/O failure
   retires the lane and fences the Worker; a runtime constructed without a lane
   still refuses a local Open normally. There is no unbounded used-ticket set.
4. A connection's persistent Job channel now belongs to one Worker epoch.
   Any end closes received and unread descriptor rights, releases its reported
   Jobs and fences the epoch. Job cancellation and ordinary admission refusal
   keep the healthy channel. Failure fencing is not proof of orderly drain or
   account-zero; active resources remain subject to the existing process reap.
5. Releasing a source grant retires its original descriptor/extension owner,
   including after an internal resource-mutex poison. An already issued
   `LocalSourceFile` holds the selected object independently until its last
   alias drops. Released grants deny new acquisition; terminal Job records
   cannot extend the grant's file ownership merely by retaining its identity.
6. The Host creates one unique 0700 scratch directory before spawn and retains
   its parent/root descriptors and identity. It passes fixed inherited FD 203
   and the exact private path, distinct from optional diagnostics FD 202. The
   Worker validates no-follow path identity,
   directory kind, uid and mode before using the existing Seatbelt profile.
   No source-parent or broader filesystem authority is granted.
7. Scratch deletion belongs to the Host process owner, after the Worker leader
   is reaped and the process group is proved empty. Failed spawn and partial
   startup have the same ownership. Cleanup is descriptor-relative and does
   not follow links or delete a replacement/moved root. Each attempt admits
   at most 16,384 work checks, 32 nested levels and a two-second cooperative
   deadline; synchronous filesystem calls are not a hard latency guarantee.
   Failed/partial cleanup retains its owner while possible and reports the
   remaining obligation. It does not claim success or sweep other temp paths.
   Starting shutdown is an admission fence, not a completion signal: native
   exit remains pending until Worker shutdown joins and outstanding tasks
   finish. Concurrent shutdown callers wait for that same completion before
   returning, including a reentrant native exit request.
   The native shell also joins this cleanup synchronously on final `Exit`:
   AppKit Quit can omit `ExitRequested`, and final exit cannot rely on an
   asynchronous task or Rust owner Drop before process termination. Existing
   Worker deadlines apply; this is not a new hard application-wide latency
   bound over filesystem calls, reaping or outstanding task completion.

The bootstrap argument and descriptor-lifetime semantics participate in the
operation contract identity. A newly built Host and Worker must agree; old
startup forms do not silently fall back. The protobuf/WebView payload shapes
and Tauri permissions remain unchanged by this slice.

## Consequences and required evidence

Read-lease adoption can later build on a known rights lifetime, and private
database copies can be removed after a crashed Worker without accepting a
Worker-selected deletion path. This decision does not adopt DuckDB, its source
lease policy, snapshot quotas, native allocation accounting or Query tables.
Those remain later gated stages.

Tests must cover unsubmitted/drop, missing/foreign rights, every early refusal,
channel close/fatal traffic, active holds and retained terminal records,
poisoned release, normal exit/SIGKILL/startup failures, replaced roots and
cleanup limits. A paired native workflow must verify actual process startup,
ordinary Open/Query/Generate, loss/Retry, retained Runs and final source/scratch
cleanup. Source-only or in-process tests cannot establish that workflow.

Host-process crash orphan recovery is not implemented by this contract. An
OS/process/filesystem cleanup failure can leave a reported scratch directory;
this is distinct from claiming every failure path has been reclaimed.
