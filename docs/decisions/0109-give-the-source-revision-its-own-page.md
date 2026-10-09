# ADR-0109: Give the Source Revision its own page

> [!WARNING]
> **Partly superseded by [ADR-0175](0175-state-each-reading-once-and-rule-one-line-listings.md) on 2026-10-09:** the hash is no longer a drill on the Properties Tool's identity line (R2(a)); the Outline leaf and the breadcrumb remain the ways in. The page has no source path as its address (R3), and of R5's accounts it keeps the Revision's scheme (and a remote object's revision), a remote object's inputs and the Session without its Tab: a local file's inputs are its Source facts, and the recipe and the guard are the contract's. The body below is preserved verbatim.

- **Status:** Accepted by the repository owner through UI review on 2026-09-06
- **Amends:** ADR-0075's identity bar — the Source Revision hash on the address
  line becomes a drill into the page this ADR adds
- **Preserves:** ADR-0031's flattening of the Route space (a root beside `query`
  and `run`, not a level under `file`), ADR-0075's Account Grid grammar and its
  depth ordering, ADR-0076's authored reading order, ADR-0077's one
  most-detailed account, and the Evidence rules in `AGENTS.md` — the page
  invents no logs, no chronology, no timestamps and no native observations

## Context

A reader opens a Parquet file and the identity bar says `rev · 8f2a:35c1`
beside the path. Nothing in the product says what that string is. It is the
value every guarded read is checked against, the value a Run records in its
target binding, and the value that decides whether Open Latest is offered — and
it was printed as an eight-character grey rail with no way in.

The facts needed to explain it were already retained. The recipe is
`source_revision` in `crates/prisena-model/src/lib.rs`; its inputs are the
canonical path, the file size and the modified stamp the overview already
carries; the Session that holds it and the moment it opened are on the Tab
binding; what it guards is `ensure_unchanged` on the read path and
`RunTargetBinding` on the record. Every one of them was on screen somewhere, or
in the source, and none of them was on screen *together with the hash*.

The eight target kinds do not each need their own answer. A Parquet file and a
Paimon table bind differently — one hashes a file stamp, the other names a
branch, a Snapshot and a Schema — but they answer the same four questions in
the same order, and those differences are rows.

## Decision

**R1 — A root route, shared by every target kind.** `InspectionRoute` gains
`{ root: "revision" }` beside `query` and `run`. One module,
`RevisionAccountPage`, renders it for all eight kinds; format differences are
rows built by `revisionRows.ts`, never pages. `inspectionRouteKey` returns
`revision`, height mode is `flow`, and scroll memory is keyed by the route like
any other. The key carries no coordinate because the route addresses none: the
Revision is the Session's whole subject here.

**R2 — Three ways in.** (a) The identity bar's `.source-revision` becomes a
`DrillLink` — a `button`, aria-label `Open Revision` — whenever a
`RevisionLinkScope` is present. `SessionRoute` provides that scope around the
route render, beside the existing `RouteActionScope` and for the same reason:
eight format modules sit between the Route that owns navigation and the
`TargetHeader` that prints the hash, and none of them has any business carrying
a destination through. Outside the scope the hash stays a plain span, so every
format's presentation test still renders an identity bar with nowhere to go.
(b) An Outline leaf `Revision` between `File` and `Query`, in both
`inspectionNavigationModel` and the standalone Parquet branch of
`inspectionOutlineModel`, drawn with the `evidence` mark in the `file` tone.
(c) The breadcrumb `source › Revision`, the same shape as `source › Query`.

**R3 — Identity.** An `AccountSubjectBar`, not a `TargetHeader`: the subject is
the Revision string, so it is the `h1`, with the source path as its address and
`Source Revision` as its kind. The emblem is `targetKindIcon[kind]` and the
tone is the split `ActiveEvidenceView` already makes — `file` for the four file
kinds, `snapshot` for the four table kinds — reused by exporting
`targetKindTone` rather than copying it, so the eighth format cannot be
forgotten in a second place. No tags.

**R4 — No claims band.** A Revision has no magnitude to headline. The file's
rows, bytes and Row Groups belong to the page that owns them.

**R5 — Four `facts` accounts, in authored order.** *Revision* (the string, the
scheme, what it was derived from, how the digest was formed), *Inputs* (the
values the recipe names), *Session* (which Session holds it, when it opened,
its Tab, its source access), *What the Revision guards* (checked by, on
mismatch, renewed by, recorded by). Every card states `complete · n` where `n`
is its row count. There is no boundary account: the page performed no read.

Three schemes cover eight kinds. A **local file stamp** derives from the
canonical path, the file size and the modified time at nanosecond precision,
and its digest is FNV-1a 64-bit over `path:bytes:modified_nanos` printed as
`rev·` and 16 hex digits — quoted from `source_revision`, not reimplemented. A
**guarded remote object** derives from the Connection Revision and the object's
revision fingerprint, and its digest is the `targetRevisionId` the guard was
built from. A **Bound Revision** names its parts directly: Paimon's branch,
Snapshot and Schema; Iceberg's metadata file, reference, Snapshot, sequence
number and Schema; Delta's version, log fingerprint and table id; Hudi's
completed Instant. Its digest is the format's own fingerprint where one exists
— Iceberg `metadataSha256`, Delta `logFingerprint`, Hudi `closureSha256` — and
a `missing` reading for Paimon, which keeps none. A remote *table* is a Bound
Revision, not a remote object: the Connection is how the bytes arrived, which
the Session account states.

Provenance follows the scheme rather than the format. The Revision account is
`applicationContract` in every case, because the recipe is Prisena's own — no
decoder declares it and no source artifact carries it. Inputs are
`decoderNative` for a local stamp, `observedRead` for a guarded object, and
`sourceArtifact` for a Bound Revision, whose parts are written in the table's
own metadata. The guards account is `applicationContract`: it states existing
behaviour, not new behaviour.

**R6 — Empty and pending.** With no overview the route renders the shared
`WorkbenchLoadingState`, the same loader every other route shows a hydrating
Session.

**R7 — Copy.** English only, under `revision.*`, sentence case inside values
and Title Case only for glossary terms already capitalised elsewhere — Session,
Revision, Open Latest, Run, Snapshot, Schema, Connection Revision, Instant.

**Read-only throughout.** Every reading comes from `session.data.overview` and
`session.tab`. The page adds no native command, no read, no state beyond the
Route, and no timestamp the Session does not already hold. Values are typed
`EvidenceRow`s; a part a scheme does not have is a `missing` reading with a
reason, never an empty string.

**The hash is never re-derived in the browser.** The page states the recipe,
shows the inputs the recipe names, and shows the string the native side
produced. Recomputing it would need the native canonical path and the
nanosecond stamp, and it would turn a statement of a contract into a claim
about one — a claim that would read as agreement right up to the moment the two
disagreed, which is exactly when a reader needs the truth.

## Consequences

The hash is now the most informative thing on the identity bar rather than the
least: one press answers what it is, what went into it, who holds it and what
it protects. Open Latest, `ensure_unchanged` and the Run's target binding stop
being three unexplained behaviours and become three sentences about one value.

Every root-route switch in the frontend now decides `revision` explicitly. Most
were type errors the moment the union grew, which is the point of the union;
two were not, and both were answered narrowly. `routeMetadataBusy` returns
`null`, because a structural read in flight elsewhere leaves this page
readable — it asked for no structure. `sectionFromRoute` returns `overview`,
this union's word for "no structural selection", rather than gaining a
`revision` member: `SectionKey` is the Detail Inspector's vocabulary, and a
synthetic member would have to be answered everywhere a section becomes a
Route.

The level class `is-level-revision` comes free from the existing rule for
non-file roots, so the route needed no new CSS. The four cards are all `facts`,
the grammar's shallow floor, so the page has no most-detailed account to
compete for — which is right for a page whose whole content is four ledgers.

The Browser Mock's revision strings are illustrative and do not follow the
native `rev·<16 hex>` shape. The page shows the string it has and states the
recipe beside it, which reads correctly in both builds: the recipe is a claim
about the native contract, not about the string on screen.

The `RevisionLinkScope` is a second route-scoped context in
`AccountGridPage.tsx`. Two is not a pattern yet, but a third would be a reason
to give the shell one scope object rather than one per concern.

## Rejected alternatives

**A popover on the hash.** Cheaper, and it would have shown the four facts
without a route. It also would have made them unaddressable — no breadcrumb, no
Outline leaf, no Command Center entry, nothing to restore on reopen — and a
popover is the wrong container for four ledgers of prose. The reader who wants
this wants to read it, not glance at it.

**Putting the recipe in the Evidence Tool View.** Evidence already names the
Tab's Revision and is the surface for "what is this Session bound to". It is
also wide and short by ADR-0108, deliberately holds ten facts, and is a
projection of the *active* Tab rather than a place to go. Adding a recipe, a
digest sentence and four guard statements would have doubled it and made the
Panel the only way to reach an explanation of something printed on the page.

**Recomputing the digest in the browser to show it agrees.** It would have made
the page a verification rather than an explanation. The browser has neither the
native canonical path nor the nanosecond stamp, so any agreement would have
been a coincidence of the mock, and any disagreement would have been reported
against the wrong inputs.

**One page per target kind.** It would have let each format phrase its own
binding freely, at the cost of eight places for the same four questions to
drift apart — the exact failure ADR-0082 records for shared nouns across
formats. The differences are rows, so they are rows.
