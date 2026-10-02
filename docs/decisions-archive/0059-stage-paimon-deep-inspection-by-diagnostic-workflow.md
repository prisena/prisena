# ADR-0059: Stage Paimon deep inspection by complete diagnostic workflows

- **Status:** Accepted 2026-08-22
- **Implementation:** Phase 0 infrastructure and the Phase 1 Current Revision
  workflow are implemented in the working tree. Complete required-size Browser
  Mock and real native WKWebView acceptance remain pending. History/Revision
  Change, an available same-pass Query Scan Account, and Physical Artifact
  Detail remain later phases
- **Relates to:** ADR-0024's evidence provenance and separate scan-planning
  axis, ADR-0025's Paimon-native routes and Physical File Rows, ADR-0050's
  atomic Open-time Structure Snapshot, ADR-0051's immutable retained arenas,
  and ADR-0052's versioned admission policy
- **Decision owner:** Repository owner
- **Scope:** The fidelity contract and implementation order for Paimon Deep
  Inspection. Later decisions own exact evidence identities, historical
  Session semantics, Query bindings, physical-format depth, budgets, and
  presentation.

## Context

The first Paimon slice already retains more evidence than the product projects,
while the larger destination adds history, Query scan explanation, and
non-Parquet or index/deletion-artifact inspection. Two tempting implementation
orders are misleading: exposing every reachable field or byte without a user
question creates an artifact dump, while landing backend layers independently
can leave no complete diagnostic workflow that a user can actually finish.

The capability research also establishes that evidence is uneven. Some facts
are already retained, some can be captured in the current Open traversal, some
require a larger admitted closure, some are hidden behind the pinned API, and
some causal or runtime claims are not represented at all. One umbrella
supported/unsupported bit cannot state those differences honestly.

## Decision

### Lead with explanation and retain bounded authority

Paimon Deep Inspection is explanation-first. Every surface starts from a
diagnostic question and states its evidence provenance, coverage, and limits.
Typed semantic evidence and relationships are the primary presentation;
bounded raw or decoder-native evidence remains the authority and escape hatch,
not a substitute for an explanation.

Each capability may combine three related diagnostic planes; they are not a
monotonic fidelity ladder:

1. **Evidence** — revision-bound persisted, decoded, planned, or observed facts
   with their exact provenance.
2. **Explanation** — a derived account of relationships or selection decisions,
   with explicit completeness and causal limits.
3. **Physical Detail** — format-native child structure and bounded payload
   evidence owned by the relevant format module. It is evidence about a lower
   physical layer, not inherently stronger truth than persisted table metadata.

No plane may infer a stronger claim from another plane. In particular,
metadata planning is not execution telemetry, physical records are not logical
rows, index presence is not index use, and file transitions are not exact
compaction lineage.

### Deliver independently claimable diagnostic workflows

Implementation is staged by complete user workflow rather than by backend
module. A workflow may cross the Paimon module, Session composition, Query Run
evidence, and presentation, but it is not accepted until its named question can
be answered end to end. The two second-stage workflows may land independently.

1. **Current Revision Account** answers what the bound Revision contains and
   why its current artifacts are admitted. It first projects evidence already
   retained or already available in the existing Open traversal: complete
   selected Snapshot/Schema details, Manifest occurrence and artifact
   provenance, complete native entry detail, admitted active/inactive/conflict
   state, typed partition and bucket facts, the bounded provider-inventory
   cross-check result, Index Manifest and declared DV metadata, authoritative
   raw or decoder-native evidence, and the existing Parquet child inspection.
   Manifest occurrence replay explains the active-file account; provider
   inventory independently checks which admitted closure is query-readable. It
   is not an Execution Run Plan Artifact. This workflow does not claim
   historical change, Query-specific pruning, or non-Parquet child structure.
2A. **Revision Change Account** answers what changed across admitted Revisions.
   It adds bounded Snapshot/Schema history, typed evolution accounts,
   cross-Schema statistics, and changelog/index/DV transition semantics.
   Selecting historical evidence never rebinds the current Inspection Session;
   the history decision owns whether selection opens another revision-bound
   Session or participates in a later Comparison relationship.
2B. **Query Scan Account** answers why one immutable Query Run planned
   particular partitions, manifests, files, and splits. It retains Run-owned
   pushed inputs, metadata-planning evidence, and revision-scoped links without
   relabelling a Plan as actual I/O, runtime pruning, or index use.
3. **Physical Artifact Inspection** answers what is inside a selected
   non-Parquet, changelog, deletion, index, sidecar, or dedicated physical
   artifact. It adds only the format families and depth selected by the owning
   physical-detail decision, through bounded leaf-module evidence. It does not
   reopen catalog, write, or universal-plugin scope.

All four workflows remain in the destination. The order permits an earlier
workflow to ship without pretending that later workflow coverage exists.

### Make partial availability explicit without breaking coherent Opens

Optional open-time structural evidence never blocks an otherwise coherent Open.
It uses the existing terminal Structure Availability vocabulary:
`unavailable`, `notImplemented`, `rejected`, `inactive`, `conflict`, or
`notRetained`, as appropriate. A later physical-detail decision may instead
define an explicitly validated Live Source Read with its own availability and
replacement lifecycle, as Page Detail already does. Genuine absence is
represented as absence or an empty bounded collection, not as unsupported
capability.

The distinction is semantic rather than user-configurable:

- missing evidence required to bind one coherent Target Revision, retain its
  required structure graph or closure, enforce containment, or stay within a
  required capacity/budget refuses Session publication;
- missing or conflicting evidence required for whole-table correctness disables
  Query while retained structure remains inspectable;
- optional structural detail that cannot be decoded, admitted, or implemented
  receives a terminal outcome and cannot silently disappear; an optional Live
  Source Read reports its separate live availability;
- a required collection is never cap-truncated, while optional evidence may be
  `notRetained` under the frozen Open Budget Policy.

### Claim only the completed workflow and capability

Documentation and UI describe the exact completed workflow and per-capability
availability. They do not claim the complete Paimon Deep Inspection destination
from a backend type, an accepted ADR, a Browser Mock, or one source kind. Local
and contained S3-compatible semantics are designed together where possible,
but remote release acceptance remains governed separately and may not be
promoted by these workflows.

## Consequences

- The fixture matrix follows diagnostic workflows and evidence questions rather
  than attempting every upstream feature indiscriminately.
- Later state, Query, physical-depth, budget, and presentation decisions must
  say which evidence plane and workflow each item serves.
- Existing retained evidence is delivered first, but “cheap” is not itself the
  product rationale; Current Revision Account is a complete workflow.
- Binary viewers and raw JSON remain bounded contextual evidence. They cannot
  become an unstructured fallback for missing typed semantics.
- A table can be highly useful to inspect while Query or one deep child
  capability is terminally unavailable.

## Alternatives considered

### Expose every reachable artifact and byte first

Rejected. It maximizes surface area while leaving provenance, interpretation,
and user questions unresolved, and it pressures bounded Open into retaining
payload that no accepted workflow needs.

### Implement one backend layer at a time

Rejected. Native types, IPC, and UI can each be locally complete while no user
can finish a diagnosis, making partial support both hard to test and easy to
overclaim.

### Finish one of the three axes before touching the others

Rejected. All three axes are required by the destination, and the useful seams
cross them: Manifest occurrence replay explains the active-file account while
provider inventory cross-checks the query-readable closure, and physical
evidence supplies the authority behind semantic explanations.

### Reject Open whenever any requested detail is unavailable

Rejected. It would turn optional inspection depth into Target coherence and
discard valuable retained evidence from damaged, unusual, or capability-gated
tables. Correctness and containment remain the deliberate hard boundaries.
