# Phase4 Worker streaming contract (2026-10-06)

Implementation extends [ADR-0171](../decisions/0171-isolate-bounded-worker-diagnostic-streams.md)
and [phase2](observability-phase2-contract-20261006.md); every stage is Rust-owned
and generated. No new WebView command or authority is added.

| Stage | Kind and placement | Count semantics |
| --- | --- | --- |
| nativePosixSpawn, nativeLaneConnect | Native Host real begin/end | none |
| workerSandboxInit, workerHello, workerLaneConnect | Worker startup real begin/end if bootstrap enabled | none |
| workerPhaseExecute, workerPhaseFinalize | real execution/finalization scopes | none |
| workerPhaseOpenSource, workerPhaseOpenCapture, workerPhaseOpenDocument | real source/capture/document scopes | none |
| workerPhaseQueryPlan | two separately observed planning scopes | none |
| workerPhaseQueryExecute, workerPhaseQueryEncode, workerPhaseQueryMetrics | real drain/encoding/metrics scopes | none |
| workerQueueInterval | accepted queue begin to reserved launch | none |
| workerQueueReasons | instant observed closed reason | classLimit/executionPermit/weightedUnits/memoryOvercommit/windowRotation/protectedHead |
| workerOpenRead, workerOpenDecode | interleaved cumulative summary, dedup with terminal fallback | none |
| workerQueryPlan | existing aggregate two-call summary, unplaced | none |
| queryReservationPeak | Query reservation sample, snapshot before account close | exact bytes |
| workerCohortReservationPeak | Worker cohort reservation peak, reset on activation | exact bytes; not sum of Query peaks |
| querySpill | exact executed physical Arc typed metrics | exact spill count/bytes |
| querySpilledRows | same executed Arc | cardinality log2 bucket only |
| workerDiagnosticUnavailable | closed diagnostic coverage marker | no fabricated values |

A begin without an observed end freezes as missingEnd partial with no inferred
duration; endpoint retirement or reported loss invalidates open scopes in that
epoch. Host-only endpoint closure is distinct from loss-only coverage: a later
genuine end repairs a loss-only partial with its actual duration. Only an observed completion after a Watching cutoff proves the scope ran
through that cutoff and permits a clipped stillRunningAtCutoff lower bound. An
end without its real begin is unplaced/missingBegin. Failed completed scopes are
partial, distinct from missing ends and confirmed running-at-cutoff scopes. Preview excludes partial durations from complete distributions
and exposes partial counts/resource maxima. Exact counters above2^53−1 are refused.
Identity/scopes are generation bounded; Watching prunes completed30-second history
and keeps a real ongoing begin for at most600 seconds. Scope tables cap10000; real
raw identities exist only in bounded private mappings and become dense ordinals.

Clock proofs require a sent outstanding ticket, one Clock record, ordered native
four timestamps and a ≤1-second round trip. The same OS clock is proved in a real
confined subprocess; owner WebView clocks retain the separate invoke four-timestamp
protocol. Calendar time, labels, paths, SQL, values and raw errors never export.
Source/epoch comes from the dedicated socket; accepted Host mappings alone bind
Jobs/owners. Diagnostics retire without invoking business fencing or shutdown.

Private receiver semantic validation precedes enqueue. Unknown/out-of-range
stage/edge/reason/shape/rights/oversize retires only that diagnostic endpoint;
unknown early Job association is bounded loss of only that Job's records; the rest of
their batch proceeds. Worker producers only enqueue (1,024 records, lock-free); the
diagnostic thread alone sends and keeps a refused batch for its next turn, so loss
means a full queue or an invalid record. All packet/table/arena/export bounds
and Off behavior are executable unit/native gates, documented in the verification
record. Browser fixture is illustrative presentation only; native GUI is pending.


The protected Host revision transition includes park/drain before Off completes;
old Off work cannot interrupt a later generation. Launch/Ready/Job producers
never wait for the diagnostic registry. Exactly32 endpoint bindings span pending
and registered states; each has1,024 pending and1,024 installed mapping entries.
Refused authority handoffs are unavailable, not record-count loss. Source packet
loss and actual rejected records are independent trusted capture coverage and
counted once even when the first associated owner is excluded. Finalize ends
at actual terminal commit (after state-lock wait); nonterminal accounting faults
remain incomplete without an invented failed outcome. Partial failed/canceled
rows preserve outcome totals and exclude duration distributions. Peak snapshots
are from the existing authority's close transaction. Worker timelines use dense
owner/epoch lanes and genuine X/C/i records; native clock1 and conservative error
are preserved even in empty Watching exports.
