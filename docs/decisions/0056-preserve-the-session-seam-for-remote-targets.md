# ADR-0056: Preserve the Session seam for remote Targets

- **Status:** Accepted; remote Parquet and Paimon Session parity implemented,
  cutover gates pending
- **Date:** 2026-08-15
- **Decision owners:** Repository owner and prototype maintainers
- **Amends:** ADR-0010 remote Session binding, ADR-0026's second production
  storage adapters, ADR-0028 remote Snapshot/object revision, and ADR-0050–0052
  remote Open/Live-read budgets
- **Preserves:** target-kind unions, format-native routes, complete retained
  structure, File/Run Tab ownership, fixed table `data`, immutable successful
  Runs, and one process-wide query gate
- **Normative detail:** [#138](https://github.com/prisena/prisena/issues/138#issuecomment-5297377437),
  [#117](https://github.com/prisena/prisena/issues/117), and
  [the implementation specification](../S3_REMOTE_READING.md)
- **Refines:** #135's early Open-Latest/current-Connection wording; Open Latest
  uses the source Session's same still-live Connection Revision

## Context

Remote storage introduces Connection, Object Revision, endpoint, permission,
retry, and availability states. Creating a parallel remote command family or a
generic structure tree would split current Parquet/Paimon behavior and make
local/remote parity untestable. Reusing current commands without binding access
and object identity, however, would let old Sessions adopt new Connection or
latest-object state.

## Decision

Keep the `Workbench` Inspection Session interface as the lifecycle and
behavior seam. A successful remote Open acquires and retains one exact
Connection Revision lease, resolved target locator, bound Object Revisions,
private read set, complete Open-time Structure Snapshot, Retained Account,
Live Read Availability, and safe remote provenance. It publishes atomically at
ADR-0050's Session Publication Point or not at all.

Use the existing local/remote target-kind unions and format-native routes.
After publication, every structure route and bounded structure page projects
retained arenas with zero source requests. Preview, Page Detail, query, and
separate-target Open remain Live Source Reads through the Session's bound
capabilities. Remote failure never turns retained structure back into loading
or erases prior committed evidence.

Open Latest Revision creates a distinct Session through the source Session's
same still-live Connection Revision and a fresh lease/Generation. It never
adopts the current Connection. Reopen from current Root is the explicit action
for current Connection configuration. A walk-minted Paimon data-file Target
opens the exact member Object Revision into an independent Session.

Create a fresh DataFusion `SessionContext` for every Run. Remote Parquet
registers only a private revision-guarding store and reader factory for its
bound subject. Remote Paimon registers only its pinned provider over the
complete Validated Object Closure and injected read-only FileIO. Both keep
`SQLOptions` read-only and independently reject storage writes. Only full drain,
final guard/lease admission, and bounded evidence capture publish an immutable
successful Run.

Expose bounded typed operation errors and next actions rather than strings or
raw provider errors. Keep Structure Availability, monotonic Live Read
Availability, and one operation outcome distinct. Automatic retries live only
inside `remote_access`; a visible Retry starts one new same-Revision operation.

## Consequences

All implemented Parquet and Paimon routes, Preview/Introspect/Stored-payload,
nested/separate-target, Open Latest, and query behavior can share one adapter
contract suite. Remote differences stay explicit: source introduction,
credential/transport/revision evidence, remote failure vocabulary and budgets,
Version-ID versus ETag behavior, range requirements, cache summaries, and
cleartext warnings.

Old Sessions remain comprehensible after Connection edit, Root removal,
endpoint failure, object drift, or revocation. Retained structure is evidence,
not a promise that old bytes remain queryable. A failed Run publishes no Run
Tab and does not replace the prior Latest successful Run.

## Rejected alternatives

- remote-only Session/format/query commands;
- a universal structure-node API;
- current-Connection lookup during old Session reads;
- mutable/reused DataFusion contexts across Runs;
- raw S3/object locations in Plan evidence; and
- treating transient operation failure, structure outcome, and monotonic
  source invalidation as one status.

## Implementation and acceptance

Remote Parquet now uses the public Session seam for Open, zero-I/O structure
navigation, Preview, Page Detail, guarded DataFusion Query, and Open Latest.
Successful operations retain safe provenance and bounded read summaries;
remote-capable shell failures use the #138 envelope and publish no partial Run.
Deterministic tests cover Query request/source-byte/wire-byte/deadline,
revision, revocation, and transport failures through the public Session
command. Remote Paimon now uses the same seam for on-demand Workspace
recognition, complete retained structure, nested Parquet Preview, fresh-budget
Query, typed replacement failure, and fresh-lease Open Latest. Its injected
Operator freezes one table-rooted read-only closure and the Silo lane covers a
real compatible round trip before and after restart. Full acceptance still
requires the remaining signed native multi-Window/WKWebView interaction and
final artifact gates.
