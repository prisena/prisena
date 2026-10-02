# ADR-0024: Source Paimon structure evidence from the validated walk

- **Status:** Accepted
- **Date:** 2026-08-06
- **Relates to:** ADR-0007 (native artifacts and derived projections), ADR-0011
  (structure inspection separate from query analysis), ADR-0022 (adoption of the
  Paimon crates), ADR-0023 (open-time containment)
- **Supersedes:** nothing
- **Amended by:** ADR-0050's complete retained closure, artifact drift, and
  post-publication no-reread rules; ADR-0052's complete retained-value budget,
  bounded retained-value windows, and whole-Open overflow behaviour; ADR-0054's
  revision-bound remote provenance and Validated Object Closure
- **Scope:** Where Paimon structure evidence comes from, how its provenance is
  labelled, and what happens when a file cannot be parsed. The route hierarchy
  that displays this evidence, and the Session lifetime that caches it, are
  decided separately.

## Context

Paimon structure evidence could come from the adopted crate's typed API
(`SnapshotManager`, `ManifestList::read`, `Manifest::read`, `DataFileMeta`) or
from hand-parsed snapshot and schema JSON plus hand-decoded manifest Avro.

Two existing positions bear on the choice. The implemented Parquet path already
uses a library's typed metadata API and hand-parses only what the library does
not expose, namely physical page headers. ADR-0007 separately establishes that
engine-native artifacts are authoritative evidence while typed projections are
derived, versioned, and replaceable.

Paimon's files are not uniform in this respect. Snapshot and schema files are
JSON, so their own text is meaningful evidence a person can read. Manifest and
manifest-list files are Avro, where the raw bytes carry no meaning to a reader;
what exists is records as decoded by some decoder.

ADR-0023 additionally requires walking the pinned snapshot's manifests at open
time to validate every path the crate could later open. That walk reads exactly
the data structure evidence needs.

## Decision

- **Use the crate's typed API as the structure evidence source**, and retain the
  snapshot and schema JSON text as authoritative raw evidence alongside the typed
  values. Hand-decoding Avro is rejected for the same reason ADR-0022 rejected
  hand-rolling the read path.
- **Label decoder provenance.** Manifest-derived evidence records that it was
  decoded by the adopted crate at its pinned version. It is not presented as raw
  evidence, because no human-meaningful raw form exists for it, and the label
  changes if the decoder ever does.
- **Degrade rather than refuse to open.** A snapshot or schema whose typed
  parsing fails still shows its JSON text. A manifest that fails to decode
  becomes an explicit unavailable state on that part of the structure rather than
  a failed open. Inspecting a damaged or unusual table is a purpose of the tool,
  not an error case. Query is unaffected by this leniency: a manifest that cannot
  be decoded cannot be validated, so ADR-0023's whole-table refusal applies.
  **Only the manifest half of this shipped — see "Amendment" below.**
- **The validated walk is the evidence walk.** One traversal both validates paths
  and produces structure evidence, so evidence can only describe entries that
  passed validation. This makes ADR-0023's containment a property of construction
  rather than a rule someone must remember to apply.
- **Scan-planning evidence is a separate axis.** The crate's scan trace and its
  pruning counters describe what one scan planned, not what the table is. It
  belongs with query evidence and is deferred; folding it into structure routes
  would blur exactly the separation ADR-0011 established.
- **Do not declare a direct Avro dependency.** The crate decodes manifests, so
  nothing requires Prisena to depend on an Avro library itself. Revisit only if
  raw manifest container evidence is later wanted.

## Consequences

- Structure evidence carries an explicit provenance distinction: JSON text is
  the file's own, manifest records are decoder output at a stated version.
- Displaying evidence that failed validation becomes impossible by construction,
  not merely forbidden.
- Contracts need explicit unavailable states for an undecodable manifest and for
  a snapshot or schema that parsed only as text. These are inputs to the route
  and seam decisions.
- Bounds on the walk, and how long its result is retained, belong with the
  Session lifetime decision.
- If the crate rejects a future snapshot or schema version outright, the table
  still opens far enough to show what the file says, which is the behaviour an
  inspection tool owes its user. **Not implemented — see "Amendment" below.**

## Amendment: a snapshot or schema that will not parse refuses the open

Recorded after the slice shipped, on the repository owner's direction, because
the decision above described behaviour the implementation never had.

The manifest half of the leniency was built as decided: a manifest that cannot
be decoded becomes an explicit unavailable state, and a manifest list that fails
the same way is materialised as an unavailable row so the failure stays visible
in the collection rather than going silently missing. Query refuses the whole
table in both cases, as ADR-0023 requires.

The snapshot and schema half was not. `SchemaManager::latest` and
`get_latest_snapshot` returning an error abort the open, and the file's own text
is read only after typed parsing has already succeeded, so it can never be shown
when parsing is what failed.

The gap is not an oversight in the reading order, which would be cheap to fix.
It is that the two halves are not alike. A manifest is one entry inside a
structure that survives without it. A schema is where the field list, the
primary keys and the schema ID all come from, and a snapshot is where the
binding itself comes from — a Target Revision cannot be formed without one. An
overview built from a schema that would not parse has nothing in it but the raw
text, so honouring the decision means either widening most of the overview to
optional fields, which ADR-0026 rules out precisely so no consumer has to guess
which fields are meaningful, or giving the overview a distinct unparsed variant
that every consumer of the Paimon route hierarchy then has to handle.

Refusing the open with the parser's own reason is what ships. It is honest about
what happened and cheap to reverse: the unparsed variant remains open as a later
decision if a real table is ever met that needs it, and nothing built since
forecloses it.

## Alternatives considered

### Hand-parse everything

Rejected. It would duplicate Avro container and record decoding for no gain the
provenance label does not already provide, and it repeats the reimplementation
risk ADR-0022 declined.

### Use the typed API only, with no raw text retained

Rejected. It would make the tool's view of a snapshot or schema exactly as
complete as the crate's model of it, and no more, which fails precisely when a
file is unusual enough to be worth inspecting.

### Treat decoded manifest records as raw evidence

Rejected. Raw evidence means the artifact as the source produced it. Calling
decoder output raw would misstate provenance in a product whose first principle
is that evidence is labelled for what it is.
