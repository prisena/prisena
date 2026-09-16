# ADR-0136: Admit a fixed format inventory before rendering

> [!WARNING]
> **Partially superseded on 2026-09-15/16 by ADR-0139, ADR-0140, ADR-0143,
> ADR-0144 and ADR-0145.** Preserve fixed first-party inventory, exact
> package/artifact/catalog identity, no runtime directory discovery and
> host-compiled recognition. The target verifies/starts/retries each Worker
> independently, delegates source authority, distinguishes Inspection owners
> from Query implementations, packages one complete Default Format Worker and
> publishes a live non-modal capability directory. Global Ready/Blocked,
> host-proxied source, selectable/embedded providers and frozen
> `available/notSelected` guidance below is historical.

- **Status:** Partially superseded by ADR-0139/0140 on 2026-09-15 and
  ADR-0143/0144/0145 on 2026-09-16;
  representative startup slice implemented on 2026-09-14,
  with #272 adding the selected host's fixed active-tree path and empty
  host-only catalog.
- **Decision ticket:** [Define startup discovery, version admission, and plugin failure behavior](https://github.com/prisena/prisena/issues/249)
- **Map:** [Chart independently built format plugins loaded at Prisena startup](https://github.com/prisena/prisena/issues/242)
- **Amends:** ADR-0133's one-process-per-format and proxy-only local-read choices.
- **Refines:** ADR-0134's function selection and ADR-0135's immutable frontend snapshot.
- **Refined by:** ADR-0137's pre-start build selection, cache and receipt
  contract.
- **Migration sequence:** ADR-0138 removes `embeddedMigration` entries one
  complete format at a time and retains this admission boundary.
- **Preserves:** first-party-only packages, restart-applied selection, host source
  authority, format-native contracts, static table children, complete Open,
  same-execution Query evidence, and host-owned publication.

## Decision

At application startup, read one explicit first-party inventory from the fixed
`Resources/format-plugins` root. Validate the complete selected cohort before
creating the main WebView. Publish exactly one process-lifetime result:

- `ready`, containing the immutable function snapshot, recognition catalog,
  verified provider map and supervised worker groups; or
- `blocked`, containing bounded safe diagnostics and recovery guidance.

The host still creates the main native Window when startup is blocked so the
failure can be explained. It starts no Workspace discovery, picker, Open,
Query, Preview, Generator or format helper in that state. A damaged or
incompatible selected package is never converted into `notSelected` and never
falls back to an embedded implementation.

Renderer capabilities grant no dialog command in any Window. The dialog plugin
is installed only for a ready startup and is a Rust-only extension used by
host-owned picker commands behind the application invoke guard. A renderer
therefore cannot invoke a picker directly during startup failure or after a
worker epoch is fenced.

Package changes take effect only after application restart. This decision adds
no runtime install, unload, upgrade or third-party compatibility promise.

## Fixed inventory and package tree

Only the application Resources root is eligible in a packaged application. An
unbundled development application may use the repository's one fixed prepared
resource root selected by build configuration. The host does not search `PATH`,
the working directory, user-writable plugin folders or renderer-supplied paths,
and it does not follow environment-selected runtime locations.

The root contains one host-owned inventory plus explicitly named package
manifests. The inventory is the selection: a directory's presence does not
select it. Every inventory and package path is a normalized relative path with
no empty, absolute, `.` or `..` component. Admission opens fixed descendants
without following symlinks, accepts only declared regular files/directories,
and checks bounded byte and item counts before parsing or allocation.

Runtime opens only inventory-selected manifest and artifact paths; unlisted
package directories are never parsed, hashed or launched and cannot become an
implicit provider. Missing declared files, symlinks, special files, duplicate
paths and case-fold collisions inside the selected tree block the cohort. The
separate prepare/bundle verifier requires an exact delivered Resources tree and
keeps development caches outside it, so unselected or stale bytes cannot enter
a claimed selective distribution even though runtime need not enumerate them.

## Provider and worker topology

The inventory selects packages; a package declares one provider kind:

- `workerGroup` owns one executable and one or more complete top-level format
  cohorts; or
- `embeddedMigration` explicitly records a target that still executes inside
  the current host during migration.

`embeddedMigration` is a temporary provider type with an exact compiled
revision. It preserves current behavior while startup and frontend plumbing are
installed. It is not a fallback and claims no process isolation or selective
build benefit. A target moves atomically from its embedded provider to one
verified worker provider; the two never coexist. The entry is deleted after the
target's worker passes its migration gates.

One worker group can own several top-level formats, but every selected target
kind and every public Function ID has exactly one provider. Process cardinality
is therefore a packaging knob, not part of format identity or the renderer
contract. Paimon's Parquet/ORC/Avro children remain private to the Paimon
cohort; they cannot be supplied by standalone providers.

Fine Function IDs control startup and runtime availability. Host-known catalog
metadata maps each function to one coarse
`format × {inspect, query, generate}` build group and its hard prerequisites.
Every available function must have its complete transitive closure and compiled
group. A compiled group may contain unadvertised siblings. Unknown IDs,
dependency cycles, missing prerequisites, duplicate owners and selected helper
or resource gaps block the whole cohort.

## Startup contract and artifact identities

Startup contract identity and artifact identity remain separate. The startup
identity is deliberately narrower than ADR-0133's complete Format Plugin
Contract Identity for Open, Query, accounting, cancellation and publication.

The exact **Format Plugin Startup Contract Identity** covers canonical
inventory, package, catalog, startup snapshot and Hello/Shutdown schemas;
named startup-admission and recognition semantics; every fixed startup bound;
the actual target platform/architecture; and the first-party startup SDK inputs.
It excludes repository HEAD, timestamps and private implementation bytes. A
startup contract change requires a matching host and selected-worker cohort.
A worker cannot use this identity to claim compatibility for Open or another
operation; those remain unavailable until their complete ADR-0133 contract
inputs are implemented and exactly matched.

Each package also declares format-specific frontend/schema identities and a
canonical Artifact Identity. The host recomputes the artifact identity from the
declared exact tree in normalized relative-path order, using length-prefixed
path, role, executable mode, size and content-digest fields. Format frontend
contract identity is derived from named, sorted public registration, route and
action interface inputs plus a semantic revision; it does not hash
the private TSX implementation graph or the whole Vite bundle. Actual bundled
frontend bytes remain part of the signed application artifact. The identity is
not merely a label chosen by the package. The inventory pins the expected
manifest and artifact identities. A package's self-reported digest never
replaces host-side byte verification.

This permits a private worker rebuild to be selected by a regenerated inventory
without rebuilding an unchanged host when the startup contract remains exact.
It rejects a stale branch artifact when startup schema/semantics or the selected
inventory no longer match, even if a human-readable package version is equal.

After all package bytes validate, the host launches every selected worker group
once. The worker Hello must exactly restate its verified group ID, contract,
artifact, formats, functions and private identities, and must echo a fresh host
nonce and monotonically fresh process epoch. Hello is an equality check against
host-owned facts, not a source of trust. A missing, extra or mismatched value,
timeout or early exit blocks startup; the host shuts down and reaps every worker
already launched before publishing the failure.

Admission retains the no-follow-opened worker descriptor and its verified stamp
until the one supervisor launch seam. macOS has no accepted `fexecve`/
`execveat` route here, so that seam rechecks the fixed private package path
against the retained descriptor immediately before spawning and then requires
the process's nonce/epoch Hello and Artifact Identity to match. No caller or
renderer receives that path. Executable permission is part of the pinned
artifact identity; a byte-identical non-executable file is not admitted. Bundle
signing remains the distribution integrity boundary; this process is not a
security sandbox.

## Host-owned recognition

A provider with an available recognize function may declare bounded ordinary
rules:

- case-insensitive file extensions;
- byte patterns at fixed offsets from the start or end of a file; and
- exact directory marker paths and marker kinds.

The host compiles those rules into one immutable recognition catalog and runs
them through the existing Root/entry/generation transaction. Worker processes
do not receive one RPC per Explorer entry. Recognition reads and directory
entries have fixed per-candidate and batch bounds summed across the whole
selected cohort, never multiplied by package count. Invalid names and special
entries still consume the enumeration bound. Stale Root generations still
discard their completions. No admitted recognizer leaves an entry generic;
`recognize` without `open` may label a candidate but activation stops before an
Open Attempt is created.

Iceberg metadata JSON remains a separately named bounded host validator because
structural metadata validation is not an ordinary magic/marker rule. Remote
rules use host-owned range/listing operations; credentials and object locators
never enter a worker.

## Local and remote sources

The host may pass a read-only descriptor for an already authorized local file.
The descriptor, operation, revision observation and frozen allowance form one
grant; the worker cannot reopen a display path or another filesystem object.
The host retains remote access and credentials and brokers bounded range/list
operations. Table-directory authority remains descriptor-relative and
no-follow, with explicit child/object bindings.

Proxy reads retain host-owned requested/delivered settlement. Descriptor reads
use a host reservation plus monotonic worker read accounting reconciled before
publication. Neither mechanism makes a first-party worker an OS sandbox. The
current prototype proves useful fd and cancellation behavior, not the remaining
production source, audit or publication gates.

## Renderer snapshot and failure presentation

The renderer receives only exact Contract Identity and one record for every
known public Function ID: `available` or `notSelected`. It does not receive
worker grouping, executable paths, source grants or credentials. Package
failure is outside that envelope.

The main realm and every detached Editor realm read the same serialized startup
result from process-owned state before React renders, then construct separate
realm-local immutable registries. Unknown fields/IDs, duplicate records,
invalid digests, incomplete closure or a mismatch with the bundled frontend
catalog blocks that realm rather than falling back to the all-bundled registry.

A blocked screen identifies only bounded package IDs and stable diagnostic
codes. Its recovery is to rebuild/reinstall the selected package set and restart
the application. Absolute paths, raw decoder errors, credentials and ambient
configuration are not exposed. A worker lost after successful startup is an
epoch failure for every format in that worker group; the frozen selection does
not change to `notSelected`, and the first cut does not restart it in-process.

## Representative migration slice

The first production wiring uses an explicit `embeddedMigration` inventory for
the currently integrated Parquet and Paimon frontend functions so existing
application behavior is preserved without claiming worker isolation. A tiny
test-only `parquet.recognize` worker package replaces that provider in a
temporary inventory and proves the external path: fixed-file admission,
artifact hashing, multi-format-capable descriptor shape, nonce/epoch Hello,
host-side `PAR1` recognition, immutable snapshot and shutdown/reap.

The sidecar does not implement Parquet Open, Query, retained structure or
Generator, and it is not included in production Resources. Its remaining
functions are honestly `notSelected`; activation cannot create an Open Attempt.

## Implementation evidence

`prisena-format-plugin-contract` generates the closed startup schema, exact
platform identities, Function Catalog digest and frontend diagnostic union.
`prisena-format-plugin-host` owns fixed-tree admission, the compiled recognition
catalog, the macOS `posix_spawn` supervisor and the public terminal
`start_inventory -> Ready | Blocked`. Its lower-level pending admission and
supervision states are crate-private.

The checked `src-tauri/resources/format-plugins` tree contains exact aarch64 and
x86_64 embedded inventories. One generated TypeScript module in that same
atomically replaced tree supplies the identities and diagnostic codes to the
single frontend build. Tauri admits the inventory before creating the main
WebView, exposes one read-only startup command, rejects application IPC and
native menus while blocked, enforces selected Open/Query/Generate boundaries,
and shuts workers down after Open and Generator drain.

The real sidecar matrix covers exact Hello, host recognition without worker
RPC, no-read and partial-frame deadlines, malformed/extra frames, early and
post-Hello exit, whole-cohort liveness, failure without embedded fallback,
forged/nonzero/hanging shutdown, descendant process-group cleanup, inherited-fd
closure and resource-root replacement. The generated embedded inventories pass
the same host admission path. Frontend tests cover both generated platform
identities, strict decoding, explicit browser admission, pre-render loading and
the blocked failure surface. The complete repository gates are recorded on the
implementation PR.

## Gates and limits

The startup module must test valid, missing, truncated, oversized, unknown-field,
symlink/special-file, undeclared-file, digest, platform, contract, duplicate
provider/function, closure, build-group, Hello/nonce/epoch and whole-cohort reap
cases. Recognition tests cover start/end magic, extensions, directory markers,
read bounds, stale inputs and many entries with zero worker calls. Restart tests
prove one process keeps one frozen selection.

This decision does not claim production Open/Query transport, multi-Session or
multi-Window worker scheduling, two-stage Session publication, remote S3
credentials, complete descriptor accounting, helper/Generator migration,
signed/notarized packaging or all-format build-time improvement. Those remain
separate implementation and acceptance gates. Prisena remains a local macOS
inspection prototype.
