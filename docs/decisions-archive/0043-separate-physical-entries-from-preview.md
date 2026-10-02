# ADR-0043: Separate Physical entries from Preview

> [!WARNING]
> **Partly superseded by [ADR-0160](0160-read-a-pages-detail-when-it-opens.md) on 2026-09-30:** selecting a physical Page now starts its bounded Page Detail read, on its own for a local source and on the page's Read for a remote one. The Physical entries Tool stays. The change lands in two stages. The body below is preserved verbatim.

- **Status:** Accepted and implemented; 435 frontend tests with 2,457
  assertions, 71 locked Rust workspace tests, the production build, rustfmt,
  workspace all-target Clippy with warnings denied, and focused Browser Mock
  verification passed on 2026-08-12. The complete required-size light/dark
  four-Panel-Alignment matrix and native WKWebView acceptance remain pending.
- **Date:** 2026-08-12
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0040's five-View closed set and File-context
  availability; ADR-0042's eager Page Detail load and nested Physical entries
  mode inside Preview
- **Preserves:** The presentation-only Tool Dock boundary; the File Tab's one
  replaceable logical-row Preview slot; the bounded Page Detail operation and
  its Page-route-local evidence ownership; structural-ordinal addressing;
  Revision and File Reference checks; Run-Tab-only Run Result

## Context

ADR-0042 removed the redundant local Overview/Page Detail tabs, but then placed
logical **Data rows** and decoded **Physical entries** behind another mode row
inside the Preview Tool View. That presentation still makes one View identity
cover two different evidence objects and produces two levels of tabs in the
Bottom Panel.

The two objects do not share a lifecycle. Preview is the File Tab's one
replaceable logical-row window and may exist at every admitted Parquet
structure scope. Physical entries are bounded Page Detail evidence for one
exact physical Page and disappear when that Page is no longer the active
Route. Treating the latter as a Preview mode obscures both ownership and load
cost.

The Page Overview also exposes a small on-disk payload prefix. A raw hex string
is technically accurate but difficult to inspect. The retained prefix is
already bounded to 64 bytes, so a useful read-only byte presentation does not
require a new native operation. Reading an entire Page would be a materially
different interface and security decision.

## Decision

### Admit a sixth fixed Tool View

The closed product set becomes:

1. **Workspace Explorer**;
2. **active-Tab Outline**;
3. **Evidence**;
4. **Preview**;
5. **Physical entries**; and
6. **Run Result**.

This remains a fixed product set, not an extension registry. Reset stores
Explorer in Primary Sidebar, Outline in Secondary Sidebar, and Evidence,
Preview, Physical entries, and Run Result in Bottom Panel order.

Contextual availability is precise:

- an active File Tab admits **Evidence** and **Preview**;
- the same File Tab additionally admits **Physical entries** only while its
  active typed Route addresses one exact physical Parquet Page, including a
  Parquet-backed Paimon data file reached through a walk-minted File Reference;
- an active Run Tab admits only **Run Result**; and
- no active Tab admits no contextual Tool View.

Physical entries is not automatically focused. Selecting a physical Page does
not start Page Detail I/O. The first explicit activation of Physical entries
starts the existing bounded Page Detail request for that Page and renders its
loading state in that View. Request identity and structural subject guards
continue to reject stale completion. Revisiting a Page may reuse only matching
already-retained Page Detail evidence; it may never display evidence retained
for another Session, Revision, File Reference, Row Group, Column Chunk, or Page
ordinal.

Navigating away removes Physical entries from the effective availability set
without changing remembered Tool placement. It does not clear or replace the
File Tab's logical Preview slot. The Preview View has no Data rows/Physical
entries mode row: it projects Preview only, while Physical entries projects
Page Detail's decoded positions only.

### Share one ephemeral metadata-rail presentation preference

Preview and Physical entries use one shared presentation preference for the
metadata rail's visibility and requested width. The rail is visible by default.
Hiding it expands the main evidence surface, while an always-reachable Tool
action restores it. Pointer and keyboard resizing update the same preference,
so moving between the two Views does not make the rail jump between unrelated
widths.

This preference belongs to the current application session's presentation
adapter. It is not File Tab, Preview, Page Detail, Workspace reducer, Tool Dock
Layout, native Session, or evidence state, and it is not persisted across
application restarts. Run Result retains its own presentation behavior and
does not participate in this shared preference.

### Add a local read-only binary sample viewer

The Page Overview's existing 64-byte on-disk payload prefix may open a local
read-only binary sample viewer. It presents:

- Page-payload-relative sample offsets;
- 16-byte hexadecimal rows with a parallel ASCII rendering;
- a selected byte in hexadecimal, decimal, and eight-bit binary forms; and
- explicit representation labels, including **stored payload**, **Hex +
  ASCII**, the retained-byte count, and the declared compression codec when
  applicable.

The viewer transforms the already-retained bounded sample only. It adds no
native command, arbitrary read, Route, history item, File Tab, Tool View,
Preview, Query, Run, or Plan. Its offset is relative to the retained Page
payload sample and must never be labelled or accepted as a file offset.

### Clarify shared encoded-value provenance

Physical entries explains stream provenance once at the table level rather
than repeating the ambiguous phrase **Shared value stream** in every row. The
presentation separates definition/repetition-level streams from the encoded
value stream, names each encoding, and shows whether a decoded position
consumes one physical value. Rows with no physical value remain explicit and
must not receive an invented encoded byte span or file offset.

### Defer complete-Page byte reading behind a bounded cursor interface

A complete-Page viewer is not part of this decision. If later accepted, the
native interface must identify the owning Session, optional walk-minted File
Reference subject, and Row Group, Column Chunk, and physical Page ordinals. It
must return a bounded byte window plus an opaque process-local continuation
cursor. The WebView may submit that identity and opaque cursor only; it may
never submit a path, file offset, byte offset, or byte range.

Response size, aggregate Page budget, cursor lifetime, codec/stored-byte modes,
cache ownership, and unavailable behavior require a separate recorded
decision, threat review, native tests, and payload-budget acceptance before
implementation.

## Consequences

The Bottom Panel gains one fixed View identity and Tool Dock pure transitions,
reset order, contextual filtering, movement, accessibility, and responsive
tests must cover six Views. A physical Page now has three honest File-context
Tools—Evidence, optional logical Preview, and lazy Physical entries—without a
second tab layer or shared evidence state.

Page navigation becomes cheaper than ADR-0042's eager policy because Page
Detail I/O starts only after explicit Physical entries activation. The Page
Overview may show inexpensive Page inventory immediately and may enrich itself
from already-loaded matching Page Detail evidence, but it must not trigger that
load merely by rendering.

The binary viewer improves the legibility of evidence already retained within
the current 64-byte contract. It deliberately does not imply complete Page
coverage. A future complete-Page viewer remains possible behind a deeper
bounded native module rather than leaking file-addressing mechanics into the
WebView.

## Revisit conditions

Revisit the sixth fixed View only if measured use shows that decoded physical
positions need an Editor-local workflow, a separately movable placement, or a
different lifecycle from the current physical Page. Preserve explicit loading
and structural subject identity; do not fold the evidence back into logical
Preview merely to reduce the visible View count.

Revisit the shared metadata-rail preference when Prisena adopts a versioned
settings-restoration contract or when Preview and Physical entries demonstrate
materially different measured width needs. Until then, keep the preference
ephemeral and presentation-only.

Revisit binary inspection when the bounded retained prefix no longer answers a
specific inspection task. A complete-Page design must first define aggregate
byte and cursor budgets, cursor expiry, stored-versus-decoded modes, native
cache ownership, unavailable behavior, and a threat review while preserving
structural addressing and forbidding caller-selected paths or byte ranges.

## Rejected alternatives

- **Keep Physical entries as a second-level mode inside Preview.** Rejected
  because it retains the two-level tab hierarchy and one public View identity
  for two evidence lifecycles.
- **Auto-load Page Detail whenever a physical Page Route is selected.**
  Rejected because users explicitly chose an activation-gated cost and Page
  inventory does not require decoded positions.
- **Store Physical entries in the File Tab's Preview slot.** Rejected because
  decoded physical positions are not logical rows and must not replace an open
  Preview.
- **Persist metadata-rail visibility or width.** Rejected for this slice
  because no versioned settings-restoration contract exists.
- **Pass a file offset or arbitrary range from the WebView to build a complete
  hex viewer now.** Rejected because it breaks structural addressing and
  widens native file access without a bounded cursor and security decision.
- **Adopt a hex-editor framework for the 64-byte sample.** Rejected for this
  slice because the retained evidence is tiny, read-only, and already bounded;
  a framework would add a wider interaction/dependency surface without adding
  evidence.

## References

- [ADR-0034: Adopt a presentation-only Tool Dock Layout](0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0040: Split Preview and Run Result into contextual Tool Views](0040-split-preview-and-run-result-tool-views.md)
- [ADR-0041: Add bounded Parquet Page Detail evidence](0041-add-bounded-parquet-page-detail-evidence.md)
- [ADR-0042: Project Page Detail through Overview and Preview](0042-project-page-detail-through-overview-and-preview.md)
- [Local Acceptance](../LOCAL_ACCEPTANCE.md)
