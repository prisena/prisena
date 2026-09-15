# Format plugin startup

Prisena now has an executable startup boundary for first-party format
implementations. The current production inventory records Parquet and Paimon as
`embeddedMigration` providers, so the application keeps its existing behaviour
while the startup, selection and frontend seams are installed. This state does
not claim that those two implementations are isolated or selectively built yet.

ADR-0136 is the startup decision record. ADR-0137 and the
[selective build contract](FORMAT_PLUGIN_BUILDS.md) define how development
commands build and stage the exact inventory before this
implemented admission path runs. ADR-0137's commands are implemented by #270.
The separate production operation handshake/runtime is implemented by #271,
and #272 supplies the separate format-neutral host registry and generic Tauri
operation boundary. #273 connects each verified worker operation catalog and
its inherited control/data sockets to that registry before Ready. No production
format uses it until the later format cutovers.
ADR-0138 and the [migration handoff](FORMAT_PLUGIN_MIGRATION.md) define when
each temporary embedded provider is replaced and finally removed.
This document describes the current startup operator and developer workflow.

## Startup flow

```mermaid
flowchart LR
  A[Fixed Resources inventory] --> B[Contract and artifact admission]
  B -->|embedded only| C[Ready terminal]
  B -->|worker selected| D[Supervised Request / Hello]
  D --> J[Verified operation catalog and dual-socket handshake]
  J --> C
  B -->|any failure| E[Blocked terminal]
  D -->|any failure| E
  J -->|any failure| E
  C --> F[Create main WebView]
  E --> F
  F --> G[Realm-local strict decoder]
  G -->|Ready| H[FormatFrontendProvider]
  G -->|Blocked or decode failure| I[Host-owned failure page]
```

The native application computes exactly one process-lifetime terminal before
creating the main WebView:

- `ready` owns the admitted function snapshot, the compiled recognition
  catalog and every live worker process;
- `blocked` owns bounded stable diagnostics and no callable provider.

`PendingWorkerInventory`, raw admission results and the worker supervisor are
crate-private transitions. Tauri can receive only `StartupOutcome::Ready` or
`StartupOutcome::Blocked`.

Every main or detached Editor realm calls the same read-only
`get_format_plugin_startup` command before its first React render. It accepts
only one of the generated macOS `aarch64` or `x86_64` identities and builds a
new immutable frontend registry inside that JavaScript realm. The browser mock
uses an explicit all-bundled fixture through the same decoder. There is no
implicit bundled fallback.

When startup is blocked, the native window still opens so it can explain the
failure. The application invoke handler rejects every Prisena command except
the startup query, and the dialog plugin is not installed. No renderer Window
has `dialog:allow-open`; the plugin is otherwise only a Rust extension used by
host-owned picker commands behind that invoke guard. Native Open menus are also
inactive. A blocked renderer cannot start Workspace discovery, a picker, Open,
Query, Preview or Generator work, and a later worker-epoch failure cannot bypass
the native fence through a direct dialog-plugin invocation.

## Inventory and identities

The packaged root is `Resources/format-plugins`. A debug build uses the one
compile-time repository path `src-tauri/resources/format-plugins`. Neither path
comes from the environment, current directory, `PATH` or renderer input.
An executable inside `*.app/Contents/MacOS` always uses that bundle's sibling
`Contents/Resources`, including a debug bundle; only an unbundled debug
executable uses the repository path.

The checked tree contains a platform directory for each supported macOS
architecture. Each platform inventory explicitly names its selected package
manifest. Runtime admission never scans sibling directories to discover a
provider. The asset verifier separately enumerates the complete generated tree
to reject extra files, empty directories, symlinks and special entries.

Three identities have different jobs:

- **Format Plugin Startup Contract Identity** covers the closed JSON schemas,
  fixed bounds, platform, startup semantics and shared frontend decoder inputs.
- **Function Catalog digest** covers public Function IDs, owners, hard
  prerequisites, coarse build groups and format-specific frontend identities.
- **Artifact Identity** covers a package manifest and its exact declared file
  tree, including content, sizes, roles and executable modes.

All wire objects deny unknown fields. Tagged enum payload fields are camelCase;
the old mixed snake_case spelling is rejected. The frontend diagnostic union
and its two expected platform identities are generated from the Rust contract.

## Functions and Rust build groups

Fine Function IDs answer “what is available in this application lifetime”.
They drive frontend presentation and runtime operation gates. Rust compilation
remains coarse at:

```text
format × inspect
format × query
format × generate
```

The host validates the complete transitive function closure, required build
groups, private implementation roles and selected artifacts. An
`AdmittedFormat` records both `provided_function_ids` and
`selected_function_ids`; only `StartedInventory::function_runtime_status` is
authoritative for invocation and keeps a dead worker epoch distinct from
`notSelected`.

The Tauri facade currently enforces the coarse native boundaries for the two
managed formats:

- Parquet/Paimon Open is checked before a picker or Explorer activation creates
  an Open request;
- Query is checked before engine settings or query admission;
- Generator is checked before helper configuration, output authority or writer
  startup;
- opening a generated Parquet/Paimon target separately checks its Open
  function.

Finer route and evidence functions remain presentation/runtime gates within an
already compiled inspect group. Paimon's Parquet, ORC and Avro children stay
private to the Paimon provider.

## Recognition

Selected packages declare bounded recognition rules. The native host compiles
and executes extension, start/end magic, directory marker and bounded directory
entry-name rules. Recognition never sends one RPC per Explorer entry.

The current generated inventory declares:

- Parquet: case-insensitive `.parquet` or `.pq`, with `PAR1` at both file ends;
- Paimon: a regular `schema/schema-<decimal>` entry.

The worker sidecar integration proves that calling host recognition after
Hello sends no worker frame. Tauri installs the admitted catalog through core's
`WorkspaceFormatRecognizer` interface before any Workbench exists. Each local
recognition batch binds the authorized Root once and executes the package rules
through descriptor-relative, no-follow reads; an unselected format stays a
generic entry. Iceberg metadata validation remains a separate bounded host
path. Core continues to own Root generation, stale-completion and remote
credential rules. Current remote Parquet/Paimon probes use those existing host
operations, while the embedded provider pins their exact declarative rules so
the manifest cannot drift from the compiled migration implementation.

## Worker startup and shutdown

Worker grouping is a packaging choice: one binary may advertise one or more
complete top-level format cohorts. The supervisor uses one Unix socketpair and
one absolute cohort deadline. On macOS it launches through `posix_spawn` with:

- `POSIX_SPAWN_CLOEXEC_DEFAULT` and a new process group;
- one fixed control descriptor installed by file action;
- `/dev/null` standard streams, an empty environment and `/` as the working
  directory;
- strict length-prefixed JSON frames;
- fresh launch, process-epoch and shutdown nonces.

The worker independently validates its compiled startup identity, catalog and
cohort before returning an exact Hello. Any malformed frame, identity mismatch,
timeout or early exit blocks the whole inventory. Previously accepted workers
receive Shutdown first; unresolved processes and their descendants are killed
as a process group and reaped before Blocked is published.

After Ready, every native operation gate rechecks the owning worker epoch. A
dead process is fenced as `formatPluginWorkerEpochFailed`; it never becomes
`notSelected`, and dropping the fenced owner aborts and reaps the remaining
cohort.

Application exit first drains active Opens and Generator work, then broadcasts
worker shutdown. Repeated exit requests remain prevented until that sequence is
complete.

The test sidecar is not listed in Tauri resources and is never a production
provider.

## Generated assets

The Rust asset tool is the only writer for the managed inventories and frontend
startup constants:

```bash
bun run format-plugins:write
bun run format-plugins:check
```

`write` stages the complete generated tree and uses macOS `RENAME_SWAP` when a
previous tree exists. Readers therefore observe either the complete old cohort
or the complete new cohort. `check` runs before native development, build and
bundle commands and fails on stale content or an inexact tree.

Changing the contract, shared decoder inputs, function catalog, frontend
format contracts or embedded provider definition requires `format-plugins:write`
and a review of the resulting identity changes.

## Current evidence and limits

The representative slice exercises real fixed-file admission, exact generated
resources, host recognition, a real sidecar process, startup failure
presentation, Tauri IPC blocking and graceful shutdown. It preserves one Vite
frontend build.

It does not yet move Parquet or Paimon Open, Query, retained structure or
Generator implementation behind the production worker transport. The
`embeddedMigration` entries therefore provide no build-time reduction. Local
descriptor accounting, remote proxying, full Open/Query publication and each
format migration remain later issues.

macOS cannot launch the retained executable descriptor through the evaluated
`/dev/fd` route. The supervisor rebinds the fixed resource root and executable
stamp immediately before launch and again after Hello, but a hostile local
writer still has a narrow path race. Read-only signed application resources are
the remaining distribution integrity boundary. First-party workers are not an
OS sandbox, and the project remains a local inspection prototype.
