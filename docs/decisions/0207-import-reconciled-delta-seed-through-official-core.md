# ADR-0207: Import a complete reconciled Delta seed through the official core

- **Date:** 2026-10-24
- **Status:** Accepted for the inventoried excluded source and finite compiled
  proof. Application adoption and production/native admission remain separate
  gates.
- **Scope:** The inventoried excluded deltalake-core source, a faithful typed
  Snapshot/active-seed import and explicit NoStats execution policy. No native
  row capability, application dependency or production resource profile.
- **Related:** ADR-0188, ADR-0194/0195 and ADR-0198–0206 remain intact.

> **Publication context — main-based source candidate, 2026-10-24.** The accepted
> finite excluded decision below is preserved verbatim from the private proof.
> Related ADR-0205/0206 and the strict native candidate mentioned in its Context
> concern separate pending runtime/source-closure and actual-context work;
> they are neither merged capabilities here nor prerequisites for this independent
> source proof. Candidate 90e3cd56 is based directly on merged b6f56ed8, with all
> 21 source files equal final private a141d808. Fresh tests, strict/source/cohort/
> format gates pass at99f539a5 on that actual parent with43/72 and equal source
> pre/post. Independent Standards and Spec reviews at 3b954a9b each report 0
> actionable findings. Publication remains pending.
> Application adoption and native admission remain separate.

## Context

The bounded Delta leaf already reconciles a fixed Version and preserves original
protocol, metadata, active Adds and selected checkpoint/log evidence. The native
strict candidate mechanism can hold the corresponding original active members.
Creating another unbounded metadata backend to replay those same inputs would
add storage/JSON/checkpoint handlers, optional namespace observations and hidden
task ownership before it supplies any physical row authority.

The selected core already enables the exact kernel's internal-api feature.
Annotated constructors for LogSegment, TableConfiguration and KernelSnapshot are
therefore callable; their unexpanded pub(crate) spelling alone is not an access
barrier. The core's Snapshot wrapping and complete canonical active seed remain
private. Trusted Snapshot serde is not an admitted import API. A literally
pre-parsed configuration would require another kernel source patch; preserving
one official bounded decode of the original schemaString avoids that inventory.

## Decision

Add one focused typed import in the existing inventoried core. Accept genuine
root, fixed V, selected LogSegment, validated official Protocol/Metadata and the
complete reconciled active Add inventory under a covering caller contract.
Preserve real table ID, optional createdTime, original schemaString/configuration
and raw Add declarations. Official configuration construction remains the schema,
partition and protocol validator; no random ID, zero timestamp, synthetic commit,
checkpoint, CRC, stats JSON or serialized Snapshot substitutes for source data.

The caller asserts complete admitted replay at V. Core checks representation and
cross-field coherence but does not authenticate that caller's Add/Remove history.
A publicly mutable leaf DTO is not the native proof token. Native adoption must
construct this input only from its private covered Session and successfully bound
source closure. Metadata-import fidelity and selected physical reader admission
are distinct profiles; retain real upstream fixtures rather than deleting fields
to fit a narrower native data profile.

Keep the canonical scan-row representation mapping inside official core, using
the kernel's schema and validated construction/evaluation interfaces. Native
passes typed Add values without duplicating private row layouts or replay logic.
Core Add paths use decoded spelling; encode once through the existing core path
encoder for the URI-spelled seed. Native supplies its already once-decoded
relative path, retains raw identity separately and must map the final admitted
URL to that same opaque held member. Include every active Add exactly once,
existing_version=V and no prior predicate. Genuine selected recipe/root/version
checks precede the low-level snapshot constructor. No LogSegment read fallback
is permitted in the checked same-V route.

The first route explicitly selects NoDV and NoStats scan policy. Preserve genuine
raw stats in retained metadata/cache while preventing stats materialization and
dedicated/runtime file pruning. Every logical predicate remains conservatively
Inexact with the full residual applied before a limit; disabling file skipping
must not leave an Exact predicate silently consumed. Official partition-value
handling and row transforms remain shared. NoStats is not a claim that official
schema or partition handling performs no JSON-related work. Checked COUNT still
uses the complete DeltaScanExec; declared record totals supply no exact answer.
An empty active inventory retains that checked outer execution boundary.

Use a caller-owned Engine with only the admitted evaluation behavior. Metadata
storage/JSON/checkpoint handlers deny unexpected access, and no stock backend or
background executor supplies a fallback. Preserve existing legacy constructors,
readers and optimization policy; a checked process-only typed seed cannot escape
through trusted persistence serde or mutation APIs.

Preserve the original P before typed P/M copies and every fresh configuration,
schema, seed/evaluator, channel, provider, container and owning error constructor.
The narrow control interface describes the real input layout and covering owner;
it does not make an unexplained multiplier a production allocation proof. The
excluded finite caller states and prepays its complete constructor scope. A
native complete allowance remains a later admission gate.

Register actual checked metadata work before queueing. Move its opaque activity
owner into the real queued/running replay closure, check current cancellation and
drop activity only after iterator/engine/sender/temporary source work cleanup.
Reuse existing source close/wait/final Required validation and actual runtime
join; no new executor/account registry or SDK dependency belongs in core.
Facade or awaiter Drop is not source quiescence. Snapshot ownership covers its
internal state, not automatically every publicly cloned nested schema/Arrow/error
alias. The conforming caller retains original covering owners to the actual last
derived value/failure Drop. Keep source drain and account zero separate.

## Verification and remaining adoption

Extend the complete source inventory and exact patch while preserving immutable
upstream archive, manifests and licenses. Run source/cohort and both locked
independent feature modes, strict harness checks and focused source format.
Keep default source behavior and the pinned DF55.1/Arrow59.3 cohort intact.

Use genuine trusted stock replay as the differential oracle at the same V:
JSON Add/Remove/re-add, classic/multipart/V2 checkpoint and tail, real P/M/schema/
partition/raw-stat declarations and actual rows/plans. Cover empty inventory,
partitions including null/empty/literal strings, path encoding, nullable evolution,
wrong declared counts, filters before limits and repeated scans. Verify unexpected
metadata IO/stats fallback refusal, exact input mismatches, original errors,
prior payment, actual queued/running cleanup, last aliases and final source fences.
Do not claim unexecuted tests or native rows from a source hook.

Application dependencies/capabilities remain unchanged. Root source adoption must
explicitly resolve the application Rust1.94 floor against core Rust1.95, derive
the production constructor/physical P/W policy, bind the actual Query/Preview
context and prove confined/native row behavior before enabling declarations.
DV/mapping/wider physical profiles, Iceberg and the remaining migration stages
are not completed by this source mechanism.
