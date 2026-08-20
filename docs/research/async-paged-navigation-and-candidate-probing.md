# Async paged navigation and candidate probing

- **Status:** Research and recommended direction; non-normative
- **Date:** 2026-08-20
- **Scope:** Local-directory and S3-compatible Workspace Roots
- **Question:** How should Prisena show each newly discovered path immediately,
  append bounded pages through an explicit **Load more** action, and recognize
  every returned row asynchronously while preserving Window, Root, Entry,
  Cursor, capability, and revision invariants?

## Recommendation in one sentence

Deepen the existing native **Workspace discovery module** into two independent
pipelines behind one small interface: a paged structural enumerator that
returns every immediate row without format I/O, and a Root-owned bounded probe
coordinator that refines the same opaque Entry identities from `checking` to a
format candidate, `notTarget`, or typed `unavailable` recognition through
ordered, batched deltas.

This is an extension of the existing Root/Entry/Cursor seam, not a new storage
abstraction. Local and S3 remain its two real **Adapters**. A candidate result
is a discovery hint only; a successful Open still creates a revision-bound
Inspection Session through the existing Session seam.

## Current state and the gap

Prisena already has several pieces of the desired interaction:

- one native Window owns zero or one local or object-store Workspace Root;
- the WebView uses only opaque Root, Entry, and Cursor references;
- pages default to 100 and are capped at 500;
- the reducer appends a cursor page, removes duplicate Entry identities, keeps
  earlier rows while the append request is loading, and rejects mismatched
  request completions; and
- the Explorer already renders an inline **Load more** control.

The public model currently folds structural kind and format classification into
one `WorkspaceEntryKind` union (`directory`, `paimonTableCandidate`, or
`parquetCandidate`) in [`src/types.ts`](../../src/types.ts#L1028-L1079). That
shape cannot represent an ordinary file, a discovered row whose probe is still
pending, or a probe failure distinct from “not a target.”

The native implementation also performs too much work before publishing the
first local page. [`scan_directory`](../../crates/prisena-core/src/workspace_root.rs#L1375-L1435)
walks up to 10,000 raw entries, calls the Paimon directory probe inline, filters
out every ordinary file, sorts the complete retained set, and only then pages
the cached result. Consequently, local “paging” currently bounds projection,
not enumeration or time to first page.

The S3 Adapter already uses bounded `ListObjectsV2` continuation pages, but its
native parser drops every object whose name is not `.parquet` or `.pq` before
the page reaches the Workspace
([`object_key_to_remote_entry`](../../crates/prisena-core/src/remote_access.rs#L7332-L7358)).
Listing a remote child directory first performs a synchronous Paimon check and
only then starts `ListObjectsV2`
([`list_workspace_entries_inner`](../../crates/prisena-core/src/workspace_root.rs#L460-L746));
activation can repeat candidate promotion. Remote discovery therefore couples
recognition latency to listing latency and still cannot show all returned
paths immediately with per-row checking state.

Finally, the frontend collection state has one `loading | loaded | error`
axis. An append failure changes the whole collection to `error` even though its
previous rows remain retained
([`workspaceRootReducer.ts`](../../src/workbench/workspaceRootReducer.ts#L136-L304)).
The desired interaction needs separate first-page, append, and refresh states.
The reducer also clears continuation at 500 retained rows per collection or
2,000 per Root, below the native 5,000/20,000 bounds
([source](../../src/workbench/workspaceRootReducer.ts#L17-L18)). A complete
contract needs one native-owned versioned retention decision and an explicit
`truncated` projection, not two independent limits that silently stop **Load
more** at different points.

Remote child recognition currently folds every Paimon probe error into
`false` before listing the directory. Authentication, timeout, and source
failure can therefore become a persistent “ordinary directory” result in the
current generation instead of visible, retryable evidence. The asynchronous
recognition model must preserve `unavailable` separately from `notTarget`.

There are two native concurrency gaps as well. A continuation is removed from
the Cursor map before its asynchronous request succeeds, so a transient error
cannot safely re-arm it; and two concurrent cursorless requests for the same
remote parent can each replace the directory listing, making the first
response's newly allocated Entry identities stale after it has been returned
([`list_workspace_entries_inner`](../../crates/prisena-core/src/workspace_root.rs#L460-L746)).
A listing epoch and transactional Cursor lifecycle are therefore correctness
requirements, not only performance refinements.

The Explorer recursively renders every retained Entry with `entries.map`
([`WorkspaceExplorer.tsx`](../../src/components/WorkspaceExplorer.tsx#L343-L440)).
It is not virtualized. Native paging alone cannot provide complete high-volume
navigation when expanded collections can retain thousands of rows; rendering
must also flatten only the visible tree and window that flattened sequence.

## Primary-source findings

### What to copy from VS Code, and what not to copy

VS Code's own tree design treats a file explorer as lazily discovered data:
the top level is rendered first, expansion resolves one folder's children by
I/O, and the tree owns conflicting refresh handling and a slow-operation
indicator. That is the useful behavior to copy. See the first-party
[Lists and Trees design note](https://github.com/microsoft/vscode/wiki/Lists-And-Trees#data-tree).

The current Code-OSS `IAsyncDataSource` interface has `hasChildren` and an
asynchronous `getChildren`, while `AsyncDataTree` retains per-node `stale`,
`slow`, and refresh state. Its renderer changes the twistie to
`treeItemLoading` after 800 ms for a slow node; it coalesces concurrent refresh
requests, loads stale children on expansion, and cancels refresh wrappers when
the input changes. See the fixed Code-OSS revision's
[`IAsyncDataSource`](https://github.com/microsoft/vscode/blob/eb5099f01f90ef03429a6681eb429500e5748af9/src/vs/base/browser/ui/tree/tree.ts#L192-L200),
[`AsyncDataTree` state and loading twistie](https://github.com/microsoft/vscode/blob/eb5099f01f90ef03429a6681eb429500e5748af9/src/vs/base/browser/ui/tree/asyncDataTree.ts#L27-L113),
and
[`setInput`/refresh cancellation](https://github.com/microsoft/vscode/blob/eb5099f01f90ef03429a6681eb429500e5748af9/src/vs/base/browser/ui/tree/asyncDataTree.ts#L719-L759).
Its data source still returns one iterable and the implementation materializes
that iterable; it is not a continuation protocol
([source](https://github.com/microsoft/vscode/blob/eb5099f01f90ef03429a6681eb429500e5748af9/src/vs/base/browser/ui/tree/asyncDataTree.ts#L1115-L1125)).

The stable extension `TreeDataProvider` reinforces two relevant facts:

1. `getChildren` is called for the root or one expandable element, so lazy
   directory expansion is the natural unit; and
2. `onDidChangeTreeData` updates an already-present element or subtree.

See the official
[Tree View guide](https://code.visualstudio.com/api/extension-guides/tree-view#tree-data-provider)
and
[`TreeDataProvider` reference](https://code.visualstudio.com/api/references/vscode-api#TreeDataProvider).

However, VS Code's `resolveTreeItem` is the wrong model for Prisena's format
probe. The official interface says it is called after a row is already shown,
only undefined properties may be filled, it is called at most once, it must not
fire `onDidChangeTreeData`, and it cannot change presentation such as label or
description. A checking icon that later becomes a Parquet/Paimon/generic icon
is presentation state and therefore needs an ordinary row-state update, not a
`resolveTreeItem` analogue
([fixed interface definition](https://github.com/microsoft/vscode/blob/eb5099f01f90ef03429a6681eb429500e5748af9/src/vscode-dts/vscode.d.ts#L12233-L12291)).

Neither the stable `TreeDataProvider.getChildren` nor Code-OSS
`IAsyncDataSource.getChildren` has a continuation parameter; each returns an
array/iterable of children. Therefore **Load more** is Prisena-owned product
behavior, not an undocumented VS Code facility. It should be a real terminal
row/control backed by Prisena's opaque Cursor, not a claim that Code-OSS itself
pages Explorer children.

### Local filesystem enumeration is blocking and not globally ordered

Tokio documents that ordinary filesystem operations are blocking on most
platforms and `tokio::fs` runs them on the blocking pool. It recommends
batching filesystem work into fewer blocking calls, while also warning that
`spawn_blocking` work cannot normally be aborted after it starts. See the
official [`tokio::fs` module](https://docs.rs/tokio/1.53.1/tokio/fs/index.html),
[`spawn_blocking`](https://docs.rs/tokio/1.53.1/tokio/task/fn.spawn_blocking.html),
and Tokio's general
[task cancellation notes](https://docs.rs/tokio/1.53.1/tokio/task/index.html#cancellation).

`tokio::fs::ReadDir::next_entry` is cancellation-safe, which makes it a useful
primitive for an incrementally advanced local continuation
([official docs](https://docs.rs/tokio/1.53.1/tokio/fs/struct.ReadDir.html#method.next_entry)).
The standard library also explicitly states that `read_dir` ordering is
platform/filesystem dependent and can change between calls; reproducible
ordering requires collecting and sorting the entire directory
([official docs](https://doc.rust-lang.org/std/fs/fn.read_dir.html)).

This creates an unavoidable product tradeoff: Prisena cannot simultaneously
promise “do not scan the whole directory before page one” and “all pages are
globally lexically sorted” on an arbitrary local filesystem. The recommended
contract is stable append order within one live cursor chain, with no global
sort guarantee. Rows already shown never jump when another page is appended.

### S3 pagination is native, opaque, and not a directory snapshot

AWS `ListObjectsV2` accepts `prefix`, `delimiter`, `max-keys`, and an opaque
continuation token. The token is explicitly obfuscated and is not a key; a
response can contain fewer than `max-keys`; each rolled-up `CommonPrefixes`
entry counts once against the limit; and `IsTruncated` plus
`NextContinuationToken`, not response length, determines whether another
service page exists. See the official
[`ListObjectsV2` API](https://docs.aws.amazon.com/AmazonS3/latest/API/API_ListObjectsV2.html).

General-purpose AWS buckets return keys lexicographically, whereas directory
buckets do not. An S3-compatible endpoint may have still different behavior.
Prisena should therefore preserve source-chain order and deduplicate appended
rows, but must not make global ordering part of the Interface. See AWS's
[directory-bucket performance guidance](https://docs.aws.amazon.com/AmazonS3/latest/userguide/s3-express-optimizing-performance-design-patterns.html).

The API defines a continuation position, not a multi-request snapshot or
revision identifier. It is therefore an inference, not an AWS guarantee, that
a mutable bucket can change between two pages. A Workspace listing remains
live discovery, never Session evidence. Root refresh starts a new generation;
Load more only continues the current discovery chain.

### Format probing must remain bounded and non-authoritative

The Apache Parquet format places `PAR1` at both the start and end of an
ordinary file and stores the little-endian footer length immediately before
the final magic. For a `.parquet` or `.pq` name, a cheap preliminary probe can
therefore reject a false candidate with one size observation and two tiny
reads; it need not download or decode the full file
([fixed Apache Parquet format](https://github.com/apache/parquet-format/blob/24102ed5c56e51b610a4897e5f79e76e43732d1d/README.md#L92-L115)).
Actual Open must still decode the footer and apply Prisena's complete Open
policy; matching magic bytes are not proof that the file is valid.

The accepted product scope names `.parquet` and `.pq` candidates. Therefore
every structural file row enters the asynchronous recognition lifecycle, but
a file without either suffix reaches `notTarget` without source I/O. Only a
suffix candidate receives the bounded magic probe. Extensionless magic
discovery would multiply ordinary S3 rows into extra metadata/range requests;
it is an optional future policy requiring explicit product approval,
measurement, and a separate versioned budget, not this recommendation.

Apache Paimon's official file-layout walkthrough shows a table schema at
`schema/schema-0`, while its Snapshot specification explains that hint files
can be inaccurate and a reader may need to inspect snapshot files to find the
true latest snapshot. See
[Understand Files](https://paimon.apache.org/docs/master/learn-paimon/understand-files/)
and the
[Snapshot specification](https://paimon.apache.org/docs/master/concepts/spec/snapshot/).
Validating bounded `schema-0` JSON is therefore a useful table-type hint, but
not proof that Prisena can successfully open the latest snapshot.

For an S3 suffix candidate, `HeadObject` returns size plus Version ID and/or ETag without an object
body. `GetObject` supports a single byte range, a `versionId`, and `If-Match`;
an ETag mismatch returns `412`. See the official
[`HeadObject`](https://docs.aws.amazon.com/AmazonS3/latest/API/API_HeadObject.html)
and
[`GetObject`](https://docs.aws.amazon.com/AmazonS3/latest/API/API_GetObject.html)
references. Prisena must still perform these operations only through
`prisena-core::remote_access`: first bind the exact observation, then issue
version-qualified or ETag-conditioned ranges, then admit the late completion.
An ETag remains an opaque version observation, not a digest.

### Ordered batched IPC is preferable to per-row global events

Tauri documents async commands as work executed on a separate async task. It
also documents Channels as fast, ordered streaming, while warning that the
global event system evaluates JavaScript and is not suitable for large amounts
of data. See Tauri's official
[command guide](https://v2.tauri.app/develop/calling-rust/#async-commands) and
[Channel guidance](https://v2.tauri.app/develop/calling-frontend/#channels).

That supports one Window-bound Channel carrying coalesced Entry deltas. It
does not justify putting scheduling in `src-tauri`: the native command façade
should only derive the caller's Window-owned Workbench and adapt the core
update stream to Tauri's Channel. The Workspace discovery module remains the
owner of state, ordering, cancellation, and admission.

### Tokio primitives support bounded workers, not one task per row

Tokio's `Semaphore` is fair and is explicitly intended to bound open files or
outgoing requests. Its docs also warn that a large `acquire_many` at the front
of the fair queue can block smaller acquisitions
([official docs](https://docs.rs/tokio/1.53.1/tokio/sync/struct.Semaphore.html)).
Probe workers should acquire one job permit each; they should not represent
weighted byte budgets with a shared `acquire_many` queue that can head-of-line
block foreground work.

`CancellationToken.child_token` propagates parent cancellation down without
letting a child cancel its parent. Cancellation itself is not atomic across
all child nodes, so cancellation must be paired with a final state-admission
check
([official docs](https://docs.rs/tokio-util/0.7.19/tokio_util/sync/struct.CancellationToken.html)).

`JoinSet::shutdown` aborts every task and waits until the set is empty; Tokio's
shutdown guidance separately emphasizes all three phases: signal, ask work to
stop, and wait for it to finish. See
[`JoinSet`](https://docs.rs/tokio/1.53.1/tokio/task/struct.JoinSet.html#method.shutdown)
and
[Graceful Shutdown](https://tokio.rs/tokio/topics/shutdown).
Because a started `spawn_blocking` closure cannot be aborted, local blocking
batches must be small and every result must pass stale-completion validation
before it can be committed.

## Recommended domain and interface model

### Separate structure from recognition

Replace the overloaded Entry kind conceptually with two orthogonal axes:

```text
Workspace Entry
├── structuralKind: directory | file
└── recognition
    ├── checking
    ├── candidate(targetKind: parquet | paimon)
    ├── notTarget
    └── unavailable(safeCode, retryable)
```

`candidate` deliberately does not say `valid`, `verified`, or `openable`.
Parquet magic and Paimon `schema-0` are bounded recognition hints. The Open
Attempt remains authoritative and can reject corrupt metadata, unsupported
features, a Paimon table with no committed snapshot, containment drift, or a
changed remote Object Revision.

Native implementation may distinguish `queued` and `running` for scheduling,
but both project as `checking`; that keeps the shell Interface small and
matches the requested icon behavior.

Directories remain expandable in every recognition state. Once a directory becomes
a Paimon candidate, the same Entry identity gains a separate label activation
for opening the table while retaining its disclosure control. Ordinary files
are not activatable until they are a Parquet candidate. `notTarget` uses a
generic file/folder icon. `unavailable` uses a warning decoration and an inline
retry action; it is not silently treated as `notTarget`.

### Recommended Entry state machine

```text
                page committed
     absent ─────────────────────► checking
                                      │
                       ┌──────────────┼──────────────┐
                       │              │              │
                       ▼              ▼              ▼
             candidate(kind)     notTarget    unavailable(code)
                       ▲                             │
                       └──────── explicit retry ────┘

Any state ── parent refresh / Root generation change ──► removed
Any in-flight completion ── stale admission ───────────► discarded
```

Do not render cancellation as a terminal row state when the Entry or
generation has gone away. Cancellation is lifecycle, not user evidence. If a
still-current low-priority probe is paused, it returns to the native queue and
continues to project as `checking`.

### Recommended collection state machine

Initial load, append, and refresh must be independent:

```text
unloaded
  ├─ load ─► loadingFirst ─► ready(items, cursor)
  │                           └─ loadMore ─► appending(items, cursor)
  │                                           ├─ success: append, new cursor
  │                                           └─ failure: keep items + cursor
  └─ failure ─► failedFirst

ready ── refresh ─► refreshing(old rows disabled) ─► ready(new generation)
```

Rules:

- at most one first/append/refresh request is in flight per collection;
- **Load more** is inline at the collection tail and disabled only while its
  own append is in flight;
- append never clears, reorders, or replaces already admitted rows;
- an append error retains both rows and the retryable opaque Cursor;
- a successful append consumes the old Cursor and publishes a new one;
- a stale/expired Cursor retains rows but offers **Refresh folder**, not a
  destructive automatic restart; and
- hitting the retained-entry cap is a terminal `truncated` warning with no
  next Cursor.

Before releasing the registry lock, a cursorless request allocates a new
per-parent `listingEpoch` and claims the collection's native single-flight
slot. The frontend also suppresses duplicates, but native single-flight is the
authority. A completion may allocate/publish Entry identities only if that
exact epoch still owns the parent; this closes the concurrent-first-page race.

The native Cursor should be transactional rather than removed before I/O:
`Ready(nativeContinuation) -> InFlight(requestId) -> Consumed` on committed
success, or `InFlight -> Ready(rearmed nativeContinuation)` on a retryable
failure. A simultaneous second use fails with a safe `cursorBusy` code. A
terminal protocol failure may consume it only when the frozen policy says the
continuation cannot be retried. Raw filesystem iterator state and S3
continuation tokens remain native-only and redacted. Every Cursor binds the
same `listingEpoch`; Refresh invalidates the epoch, its Entries, and all of its
Cursors atomically.

### Small external interface, deep native implementation

The Workspace discovery **Module** should expose only behavior callers need:

1. list or continue one bounded page for a Root and optional parent Entry;
2. subscribe to one caller-Window's ordered Root update stream; and
3. cancel/close through the existing Root lifecycle.

The page contains safe structural rows, opaque identities, generation,
collection epoch, next opaque Cursor, and truncation. The update stream carries
only batches such as:

```text
reset(rootId, generation, sequence, retained recognition states)
changed(rootId, generation, sequence, [{ entryId, recognition }...])
```

It must not carry local paths beyond existing display projections, S3 bucket
or object keys, endpoint, credential material, service continuation tokens,
Version IDs, ETags, ranges, or provider errors.

One subscription is owned by the caller's Window Workbench. Registration
emits a bounded `reset` of current retained states before incremental batches,
so a renderer reload or a probe that completed before subscription cannot lose
the terminal state. Sequence gaps force resubscription/reset; the frontend
never guesses.

The Tauri **Adapter** maps this stream to one ordered Channel. The browser mock
is the second Adapter at the frontend/native seam and supplies deterministic
deltas for reducer and presentation tests. It remains visual-development
evidence, not native acceptance.

Do not expose an external `CandidateProber` interface merely for tests. The
format-specific probes are internal seams of the Workspace discovery Module:
`prisena-core` composes the existing Parquet and Paimon Modules, and injected
local/S3 test doubles exercise the same outer Interface.

## Pagination implementation

### Local Adapter

For each incomplete directory listing, retain a native continuation over a
`ReadDir`-like iterator. Advance only enough raw entries to return one page or
hit a per-page raw-scan/time budget. Return ordinary files and directories;
skip symlinks under the existing policy, but do not probe formats in the
enumeration loop.

The continuation must be bound to:

- Window-owned Workbench;
- Root ID and Root generation;
- parent Entry ID and parent collection epoch;
- page limit and listing policy version; and
- a single in-flight request identity.

Global lexical sorting is intentionally absent. Within one page, avoid sorting
if it would imply a misleading cross-page order. Preserve the source chain and
append. Deduplicate by native-only structural identity/path plus Entry
incarnation before allocating a new opaque Entry ID.

An incomplete local continuation owns a filesystem resource, so the existing
1,024 Cursor ceiling cannot also mean 1,024 open directory handles. Add a
smaller Root-owned live-enumerator budget (recommended starting point: 32), a
TTL, and least-recently-used eviction. Eviction makes only that Cursor stale;
it does not remove already returned rows.

Use short bounded filesystem batches. `tokio::fs::ReadDir` is acceptable, or a
short `spawn_blocking` batch may advance a native iterator, but never put a
complete 10,000-entry scan or persistent worker loop in one non-abortable
closure.

### S3 Adapter

Keep the existing contained `ListObjectsV2` Adapter and its signer, endpoint,
retry, lease, budget, response-size, item, token, and prefix validation. Change
only its discovery projection so every immediate `Contents` object becomes a
structural file row and every `CommonPrefixes` item becomes a structural
directory row. Do not extension-filter in the XML parser.

Continue to send `delimiter=/`, exact contained `prefix`, explicit `max-keys`,
and the native-only continuation token. A page with zero rows and a valid next
token is still a successful page. A page shorter than the limit is not
terminal unless the protocol says it is not truncated.

Custom S3 compatibility remains fail-closed: repeated/oversized/missing tokens,
out-of-prefix names, invalid XML, redirects, or inconsistent truncation are
typed protocol failures. Do not add a second AWS SDK or signer.

### Exact mounted-root Paimon target

When the Mounted Root prefix may itself be a Paimon table, create one synthetic
root-target row with a stable opaque Entry identity and `checking` recognition.
Probe `schema/schema-0` through the same coordinator. Do not depend only on
seeing `manifest`, `schema`, and `snapshot` in the first child page; required
prefixes may appear on a later or differently ordered page.

## Probe scheduling and format work

### Root-owned coordinator

Use one Root-owned coordinator with a bounded queue of Entry IDs and a fixed
number of workers. Do not spawn one Tokio task per retained row and make all of
them wait on a semaphore; up to 20,000 retained entries would turn a discovery
bound into a task-allocation spike.

Recommended priorities:

1. a visible row the user explicitly activates or retries;
2. rows in the newest visible page of an expanded collection;
3. other visible loaded rows; and
4. loaded rows in collapsed/offscreen collections.

Every retained row eventually reaches terminal recognition while its Root
generation remains live. Collapse may lower priority but must not permanently
cancel the requirement. Root refresh/removal, Window close, Entry removal,
collection refresh, and Access Lease revocation are hard cancellation.

Use one-permit jobs. Keep foreground Open, Query, and listing outside the
background probe queue. For remote probes, introduce a discovery-probe purpose
inside `remote_access` with its own frozen aggregate request/deadline/byte
limits; it must still use the same Connection-level and process-level
admission, signer, transport, cache policy, lease, and revision guards.

### Local probes

- **file without `.parquet`/`.pq`:** complete asynchronously as `notTarget`
  without opening or reading the source;
- **suffix candidate:** inspect bounded beginning/tail bytes and size for the
  Parquet file shape;
- **directory:** inspect bounded `schema/schema-0`, require an ordinary file,
  reject symlinks, cap bytes before JSON parsing, and validate the required
  schema shape; and
- **all results:** recheck Entry/root/collection admission after the blocking
  work returns. A probe result is never an authorized path introduction.

### Remote probes

- **file without `.parquet`/`.pq`:** complete asynchronously as `notTarget`
  without issuing HEAD, GET, or any other source request;
- **suffix candidate:** `observe` the exact contained object through
  `remote_access`, then read only the small Parquet beginning/tail ranges
  against the bound Object Revision, and perform the final
  late-completion/revision admission;
- **directory:** probe only the exact contained `schema/schema-0` object using
  the existing bounded JSON shape check, under a discovery-probe budget; and
- **all results:** retain no raw Object Revision in IPC. Opening the candidate
  observes again and performs the full Open capture; it never trusts the probe
  cache as Session evidence.

A file may change between listing and probing or between probing and Open.
That is normal live-source behavior. The row becomes
`unavailable(objectChanged, retryable=true)`
if the probe itself cannot keep one revision; a later explicit retry can
classify the current object. Open always revalidates independently.

### Batched update delivery

Commit each terminal recognition state to the native registry first, then enqueue a
safe delta. Coalesce deltas for a short interval or batch ceiling and send one
ordered Channel message. The registry is authoritative if Channel delivery
fails; a later subscription reset reconstructs the current projection.

Recommended starting batch bounds, to be measured rather than treated as
release facts:

- flush after 16 ms or 100 changed Entries, whichever comes first;
- cap one serialized delta at 64 KiB and split larger batches; and
- never send more than one outstanding reset per Root generation.

The frontend reducer applies a delta only when Root ID, generation, Entry ID,
and monotonic sequence are current. It refines the row in place, preserving
children, disclosure, selection, scroll position, open-source dots, and any
unrelated Session/Tab state.

### Flatten and window the visible tree

Replace recursive mounting of every loaded descendant with a pure projection
that flattens only the expanded tree into stable presentation rows. Window that
sequence to the viewport with bounded overscan; collapsed descendants remain
in Workspace state but create no presentation row or DOM node. The windowing
**Implementation** is presentation-only and must not own Root, Entry, Cursor,
recognition, or disclosure state.

The flattened sequence contains real Entry rows plus typed action/status rows.
**Load more** is a focusable action/sentinel row bound to a collection Cursor,
never a fake Entry identity or path. Recognition deltas may change only the
fixed icon/badge slot and accessible state: they must not change row height,
sort position, indentation, or stable row key. Appending anchors scroll to the
same first visible Entry; it never remounts or jumps rows already shown.

Windowing acceptance must preserve roving keyboard navigation across
unmounted rows, restore focus when a focused row leaves/re-enters the window,
publish correct tree level/expanded/selected semantics, and expose **Load
more**, Retry, and unavailable state to keyboard and screen readers. Overscan
is a measured rendering budget, not a reason to prefetch or probe beyond the
retained rows.

## Cancellation and stale-completion admission

Use a hierarchy of child cancellation tokens:

```text
Window lifetime
└── Root lifetime
    └── Root generation
        ├── collection listing/continuation
        └── probe coordinator/workers
```

For a future per-directory refresh, add a collection-epoch child beneath the
generation. Cancelling a collection does not cancel the Root or sibling
collections. A Root refresh cancels the old generation before publishing a new
one. Root removal and Window close cancel the Root.

Every job captures an admission tuple:

```text
(rootId, rootGeneration, parentEntryId, collectionEpoch,
 entryId, probeAttemptId, sourceBinding)
```

For S3, `sourceBinding` is the already-accepted Mounted Root/Connection
Revision/Access Lease capability retained natively by the Root; it is never
re-resolved from current mutable Connection settings.

Admission is two-phase:

1. validate the tuple before starting I/O and observe cancellation/revocation
   around every await; and
2. under the Workspace registry lock, compare the exact tuple again before
   replacing `checking` or emitting a delta.

This final comparison is mandatory even after cancellation because
`CancellationToken.cancel` is not atomic across children and a blocking task
may finish after cancellation. A stale completion performs no state mutation,
emits no delta, and cannot mint or revive an Entry.

Track worker tasks in a Root-owned `JoinSet`. On replacement, invalidate state
first so late admission is impossible, signal cancellation, and drain the old
set. Root removal/Window close should not claim completion until async workers
are drained. Short local blocking batches may finish after the signal, but
their returned values are discarded by the admission tuple.

Access Lease revocation is an additional mandatory signal, not a substitute
for Root cancellation. Every remote request and late completion continues to
cross `remote_access`'s lease authorization, exactly as Open/Preview/Query do.

## Performance and resource budgets

The current 100 default / 500 maximum page size, 5,000 retained entries per
directory, 20,000 per Root, 256 cached directories, and 1,024 opaque Cursors
are sensible starting outer bounds. This research does not silently raise
them. Remove the lower independent renderer limits: the frontend should retain
only pages admitted by the native policy and stop on the native `truncated`
projection, while virtualization bounds mounted DOM work independently of
retained Workspace state.

Add the following measurable budgets:

| Axis | Recommended starting bound | Reason |
| --- | ---: | --- |
| First/append listing per collection | 1 in flight | Cursor order and duplicate-click safety |
| Concurrent collection listings per Root | 4 | Expanded siblings remain responsive without unbounded scans |
| Live local directory enumerators per Root | 32 | Bound file descriptors independently of opaque Cursor count |
| Local probe workers per Root | 4 | Bound filesystem handles/blocking-pool pressure |
| Remote probe workers per stable Connection | 2 | Leave the existing eight Connection HTTP attempt slots available for foreground work |
| Remote probe workers process-wide | 8 | Bound many-Window background traffic |
| Local raw scan per page | max `4 × limit`, capped at 2,000 | Symlink/error skips cannot create an unbounded first page |
| Local blocking batch | max 128 entries or 10 ms of loop work | Bound non-abortable cancellation latency |
| Parquet probe admitted bytes per `.parquet`/`.pq` candidate | 12 bytes plus metadata observation | Start magic plus footer length/end magic; no footer decode; non-suffix rows use zero source bytes |
| Paimon schema probe | at most 1 MiB before JSON parse | Prevent discovery-time metadata amplification |
| Probe delta | 100 Entries or 64 KiB | Avoid per-row IPC and oversized WebView work |
| Delta coalescing | up to 16 ms | Approximately one display frame without delaying visible feedback materially |

The numeric values above are hypotheses for an implementation ticket. Freeze
them in a versioned policy only after fixtures measure local APFS, loopback
S3-compatible, and realistic network cases.

Required performance assertions should be relative to the external source:

- local first page performs no complete-directory scan and returns after at
  most its raw-page budget;
- S3 first page costs exactly one admitted list logical request unless bounded
  retry policy is exercised;
- listing performs zero format reads;
- non-`.parquet`/`.pq` file recognition performs zero source requests and zero
  source bytes;
- task count is `O(worker concurrency)`, not `O(loaded Entries)`;
- memory is `O(retained Entries + bounded cursors + bounded deltas)`;
- background probes cannot occupy every stable-Connection or process HTTP
  attempt slot;
- page append does not remount the list or change existing row identities; and
- rendering a delta batch stays within one 16.7 ms frame on the accepted
  reference fixture at 1280×720.

For network measurements, report client overhead separately from service
latency. Do not adopt an absolute S3 p95 target that a remote endpoint controls.
Useful native counters are rows enumerated, raw entries advanced, pages,
queued/running/terminal probes, probe bytes, probe requests, cancellations,
stale completions discarded, Channel batches, and delta bytes. Expose only
safe aggregates; never log paths, keys, revisions, credentials, or provider
bodies.

## Failure semantics

### Listing failures

| Situation | Required result |
| --- | --- |
| First page fails | Empty inline error for that collection with Retry; sibling collections and open Tabs remain intact |
| Load more fails transiently | Keep all rows and the same Cursor; show inline **Retry load more** |
| Cursor is busy | Ignore/disable the duplicate request in UI; native returns a safe typed conflict if it still arrives |
| Cursor expired/evicted/stale | Keep rows; show **Refresh folder**; never restart invisibly |
| Root/collection changes during list | Discard stale completion; current generation remains unchanged |
| Entry/cache cap reached | Keep admitted rows, clear Cursor, set terminal `truncated` warning |
| Malformed S3 continuation/protocol | Fail that append with a safe protocol code; do not fall back to unbounded or unguarded listing |

### Probe outcomes

| Situation | Required result |
| --- | --- |
| File has neither `.parquet` nor `.pq`, or bounded recognition rejects its expected format | `notTarget`; this is not an error |
| Bounded signature/schema recognized | `candidate(targetKind)`; still not Session evidence |
| File/object disappeared or changed during probe | `unavailable(sourceChanged, retryable=true)` with Retry/Refresh hint |
| Permission/authentication/credential expiry | `unavailable` with existing safe remote code; do not leak provider text |
| Timeout/endpoint unavailable/throttling exhausted | `unavailable` and retryable according to frozen policy |
| Access Lease revoked | `unavailable(revoked, retryable=false)` only if Entry/generation is still current; otherwise silently discard |
| Root refresh/removal/Window close | Cancel and discard; no terminal row survives |
| Worker panic/internal invariant | Mark still-current jobs assigned to that worker with safe internal failure, restart only within a bounded supervisor policy |

Probe failure must never fail the parent list. A directory with unavailable
Paimon recognition remains structurally expandable. An ordinary file with
unavailable recognition remains visible but cannot be activated as a Target until a
retry succeeds.

## UI behavior

- Publish the row immediately after the structural page is committed.
- Show a non-animated checking glyph for `prefers-reduced-motion`; otherwise a
  compact spinner may occupy the normal icon slot. The label never shifts.
- Use the Parquet or Paimon icon only for `candidate`.
- Use the ordinary file/folder icon for `notTarget`.
- Decorate `unavailable` with a warning indicator and accessible tooltip/inline
  action; do not open a dialog, scrim, overlay, or covering page.
- Announce bounded batches through one polite live region, for example “12
  items checked, 3 supported,” rather than one screen-reader announcement per
  row.
- Preserve keyboard position, expansion, and scroll on probe deltas and Load
  more append.
- While a row is checking, clicking it may raise its probe priority and announce
  “Checking file type”; it must not bypass the probe or invent a Session. Do not
  auto-open after a late result in the first slice; requiring one deliberate
  activation avoids surprising navigation.

The Explorer footer and target-opening semantics stay discovery-only. The
checking glyph is not Open progress. Once activation starts, the existing
non-modal Open Attempt status surface owns progress and cancellation.

## Test matrix

### Pure/core state tests

- first page publishes structural rows with `checking` and one Cursor;
- Load more appends without replacing or reordering prior rows;
- duplicate names/objects across pages do not mint duplicate live Entries;
- cursor success consumes exactly one continuation; retryable failure retains
  it; concurrent use is rejected;
- Root generation and collection epoch reject stale list/probe completions;
- a probe delta refines the same Entry ID and preserves loaded descendants;
- out-of-order or skipped delta sequences trigger reset rather than guesswork;
- queue length can reach the 20,000 Entry bound while spawned tasks remain at
  the worker bound;
- priority raises visible/explicit rows without starving retained low-priority
  rows; and
- cancellation plus `JoinSet` drain leaves no admitted late completion.

### Local Adapter tests

- a directory larger than one page returns before scanning its tail;
- many symlinks/errors hit the raw-page budget and still return a continuation;
- `ReadDir` source order is appended stably without a global-sort claim;
- directory mutation between pages cannot corrupt identity or escape the Root;
- symlink, replacement, and containment checks remain fail-closed;
- valid, short, fake-suffix, damaged, and changing `.parquet`/`.pq` files reach
  the correct recognition state, while an extensionless-valid Parquet fixture
  reaches `notTarget` with zero source reads;
- valid/missing/oversized/damaged `schema/schema-0` cases classify correctly;
- local blocking work that finishes after refresh is discarded; and
- live-enumerator TTL/LRU eviction stales only the affected Cursor.

### Remote contract tests with injected transport

- `ListObjectsV2` returns ordinary objects and prefixes, including an empty
  visible page with a valid continuation;
- a short service page with a continuation still exposes **Load more**;
- repeated/oversized/missing continuation tokens and out-of-prefix keys fail
  closed;
- `.parquet`/`.pq` file probes bind HEAD identity and issue only guarded tiny
  ranges, while every non-suffix object reaches `notTarget` with no source
  request;
- Version ID and ETag-conditioned tiers are both covered;
- ignored Range/condition, full-body fallback, redirect, mutation between
  HEAD/ranges, missing revision witness, timeout, throttling, credential expiry,
  and revocation produce typed terminal states;
- directory probes use only contained `schema/schema-0` and never Paimon-owned
  cloud FileIO;
- exact Mounted Root Paimon recognition does not depend on first-page child
  order;
- Connection edit/revocation cannot make an old Root probe through a new
  Connection Revision; and
- background probes leave reserved foreground admission for List/Open/Query.

### Frontend/reducer tests

- checking rows render immediately and change icon in place;
- directory disclosure works during `checking`, `unavailable`, and `notTarget` states;
- candidate table activation and disclosure remain separate controls;
- append loading and append failure retain rows and scroll;
- stale request/generation/sequence deltas are ignored;
- a Paimon refinement retains the existing children collection;
- screen-reader output is batched, checking state is named, and reduced-motion
  avoids indefinite animation; and
- no popup, overlay, focus trap, or covering page appears.

### Integration and acceptance

- Silo contains multiple pages with ordinary files, real/fake-suffix and
  extensionless-valid Parquet objects, ordinary prefixes, and a Paimon table;
  the extensionless object proves zero-request `notTarget`, while signed and
  anonymous applicable lanes exercise List, probes, Load more, endpoint stop,
  and restart;
- a large APFS fixture measures time to first page, raw entries advanced,
  blocking cancellation latency, handle ceiling, and memory;
- Browser Mock light/dark 1280×720 checks the checking/candidate/unavailable icons,
  inline Load more, no row jump, and clean console; and
- native WKWebView acceptance opens several native Windows with isolated local
  and S3 Roots, scrolls and loads pages while probes finish, closes a Window
  during work, and verifies UI responsiveness plus complete native drain.

Browser Mock and deterministic transport tests do not replace the native/Silo
gates. Test infrastructure remains excluded from final application resources
and shipping artifacts.

## Explicit non-goals

- No automatic infinite scroll; the product action remains explicit **Load
  more**.
- No eager recursive walk, recursive probe, directory dataset, or recursive
  target Open.
- No global lexical-order guarantee without a complete scan.
- No claim that a multi-page local or S3 listing is a source snapshot.
- No claim that a successful probe guarantees successful Open.
- No extensionless Parquet discovery in the default policy; enabling it needs
  an explicit product decision, measured request-amplification budget, and new
  acceptance evidence.
- No use of probe bytes as Session evidence or reuse of a probe's credential
  generation/object observation as an Open capability.
- No arbitrary-path, bucket, prefix, key, range, or URL IPC command.
- No universal storage/plugin interface and no second S3 signer/SDK.
- No Paimon catalog, write, historical snapshot, branch/tag, or cloud FileIO.
- No persisted Workspace Entry/Cursor/recognition state across application launches.
- No filesystem/object-store watcher or automatic live reconciliation in the
  first slice; Refresh is explicit.
- No increase to the current Root/cache/retention bounds without a separate
  versioned policy decision and measurements.
- No modal, dialog, scrim, overlay, or covering-page navigation surface.

## Suggested implementation order

1. Record the state and budget contract in an ADR before changing IPC.
2. Close the existing paging races with per-parent `listingEpoch`, native and
   frontend single-flight, and transactional/re-armable Cursors.
3. Split structural kind from recognition state in Rust/TypeScript and prove
   reducer refinement plus checking UI with the browser mock.
4. Make local listing genuinely incremental and add bounded local probes.
5. Make S3 listing return every immediate object/prefix and add the guarded
   discovery-probe purpose inside `remote_access`.
6. Add ordered batched Channel delivery, reset/sequence recovery, lifecycle
   drain, and flattened/windowed Explorer presentation.
7. Run deterministic, local-scale, Silo, Browser Mock, and native WKWebView
   gates; freeze measured policy values only after the final implementation.

The key acceptance invariant is simple: **listing latency is independent of
format recognition latency**. A page may be useful while every row still shows
checking, and no late recognition result may cross its original Window, Root,
generation, Entry, Connection Revision, or Access Lease.
