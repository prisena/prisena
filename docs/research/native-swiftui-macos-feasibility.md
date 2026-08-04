# Prisena native SwiftUI macOS feasibility

- **Status:** Research snapshot; no product scope, dependency, or implementation change
- **Date:** 2026-07-30
- **Question:** If Prisena remains macOS-only, should its React + Tauri UI be
  replaced by a native SwiftUI UI, with AppKit used only where SwiftUI has no
  adequate control?

## Executive conclusion

**Yes, a macOS-only native Prisena is feasible, but the practical architecture
is “SwiftUI-first with explicit AppKit escape hatches,” not strict SwiftUI-only.**

For the current bounded, single-file prototype, SwiftUI can cover nearly all of
the visible UI: windows, toolbar, navigation sidebar, schema outline, metadata
tables, SQL editor, result preview, and exact plan text. It also gives Prisena
the most direct route to the macOS 27 appearance: standard SwiftUI and AppKit
components automatically inherit the current system look, including Liquid
Glass behavior, active/inactive-window treatment, accessibility settings, and
future refinements. Apple explicitly recommends adopting the new appearance by
using system components and removing custom backgrounds rather than manually
reproducing glass. [Adopting Liquid Glass](https://developer.apple.com/documentation/TechnologyOverviews/adopting-liquid-glass),
[What's new in SwiftUI at WWDC26](https://developer.apple.com/videos/play/wwdc2026/269/)

The difficult part is not rendering the inspector. It is reproducing the
proposed **Dockview-like workbench**: arbitrary in-window tab groups, nested
horizontal/vertical splits, drag targets, detachable documents, focus
restoration, and serialized layouts. Apple provides the lower-level parts but
no first-party SwiftUI or AppKit type that composes them into an IDE-style
docking manager. That absence is an inference from the responsibilities of the
relevant public APIs, not an Apple compatibility promise.
[WindowGroup](https://developer.apple.com/documentation/SwiftUI/WindowGroup),
[NSWindowTabGroup](https://developer.apple.com/documentation/appkit/nswindowtabgroup),
[NSSplitViewController](https://developer.apple.com/documentation/appkit/nssplitviewcontroller),
[SwiftUI drag and drop](https://developer.apple.com/documentation/SwiftUI/Adopting-drag-and-drop-using-SwiftUI)

That does **not** mean Prisena must immediately build docking itself.
[Bonsplit 1.1.1](https://github.com/almonk/bonsplit) is a small native Swift
Package candidate that already exposes SwiftUI pane content, tabs, horizontal
and vertical splits, cross-pane tab drag and drop, keyboard pane navigation,
and layout/tree snapshots. It materially lowers the native experiment's entry
cost. It is not yet a proven product dependency: its documented restoration
surface and test depth need a focused proof of concept before Prisena relies on
it.

The recommended decision is therefore **not an immediate rewrite**. First build
a thin native feasibility slice while extracting the existing DataFusion logic
into a Tauri-independent Rust core. Keep React + Tauri working until the native
slice proves four gates:

1. the Rust/Swift boundary preserves every current evidence and limit contract;
2. a two-document comparison workspace feels correct with keyboard and
   VoiceOver;
3. native tables and exact plan text stay smooth at current and stress-test
   sizes; and
4. Bonsplit passes restore, accessibility, lifecycle, and stress tests, or the
   remaining custom workspace code is acceptable to own long-term.

If native fidelity is the primary product differentiator and Prisena accepts
macOS-only distribution, passing those gates would justify migration. If rapid
delivery of a highly customizable docking workspace is more important,
React + Tauri + Dockview remains the lower-risk route.

## What “pure SwiftUI” should mean here

There are three materially different choices:

| Choice | Feasibility | Assessment |
| --- | --- | --- |
| Strict SwiftUI, no AppKit adapters | Enough for the current single-file prototype and a fixed three-pane layout | **Not recommended** for the proposed customizable workbench or worst-case table/text workloads |
| SwiftUI app shell plus small AppKit adapters | Native scenes, toolbar, sidebar, forms, menus, and most tables in SwiftUI; AppKit for advanced split control, table/outline fallback, large text, and window-tab integration | **Recommended native architecture** |
| AppKit app with SwiftUI hosted inside | Maximum control over an IDE-like workbench, but more imperative code and less benefit from SwiftUI's scene/document model | Viable fallback only if the workspace controller dominates the app |

Bonsplit fits the second choice as a native Swift Package with a SwiftUI-facing
workspace API. It reduces how much Prisena may need to implement, but it does
not justify forbidding targeted AppKit fallbacks for tables, text, or window
integration.

Apple officially supports embedding AppKit views and controllers in SwiftUI
through `NSViewRepresentable` and `NSViewControllerRepresentable`; coordinators
bridge delegate and target-action events back into SwiftUI state.
[NSViewRepresentable](https://developer.apple.com/documentation/swiftui/nsviewrepresentable)

This is still a native macOS app. “SwiftUI-first” is a more useful quality bar
than banning AppKit, because `NSTableView`, `NSOutlineView`, `NSSplitView`,
`NSTextView`, and native window tabbing are public platform APIs, not visual
workarounds.

## Product model: documents, windows, tabs, and sources

### Native document and window support

SwiftUI's `DocumentGroup` supplies document menus, open/save handling, and
multiple documents on macOS. `WindowGroup` supplies multiple instances of a
window and macOS can gather those windows into a system tabbed window.
[DocumentGroup](https://developer.apple.com/documentation/SwiftUI/DocumentGroup),
[WindowGroup](https://developer.apple.com/documentation/SwiftUI/WindowGroup)

macOS 27 adds a new URL-based `Document` / `ReadableDocument` model. It gives a
document direct file-URL access, coordinated reads, progress reporting, and
asynchronous readers. It is especially relevant to a viewer that passes a file
URL to a Rust parser instead of loading the file into Swift `Data`. It is beta
API as of this research snapshot and must be retested against the final SDK.
[Creating a document-based app](https://developer.apple.com/documentation/swiftui/creating-a-document-based-app),
[URLDocumentConfiguration](https://developer.apple.com/documentation/swiftui/urldocumentconfiguration)

Parquet, database, and future storage formats that the app does not own should
be declared as imported Uniform Type Identifiers rather than as Prisena-owned
formats. Apple distinguishes imported types from exported formats and supports
functional conformance such as `public.database`.
[Defining file and data types](https://developer.apple.com/documentation/uniformtypeidentifiers/defining-file-and-data-types-for-your-app)

### Why `DocumentGroup` alone is not Prisena's future workbench

`DocumentGroup` naturally models **one file-backed document per scene**. That is
excellent when a Parquet file is the document. It becomes a poor root abstraction
when one Prisena workspace can hold:

- several local files;
- a database relation or query result with no document URL;
- an object-store or lakehouse target;
- query Runs and Plans derived from a source; and
- two or more of those targets arranged in one comparison layout.

For that future, use `WindowGroup(for: WorkspaceID.self)` as the application
scene and let a Prisena-owned `WorkspaceSession` contain `SourceSession`
values. The scene identity opens or focuses a workspace; the session owns its
source tabs, selection, query runs, Plan views, and layout adapter.
Each source session may be file-backed, database-backed, remote, or derived.
Native macOS windows can still be gathered into tabs, and AppKit exposes their
tab group when Prisena needs to observe or control it.
[NSWindow tabbing mode](https://developer.apple.com/documentation/appkit/nswindow/tabbingmode-swift.property),
[NSWindowTabGroup](https://developer.apple.com/documentation/appkit/nswindowtabgroup)

For the **currently implemented** single-file slice, either scene model works.
Choosing `WindowGroup` now would be the more forward-compatible option only if a
recorded product decision actually adds multi-source workspaces. This research
does not make that scope change.

## Customizable in-window workspace

### Capabilities available from Apple

- `NavigationSplitView` provides a conventional two- or three-column Mac
  hierarchy with sidebar visibility and width preferences.
  [NavigationSplitView](https://developer.apple.com/documentation/swiftui/navigationsplitview)
- `HSplitView` and `VSplitView` provide user-resizable linear panes and can be
  nested.
  [HSplitView](https://developer.apple.com/documentation/swiftui/hsplitview)
- `NSSplitViewController` provides more control over child insertion/removal,
  collapse behavior, holding priorities, inspectors, and lazy child loading.
  `NSSplitView` can autosave divider positions.
  [NSSplitViewController](https://developer.apple.com/documentation/appkit/nssplitviewcontroller),
  [NSSplitView autosave](https://developer.apple.com/documentation/appkit/nssplitview/autosavename-swift.property)
- `TabView` / `NSTabViewController` provide an in-content tab selection model;
  `NSWindowTabGroup` manages a tabbed collection of whole windows.
  [NSTabViewController](https://developer.apple.com/documentation/appkit/nstabviewcontroller),
  [NSWindowTabGroup](https://developer.apple.com/documentation/appkit/nswindowtabgroup)
- SwiftUI's `draggable` and `dropDestination` modifiers move typed
  `Transferable` values between views and apps.
  [Adopting drag and drop using SwiftUI](https://developer.apple.com/documentation/SwiftUI/Adopting-drag-and-drop-using-SwiftUI)
- `SceneStorage` restores lightweight state scoped to a scene, while larger
  layout state should remain in a Prisena-owned model or persistence layer if
  persistence is later approved.
  [SceneStorage](https://developer.apple.com/documentation/swiftui/scenestorage)

### Missing composition layer

None of those APIs owns the complete relationship below:

```text
WorkspaceNode
  = tabGroup(activeTab, tabs[])
  | split(axis, ratio, first: WorkspaceNode, second: WorkspaceNode)
```

Apple does not own this complete tree. Prisena therefore needs either a native
workspace package or its own implementation of the tree, mutation rules,
stable panel IDs, minimum sizes, drop zones, keyboard equivalents, focus
recovery, undo behavior, and encoding. A custom renderer could recursively use
`HSplitView` / `VSplitView`, though AppKit is likely preferable for exact dynamic
insertion/removal and divider persistence.

### Bonsplit as the first native workspace candidate

[Bonsplit](https://github.com/almonk/bonsplit) is the most directly relevant
off-the-shelf native candidate found in this review. Its own README documents:

- SwiftUI content hosted in a native macOS tab-and-split layout;
- tab reordering within and between panes;
- horizontal and vertical splits;
- keyboard navigation and delegate callbacks;
- configurable view lifecycle, including `keepAllAlive` for preserving focus,
  selection, scroll position, and SwiftUI state; and
- `layoutSnapshot()` and `treeSnapshot()` inspection APIs.

Version 1.1.1 is installable through Swift Package Manager. The package manifest
sets macOS 14 and Swift tools 5.9 as its minimums and declares no package
dependencies. [Package manifest](https://github.com/almonk/bonsplit/blob/main/Package.swift),
[1.1.1 release](https://github.com/almonk/bonsplit/releases/tag/1.1.1)

This changes the assessment from “Prisena must build docking” to **“Apple has
no first-party manager; evaluate Bonsplit behind a Prisena-owned adapter before
building one.”** The adapter should expose only domain-neutral operations such
as `open`, `close`, `move`, `split`, `activate`, and `snapshot`; presentation
views still receive a `SourceSessionID`, and inspection evidence must never be
stored in the workspace tree.

Bonsplit is promising, not yet validated:

- its README describes saving/restoring layouts, but the documented public API
  shows snapshot/query and divider-setting calls without a matching complete
  snapshot-import or restore operation;
- the public test file currently covers a small set of controller operations,
  not drag/drop, nested split restoration, keyboard navigation, accessibility,
  or large content lifecycles; and
- `keepAllAlive` preserves UI state by retaining every tab view, so Prisena must
  measure memory with multiple result tables and plans rather than adopting it
  globally.

[Bonsplit API documentation](https://github.com/almonk/bonsplit#api-reference),
[Bonsplit tests](https://github.com/almonk/bonsplit/blob/main/Tests/BonsplitTests/BonsplitTests.swift)

The Bonsplit proof of concept must verify nested split creation, cross-pane tab
drag, source/tab identity, focus restoration, VoiceOver order, full keyboard
operation, minimum pane sizes, light/dark and inactive-window appearance,
memory under both lifecycle modes, and a real encode/reconstruct round trip.
If any gate fails, the package remains replaceable behind the adapter and
Prisena can fall back to a focused SwiftUI/AppKit workspace module.

Recommended first-native scope:

1. fixed sidebar + center + inspector structure;
2. Bonsplit-backed center tab groups with horizontal/vertical split;
3. drag tabs between existing groups and reconstruct one saved layout;
4. no floating panels, detached inspector, or persisted layouts;
5. native “Open in New Window” as a separate capability.

That is deliberately narrower than Dockview but tests the user-critical compare
workflow.

## Tables, outlines, and very large data

### SwiftUI path for bounded evidence

SwiftUI `Table` supports selection, sorting, hierarchical rows, dynamic columns,
and macOS column reordering/visibility through `TableColumnCustomization`.
[Table](https://developer.apple.com/documentation/swiftui/table),
[TableColumnForEach](https://developer.apple.com/documentation/swiftui/tablecolumnforeach),
[TableColumnCustomization](https://developer.apple.com/documentation/swiftui/tablecolumncustomization)

That is enough to reproduce the current Prisena contracts:

- Row Groups and Column Chunks remain paged, currently 100 rows at a time;
- the result preview remains capped at 500 rows;
- Arrow batch summaries remain capped at 64; and
- cells remain truncated at 4,096 characters.

Using a native table is not permission to remove those backend limits. They
bound evidence transfer and memory, not merely DOM rendering.

`OutlineGroup` can represent the current schema tree and computes disclosure
groups on demand. A hierarchical SwiftUI `Table` is also available when the
schema needs multiple aligned columns.
[OutlineGroup](https://developer.apple.com/documentation/swiftui/outlinegroup)

### AppKit fallback for stress cases

Apple does not document a hard data-size guarantee for SwiftUI `Table`. Before
committing to it, Prisena should stress-test wide schemas, rapid resize, large
cell strings, selection restoration, and paging. If it fails the acceptance
budget, wrap:

- `NSTableView` for dense row/column evidence; and
- `NSOutlineView` for deeply hierarchical schema or plan nodes.

Both are data-source driven. Apple documents that an `NSTableView` requests
values as needed and that `NSOutlineView` retrieves only data that needs to be
displayed, making them appropriate for a paged model without materializing the
entire source in UI state.
[NSTableView](https://developer.apple.com/documentation/appkit/nstableview),
[NSOutlineView](https://developer.apple.com/documentation/appkit/nsoutlineview)

For custom long, single-column content, `LazyVStack` creates views only as they
are needed onscreen. Apple also cautions that offscreen sizes are estimated and
state must live outside views that can be evicted.
[LazyVStack](https://developer.apple.com/documentation/swiftui/lazyvstack),
[Dive into lazy stacks and scrolling](https://developer.apple.com/videos/play/wwdc2026/321/)

Recommended control selection:

| Surface | Start with | Fallback trigger |
| --- | --- | --- |
| Schema | SwiftUI hierarchical `Table` or `OutlineGroup` | Very deep trees, Finder-grade outline interactions, or measurable update cost -> `NSOutlineView` |
| Row Groups / Column Chunks | SwiftUI `Table` | Stress test misses frame/latency budget -> `NSTableView` |
| Result preview | SwiftUI `Table` with dynamic columns | Very wide results, complex copy/selection, or scrolling regression -> `NSTableView` |
| Arrow summaries | SwiftUI `Table` | No likely AppKit need at current cap |
| Plan lines | Selectable SwiftUI text or lazy lines | Large text/search/line-navigation regression -> `NSTextView` |

## Plans: authoritative text and graphical projection

The current backend returns three authoritative strings: logical plan,
physical plan, and terminal-metrics plan. A native UI can display them using
monospaced selectable `Text` for the bounded case or a read-only `NSTextView`
inside `NSScrollView` when search, line navigation, syntax attributes, or large
text performance matters. SwiftUI explicitly supports selectable text, while
`NSTextView` is AppKit's full text-system front end.
[SwiftUI text selection](https://developer.apple.com/documentation/swiftui/textselectability/enabled),
[NSTextView](https://developer.apple.com/documentation/appkit/nstextview)

A graphical Plan remains a **derived projection**, regardless of frontend
technology. Do not parse display text into authoritative nodes. First add a Rust
contract with stable node IDs, operator kind, typed properties, child edges,
metric references, and explicit unavailable states. Keep the exact plan text
visible alongside it.

SwiftUI `Canvas` can efficiently draw edges and noninteractive decoration, and
the `Layout` protocol can position a known set of node views. Neither supplies a
DAG layout algorithm, pan/zoom model, hit testing, or graph semantics. `Canvas`
also provides no per-element interaction or accessibility, so interactive plan
nodes must be real SwiftUI/AppKit accessibility elements over or instead of the
canvas.
[Canvas](https://developer.apple.com/documentation/swiftui/canvas),
[Custom layout](https://developer.apple.com/documentation/swiftui/custom-layout)

Compared with React Flow, a native plan graph therefore has higher initial cost.
It can be excellent once built, but it should remain deferred until structured
backend evidence exists, matching the current product scope.

## Theme and macOS 27 / Liquid Glass

This is the strongest reason to choose native UI.

Apple's macOS guidance emphasizes large, flexible workspaces, precise pointer
input, keyboard shortcuts, menu-bar commands, and user-customizable windows and
toolbars. [Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos/)

For macOS 27 specifically:

- apps using standard SwiftUI/AppKit components receive the refreshed Liquid
  Glass appearance and later refinements automatically;
- standard bars, sheets, popovers, split views, and controls adapt to active
  state, Reduce Transparency, Reduce Motion, Increase Contrast, and the user's
  Liquid Glass preference;
- macOS 27 adds further system refinements such as tighter window corners,
  updated sidebars, and border visibility support; and
- custom glass remains available through `glassEffect`, `GlassEffectContainer`,
  or `NSGlassEffectView` when there is a real functional-layer need.
  [Platforms State of the Union 2026](https://developer.apple.com/videos/play/wwdc2026/102/),
  [Applying Liquid Glass to custom views](https://developer.apple.com/documentation/SwiftUI/Applying-Liquid-Glass-to-custom-views)

The correct Prisena design would be restrained:

- use a standard title bar, toolbar, sidebar, menus, popovers, and inspector;
- put Liquid Glass in the functional navigation/control layer;
- keep tables, schema values, raw plans, query text, and results in an opaque or
  standard-material content layer;
- use semantic system colors, materials, typography, spacing, focus, and
  vibrancy instead of theme-specific hex values; and
- expose only an accent or density preference unless a concrete theme system is
  later required.

Apple explicitly says not to use Liquid Glass in the content layer and to apply
custom glass sparingly. This directly explains why the earlier demos felt
overdone. [Materials HIG](https://developer.apple.com/design/human-interface-guidelines/materials)

“Quickly introducing different themes” changes meaning in a native app. A
SwiftUI environment can still supply Prisena semantic roles such as
`evidenceBackground`, `warning`, `coverage`, and `selection`, but modules should
prefer system colors and control styles. Light/dark, contrast, transparency,
focus, and inactive-window behavior then come from macOS. A wholesale CSS-like
skin engine would work against the goal of native fidelity.

## Accessibility and keyboard operation

SwiftUI provides baseline accessibility semantics for standard navigation,
lists, tables, fields, sliders, and buttons, with modifiers for labels, values,
hints, actions, grouping, focus, and rotors.
[Accessibility fundamentals](https://developer.apple.com/documentation/swiftui/accessibility-fundamentals),
[Accessible navigation](https://developer.apple.com/documentation/swiftui/accessible-navigation)

Standard AppKit controls also include accessibility by default. Custom AppKit
views or nonstandard uses must expose role-specific properties, actions, and
notifications through `NSAccessibility`; custom canvas nodes need explicit
accessibility elements.
[Accessibility for AppKit](https://developer.apple.com/documentation/appkit/accessibility-for-appkit),
[NSAccessibilityProtocol](https://developer.apple.com/documentation/appkit/nsaccessibilityprotocol)

The Bonsplit-backed or custom workspace is where native does **not** make
accessibility automatic. Its acceptance contract needs:

- a stable key-view/focus chain after moving, closing, and splitting a tab;
- menu commands and shortcuts for every drag-only action;
- VoiceOver names for groups, tabs, split orientation, and position;
- keyboard resizing or explicit resize commands for splitters;
- announcements after a tab moves between groups;
- table/outline row and column semantics; and
- Reduce Motion, Reduce Transparency, Increase Contrast, and Show Borders QA.

Automated accessibility audits can run inside XCTest UI tests, but Apple notes
that passing an audit does not replace testing with VoiceOver and other
assistive technologies.
[Performing accessibility audits](https://developer.apple.com/documentation/accessibility/performing-accessibility-audits-for-your-app)

## Reusing the existing Rust + DataFusion backend

### What can be reused

The valuable native implementation should remain Rust:

- Parquet footer and schema parsing;
- Row Group and Column Chunk paging;
- source revision and change detection;
- DataFusion registration, read-only SQL enforcement, execution, and complete
  drain;
- preservation of the exact executed physical-plan `Arc` for terminal metrics;
- bounded row/cell/batch capture; and
- existing Rust tests.

DataFusion is an embeddable Rust query engine, and its `SessionContext` remains
the correct engine entry point. [DataFusion `SessionContext`](https://docs.rs/datafusion/latest/datafusion/execution/context/index.html)

The present crate already declares `staticlib`, `cdylib`, and `rlib` outputs,
but `src-tauri/src/lib.rs` currently mixes four Tauri commands, `tauri::State`,
the native file dialog, application state, DTOs, and all parsing/query behavior.
That file is not yet a clean Swift-callable library. The first migration step is
module extraction, not an FFI wrapper around the entire Tauri application.

### Recommended native boundary: static Rust library + UniFFI + Swift actor

```text
SwiftUI / AppKit presentation
        |
        v
Swift PrisenaClient actor
  - owns generated session objects
  - maps generated records/errors into UI state
  - serializes the current one-query-at-a-time contract
  - never blocks MainActor
        |
        v
UniFFI-generated Swift bindings
  - Swift API + C header + module map
  - generated lifting/lowering and lifetime glue
        |
        v
prisena_core / prisena_uniffi (Rust static library)
  - source/session state
  - format adapters
  - paging and bounded evidence
  - DataFusion / Arrow / Parquet
        |
        +--> tauri_adapter (kept during migration)
```

Rust officially defines `staticlib` for linking Rust into a non-Rust
application. UniFFI generates a high-level Swift source file plus the C header
and module map that connect that API to its Rust scaffolding. It maps records,
enums, errors, byte buffers, and object interfaces into Swift types, avoiding a
large hand-written pointer/ownership layer.
[Rust linkage](https://doc.rust-lang.org/reference/linkage.html),
[UniFFI Swift bindings](https://mozilla.github.io/uniffi-rs/latest/swift/overview.html),
[Compiling a UniFFI Swift module](https://mozilla.github.io/uniffi-rs/latest/swift/module.html)

Keep the exported surface smaller than the current Tauri facade: a session
object with `open`, paged metadata, `runQuery`, and `close`, plus bounded value
records and structured errors. DataFusion, Arrow arrays, Tokio handles, paths,
and the exact executed plan `Arc` remain private to Rust. The Swift
`PrisenaClient` actor owns session references, enforces the one-query-at-a-time
rule, and schedules blocking native work away from `MainActor`.

UniFFI is the **first choice, subject to a toolchain spike rather than an
assumption**. Its current guide explicitly calls Swift 6 support partial. Most
generated code is `Sendable`, but generated async code is a known gap. The
first bridge should therefore expose synchronous Rust operations, wrap them in
the Swift actor using a non-main execution path, enable strict Swift 6
concurrency checks, and test cancellation/lifetime behavior before any wider
binding design.
[UniFFI Swift 6 support](https://mozilla.github.io/uniffi-rs/latest/swift/overview.html#swift-6-support)

UniFFI generates bindings; it does not own cross-architecture compilation,
XCFramework/static-library packaging, Xcode build phases, signing, or symbol
handling. Those remain Prisena build-system work.
[UniFFI user guide](https://mozilla.github.io/uniffi-rs/latest/),
[UniFFI Xcode integration](https://mozilla.github.io/uniffi-rs/latest/swift/xcode.html)

### Fallback: tiny C ABI + bounded JSON

If the UniFFI spike fails strict Swift 6 compilation, session lifetime tests,
or the release/archive build, fall back to a deliberately small C ABI. Preserve
the current normalized JSON contract and all existing bounds, moving owned
UTF-8 bytes rather than Tauri messages:

```c
uint32_t prisena_abi_version(void);
PrisenaResult prisena_open(const uint8_t *request, size_t request_len);
PrisenaResult prisena_row_groups(uint64_t session, const uint8_t *request, size_t len);
PrisenaResult prisena_column_chunks(uint64_t session, const uint8_t *request, size_t len);
PrisenaResult prisena_run_query(uint64_t session, const uint8_t *request, size_t len);
void prisena_result_free(PrisenaResult result);
void prisena_session_close(uint64_t session);
```

Exact signatures are a later design decision. The fallback invariants are more
important:

- no Rust `String`, `Vec`, reference, trait object, `Arc`, Tokio handle, or
  DataFusion type crosses the ABI;
- every allocation has one documented owner and one matching release function;
- Swift copies bytes before release and decodes them into typed `Codable`
  values;
- all fallible operations return structured errors; routine failures never
  panic; and panics do not unwind into Swift;
- synchronous FFI work runs away from `MainActor`; completion is delivered back
  to observable UI state; and
- session handles are validated, scoped, and explicitly closed.

Rust's standard documentation warns that raw C-string pointers have strict
lifetime requirements and that `extern "C"` functions abort if a panic attempts
to cross a non-unwinding foreign boundary. Graceful fallback boundaries must
convert failures before return and may use `catch_unwind` as a final containment
layer, not as ordinary error handling.
[Rust `CStr`](https://doc.rust-lang.org/std/ffi/c_str/struct.CStr.html),
[Rust `catch_unwind`](https://doc.rust-lang.org/std/panic/fn.catch_unwind.html)

### Transport choice

| Boundary | Advantages | Costs / risks | Recommendation |
| --- | --- | --- | --- |
| Static Rust library + UniFFI | Single signed app, typed generated Swift API, less manual memory glue, preserves Rust engine | Partial Swift 6 support; generated-code/version and Xcode/Cargo packaging work; an in-process abort ends the app | **Default, after a strict-concurrency spike** |
| Static Rust library + tiny C ABI + bounded JSON | Predictable minimal surface; reuses normalized DTO shape; no binding generator dependency | Manual ownership, panic, versioning, and Codable glue | **Fallback if the UniFFI gate fails** |
| Bundled Rust sidecar + framed JSON/IPC | Process isolation, crash recovery, easiest reuse of serde contracts | Helper packaging/signing, lifecycle, protocol/versioning, larger operational surface | Consider only if hostile-file isolation or independent engine lifecycle becomes a requirement |
| Rewrite DataFusion behavior in Swift | One frontend language | Discards the working Rust engine, Arrow/DataFusion integrations, and tests | **Reject** |
| Keep a hidden Tauri WebView behind SwiftUI | Reuses current UI temporarily | Two UI trees, two focus/accessibility systems, not a pure native architecture | Use only as a short-lived migration aid, if at all |

Tauri currently uses JSON-serializable command messages between a Rust core
process and WKWebView; large serialized responses have a documented cost. The
C-ABI fallback would preserve contract shape, not Tauri IPC itself; the UniFFI
route instead maps the same bounded domain values into generated Swift types.
[Tauri process model](https://v2.tauri.app/concept/process-model/),
[Calling Rust from the frontend](https://v2.tauri.app/develop/calling-rust/)

### Arrow transfer: defer until measurement

The current product correctly transfers bounded JSON rows and summaries, not
Arrow buffers. Keep that contract for the first native implementation. If a
future typed grid proves JSON formatting/copying to be the bottleneck, the Arrow
C Data Interface provides a stable, zero-copy, same-process ABI and explicit
release callbacks; Arrow Rust already implements it.
[Arrow C Data Interface](https://arrow.apache.org/docs/format/CDataInterface.html),
[Arrow Rust FFI](https://arrow.apache.org/rust/arrow/ffi/index.html)

It is not a free optimization. Swift would still need safe type decoding,
null/offset handling, nested-type support, buffer lifetime management, and a
table model. Adopt it only after profiling and keep unsupported Arrow types
explicit.

## Migration path without a rewrite cliff

### Phase 0 — decision constraints

Record, but do not silently assume:

- deployment target: macOS 27 only, or macOS 26 with availability fallbacks;
- distribution route and sandbox/signing requirements;
- whether multiple sources and persisted workspace layouts enter product scope;
- whether direct cloud/database network access is allowed; and
- the acceptance thresholds for native feel, table performance, and workspace
  customization.

The new URL-based SwiftUI `Document` APIs are macOS 27 beta APIs. If Prisena
needs macOS 26 support, use the established document APIs or a `WindowGroup`
workbench until availability permits migration.

### Local toolchain gate

The local check on 2026-07-30 reports **Xcode 26.6 (17F113)** and **Apple Swift
6.3.3**, targeting `arm64-apple-macosx26.0`. This is sufficient to prototype
the established SwiftUI/AppKit path and Bonsplit's documented macOS 14 / Swift
5.9 minimum, but it does not contain the macOS 27 SDK symbols needed to compile
macOS 27 beta-only document APIs. That last statement is an inference from the
installed target SDK and the APIs' macOS 27 availability. A macOS 27-specific
spike therefore requires a separately installed Xcode 27 beta/final toolchain;
the first workspace/FFI spike does not.

### Phase 1 — extract `prisena_core`

Move file metadata, paging, query execution, limits, revision checks, and DTOs
behind ordinary Rust interfaces. Keep four thin Tauri command adapters so the
current app behaves identically. Add no new source type or multi-file behavior.

This phase improves the existing architecture even if the native experiment is
abandoned.

### Phase 2 — add a narrow bridge and contract tests

Create `prisena_uniffi` as a separate crate or module, generate Swift bindings
from the static library, and expose one fixture-driven open/page/query flow.
Compile under Swift 6 strict concurrency and test:

- generated record/error mapping and API versioning;
- actor/session ownership, close behavior, and concurrent-call rejection;
- async/sendability constraints without running Rust work on `MainActor`;
- panic/error translation;
- all current collection and cell limits; and
- Apple silicon release linking and code signing.

If that spike fails, implement the bounded-JSON C fallback and restore explicit
tests for byte-buffer ownership/free behavior, invalid UTF-8/null pointers,
invalid handles, double close, panic containment, and exact JSON/Codable
compatibility.

### Phase 3 — native parity shell

Build a separate SwiftUI target that can:

1. open `test-data/prisena-demo.parquet`;
2. visit Overview, Schema, Row Groups, and Columns;
3. page metadata;
4. run the read-only query against `data`;
5. show exact logical, physical, and terminal-metrics plans;
6. show bounded results and Arrow batch summaries; and
7. detect file revision changes with the same semantics as Rust today.

Use a conventional native sidebar/toolbar/content/inspector layout first. Do
not combine backend parity with docking or graphical Plan work.

### Phase 4 — workspace feasibility slice

Add two mock or fixture-backed source sessions solely to evaluate UI mechanics.
Put Bonsplit behind a tiny `WorkspaceLayout` adapter; implement center tabs,
one nested split, drag between two groups, keyboard commands, focus restoration,
and an actual snapshot-to-reconstructed-layout round trip. Test both content
lifecycle modes with result and Plan views. If restoration or accessibility
cannot meet the gate without forking the package, repeat the same adapter
contract with a focused SwiftUI/AppKit implementation. Do not claim production
multi-file support from this visual spike.

### Phase 5 — measured AppKit fallbacks

Stress-test SwiftUI tables and plan text. Add `NSTableView`, `NSOutlineView`, or
`NSTextView` adapters only where a failing benchmark or missing interaction
justifies the extra module.

### Phase 6 — product decision

Retire React/Tauri presentation only after native parity, accessibility,
performance, signing, and workspace gates pass. Until then, both frontends call
the same Rust core; there should never be two implementations of inspection or
query semantics.

## Test strategy

Keep all existing Rust tests and add the following layers:

| Layer | Tool and responsibility |
| --- | --- |
| Rust core | Existing `cargo test`, Clippy, format; add adapter-independent metadata/query/limit tests |
| FFI | Rust tests plus a small Swift integration target for UniFFI API/version, actor/session lifetime, error, and fixture parity; pointer ownership tests apply to the C fallback |
| Swift model | Swift Testing with `@Test` / `#expect` for workspace-adapter operations, snapshot reconstruction, generated contracts, formatting, and selection |
| Native UI | XCTest UI tests for open, navigation, paging, query, plan tabs, result selection/copy, split/move/close, and keyboard commands |
| Accessibility | XCTest accessibility audits at every main surface plus manual VoiceOver, keyboard-only, Voice Control, Reduce Motion/Transparency, Increase Contrast, and Show Borders checks |
| Performance | XCTest metrics for launch, table scrolling, page replacement, split resize, raw-plan load/search, memory, and hitches; profile SwiftUI/AppKit representable updates in Instruments |
| Visual | 1440×920 and 1080×700, light/dark, active/inactive window, macOS 27 Liquid Glass preference variants |

Swift Testing is Apple's current unit/integration framework; XCTest remains the
UI automation and performance framework. Xcode's SwiftUI Instruments track
separately reports long SwiftUI view updates and hosted AppKit representable
updates.
[Swift Testing](https://developer.apple.com/documentation/testing),
[Xcode testing strategy](https://developer.apple.com/documentation/xcode/testing),
[XCTest performance metrics](https://developer.apple.com/documentation/xctest/performance-tests),
[Understanding SwiftUI performance](https://developer.apple.com/documentation/Xcode/understanding-and-improving-swiftui-performance)

Native smoke parity must retain the repository's existing definition of real
evidence. Browser or Swift fixture mocks prove presentation only; only the Rust
bridge executing the tracked Parquet fixture proves native integration.

## Cost and risk assessment

| Area | Relative cost | Principal risk | Mitigation |
| --- | --- | --- | --- |
| Native shell and current inspector | Medium | Rebuilding established React presentation and i18n/theme plumbing | Deliver parity surface-by-surface against shared fixture contracts |
| Rust extraction | Medium | Behavior changes while separating Tauri state/dialog code | Keep thin Tauri adapter and run both frontends against the same core tests |
| UniFFI bridge | Medium | Partial Swift 6 support, actor/sendability edges, generated-code and packaging drift | Strict-concurrency spike; pin versions; keep generated surface small; retain C fallback |
| C ABI fallback | Medium-high | Pointer ownership, panic, threading, and version drift | Tiny handle/byte ABI, bounded JSON, explicit free, contract tests, no Rust types across boundary |
| Bonsplit workspace | Medium initially | Restore/import gap, shallow integration tests, lifecycle memory, accessibility, package maintenance | Hide behind adapter; PoC the exact comparison flow and reconstruction before adoption |
| Owned dockable workspace | High fallback | Reimplementing mature layout behavior and accessibility if Bonsplit fails | Narrow scope; isolate as a deep module; compare ownership cost with Dockview before commitment |
| Dense native tables | Low-medium initially; medium with AppKit | SwiftUI performance under wide/dynamic data; delegate synchronization | Preserve paging; stress test; add one focused AppKit adapter only if needed |
| Graphical Plan | High | DAG layout and accessible interaction; accidental invention of evidence | Defer until typed Rust PlanGraph; keep exact text authoritative |
| macOS 27 appearance | Low with standard controls | Over-customizing Liquid Glass or relying on beta API behavior | Prefer system controls; sparse custom glass; final-SDK and accessibility QA |
| Packaging/build | Medium | Coordinating Cargo, Xcode, architectures, symbols, signing | Build one universal/static artifact pipeline; test clean archive early |
| Long-term platform reach | High strategic cost | Native UI cannot be reused for Windows/Linux | Accept explicitly as part of macOS-only product decision |

Additional architectural risks:

- **Single-source state is embedded today.** `AppState` contains exactly one
  `CurrentFile`; a multi-source UI cannot be honestly implemented by SwiftUI
  alone. The Rust session model must eventually change under an approved scope.
- **DTOs are private and serialization-only.** Swift needs a stable contract and
  should not duplicate backend semantics in presentation code.
- **In-process FFI reduces isolation.** UniFFI removes much manual glue, but a
  malformed input that triggers an aborting Rust defect can still terminate the
  native app; a sidecar is the future isolation option, not an assumption.
- **macOS 27 APIs are current beta surface.** Direct document APIs and visual
  details can change before final release, and the installed Xcode 26.6 cannot
  compile that SDK-only surface.
- **Native does not eliminate custom design work.** It eliminates CSS imitation
  of system controls; Bonsplit may supply workspace mechanics, but not Prisena's
  domain hierarchy, policy, PlanGraph, or format-specific inspectors.

## Decision matrix: Bonsplit, owned native workspace, or Dockview

Scores are relative for Prisena's stated direction, not universal framework
ratings.

| Criterion | SwiftUI + Bonsplit | SwiftUI/AppKit + owned workspace | React + Tauri + Dockview |
| --- | --- | --- | --- |
| macOS 27 fidelity | Strong: system shell and native package content | Strongest control, all public native APIs | DOM/CSS inside WKWebView; native effects mostly stop at window chrome |
| Restrained Liquid Glass | Natural for standard toolbar/sidebar/content controls | Natural, but custom workspace chrome must remain restrained | Requires approximation and native/WebView integration |
| Docking readiness | Promising: tabs, nested H/V splits, cross-pane drag, keyboard navigation already exposed | Low initially: tree, drag zones, focus, restore, and accessibility must be built | Strongest today: mature tabs, groups, docking, and serialization |
| Layout reconstruction | **Unverified gate:** snapshots are documented; complete import/restore is not | Exactly controllable but entirely Prisena-owned | Existing serialization path |
| Multiple native windows/tabs | First-class `WindowGroup` and AppKit window tabbing around the in-window package | First-class and fully controllable | Multiple Tauri windows exist, but Dockview popouts are not automatically native document semantics |
| Current frontend reuse | Presentation rebuild | Presentation rebuild plus workspace implementation | Reuses React, types, i18n, theme, and mocks |
| Rust/DataFusion reuse | High after core extraction; UniFFI bridge required | Same | Already integrated through Tauri commands |
| Bounded metadata/results | SwiftUI `Table`; AppKit fallback remains available | Same | Existing virtualized DOM plus web-grid options |
| Very wide/dense tables | `NSTableView` adapter available if measurement requires it | Same | Broader web data-grid ecosystem |
| Raw Plan text | Native selectable text / `NSTextView` | Same | Existing virtual-line implementation |
| Graphical Plan | Custom native renderer/layout still required | Same | React Flow provides interaction rendering; typed PlanGraph still required |
| Accessibility | System shell is strong; Bonsplit drag/focus/VoiceOver behavior must pass PoC | Can be made exact, at high ownership/test cost | WebView tree can be strong, but custom docking still needs keyboard/ARIA QA |
| Tab content lifecycle | Built-in recreate/retain modes; retain mode needs memory measurement | Fully owned | React state strategy already understood |
| Cross-platform option | None without another frontend | None without another frontend | Preserves a Windows/Linux route |
| Initial delivery risk | **Medium:** smallest native route if Bonsplit passes | **High** | **Low-medium:** current app plus established docking library |
| Long-term dependency/ownership risk | Small third-party package; restore/test/maintenance maturity unknown | No docking dependency, highest custom-code ownership | Larger web/Tauri/Dockview stack, lower docking ownership |
| App Store/public API posture | Public native APIs in reviewed package source; re-audit every upgrade | Public SwiftUI/AppKit APIs under Prisena control | Native glass workarounds may require Tauri private API; avoid them for store distribution |

## Recommendation and decision gates

### Recommended direction

Treat a native macOS UI as a **credible strategic option**, especially because
the user has rejected hand-styled “macOS-like” demos and wants the current
macOS 27 design language. The design should use the platform, not imitate it.

However, do not authorize a full rewrite based on visual preference alone. Run
two comparable, throwaway workbench slices:

1. the restrained Dockview prototype already proposed; and
2. a SwiftUI-first native prototype using `WindowGroup` + `WorkspaceSession`,
   Bonsplit behind a replaceable adapter, and the UniFFI bridge spike.

Evaluate the actual tasks, not screenshots:

- open three source/run tabs;
- move one tab into a side-by-side comparison;
- resize, close, reconstruct the layout, restore focus, and navigate entirely
  by keyboard;
- inspect a 100-row metadata page and exact plan text;
- test light/dark, active/inactive, 1440×920 and 1080×700; and
- run VoiceOver and accessibility audits.

### Choose SwiftUI-first if

- macOS-only is an explicit durable product decision;
- authentic current/future Mac interaction is more valuable than shipping an
  IDE-grade dock immediately;
- Bonsplit passes the workspace gates, or the team accepts ownership of a small
  native fallback module;
- UniFFI passes Swift 6/build/archive gates, or the team accepts the bounded-JSON
  C fallback; and
- the native slice passes parity, accessibility, and performance gates without
  growing into an AppKit framework rewrite.

### Keep React + Tauri + Dockview if

- arbitrary docking and fast workspace experimentation are near-term priorities;
- Windows/Linux remains even a plausible product path;
- the UniFFI/fallback build-signing pipeline or Bonsplit replacement becomes a
  larger project than the inspector itself; or
- the native prototype's usability advantage is cosmetic rather than material
  in real compare/query workflows.

### Final judgment

For **the current prototype**, switching to SwiftUI is technically safe but not
economically necessary. For **a deliberately macOS-only Prisena whose product
identity depends on feeling native**, SwiftUI-first + targeted AppKit is a
coherent and likely superior long-term UI architecture. The decisive unknown is
whether Bonsplit meets Prisena's restoration, accessibility, and lifecycle bar;
only if it fails does Prisena-owned docking become the decisive cost. DataFusion
reuse and Liquid Glass are not the blockers.

The next engineering action should therefore be a native parity-and-workspace
spike after extracting a shared Rust core—not an all-at-once rewrite and not a
strict ban on AppKit.
