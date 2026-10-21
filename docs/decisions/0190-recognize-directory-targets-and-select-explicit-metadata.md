# ADR-0190: Recognize directory targets and select explicit metadata

- **Status:** Accepted on 2026-10-22 within ADR-0188's local read-only migration;
  implementation and acceptance state belong to its execution ledger.
- **Date:** 2026-10-22
- **Refines:** ADR-0155's generic declaration/Document path. No dependency,
  product promotion, network or writable-source authority is added.

## Context

A table is a directory target. File extensions and magic cannot describe its
recognition, and a directory's filesystem size is not a table data size.
Iceberg also needs the exact metadata file chosen by the user; neither a
lexicographic filename nor the newest directory timestamp proves authority.
The generic source contract already has a root plus metadata tuple, but its
native entry and cancellation must preserve that tuple's ownership.

## Decision

Use one closed `prisena-format-plugin-source-v10` declaration. A file retains
its extension/magic rules. A directory declares `recognition.directory.markers`:
all 1–4 literal relative paths must have their declared `file` or `directory`
kind. Each path is at most 512 UTF-8 bytes, four components and 128 bytes per
component. Reject duplicate paths, dot/parent/empty components, absolute paths,
backslashes, colons and control text. There are no patterns, recursive listing,
content parsing or implicit latest-metadata choices in recognition.

The engine-free Host probes markers relative to opened no-follow descriptors,
retaining and rechecking the candidate, intermediate and marker observations.
Only ENOENT means missing; denied/I/O/symlink/special inputs cannot become
absence. Opposite ordinary file/directory kinds do not match. These bounded,
non-atomic observations are candidate hints, never Session Revisions. Rules
participate in local recognition only when that implementation has admitted
local Open source authority; target shape and actual file/directory authority
must agree. A remote-only peer cannot cause local marker probes.
Same-format matches union their applicable source modes; different matching
formats remain ambiguous.

Separate native picker intent from target shape. A file target uses `file`;
a directory target uses `directory` or `tableWithMetadata`. The latter takes
one explicitly chosen root followed by one explicitly chosen regular metadata
file beneath it. A dialog's starting folder is not containment. Hold and
revalidate the root identity around no-follow metadata validation and accept
one native `TableRootWithMetadata` source. The WebView receives opaque source
identity, never the metadata path as replacement authority or Worker JSON.
Explicit qualified selection supports nonconventional layouts without relying
on recognition markers. No metadata-file contents infer or expand a root.

An Explorer directory can provide its opaque Root/Entry/generation instead of
the first chooser. Native code resolves it and revalidates the live generation
and root identity after metadata selection. A Workspace Root itself need not
have a fabricated Entry: the native root chooser can authorize it directly.
Directory Opens stay fresh until exact metadata/revision identity can justify
focus reuse; existing file reuse remains. Open Latest reuses the retained
native tuple with a fresh source acquisition, not another metadata choice.

Cancel is Window-owned and fences pending source acquisition. Native state
has at most 64 active selections, 64 unconsumed early cancellations and 64
recent completed IDs. A cancellation received before the first native
invocation remains fenced until consumed or owner retirement. An unrecordable
early cancellation latches refusal of unmatched new selections process-wide;
freeing slots or retiring one Window cannot clear it. Full Host shutdown resets
it only after all Workbenches have been fenced. A refusal explains that the
application must restart to reset this state.

The same guard covers chooser, direct Workspace, Open Latest and published
output source acquisition. Each OpenRequestId names one native invocation and is never reused. The bounded
completed history is recent duplicate detection, not permanent anti-replay;
reuse after eviction is outside this interface contract. Owner retirement
clears its entries and prevents later acquisition. Cancellation may dispose
an accepted source only before dispatch preparation. Once a prepared sequence or Job exists, ordinary
Job cancellation/drain retains authority ownership. Late or malformed replies
must not leave an undispatched source installed. Native helpers own this
lifecycle; the shell facade does not grow format-specific routing.

Make common Document `fileSize` and `modifiedAt` optional omitted output facts.
Known file values retain their existing JSON representation, including zero;
unknown or inapplicable facts are absent, never null or fabricated zero. The
shared File/Run tooltip omits absent facts. Tables report separately labelled,
provenance-bearing metadata/data facts in their Documents. Session opening
time is a required publication fact independent of source modification time.
All wire changes originate in Rust and regenerate schemas and validators.

Rebuild paired Host and Worker with the changed declaration and description
contract. Exact build-identity admission is the compatibility mechanism;
protocol v3 remains unchanged and there is no mixed-version negotiation.

## Consequences

Generic prerequisites can be tested with synthetic declarations without
shipping a placeholder format. No Delta/Iceberg support is implied until its
adapter, bounded semantics and native acceptance land. ADR-0189 separately
owns confined source-root access. Marker observations do not replace positive
and negative table metadata witnesses, Snapshot/Version identity or revision
checks. Existing real file recordings need no edit when their facts serialize
identically. Native chooser and lifecycle checks remain required; browser
presentation tests cannot establish source authority.
