# Prisena

Prisena is a local-first macOS data-engineering workbench for examining local
Parquet, ORC, Avro OCF, and `csv-standard-v1` files plus Apache Paimon table
directories, executing read-only SQL with Apache DataFusion, and inspecting the
resulting plans and Arrow batch summaries.

> [!IMPORTANT]
> This repository is an experimental, single-user prototype. It is not a
> production release and is not an official Apache Software Foundation
> project.

## Visual direction

![Prisena optical-layer brand foundation](docs/assets/prisena-optical-layer-concept.png)

Prisena is organized around successive inspection layers—from a local file and
its metadata to query plans and a focused result. The editable visual asset is
available at [docs/assets/prisena-optical-layer-concept.blend](docs/assets/prisena-optical-layer-concept.blend);
the image is the 1024px rendered brand foundation.

The shipped application icon is the same idea reduced to three overlapping glass
plates, each tilted a little further than the one in front of it. Its editable
source is the tracked [`AppIcon.icon`](src-tauri/AppIcon.icon/) document: flat,
full-bleed SVG layers let macOS supply the enclosure and material, while authored
Default and Dark artwork lets the external Dock/Finder icon follow the system
appearance. `bun run icon` compiles that source into the ignored bundle
resources; both `tauri dev` and `tauri build` run it before compiling so a clean
worktree never launches with Tauri's generic development icon.
[ADR-0058](docs/decisions/0058-replace-the-beam-mark-with-a-fanned-glass-stack.md)
records the decision and [`docs/APP_ICON_SPEC.md`](docs/APP_ICON_SPEC.md) owns
the exact geometry and acceptance gate.

The mark was designed in the browser first, and that reconstruction is kept at
[`prototypes/icon-glass/`](prototypes/icon-glass/) — a pure-SVG glass
renderer with real refraction, run with `bun run prototype:icon-glass`. It is the
design record and a way to view the mark off macOS. None of its glass ships:
specular, shadow, blur and refraction belong to the system, and only the geometry
and palette crossed over.

Every other mark the application draws — the eight Target Icons (Parquet's
herringbone parquet tile, Paimon's LSM tree of sorted runs, and a framed
two-letter mnemonic for each of the six targets still awaiting their own
pass), the fifty-five neutral Structure
Glyphs, the twenty Data Type, Value Encoding
and Compression Codec marks, and the Shell's own sixty-seven verbs, chrome,
Tools, routes and companions — comes from one versioned source graph under
[`design/icon-system/`](design/icon-system/), compiled by
`bun run marks:write` into a typed catalog, the per-theme identity and storage
colour tokens, an audit and a specimen catalog, and drift-checked by
`bun run marks:check`. [`docs/SEMANTIC_MARK_SYSTEM.md`](docs/SEMANTIC_MARK_SYSTEM.md)
is the specification; the Shell still asks for a mark by name through the one
`WorkbenchIcon` seam, whose names are the registry's own binding table, and
the pinned Codicons draw the Shell marks as provider renditions the registry
records.

## Project status

| Area | Current state |
| --- | --- |
| Platform | macOS development build |
| Format Worker redirect | ADR-0139–ADR-0146 accept one featureless format/engine-free host, one complete DataFusion/all-format Worker, private tonic/prost gRPC Jobs, Worker-owned Sessions/generation and live per-Worker frontend availability. The exact Protobuf contract, dual inherited gRPC lanes and bounded common Job scheduler/result store are implemented. `prisena-default-worker` owns unconditional private DataFusion, one executable, eight exact internal format-feature closures and a catalog-validated adapter seam. Schema-v3 Settings persist and project all 20 Worker Job capacities, deadlines and result limits; selected Workers expose unresolved/saved-pending/applied policy state, acknowledge shared admission revisions, and retain connection-independent Job plus explicit call snapshots. Only the non-shipping lifecycle adapter can start, while the incomplete production catalog and isolated-feature binaries fail before Hello. The default application still runs the static core, and delegated authority, production Session arenas/adapters and cutover remain pending. See the target [native](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md), [startup](docs/FORMAT_PLUGIN_STARTUP.md), [frontend](docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md) and [Settings](docs/APPLICATION_SETTINGS.md) interfaces; archived selection/cutover documents are historical evidence |
| Editor Windows | Drag a Tab outside its window or choose **Move into New Window** in its context menu. Dropping it on another window of the same Workspace moves it there instead; **Move into Main Window** sends one Tab back and the Tab strip's menu sends them all. A newly opened file or table appears in the window you are working in, and its file picker opens on the window you asked from. Each Editor Window is managed independently by macOS through its title bar and Window menu; minimizing the main window leaves it usable. The editor retains the same Session and query state; closing it returns its Tabs to the main window. See [ADR-0119](docs/decisions/0119-detach-tabs-into-workspace-owned-editor-windows.md), [ADR-0120](docs/decisions/0120-use-native-title-bars-for-editor-windows.md) [ADR-0121](docs/decisions/0121-open-new-tabs-in-the-focused-window-and-move-tabs-between-existing-ones.md) and [ADR-0124](docs/decisions/0124-manage-workspace-editor-windows-as-independent-native-windows.md) for the current independent-window design and verification status |
| Sources | User-authorized local-directory Workspace Roots discover Parquet (`.parquet` / `.pq`), ORC (`.orc`), Avro OCF (`.avro`), `csv-standard-v1` (`.csv`), and Paimon table-directory candidates. The unaccepted remote slice binds one committed S3-compatible bucket/prefix Mount to a native Window and recognizes the same guarded file targets plus snapshot-backed Paimon directories; every opened target remains an independent revision-bound Inspection Session |
| Workspace | ADR-0045 uses six fixed Tool projections—Explorer, one shared active-Tab Outline, File-only Evidence and Preview, contextual Physical entries after Introspect, and Run-only Run Result. ADR-0046 lets the Bottom Panel use the current viewport and maximize across every normal Alignment without persisting layout |
| Open lifecycle | One non-queued foreground Open Attempt captures, finally validates, admits, and atomically publishes a complete Structure Snapshot plus Retained Account; progress/cancellation are bounded, and Open Budget Policy V2 supplies versioned future-settings defaults. Remote operations additionally freeze Remote Read Budget Policy V2 |
| Test-data generator | Far-left sidebar for TPC-H table multi-selection and one output format per generation, four scales and new local output directories; selecting a format immediately shows its Row Group/Page, compression, statistics, index and file controls. Rust writers, a bundled native Apache ORC writer, and the bundled Hudi Java writer create the outputs. See [generator behavior and verification](docs/DATA_GENERATOR.md) for the working-tree gate status |
| Parquet inspection | Open retains Footer, nested Schema, every Row Group and Column Chunk, and the complete admitted physical Page inventory; those paged structure routes perform no later source I/O. Bounded logical Preview, explicit-click-only Page Detail, and the direct `Page > Stored payload` depth remain live reads |
| Paimon inspection | A local table directory selects one latest `main` Snapshot then its exact Schema and publishes one immutable Current Revision Account. It preserves Manifest occurrence/shared-artifact/entry/data-identity layers, exact active/inactive/conflict membership, typed partition/bucket/layout, changelog, Index, DV, statistics, and provider cross-check evidence, and captures every admitted active Parquet, ORC, or Avro child. The Current Revision-to-format-native route chain then performs no source reread. The implementation is not yet native/release accepted |
| Quick Look | Every Overview and layer page leads with one bounded, zero-I/O picture of the subject's own structure crossed by load (ADR-0087): Parquet Row Groups × leaf Columns and Column Chunks × page positions, ORC stripes × columns and columns × stream kinds, Avro block ranges × size bands, Paimon partitions × buckets and buckets × LSM levels, Iceberg/Delta partition tuples × file classes or size bands, Hudi partition paths × file roles, and CSV as a stated `not applicable`. Colour reads each cell's skew against its even share — the layer's load spread over the member crossings that declare it, so yellow is even, green lighter and red heavier, in a range the reader picks (2× / 4× / 8×) — rather than against the heaviest cell. Heads and cells drill through the app's own routes and ring the Outline. Each picture has two states: folded, where a long axis is drawn as at most 24 row ranges or 48 column ranges with nothing capped beneath, and all, where one "Load all" draws every member un-elided for the Tab's life (bounded at 2,048 rows × 256 columns; beyond that the folded picture stands and says so). The native Quick Look smoke step (AGENTS.md step 14) passed on 2026-09-04 |
| DataFusion | Read-only SQL against the fixed table name `data`, backed by standalone Parquet, ORC, Avro OCF, or `csv-standard-v1`, or by an already-pinned Paimon table snapshot |
| Plans | Native phases with searchable, foldable, virtualized Map views, bounded Captured Projection path navigation, and a bounded overview rail; qualified captured native-metric Profile sequences; Raw views; and a same-Run Evidence Overview → Twin Canvas Phase Pair |
| Results | Fully drained execution with authoritative totals and up to 500 retained rows; the Run Result Tool View projects only the active Run Tab's immutable snapshot, while File Tabs never fall back to Latest Run output |
| Arrow | Total output batch count and up to 64 batch summaries |
| Persistence | In-memory Roots, Tabs, Sessions, and open Run snapshots only; no persisted Workspace, layout, Revision, or Run history |
| Implemented, not release-accepted remote slice | Named Connections, non-secret persisted Mounts, Keychain-backed native credentials, optional bounded Bucket Discovery plus manual Mount, and zero/one path per native Window are wired through the Connections Activity and Tauri commands. One guarded `object_store` S3 data plane opens remote Parquet, ORC, Avro OCF, `csv-standard-v1`, and remote Paimon through the ordinary Root/Session seam under Remote Read Budget Policy V2. Remote Paimon transactionally freezes a table-rooted read-only positive/negative object closure, audits its retained bytes, retains Manifest plus Parquet/ORC/Avro child structure, and performs guarded Preview/Query/Open Latest without Paimon `storage-s3`. Six-fixture deterministic HTTP and digest-pinned Silo query matrices pass for append-only, PK merge, deletion vectors, schema evolution and ORC, including exact logical values and local SQL execution. Broader provider/adversarial coverage, signed native macOS/WKWebView acceptance, distribution signing/notarization, and the final delivered-artifact audit remain blocked, so the supported product claim stays local-only. See [Connection-based S3-compatible remote reading](docs/S3_REMOTE_READING.md) |
| Semantic marks | Every in-application mark — Target, Structure, Storage and the Shell's own — is drawn from the compiled Semantic Mark Registry (145 marks, per-surface derived colour, ADR-0098 through ADR-0105) behind the one `WorkbenchIcon` seam, whose 84 names are the registry's binding table; no literal character stands for a mark, no module holds a path or an icon table of its own, and every type, encoding and codec tag resolves a typed fact the Format Adapter reported rather than a regular expression over the label. The macOS Document Icon profile waits on the Document Association decision — see the handoff in [`docs/SEMANTIC_MARK_SYSTEM.md`](docs/SEMANTIC_MARK_SYSTEM.md) |
| Distribution | `tauri build` produces a local `.app` carrying system-selected Default/Dark icon appearances plus an `icns` fallback; it is neither signed nor notarized |

See [Product Map](docs/PRODUCT_MAP.md) for the complete current/deferred
capability map and [Architecture](docs/ARCHITECTURE.md) for runtime contracts.

The **Data generator** Activity creates TPC-H-derived inspection data in
Parquet, ORC, Avro OCF, CSV, Paimon, Iceberg, Delta Lake and Hudi. Select the
current local Workspace or choose another output folder; each generation gets
a new child directory and never overwrites existing data. The application
includes its generation environment for first-use offline operation. Native
development/build prepares verified resources first; developers need Python
3.12+ and network access for missing build inputs. Application users need no
installed Java, Spark, Docker or Python. See [Offline test-data generator](docs/DATA_GENERATOR.md).

Select one output format to show its configuration directly below the format
selector. Tables remain multi-select, and switching formats preserves each
format's draft settings. Controls retain their native meanings: Parquet Row
Groups and Page indexes, ORC Stripes and Row Indexes/Bloom Filters, Hudi write
indexes, Avro blocks, Paimon buckets/Manifest statistics, and independent
Iceberg/Delta Parquet file settings.

The implemented remote file slice deliberately covers only the S3
operations Prisena uses and tests. It is not a full-S3 claim. Secrets remain
native and outside the settings document/WebView; cleartext HTTP is explicit
and visibly warned; Silo is digest-pinned CI/development infrastructure and
must not enter the application or release package. Until the remaining native
and signed-delivery gates pass, this code is development evidence rather than a
shipped remote capability.

### Remote credential quick start

Until signed native Keychain delivery is available, use one of the two explicit
portable static sources. Prisena never copies either source into its application
settings document and never falls through to another AWS provider.

**Environment fields** read only `AWS_ACCESS_KEY_ID`,
`AWS_SECRET_ACCESS_KEY`, and optional `AWS_SESSION_TOKEN` from the Prisena
process. Launch the app from the same shell that defines them:

```bash
export AWS_ACCESS_KEY_ID='<access-key-id>'
export AWS_SECRET_ACCESS_KEY='<secret-access-key>'
export AWS_SESSION_TOKEN='<optional-session-token>'
./target/debug/bundle/macos/Prisena.app/Contents/MacOS/prisena
```

Then select `Environment key fields only` in the Connection form. Each
Connection Check and newly acquired access lease resolves a fresh Generation;
an existing lease does not silently adopt a later environment change.

**Named shared static profile** reads one exact profile from the standard files
`~/.aws/credentials` and `~/.aws/config`:

```ini
# ~/.aws/credentials
[prisena]
aws_access_key_id = <access-key-id>
aws_secret_access_key = <secret-access-key>
aws_session_token = <optional-session-token>
```

```ini
# ~/.aws/config
[profile prisena]
region = us-east-1
```

Select `Named shared static profile` and enter `prisena` as the profile name.
Prisena deliberately ignores `AWS_PROFILE`, `AWS_SHARED_CREDENTIALS_FILE`, and
`AWS_CONFIG_FILE`; it reads only the exact selected profile from the two
standard paths, with a 1 MiB bound per file. These files are plaintext managed
by the user, so keep the `.aws` directory owner-only and each file mode `0600`.
They are a bring-up source, not equivalent to Keychain-backed delivery.

### Query a remote Paimon table locally

The development path reads Paimon objects from S3-compatible storage and
executes SQL with DataFusion inside the Prisena process. It uses the same
Query editor, plans, immutable Run Tabs and bounded results as a local table.

1. In **Connections**, create an AWS Regional or custom S3-compatible
   Connection with its explicit credential source, region, addressing and
   transport settings. Use one of the credential sources described above for
   an unsigned development build.
2. Create a Mount for the bucket and optional prefix, then open that Mount.
   Bucket Discovery is optional; a manually entered bucket is sufficient when
   the service permits listing and reading the mounted prefix.
3. In Explorer, open the Paimon table directory. Mounting the table directory
   itself also exposes it as a target. Open binds its latest committed `main`
   Snapshot and captures the admitted object inventory.
4. Open **Query** and run read-only SQL against `data`, for example:

   ```sql
   SELECT * FROM data LIMIT 100
   ```

Query operates on the Session's bound Snapshot. A writer publishing a newer
Snapshot does not switch an existing Session; **Open Latest Revision** opens
a separate Session for the latest data. Changed or missing required objects,
revoked access, and exhausted read budgets fail explicitly without publishing
a successful Run. Retained structure remains available.

CPU and Query memory belong to the local Prisena process; remote requests are
bounded S3 reads. This path requires no Spark, Flink, Kyuubi or Paimon catalog
service. SQL cannot write to the opened table. The development query acceptance
plan and its fresh results are recorded in
[Remote Paimon reads with local SQL execution](docs/PAIMON_REMOTE_QUERY_PLAN.md);
the remaining native and release gates above still apply.

### Locked VS Code 2026 Workbench direction

[ADR-0031](docs/decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
accepts the next presentation contract from the owner-reviewed Variant A:
neutral Editor, Tool, and transient Action roles; a bounded title Command
Center; one shared collapsible Tab Outline below Explorer that follows the
active Pane and Tab; Pane-local Breadcrumb plus Structural Quick Navigation;
and a continuous evidence editor with only semantic evidence islands retained.
ADR-0034 later supersedes the fixed placement of Explorer and Outline, and
ADR-0035 refines the shared Outline from the current trace into a complete but
bounded, lazy, default-collapsed address tree.
It also removes the resting active-Pane accent perimeter and raises visible UI
copy to a 13px primary, 12px body/evidence, and 11px secondary baseline.

This direction is **implemented and natively accepted**. Issues #77–#80
have landed the three role surfaces, neutral resting Pane/Tab framing,
Codicons adapter, visible-type floor, bounded Command Center, one shared
active-Tab Outline, Pane-local typed-route quick navigation, and named
route-frame flattening in the production Shell. The retained
browser-only Mock was decision evidence, not native evidence, and was archived
after the 2026-08-08 native 1440×920 / 1080×700 light/dark/system acceptance.

### Tool Dock Layout — ADR-0045/ADR-0046 focused browser passed; full matrix/native pending

[ADR-0034](docs/decisions/0034-adopt-a-presentation-only-tool-dock-layout.md)
accepts the later **Docking Workbench Variant A**, which is distinct from
ADR-0031's earlier Variant A. The accepted target keeps Explorer, the one
active-Tab Outline, and a real read-only active-context Evidence projection as
fixed Tool Views that may move among Primary Sidebar, Secondary Sidebar, and
Bottom Panel. [ADR-0035](docs/decisions/0035-refine-tool-regions-and-active-context-projections.md)
introduced the bounded Outline and first Results projection. [ADR-0040](docs/decisions/0040-split-preview-and-run-result-tool-views.md)
supersedes that combined output surface with five fixed View identities.
[ADR-0043](docs/decisions/0043-separate-physical-entries-from-preview.md)
historically introduced a sixth fixed Physical entries identity, replacing
ADR-0042's nested Preview mode. [ADR-0044](docs/decisions/0044-move-page-introspection-into-the-editor.md)
historically replaced that placement with an Introspect Editor route.
[ADR-0045](docs/decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
supersedes that route model: Introspect keeps the ordinary Page Route, Page
Detail expands inline, Physical entries returns as a peer Tool after Preview,
and Stored payload is the Page's direct child. Sidebars stack assigned Views and the
Bottom Panel tabs the Views available to its current context. Regions
and Views can be revealed, toggled, resized, moved, reordered, collapsed, and
reset without changing the recursive File/Run Editor Split Tree. Customize
Layout exposes the Bottom Panel's Left, Center, Right, and Justify footprints;
Reset keeps the previously accepted Justify span across both Sidebars and the
Editor. Alignment is presentation-only and never moves a File/Run Tab or Tool
View.

[ADR-0046](docs/decisions/0046-let-the-bottom-panel-use-the-viewport.md)
removes the Bottom Panel's fixed state-level height ceiling while keeping its
rendered size inside the current Workbench viewport. Normal bottom resize leaves
a 35px Editor restore strip and exposes one finite viewport-derived pointer,
keyboard, and ARIA edge. Explicit Maximize is available from Left, Center,
Right, and Justify; it temporarily ignores that normal footprint and occludes
the Activity rail, both Sidebars, and Editor across the Workbench content
surface. Restore preserves peer-region requested visibility and sizes, Tool
placement, active Tool, and Alignment. This is an intentional Prisena deviation from pinned Code-OSS
1.132's Center-only top/bottom maximize behavior, not an upstream claim.

The ADR-0034 Tool Dock baseline is **production-implemented**. Its pure layout
module, React Dock Host, fixed View adapters, keyboard/menu move path, bounded
resize controls, and 1440×920 / 1080×700 light/dark Browser Mock visual gates
pass. The separate macOS WKWebView pointer/title-drag and real source/session
workflow recheck remains pending. ADR-0035's fresh automated/build and Browser
Mock reacceptance passed on 2026-08-08: the implementation makes region toggles local, preserves an
explicit empty region as a drop target, keeps only Explorer in the Activity
Bar, expands the shared Outline contract, moves bounded Results into a Tool,
projects the selected Plan node Inspector in Outline, and aligns the Structural
Breadcrumb presentation to Code-OSS 1.132. The separate native reacceptance
remains pending. The implementation adds no persistence,
native command, PTY/Terminal, extension host, detached window, or new
source/evidence owner. Its neutral 1px central Editor border is a deliberate
Prisena adaptation of the pinned Modern UI geometry, not an accent or claim of
pixel identity with VS Code.

ADR-0040's contextual Preview/Run Result split is accepted. Its fresh frontend
gate passed 404/404 tests and its production build passed on 2026-08-11 (with
only the existing chunk-size warning). A focused Browser Mock smoke passed the
File Evidence+Preview, immediate replacement, Run-Tab-only Run Result,
File-state restoration, no-duplicate, and clean-console paths. Required-size
light/dark Browser Mock reacceptance also passed at 1440x920 and 1080x700,
including the four Panel Alignment footprints and adjustable Preview frame.
Real WKWebView acceptance remains pending.

ADR-0043's historical sixth Physical entries View passed
435 frontend tests with 2,457 assertions, 71 locked Rust workspace tests, the
production build, rustfmt, workspace all-target Clippy with warnings denied,
and focused Browser Mock checks on 2026-08-12. The focused browser evidence
covers Page-only admission, no navigation-time load or focus steal, explicit
activation, the shared default-visible metadata rail, the retained 64-byte
stored-payload viewer, Run-only Run Result, and no horizontal overflow at
1440x920 light and 1080x700 dark. The complete required-size light/dark
four-Panel-Alignment matrix and native WKWebView acceptance remained pending
when ADR-0044 superseded that Tool placement.

ADR-0044's historical implementation kept Page
Overview free of Page Detail I/O, exposed peer **Preview data** and
**Introspect** actions, started the bounded Page Detail request only from an
explicit Introspect transition or Retry, and presented physical entries plus the
retained 64-byte sample inside the typed
`Page > Introspect > Stored payload` Editor hierarchy. Entering Stored payload
reuses retained evidence and performs no new native I/O. Its fresh gate passed
438 frontend tests across 44 files with 2,472 `expect()` calls, 71 locked Rust
workspace tests, the production build, rustfmt, and workspace all-target Clippy with warnings
denied on 2026-08-12. A focused Browser Mock smoke at 1280×720 DPR 1 passed:
both Sidebars and a 220px Bottom Panel left a 574×435 Editor host; Page stayed
free of Detail/loading until Introspect was invoked; Introspect then loaded;
Stored payload had no horizontal header overflow, kept its labels on a second
line, restored focus on Back, retained semantic tones, and left the application
console at zero errors. The complete required-size light/dark four-Panel-Alignment
matrix and native acceptance remain pending.

ADR-0045 implements the corrected current placement. On an exact Page,
**Introspect** is an explicit command rather than a destination: only that click
or Retry loads the bounded Page Detail, which expands inline beneath the Page
summary without its decoded table. Matching decoded positions appear in the
contextual **Physical entries** Tool immediately after Preview. Stored payload
is addressed directly as `Page > Stored payload` and still performs zero new
I/O. The fresh gate passes 455 frontend tests across 47 files with 2,608
`expect()` calls, 71 locked Rust workspace tests, the production build, rustfmt
check, and workspace all-target Clippy with warnings denied. A focused 1280×720
Browser Mock also passes: Introspect
keeps the Page Breadcrumb, expands Detail beneath the Page summary, and reveals
active Physical entries after Evidence and Preview; only the Tool contains the
decoded table. Physical entries exposes a loading state, moves stream
provenance and a readable vertical structural scope into its metadata rail,
and labels each compact physical-value ordinal as Page-local occurrence order,
not a Dictionary index, unique-value ID, or byte offset. Preview and
Physical entries switch independently and share rail visibility, requested
width, and table metadata-column visibility. Rail restoration stays in the
Tool's current region—before Bottom Panel tabs or in a stacked Sidebar
header—with focus handed to the replacement control. At 320px or narrower it
keeps an icon-only compact presentation with its accessible name and tooltip.
The table-column control remains inside the rail and leaves that rail in place.
Dismissing Physical entries preserves both the Page Route and
logical Preview. Stored
payload is the Page's direct child, preserves the Physical Tool selection, and
Back restores Page plus **Inspect bytes** focus. Body horizontal overflow and
application-console errors are both zero. The complete required-size light/dark
four-Panel-Alignment matrix and native WKWebView acceptance remain pending;
ADR-0044's focused smoke is historical evidence only.

ADR-0046's final frontend gate passes 457 tests across 47 files with 2,641
`expect()` calls, together with the production frontend build. At 1280×720 DPR
1, a focused Browser Mock interaction drags the Bottom Panel from 220px to
620px, leaves the 35px Editor restore strip, maximizes the Panel to 661px inside
the 663px Workbench content row, restores 220px, and reports zero application
console errors. The complete 1440×920 / 1080×700 light/dark four-Alignment
matrix and native WKWebView/macOS acceptance remain pending.

The current Panel adapter follows the pinned
Code-OSS 1.132 title grammar: one
32px row contains the context-valid Evidence/Preview/Physical entries or Run Result tabs,
active actions, movement,
Maximize/Restore, and Close. Bottom Tool content does not repeat the selected
Tab as a second header. Explorer and Outline icons come from typed resource and
address kinds with theme-adaptive category tones. The Pane toolbar keeps one
visible split/move action and places **Open Latest to Right** in its overflow.
Those Panel, Pane, and Outline refinements are the historical ADR-0035/0036
baseline and passed that baseline's required-size light/dark gate. ADR-0040
adds the contextual Preview and Run Result identities, which name the File or
immutable Run source they project, plus a continuous data-frame grammar with
an accessible pointer- and keyboard-adjustable context rail. ADR-0040's
required-size light/dark Browser Mock reacceptance passed on 2026-08-11;
native WKWebView reacceptance remains pending. The
exact upstream seams and licensing boundary are recorded in the
[Code-OSS 1.132 Panel/tab/icon research](docs/research/code-oss-1.132-panel-tabs-and-tree-icons.md).

### Session Workspace

[ADR-0010](docs/decisions/0010-revision-bound-inspection-sessions.md) replaces
the shared-Document Split view with revision-bound Inspection Sessions, while
[ADR-0018](docs/decisions/0018-bind-tabs-to-files-and-runs.md) binds durable
Tabs to opened files or successful Execution Runs. ADR-0018 supersedes the
route-per-Page ownership selected by ADR-0016/ADR-0017:

ADR-0045 implements the current runtime hierarchy:

```text
Workspace
├── Tool Dock Layout (presentation only)
│   ├── Primary Sidebar → Workspace Explorer by default
│   ├── Secondary Sidebar → shared active-Tab Outline by default
│   └── Bottom Panel → File: Evidence + Preview + contextual Physical entries
│                       Run: Run Result only
└── recursive Editor Split Tree
    └── Pane-local Workbench Tab Group
        ├── File Tab → one revision-bound Inspection Session
        │   ├── in-place File / Query route
        │   │   └── physical Page → summary + inline Page Detail after Introspect
        │   │                       └── Stored payload
        │   └── Structural Breadcrumb + bounded route picker
        └── Run Tab → one immutable successful Run snapshot
            └── in-place Summary / Plans / Results / Arrow route
```

[ADR-0015](docs/decisions/0015-add-parquet-page-inspection-and-inline-data-preview.md)
extends the File hierarchy through physical Page and defines its bounded inline
current-data preview as inspection state rather than Query/Run state.
[ADR-0041](docs/decisions/0041-add-bounded-parquet-page-detail-evidence.md)
adds a separate lazy Page Detail subview for bounded header, payload-layout,
and decoded physical-position evidence. A Column Chunk Preview identifies a
row's physical Page and shows both Column-Chunk-relative and Page-relative row
offsets when native evidence proves the mapping; a Page Preview omits the
redundant Page identity and shows only its Page-relative row offset.
[ADR-0043](docs/decisions/0043-separate-physical-entries-from-preview.md)
keeps logical Preview and decoded Physical entries as separate first-level
Tool Views. Page Detail loads only after the user explicitly activates
Physical entries on an exact Page Route; that View does not auto-focus or
replace Preview.
[ADR-0044](docs/decisions/0044-move-page-introspection-into-the-editor.md)
historically superseded that placement with a typed Page Introspect Editor child. Page
Overview remains the default and performs no Page Detail I/O; its peer Preview
data and Introspect actions preserve separate logical and physical evidence
lifecycles. Introspect owns a nested Stored payload route that appears in
Breadcrumb and Outline and reuses the retained 64-byte sample without new I/O.
The historical ADR-0044 migration passed its fresh automated, build, formatting, Clippy,
and focused 1280×720 DPR-1 Browser Mock gates. The complete required-size
light/dark four-Panel-Alignment matrix and native verification remain pending.

[ADR-0045](docs/decisions/0045-keep-page-detail-inline-and-restore-physical-entries.md)
supersedes ADR-0044's placement. Introspect is now an explicit command on the
ordinary Page Route. It admits matching Page Detail and expands the structural
evidence beneath the Page summary; decoded positions project in the separate
Physical entries Tool beside Preview. Stored payload is the Page's direct
typed child and reuses the retained 64-byte sample without new I/O.

ADR-0041's working-tree gate passed 423/423 frontend tests, 71 locked Rust
workspace tests, the production frontend build, rustfmt, workspace Clippy with
warnings denied, and a focused Browser Mock interaction check on 2026-08-11.
The Browser check covered the two scope-specific Preview column sets, semantic
metadata-column tones, the local Overview/Page Detail tabs, bounded Page kind,
compression, payload-layout, and decoded-position presentation, plus light/dark
and `1080 × 700` overflow checks. This is not native evidence; the real
WKWebView command and rendering workflow remains pending.

The Explorer is a discovery surface, not an Open Tabs list. A local Root is
introduced only through the native folder picker, and its directories and
Parquet candidates are listed lazily through opaque process-local Root, Entry,
and Cursor references. Ordinary activation focuses an already-open Session for
the candidate's exact current Revision or opens one; **Open Again**, **Open to
Side**, and Explorer drag-to-Pane perform a fresh read. Refresh replaces that
Root's discovery generation, while removing the Root leaves every opened Tab
and its evidence unchanged. There is no filesystem watcher or Root persistence.

Source requests create their Tabs immediately. The application loads up to two
sources concurrently and queues additional requests, with independent progress,
cancellation and errors. Queue time is separate from reading time, and existing
files remain available while sources open. See [the Open request design](docs/MULTI_SOURCE_OPEN_PLAN.md).

Each File Tab owns one mutable File-or-Query Route and route-local inline
preview while binding one revision-bound Inspection Session. Structure
navigation changes that Route in place; it never creates another Tab. A
successful query leaves the File Tab at Query and creates a Run Tab holding the
exact bounded `QueryResult` snapshot. Summary, Plans, Results, and Arrow change
inside that Run Tab, and later Runs do not rewrite earlier Run Tabs. Picker-open
and explicit fresh actions create a File Tab plus a new Session; ordinary Tab
movement performs no reread. Open Latest Revision creates another Session and
File Tab, copies draft plus a newly validated File route, and copies no Run.
Closing a Tab releases its native Session only when it was the final File or Run
Tab reference.
Tabs may move into an existing Pane or create a resizable Pane above, below,
left, or right of any Pane. Nested layout remains presentation-only and creates
no Comparison semantics; an empty Pane contracts after its final Tab leaves.
[ADR-0033](docs/decisions/0033-use-recursive-directional-editor-groups.md)
records this main-window Editor Group contract and explicitly excludes detached
macOS windows and persisted layouts.

The automated gate and Browser Mock interaction checks pass. The native app also
compiles and starts without a logged error. Real native file selection and the
pre-ADR-0018 GUI workflow received manual acceptance on 2026-08-04. The newer
File/Run Tab, drag, and final-reference lifecycle has Browser Mock coverage but still
needs its own native manual recheck; the record is in
[Local Prototype Acceptance](docs/LOCAL_PROTOTYPE_ACCEPTANCE.md).

## Why this exists

The prototype tests whether a dense, native-feeling workbench is an effective
way to move through this investigation path:

```text
local format target
  -> format-native retained structure
  -> Parquet Page, ORC Stream, Avro Block, or CSV contract evidence
  -> bounded current-scope data preview where row mapping is trustworthy
  -> DataFusion SQL and plans
  -> limited result preview and Arrow batch evidence
```

The Rust backend owns file access, format parsing, DataFusion execution, and
Arrow arrays. The WebView receives count-bounded metadata pages, a separately
bounded inline structure preview, row- and cell-bounded Run result previews,
and count-bounded batch descriptors. Complete schema and plan text also cross
this interface and do not yet have a total-byte ceiling. A normal browser build
uses explicitly labelled Parquet, ORC, Avro, CSV, and Paimon fixtures for
visual/interaction development; only the Tauri application reads real files
and runs DataFusion.

## Requirements

- macOS with Xcode Command Line Tools;
- [Bun](https://bun.sh/) 1.4.0, pinned by `packageManager` and checked before a run;
- Rust and Cargo compatible with the crate's minimum Rust version, 1.94 —
  `rust-toolchain.toml` pins it, so a checkout selects the right toolchain
  without you choosing one;
- Protobuf compiler (`protoc`) 33.4 for the exact Format Worker descriptor set;
- Python 3.12+ and CMake 3.25+ for native Generator resource preparation;
- network access to the JavaScript and crates.io registries on the first build,
  or an already populated local dependency cache.

The root Cargo workspace selects the published crates.io DataFusion `54.1.0`
release once for every engine-facing crate. Because this is an application, the
committed root `Cargo.lock` fixes the resolved DataFusion and transitive
Arrow/Parquet versions for reproducible builds. No sibling DataFusion source
checkout is required.
Apache Paimon table inspection pins the `paimon` and `paimon-datafusion`
`0.4.0` crates together at immutable community revision
`403a2b2e9bfc4ea66cd7e633619f1460efd18bc8`. They use DataFusion `54.1.0`
under the workspace dependency policy and keep their default features.

The first native build also prepares the checksum-locked ORC C++ helper and
Hudi Java runtime from their build inputs. See the [native ORC build contract](tools/orc-generator/README.md)
and [Hudi build contract](tools/generator-runtime/README.md). Build caches can
occupy several gigabytes under `target/` and `.scratch/`.

## Quick start

From the repository root:

```bash
./run-prototype.sh
```

For a repository-local Python environment, create it with a Python 3.12+
interpreter (for example, `python3.13 -m venv .venv`). The startup script
automatically uses `.venv` when present.

The script verifies Bun and Cargo, installs frontend dependencies when
`node_modules` is absent, and starts `bun run prisena:dev`, the fixed
Application Build Plan's development phase.

To install exactly the locked frontend dependencies before starting:

```bash
bun install --frozen-lockfile
bun run prisena:dev
```

## Use the workbench

1. Select **Add Workspace Root** in the Workspace Explorer and authorize a local
   directory. Expand directories to load bounded pages of Parquet, ORC, Avro,
   CSV, and Paimon candidates. The title-bar **Open…** menu exposes separate
   native pickers for Parquet, ORC, Avro OCF, `csv-standard-v1`, and a local
   Paimon table directory. The Workspace Explorer surfaces the same recognized
   targets. A table
   directory's own row opens the table; a separate chevron expands it, so
   browsing its files stays available.
2. Activate a candidate to focus its already-open exact Revision or create a
   File Tab. Use **Open Again**, **Open to Side**, or drag the candidate into a Pane
   when a fresh independent Session and File Tab are required.
3. Use the active File Tab's default-collapsed Outline to move between File and
   Query or lazily expand the complete bounded structural address tree. Known
   Row Group addresses are available without preloading every descendant;
   deeper Column Chunk and Page evidence still loads through the existing
   bounded actions. Successful
   executions open as separate Run Tabs; Run content is not projected back into
   the File Tab.
   Under File, move through Overview, Schema, Row Groups, Column Chunks, and
   physical Pages; the Structural Breadcrumb shows the current ancestor path.
   At any Parquet structure level, **Preview data** opens a separately paged
   bounded Preview window and immediately activates the movable Preview Tool
   View. The same slot advances from loading to its terminal state. It does not
   create a Run or Plan and does not
   replace Latest Run. On the Row Groups collection, the
   preview's first `RG` column opens the owning Row Group; inside one Row Group,
   that redundant column is omitted. Narrow Panes expose the same Outline
   from the **Outline** button instead of compressing the evidence view. Every
   standard evidence Panel, including Plan and Phase Pair, has an initially
   expanded title disclosure; folding it preserves the mounted view and its
   current selection, scroll, and draft state while leaving header actions
   independently usable. File structure navigation changes only the active
   File Tab's route; the Tab strip does not grow while drilling down.
   On an exact physical Page Route, Page Overview exposes peer **Preview data**
   and **Introspect** actions. Preview data opens or replaces only the logical
   Preview slot. Introspect keeps the ordinary Page Route and is the explicit
   Page Detail load boundary; merely navigating to the Page, opening Preview,
   or rendering the route starts no Page Detail work. Loaded structural
   evidence expands beneath the Page summary, while decoded positions appear
   in the separate **Physical entries** Tool immediately after Preview. The
   direct **Stored payload** child renders the retained sample as a
   Breadcrumb/Outline-visible depth transition without another native read.
4. Opening a Paimon table directory instead binds the latest `main`-branch
   snapshot and adds its own File Tab. Its default landing is the immutable
   **Current Revision** account and Evidence Spine. The Outline and Breadcrumb
   reach Snapshot, Schema, Manifest occurrences, the active-file account,
   partitions and buckets, changelog, Index entries, deletion-vector
   declarations, one Manifest's entries, and one Data identity; retained raw
   Snapshot/Schema/native values open through bounded zero-I/O windows. A
   Parquet-backed data file then nests the same Row Groups, Column Chunks, and
   Pages levels used for a standalone Parquet file, and that data file can also
   be opened as its own standalone Parquet Target with an independent Session.
   Current-data preview at a data file shows **Physical File Rows** — the rows as
   that one file stores them, before merge, delete markers, deletion vectors,
   and schema mapping, including Paimon system columns — labelled as such and
   pointing at Query for the table's actual rows; system columns never appear
   in query results. Active ORC- and Avro-backed data files use the same
   walk-minted File Reference boundary: the Table Tab retains and projects an
   ORC-native Stripe/Stream hierarchy or an Avro-native Header/Schema/Block
   hierarchy, exposes bounded Preview and explicit format-native Introspect,
   and can open the child as an independent format Target when requested. If the
   pinned snapshot's manifests name a file outside the table directory, the
   table still opens and Structure lists the rejected path verbatim, but query
   is disabled for the whole table. Unlike a Parquet Session, a concurrent
   writer committing a newer Paimon snapshot does not invalidate the already
   selected Snapshot. Expiration or later drift of the bound roots, Manifest
   closure, active data/sidecar/schema inputs, or index/deletion-vector inputs
   blocks only the affected live-read scope; retained structure stays visible.
5. Open another file to add a File Tab, move an existing File or Run Tab to a second Pane without
   rereading it, or use **Open Latest Revision to Right** to create a new Session
   with a copied draft and valid route but no copied Run. Side-by-side Panes are
   independent layout, not a Comparison mode.
6. Query the file or table using the fixed table name `data`. A fresh Parquet
   Session starts with a wildcard-free draft that explicitly projects every
   top-level field reported by the Parquet schema in metadata order; a fresh
   Paimon Session's draft starts empty instead. Every Paimon table kind in this
   slice — append-only, primary-key, deletion-vector, and schema-evolution — is
   queryable when Open captured its complete coherent provider-readable closure.
   Each successful execution adds a Run Tab;
   Summary, Plans, Results, and Arrow remain destinations inside it. The typed
   Results destination is a compatibility bridge to the movable Run Result Tool
   View and never renders a duplicate table. An active File Tab exposes Evidence
   plus one replaceable Preview slot with no Latest-Run fallback; an active Run
   Tab exposes only its own immutable Run Result.
7. Inspect native Plan phases through Map, Profile, and Raw views. Map search
   matches only the typed native kind and label of captured operators without
   filtering topology. In a tree or forest, a visible collapsed branch reports
   captured matching descendants hidden inside it; each hidden match belongs
   only to its nearest visible collapsed ancestor, while a match on that
   ancestor remains a direct card match. **Next** or **Previous** expands the
   captured path before selecting a hidden result. Narrow Map panes keep a
   compact search marker at the card's leading edge when the full match badge
   lies beyond the horizontal viewport. Tree-shaped
   projections also show captured input-edge connectors and the selected
   root-to-operator path, plus a bounded Captured Projection path navigator,
   branch folding, keyboard traversal, and Fit Width. Selecting an ancestor in
   that navigator reveals and selects it in the same Artifact's Map. Every
   change to the current selection uses the same vertical and horizontal
   reveal: a card that fits is brought fully into view by the nearest scroll,
   while an overwide card keeps its logical leading edge at an approximately
   14-pixel gutter so the operator identity remains visible. Manual horizontal
   scrolling is not continuously pulled back; selection or layout changes such
   as scale, folding, or viewport size can reveal the current node again. A
   bounded overview rail locates the viewport, selection, and visible search
   results in the current Map order without interpreting them as topology or
   cost. Each Map card previews one preferred captured metric observation using
   its native scope/partition and remaining-observation count. Nanosecond time
   observations are human-scaled to milliseconds on the compact card while the
   exact raw value and native unit remain available in its evidence attributes,
   tooltip, and Inspector. Other exact decimal text is visually digit-grouped without numeric coercion;
   when a separate captured `output_rows` observation exists, it is shown as a
   second native observation rather than merged into a total. The complete
   qualifiers remain available in the card description and selected-node
   Inspector.
   Profile keeps native metric scope, partition, aggregation, and labels in its
   sequence identity; it defaults to Plan order and displays exact values even
   when a safe relative scale is unavailable. During one continuous visit to
   Plans, each Artifact remembers its own selected operator across Map, Profile,
   and Raw round trips;
   Raw keeps that anchor latent, and returning to an Artifact restores only its
   exact Artifact-local node reference. Each Artifact also remembers its own
   available Map/Profile/Raw representation; a first visit uses Profile when
   metrics exist, otherwise Map when a Projection exists, then Raw. Merely
   focusing a Profile sequence that does not report the selected operator moves
   only a non-selecting keyboard cursor to the first captured observation and
   leaves that operator anchored; only explicit observation navigation changes
   it.
   This does not match nodes across phases, and view-local search, folding,
   scale, metric, sort, and scroll state may reset when a view is remounted. In
   a single Artifact, Map and Profile project the selected-operator Inspector
   below the active-Tab tree in the shared Outline, leaving the central Plan
   canvas at full width. The bridge carries only Tab/Run, Artifact, node, mode,
   and representation IDs and resolves them against the Run Tab's immutable
   Plan evidence. Raw and Phase Pair keep their existing evidence layouts and
   expose no single selected-operator Inspector. A new Run clears remembered
   operator and representation state; leaving Plans ends this ephemeral
   Plan-surface state and returning starts from the Artifact defaults.
8. Open the same Execution Run's Evidence Overview and place two distinct Plan
   Artifacts in the Twin Canvas for side-by-side inspection. Raw capture and
   derived Projection completeness remain separate: Map panels label Projection
   coverage, while Raw panels label authoritative capture coverage and replace
   an unavailable Map without implying that its Projection was complete. Each
   Map keeps an independent, collapsible selected-operator evidence tray with
   captured native attributes, exact metric fields, and Artifact-scoped
   references.
9. Inspect the active Run Tab's bounded Results in Run Result and inspect Arrow
   batch summaries in the Run Tab.

Refreshing a Workspace Root rereads its discovery listing and invalidates old
Entry and Cursor references; it does not refresh an open Inspection Session.
Removing a Root likewise removes only the discovery scope and never closes a
Tab or Session.

Queries are fully drained so `totalRows`, `totalBatches`, and terminal metrics
describe the completed output stream. Only one query runs at a time. If a
Session's path changes, its File and Run Tabs remain visible with their
complete revision-scoped structural evidence: Row Groups, Column Chunks, Pages,
and Paimon structure continue to page from the Open-time arena without source
I/O. Preview, Page Detail, Query, **Open Latest Revision**, and opening a child
as a separate target remain live reads and may fail after source drift; refresh
creates a new File Tab instead of relabeling or clearing the old one.

## Demo Parquet file

The tracked fixture is
`test-data/prisena-demo.parquet`. It contains:

- 6,000 rows in 12 Row Groups;
- 15 physical leaf columns;
- nested Struct and List values;
- Decimal and UTC Timestamp fields;
- ZSTD compression and dictionary encoding;
- page statistics, Column/Offset indexes, and Bloom filters.

Regenerate a disposable copy without changing the tracked fixture:

```bash
cargo run -p prisena-parquet --locked --example generate_demo_parquet -- \
  /tmp/prisena-demo.parquet
```

## Demo Paimon tables

Local and contained S3 Paimon tables offer **Preview** on table/Snapshot/Current Revision
pages and on an exact partition or bucket in Physical layout. This shows merged
logical rows in the existing Preview Tool without creating a Query Run.
Data-file Preview continues to show physical records. Until the total is known,
the window says “more rows”. Logical Preview accepts offsets through 500;
Query remains available for larger scans. See
[ADR-0110](docs/decisions/0110-preview-logical-paimon-rows-at-table-and-layout-scopes.md)
and its [contract refinement](docs/decisions/0112-tighten-inspection-preview-contracts-and-navigation.md)
for scope and limits.
The [reading and presentation follow-up](docs/decisions/0113-stabilize-preview-reading-and-make-scope-persistent.md)
keeps reread pagination stable, preserves actual short-window backtracking, and
retains the captured scope with its Preview. The later
[presentation refinement](docs/decisions/0115-dismiss-preview-notes-and-remove-the-repeated-scope-header.md)
keeps scope details in Metadata and removes the repeated header above the data.
Closing a row-semantics explanation removes it completely for the application
session, with no collapsed title left behind.
[Remote logical Preview](docs/decisions/0114-preview-remote-paimon-logical-rows-through-the-frozen-closure.md)
uses the same bounded reader over the Session's frozen S3 object closure, with
typed failures and remote read counters. Rows are decoded locally and Preview
creates no Query Run.

For a portable demo workspace with ten clean tables, Chinese walkthrough,
per-table SQL, and SHA-256 inventory, run
`python3 tools/paimon-fixtures/export-demo.py`, then open
`test-data/paimon-demo` as a local Workspace Root. See the
[demo walkthrough](tools/paimon-fixtures/DEMO.zh-CN.md). The exporter copies
reviewed artifacts unchanged and refuses to overwrite an existing directory;
use `--verify` to check an export or `--output` to select a new directory.

Tracked fixture tables live under `test-data/paimon/`: `append_only`, `pk_mor`
(primary-key, merge-on-read), `pk_dv` (primary-key, deletion vectors),
`orc_append` (ORC-backed data files), and `schema_evo` (a schema-evolved
table). Three further directories — `adversarial_manifest_list`,
`adversarial_manifest_name`, and `adversarial_data_file` — are each a copy of
`append_only` with exactly one name changed to violate open-time containment,
used to exercise the rejection paths against a hostile table rather than only
asserting them.

These warehouses were written by the reference implementation, Java Paimon
1.3.1 through Spark 3.5.3, and are tracked directly rather than generated by a
Rust example so tests need neither a JVM nor Docker. Regenerating or extending
them requires that same reference pipeline, described in
`docs/research/paimon-snapshot-correctness-verification.md`; the adversarial
copies are produced by `test-data/paimon/build-adversarial-fixtures.py`, which
patches a name in place at identical byte length and fails loudly if its
target pattern is not found exactly once. Do not hand-edit the tracked
Avro/ORC bytes directly.

## Verification

Run the complete automated verification set from the repository root:

```bash
bun run build
bun run test:frontend

cargo fmt --all -- --check
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Current automated coverage includes the pure Plan Map, Metric Profile, and
Workspace state models; typed Plan Map connector rendering; Metric Profile
listbox/option accessibility semantics; Artifact-local Phase Pair node-evidence
rendering; the shared active-Tab Outline and Pane-local typed-route projection,
Workbench shell and Parquet
detail-module semantics; real Parquet metadata and physical Page inventory;
read-only SQL rejection; command-state execution through terminal metrics;
registered Tauri MockRuntime IPC command payloads; bounded inline data and Run
result previews; bounded Plan serialization; and metadata paging boundaries. It
also covers real Paimon table opening; the validated walk and open-time
containment gate, including against the adversarial fixtures; the Phase 0
policy/capture/remote-closure contracts; strict capability and frontend
decoding; Current Revision occurrence/artifact/entry/identity ownership;
active/inactive/conflict, layout/changelog/index/DV/provider semantics; bounded
account paging and retained-value projection; Physical File Rows preview; and
Paimon-backed query execution across the append-only, primary-key,
deletion-vector, and schema-evolution fixtures. The structure observer also
checks all nine clean fixtures, including partitioned-bucket, changelog,
dynamic-bucket, ORC, and Avro cases.
The current repeatable working-tree gate passes the production frontend build,
678 frontend tests across 77 files with 3,688 `expect()` calls, 382 locked Rust
workspace tests plus three explicit ignored external tests, Rust formatting,
and Clippy with warnings denied. It covers the Session-keyed and Workspace Root registries, File/Run Tab
ownership, bounded discovery and activation, Open Latest behavior, Tab
movement, close lifecycle, native command contracts, existing evidence limits,
and the Paimon Session's pinned-snapshot binding and containment gate.
There are no automated browser end-to-end or accessibility tests. A dedicated
CI workflow runs only the digest-pinned external Silo remote lane; it does not
replace the ordinary local checks or native acceptance. Native
file selection and the WebView bridge remain a manual smoke gate; the
pre-ADR-0018 workflow received manual acceptance on 2026-08-04, while the
File/Run Tab lifecycle and the Paimon Current Revision slice still need their
own native recheck. The focused Browser Mock evidence does not replace the
complete required-size light/dark/four-Panel-Alignment matrix. The complete
local delivery gate is documented in
[Local Prototype Acceptance](docs/LOCAL_PROTOTYPE_ACCEPTANCE.md) and the
repeatable checks are available through `./verify-local-prototype.sh`.

## Appearance and language

The native macOS traffic lights overlay the WebView title surface. The slim
`AppChrome` strip is a Tauri deep drag region with explicit no-drag islands for
the bounded Command Center and title actions. The VS Code-shaped Shell that
[ADR-0029](docs/decisions/0029-adopt-a-vs-code-shaped-shell-on-macos-native-chrome.md)
records now reserves the Activity Bar for Workspace Explorer, puts Appearance
and region-local Primary/Secondary/Bottom toggles in the title actions, and
uses Tool headers, menus, drag, and keyboard paths for Outline, Evidence, and
the contextual Preview and Run Result placements. It exposes native source pickers through the Command Center
and retains a 22px
Status Bar that only restates the active Session's identity, the running-query
state, and the Guarded and Browser Mock tags.
[ADR-0030](docs/decisions/0030-render-the-shell-as-floating-cards-on-a-backdrop.md)
originally rendered that Shell as two planes; ADR-0031 now maps the rounded
hosts to distinct Tool and Editor roles over the retained backdrop, with the
active Tab as a neutral chip inside its Pane. The Command Center, Appearance
Popover, and Pane Tab overflow Menu use narrowly wrapped Radix overlay
behavior for keyboard navigation, collision positioning, dismissal, and focus
restoration. The Appearance Popover provides system, light, and dark color
modes for the current session. The former four-color palette selector is
parked pending a separate redesign; a fixed semantic accent still serves
focus, selection, primary action, and drag/drop. Status and evidence colors
remain intentionally separate from that accent.

[ADR-0031](docs/decisions/0031-adopt-the-vs-code-2026-workbench-direction.md)
partially supersedes those presentation clauses while preserving the rounded
macOS geometry and existing state/API/native ownership. Its current contract
assigns fixed Tool Views to neutral Tool surfaces, Panes to an Editor surface,
and menus/Quick Access to transient Action surfaces. The title center becomes a
bounded Command Center; accent is
reserved for focus, selection, primary action, and drag/drop rather than a
resting Pane perimeter. The role surfaces, neutral framing, Codicons, type
floor, bounded Command Center, navigation relocation, and named editor-frame
flattening from #77–#79 are current and passed the #80 native acceptance gate
on 2026-08-08.

[ADR-0094](docs/decisions/0094-align-the-command-center-quick-access-and-welcome-with-the-1132-modern-ui.md)
draws that Command Center, its Quick Access widget, the Pane-local structural
picker, and the Welcome page to the Code-OSS 1.132 Modern UI. The trigger is
transparent at rest inside a hairline and keeps `⌘P` in its tooltip; the
widget opens 6px under the window top over the title bar at up to 600px,
with 22px rows, inline descriptions, right-aligned group separators, an
accent-filled focused row, highlighted matches, and no footer; the Welcome
page is the Getting Started composition of a product name, subtitle, Start
rows, Supported targets rows, and a footnote. What the Command Center
searches is unchanged. The ADR's status line records which gates that pass
has cleared.

[ADR-0095](docs/decisions/0095-align-the-activity-rail-side-bar-and-tab-selection-with-the-1136-modern-ui.md)
brings the navigation surfaces to Code-OSS 1.136.1's Modern UI: the Activity
rail is a bordered card joined flush to the Primary Side Bar, with 24px
icons and a 32px rounded square for the selected and hovered item; the
Explorer's rows are 22px, inset and rounded, and its active source, the
editor Tabs and the Tool tabs all select with the theme's one neutral
selection fill instead of accent or a translucent tint. The ADR's status
line records which gates that pass has cleared.
[ADR-0096](docs/decisions/0096-size-editor-tabs-to-their-labels-and-shrink-before-scrolling.md)
then sizes editor Tabs to their labels: a Tab is as wide as its name while
the strip has room and every Tab shrinks evenly to 80px before the strip
scrolls; the close button is a 24px overlay in a reserved trailing column;
the strip has a 3px hover-visible scrollbar, scrolls sideways under a
vertical wheel, and reveals the active Tab.
[ADR-0097](docs/decisions/0097-make-the-empty-explorer-a-welcome-pane-and-close-the-card-seam.md)
makes the empty Explorer a welcome pane — a 28px "No Folder Opened" header
over left-aligned paragraphs and full-width Open Folder and Open from
Connection buttons in the 2026 themes' button colours — and closes the gap
between the Shell's cards to upstream's 4px.
[ADR-0118](docs/decisions/0118-open-vs-code-shaped-context-menus-on-tabs-the-activity-bar-and-the-panel.md)
gives the Shell upstream's context menu: a right-click on an editor Tab, on
the strip beside the Tabs, on the Structural Breadcrumb strip, on the
Activity Bar or on the Bottom Panel's tabs opens the `.monaco-menu`-shaped
menu in the 2026 themes' `menu.*` colours, offering only actions the Shell
already owns — Close, Close Others, Close to the Right, Close All, Copy
Path, Copy Name and Split & Move for a Tab; Copy Path, Copy Name and Open
Query for the Route strip, which also stops taking a text selection the way
`.monaco-breadcrumbs` does, down to the repeat click that would otherwise
reach past it into the page beneath; the Activity switcher and the Primary Side Bar
for the rail; view toggles, Panel Position, Align Panel, maximize and Close
Panel for the Panel — while the WebView's own menu is suppressed everywhere
but in editable text.

The Explorer's file and table rows also have context menus for Open, Open Fresh,
Open Fresh to the Side, and copying the displayed full path, relative path or
name. Directories add independent Expand/Collapse and Refresh actions. Root
headers and empty listing space offer Open Folder, Open from Connection,
Refresh, Collapse All and Close Folder as applicable; closing a folder only
removes discovery and keeps its open Tabs. Sidebar Tool headers expose their
existing collapse and layout actions on right-click. Opening any of these
menus does not open a source, expand a directory or change the active Editor.
Choosing **Query Current File** (or **Query Current Table**) executes
`SELECT * FROM data` and activates a new immutable Run on success. The command
resolves that entry through the normal Open path, reuses an exact-revision File
Tab when available, and initializes an unopened target before querying. A
source retained only by older Run Tabs gets a fresh File Tab. Existing SQL
drafts and older Runs remain intact. There is no implicit SQL `LIMIT`; normal
read-only query admission and bounded result capture still apply. While another
query or source Open is active the command is disabled, and failures publish no
successful Run.

While a query executes, its File Tab shows a loading page using the source Open
page's identity and status layout: the submitted SQL, source Revision,
indeterminate activity and elapsed time observed by this Window. The original
editor stays mounted and its SQL draft is retained. Switching to an older Run
keeps that Run visible; returning to the File Tab continues the same elapsed
reading. Success clears the loading page and activates a new Run; failure
restores the Query editor and its error. The page does not infer engine stages,
percentage completion or an ETA, and adds no query-cancellation command.

The Workbench preloads a deferred CodeMirror 6 chunk after its first paint so
the first Query Route does not swap through the former editor. The reducer-owned
Session SQL draft remains authoritative; CodeMirror retains only Session-scoped
selection, scroll, and undo state and offers syntax-aware Schema completion for
the fixed table `data` plus bounded identifiers from the current draft. SQL
highlighting uses VS Code Light+/Dark+ semantic colors. Typing or `Ctrl+Space`
opens matching candidates; Tab accepts the selected candidate only while that
list is open. Successful Runs capture SQL text rather than editor state.

All static UI copy comes from the typed English catalog. The i18n module owns
interpolation, document language, and locale-aware number, byte, and duration
formatting. English is the only catalog today. Raw source paths, Parquet values,
plans, metrics, warnings, and backend errors remain untranslated evidence.
ADR-0020 records this as an explicit prototype contract rather than incomplete
multilingual support. ADR-0019 likewise keeps theme, layout, and recent-source
persistence deferred until one versioned, security-reviewed settings seam
exists.

## Current limitations

- Native file selection and the complete Tauri GUI workflow are manually rather
  than automatically verified. The current prototype is accepted, but future
  cross-stack changes must rerun that smoke gate.
- Open capture has Open Budget Policy V2 per-attempt and process
  Session/retained-byte
  admission plus cooperative cancellation. Its Retained Account is policy
  accounting rather than allocator-exact RSS, a blocking dependency call may
  delay cancellation drain, and the future settings panel/persistence is not
  implemented. Query still has separate cancellation and resource-control debt.
- Workspace Roots are process-local discovery scopes with bounded, on-demand
  directory listings. They have no watcher, persistence, or dataset semantics.
- Workspace containment checks are path-based and do not eliminate a
  time-of-check/time-of-use race if another process mutates an authorized path
  during enumeration or activation. Descriptor-relative no-follow opening is a
  release blocker before treating Root containment as a production guarantee.
- Directory-backed datasets, lakehouse catalogs, database
  sources, and object-store adapters other than the bounded S3-compatible
  remote file/Paimon slice are not implemented. That remote slice is not a
  release-supported capability until its remaining gates pass.
- Paimon uses no catalog and permits no write to an opened table. Local paths
  use the validated filesystem walk; remote tables use one contained injected
  Operator and never Paimon's `storage-s3`. Branch and tag selection,
  historical snapshots, and snapshot-history browsing are not implemented;
  the Session always binds the latest `main`-branch snapshot. The remote
  deterministic PK/DV/schema-evolution/ORC matrix passes; broader provider and
  native acceptance remain release gates.
- Every successful Run carries the closed Query Scan Account availability
  contract. A Parquet-target Run reports `noPaimonScan`; every Paimon-bound Run
  at the pinned dependency conservatively reports
  `notImplemented/samePassObserverUnavailable`. No same-pass Query Scan Account
  is available, and Prisena neither parses Plan text nor replans to fabricate
  one.
- The browser preview opens an illustrative Paimon table rather than a real
  one, because it has no filesystem. Every payload it returns carries the same
  `browserMock` evidence origin the Parquet preview uses.
- The Workspace Explorer detects a local Paimon table directory by the presence
  of `schema/schema-N`; a remote directory is promoted on demand after a
  guarded `schema/schema-0` probe. A table whose schema directory is missing or
  unreadable browses as an ordinary directory and stays openable through the
  picker.
- Active ORC- and Avro-backed Paimon data files retain their format-native
  arenas and support drill-in, inline Preview, bounded Introspect where
  applicable, and independent Target Open. Paimon table-index and
  data-file-index payload contents are still not exposed.
  Their declarations and typed capability outcomes are evidence in Current
  Revision, not Physical Artifact Detail.
- Paimon containment is temporal, not physical: opening validates every name
  the pinned snapshot's manifests can cause to be read before it is joined
  onto the table directory, but a validated plain name can still be a symlink
  outside the table. Manifest decoding also lacks a parser-safe pre-allocation
  bound for decompressed bytes and attacker-declared entry counts; the later
  20,000-entry and retained-byte admission gates cannot undo an allocation the
  pinned decoder already performed. Neither gap is defended in this slice; see
  [Security](SECURITY.md).
- Run history, settings persistence, query cancellation, and timeouts are not
  implemented.
- Physical Page headers are inventoried, and Page-scoped logical values are
  previewed only when a trustworthy row range is available. `ordinal` counts
  every physical Page, while `dataPageOrdinal` counts only Data Page V1/V2.
  Dictionary and Index Pages are not rows, and nested/repeated Data Page V1
  values are not labeled as rows without usable Offset Index evidence.
- Offset Index locations may be retained under a per-Session bound for Page-row
  mapping. Page Detail exposes only bounded on-disk prefixes, decoded payload
  layout, and decoded physical-position samples. Under ADR-0045, encoded
  provenance remains stream-level and never invents a
  per-entry byte span. The retained 64-byte on-disk prefix may be rendered only
  by the typed `Page > Stored payload` read-only Hex + ASCII page
  with Page-payload-relative sample offsets and selected-byte forms. Entering
  that route performs no new native I/O, and it does not export a complete
  Page, per-value encoded byte spans, dictionary IDs, or a physical-to-logical
  row join. `physicalValueOrdinal` is only Page-local occurrence order among
  present decoded physical values; equal values may have different ordinals.
  Any future real Dictionary index requires separate typed decoder evidence,
  tracked by [issue #93](https://github.com/prisena/prisena/issues/93), and
  must not be inferred from that ordinal or the final value. A future
  complete-Page reader would require a separately accepted bounded
  opaque-cursor interface addressed by Session and structural Page identity;
  the WebView must not supply file offsets or ranges. Dedicated
  Column Index, Offset Index-location, and Bloom-filter
  content views remain out of scope.
- Plan Projection node references are scoped to one Artifact and do not claim
  identity across phases, Runs, or engines.
- Map branch folding is available only when a Projection is a tree or forest;
  general graphs are flattened into a searchable, virtualized ordered list
  without ambiguous hierarchy, folding, an invented connector tree, or a
  canonical parent path. The Captured Projection path is derived only from
  typed captured edges and is labeled as truncated when its source Projection
  is truncated; it does not reconstruct missing topology from Raw text. Hidden
  search summaries likewise count only captured/retained matching descendants,
  never a native total, and are not produced for general graphs.
- The Map overview rail uses at most 64 visible-search bins plus one viewport
  and one selected-operator indicator over the current visible Map order. It is
  not a topology, hot-path, cost, or cross-Artifact alignment view.
- A Map card shows one preferred exact captured metric observation and, when
  separately captured, one `output_rows` observation. Neither is aggregated or
  inferred as a total. The primary presentation-only unit preference is
  nanoseconds, then bytes, then rows, with capture order as the tie-break;
  Profile and the selected-node Inspector retain the complete observation set.
- Plan Phase Pair is limited to two Artifacts from the same Execution Run. It
  exposes only each side's captured Projection evidence and does not align
  nodes, compare Run Metrics, synchronize selections or scroll, or produce a
  semantic diff. Cross-Run and cross-engine comparison remain deferred.
- Native Plan text can be explicitly truncated at its capture limit; lossless
  paged Plan Artifact reading is not implemented.
- Arrow inspection is batch-level; Array and Buffer trees are not exposed.
- Query rows cross the Tauri interface as JSON with row and cell limits, not
  Arrow IPC. Result width and total response bytes are not capped yet.
- Complete schema, SQL, metadata strings, result width, and the overall
  response still have no total-byte ceiling. Plan evidence has separate local
  capture limits. Inline preview has an approximately 2 MiB local accounting
  budget, but that is not a hard serialized IPC-message ceiling.
- External Parquet Column Chunk files are reported but not followed.
- A Parquet Session's Target Revision guard uses canonical path, file size, and
  modification time; it is not a content hash. A Paimon Session's Target
  Revision instead composes table directory, branch, snapshot ID, and schema
  ID — a composite identity, never a hash either.
- Open admission uses a validated versioned policy frozen per attempt, with
  default per-Session and process retained-byte/count bounds. The native policy
  can be replaced for future Opens, but no settings panel or persistence exists
  yet. Cancellation cannot preempt a blocking dependency call already running.
- Tauri can build an unsigned local application bundle, but signed/notarized
  distribution is not accepted and the development configuration has no CSP.

These limitations are intentional prototype boundaries, not supported behavior
waiting behind hidden flags.

## Repository layout

```text
.
|-- src/                         React/TypeScript WebView
|   |-- api.ts                   frontend/native adapter seam
|   |-- types.ts                 shared frontend contracts
|   |-- components/              workbench plus concrete Parquet, Paimon, and Plan View Modules
|   |-- workbench/               reducer, state, selectors, Route, Split Tree, and projection seams
|   |-- i18n/                    typed English catalog and formatters
|   `-- theme/                   system/light/dark mode state
|-- crates/                      frontend-independent Rust kernel
|   |-- prisena-model/           shared types and pure helpers
|   |-- prisena-capture/         Open budgets, progress, cancellation, drain, and retained accounting
|   |-- prisena-format-plugin-build/ Format Build Plans, source manifests, receipts, reports, and atomic staging
|   |-- prisena-format-plugin-contract/ closed startup/operation schemas, catalogs, and exact identities
|   |-- prisena-format-plugin-host/ inventory admission, recognition, supervision, and generic gRPC Job client
|   |-- prisena-format-worker-runtime/ bounded Worker Job scheduling, cancellation, results, and adapter dispatch
|   |-- prisena-parquet/         Parquet evidence, Pages, and inline-data inspection
|   |-- prisena-paimon/          validated Paimon walk and table evidence
|   |-- prisena-query/           DataFusion execution and Plan evidence capture
|   `-- prisena-core/            Session kernel, Workspace discovery, and format composition
|-- src-tauri/
|   |-- src/lib.rs               thin Tauri command façade, native pickers, and app lifecycle
|   |-- resources/format-plugins/ generated first-party startup inventories
|   `-- capabilities/            minimal Tauri permissions
|-- test-data/                   tracked Parquet fixture plus tracked Paimon table fixtures
|-- tests/                       frontend model and SSR presentation-module tests
|-- docs/assets/                 visual concept reference and editable design asset
|-- docs/                        architecture, product map, and decisions
|-- AGENTS.md                    project instructions for coding agents
|-- CONTRIBUTING.md              development and review workflow
|-- SECURITY.md                  prototype threat model and reporting
`-- CHANGELOG.md                 notable changes by release
```

## Documentation

- [Domain glossary](CONTEXT.md)
- [Product Map](docs/PRODUCT_MAP.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Format Worker native interface](docs/FORMAT_PLUGIN_NATIVE_INTERFACE.md)
- [Format Worker startup and availability](docs/FORMAT_PLUGIN_STARTUP.md)
- [Format-native frontend registration and live availability](docs/FORMAT_PLUGIN_FRONTEND_INTERFACE.md)
- [Application Build Plan](docs/APPLICATION_BUILD_PLAN.md)
- [Archived Format Plugin migration handoff](docs/FORMAT_PLUGIN_MIGRATION.md)
- [Archived selective Format Plugin build contract](docs/FORMAT_PLUGIN_BUILDS.md)
- [Paimon Table Target specification](docs/PAIMON_TABLE_TARGET.md)
- [Paimon Deep Inspection contract and phase status](docs/PAIMON_DEEP_INSPECTION.md)
- [Architecture decision records](DESIGN_DECISION.md)
- [VS Code upstream reuse manifest](docs/UPSTREAM_VSCODE.md)
- [Third-party notices](THIRD_PARTY_NOTICES.md)
- [Contributing](CONTRIBUTING.md)
- [Security](SECURITY.md)
- [Changelog](CHANGELOG.md)
- [Agent guide](AGENTS.md)

## Release and license

Version `0.1.0` is a development prototype. There is no compatibility promise,
installer, updater, code signature, notarization, or supported release channel.

No license file has been selected. Do not redistribute or present this project
as open source until the repository owner explicitly chooses and adds a
license. Third-party material used by the development prototype retains its
own licenses and attribution in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
