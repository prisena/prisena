# ADR-0057: Page structure before recognizing targets

- **Status:** Accepted; implementation complete, release acceptance pending
- **Date:** 2026-08-20
- **Decision owners:** Repository owner and prototype maintainers
- **Preserves:** one Root per Window, opaque Root/Entry/Cursor references,
  discovery-only Root ownership, contained remote access, and authoritative
  Open-time validation
- **Research:**
  [async paged navigation and candidate probing](../research/async-paged-navigation-and-candidate-probing.md)

## Context

The existing Explorer exposes an inline **Load more** action, but local listing
scans, Paimon-checks, filters, and sorts the complete bounded directory before
returning page one. Remote listing uses a real service continuation yet filters
ordinary objects and can serialize Paimon recognition before child listing.
The renderer recursively mounts every retained descendant, and the current
Entry kind conflates structural disclosure with candidate recognition.

Keeping those concerns together makes time to first page depend on the slowest
format check, hides retryable recognition failure as an ordinary directory, and
cannot represent the requested checking state. Existing Cursor consumption and
same-parent refresh also lack a transactional single-flight/epoch contract,
which can let an older completion invalidate Entry identities already shown by
the renderer.

## Decision

Deepen the native **Workspace discovery Module** behind its existing
Root/Entry/Cursor seam. It owns two independent pipelines:

1. structural enumeration returns one bounded **Directory Page** immediately,
   without Parquet or Paimon format I/O; and
2. a Root-owned bounded coordinator refines each retained Entry's independent
   **Entry Recognition** from `checking` to `candidate`, `notTarget`, or typed
   `unavailable`.

`structuralKind` is only `directory | file`; directories remain disclosable in
every recognition state. A candidate is a discovery hint, not validation or
Session evidence. Activation still crosses the authoritative Open Attempt and
re-observes the exact local stamp or remote Object Revision under the existing
budget and capability rules.

Each directory owns a listing epoch and at most one first/append/refresh
request. A Discovery Cursor is transactional: it becomes in-flight for one
request, is consumed only after a committed successful append, and is re-armed
after a retryable failure. Refresh, Root generation replacement, Root removal,
Window close, and remote revocation cancel work and reject every late result by
exact Window/Root/generation/epoch/Entry/attempt/source binding.

Local enumeration retains a bounded live iterator and publishes stable source
order without promising global lexical order across pages. Global sorting
would require a complete name scan or a separate directory index and would
defeat this decision's time-to-first-page goal. S3 keeps its native opaque
`ListObjectsV2` continuation and contained transport; no token or object
identity crosses IPC.

Every structural row enters recognition. The default file policy preserves
the accepted `.parquet`/`.pq` candidate scope: other file names become
`notTarget` asynchronously without source I/O, suffix candidates receive a
bounded Parquet signature probe, and directories receive a bounded Paimon
probe. Extensionless Parquet discovery requires a later explicit policy and
request-amplification budget.

Recognition updates are committed to the native registry, then delivered as
ordered, replayable, coalesced Window-bound batches. V1 uses a bounded pull
adapter after each structural page; a later Channel adapter may replace that
delivery mechanism without moving probe ownership into the WebView. The
Explorer will flatten the expanded tree and window that presentation sequence;
**Load more** is a typed focusable action row, never a fake Entry. Recognition
changes preserve stable row identity, position, height, disclosure, selection,
and scroll anchor.

## Implementation status

Implemented in the current working tree: transactional single-flight Cursors,
listing epochs, retryable remote Cursor re-arming, live local `ReadDir` pages,
all-object remote structural pages, independent serialized recognition state,
bounded four-way native recognition batches, reducer admission, checking /
unavailable Explorer presentation, and a flattened fixed-height Explorer row
projection with viewport overscan and one pinned roving-focus row. The explicit
Load-more and Retry rows participate in the same keyboard sequence without
becoming Entries.

The implementation passes 539 frontend tests across 53 files, the production
frontend build, 308 locked Rust workspace tests with three explicit external
tests ignored, rustfmt, and workspace all-target Clippy with warnings denied. A
local Browser Mock check observed three checking rows before recognition, one
explicit Load-more row, one checking row after append, terminal refinement,
one roving tab stop, End-key focus on the final Entry, bounded mounted rows, and
no console error. The separate app-icon test remains blocked by this host's
unavailable CoreSimulatorService/`actool`, and native large-directory, Silo,
multi-Window drain, required-size Browser matrix, and WKWebView acceptance are
still release gates; this status is not release acceptance.

## Consequences

Listing latency becomes independent of format-recognition latency, and
background probes cannot consume all foreground listing/Open/Query capacity.
The native Module remains the sole owner of retention and truncation policy;
the renderer does not impose a second lower Entry cap. Probe bytes, revisions,
paths, keys, provider errors, and service continuations remain native-only.

Tests exercise the same public Workspace interfaces as callers: deterministic
local and injected remote pages, Cursor retry/single-flight, stale-completion
admission, bounded recognition, reducer delta refinement, virtualized Explorer
interaction, Silo compatibility, and native multi-Window drain. Browser Mock
evidence remains presentation-only and cannot replace native/Silo acceptance.

## Rejected alternatives

- full directory scan and global sort before page one;
- format checks inside the listing loop;
- one unbounded asynchronous task or one IPC event per Entry;
- recognition in the WebView or a second S3 signer/storage stack;
- treating a candidate as proof that Open will succeed;
- automatic infinite scroll instead of explicit **Load more**; and
- reordering or removing visible rows as recognition completes.
