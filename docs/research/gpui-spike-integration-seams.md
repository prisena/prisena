# GPUI spike integration seams, surveyed from the local sources

Status: historical feasibility survey, 2026-08-10, for
[#84](https://github.com/prisena/prisena/issues/84), child of map
[#81](https://github.com/prisena/prisena/issues/81) (evaluate a GPUI-native
technical route for the Workbench). No dependency or production behavior has
changed as a result of this note. The survey informed the subsequently executed
spike; [ADR-0038](../decisions/0038-park-the-gpui-native-workbench-route.md)
parks the route and prototype governance removes the disposable workspace.

All findings were read from the two local read-only clones and are stated
against these exact revisions:

| Clone | Path | Rev surveyed |
| --- | --- | --- |
| zed-industries/zed | `/Users/qiwei.huang/Source/zed` | `1271f8b0e8f3278eed5dd3fc12ad4bd30dce2c5d` |
| longbridge/gpui-component | `/Users/qiwei.huang/Source/gpui-component` | `dfe34172ef454f44475887addd5490adc84d8475` |

File paths below are relative to those clone roots. Each claim is labeled
**verified** (read directly from the file at the given path/lines) or
**inferred** (a conclusion drawn from verified facts plus general Cargo/Rust
knowledge).

One cross-cutting fact discovered while surveying: gpui-component's own
`Cargo.lock` currently resolves its unpinned `gpui = { git =
"https://github.com/zed-industries/zed" }` dependency (`Cargo.toml` line 37)
to zed commit `cc053a4a6fa2fd0e8793201ed9099466af1be0b1` (`Cargo.lock` lines
1200, 1756, 2903, 3153, 3205 — verified). That is an older commit than the
local zed clone (`1271f8b0`). The spike must decide which single zed source
both `gpui` and `gpui_tokio` resolve to; see "Recommended spike wiring".

## 1. Tokio bridging for DataFusion inside a GPUI app

**zed has a dedicated `gpui_tokio` crate and it is exactly the bridge the
spike needs** — verified.

- Crate: `crates/gpui_tokio/` — a single ~100-line source file,
  `crates/gpui_tokio/src/gpui_tokio.rs`, plus `crates/gpui_tokio/Cargo.toml`
  (deps: `gpui`, `gpui_util`, `anyhow`, `tokio` with features
  `["rt", "rt-multi-thread"]`; zed's workspace pins `tokio = { version = "1" }`
  at `Cargo.toml` line 832). Verified.
- How the runtime is owned (verified, `src/gpui_tokio.rs` lines 12-48):
  - `gpui_tokio::init(cx: &mut App)` builds a multi-thread tokio runtime with
    **2 worker threads** and `enable_all()`, then stores it as a GPUI global:
    `GlobalTokio { owned_runtime: Option<tokio::runtime::Runtime>, handle:
    tokio::runtime::Handle }` via `cx.set_global`. `impl Global for
    GlobalTokio`.
  - `init_from_handle(cx, handle)` stores only a `Handle` when the app owns
    the runtime elsewhere (e.g. if Prisena wants more worker threads or wants
    prisena-core to own the runtime).
  - `impl Drop for GlobalTokio` calls `runtime.shutdown_background()`, so the
    runtime dies with the GPUI `App`.
- How results hop back to the GPUI executor (verified, lines 50-100):
  - `Tokio::spawn(cx, fut) -> Task<Result<R, JoinError>>` — spawns the future
    on `tokio.handle`, takes the tokio `abort_handle`, wraps it in
    `gpui_util::defer` (a drop guard, `crates/gpui_util/src/lib.rs` line 523),
    and then `cx.background_spawn(async move { join_handle.await })`. The
    returned value is a normal GPUI `Task`; **dropping the GPUI task aborts
    the tokio task**. The hop is: tokio thread pool runs the work, GPUI's
    background executor merely awaits the tokio `JoinHandle`.
  - `Tokio::spawn_result(cx, fut) -> Task<anyhow::Result<R>>` — same, but
    flattens `anyhow::Result` futures (this is the variant DataFusion calls
    will want, since DataFusion APIs return `Result`).
  - `Tokio::handle(cx) -> tokio::runtime::Handle` — raw handle escape hatch.
  - Both `spawn` variants take any `C: AppContext`, so they work from `App`,
    `Context<T>`, and async contexts alike.
- Production usage evidence (verified): zed calls `gpui_tokio::init(cx)`
  early in app startup at `crates/zed/src/main.rs` line 492, and consumes the
  bridge from `crates/livekit_client`, `crates/client/src/client.rs`,
  `crates/extension_host/src/wasm_host.rs`,
  `crates/language_models/src/provider/bedrock.rs`, and
  `crates/cloud_api_client/src/websocket/native.rs`.
- gpui itself has **no** tokio dependency (verified: no `tokio` entry in
  `crates/gpui/Cargo.toml`), and gpui-component runs entirely on GPUI's
  smol-based executors — its `crates/ui/Cargo.toml` line 150 depends on
  `smol`, with no tokio anywhere. So the tokio runtime enters the picture
  only through this one seam. Verified.
- gpui-component's native async pattern, for the non-tokio side of the
  bridge (verified from `crates/ui/src/input/lsp/completions.rs`):
  `cx.background_spawn(async { ... })` for off-main-thread work (line 176 of
  the story editor example), `cx.spawn_in(window, async move |entity, cx| {
  ... })` to re-enter entities (completions.rs lines 173, 227), and
  `cx.background_executor().timer(duration).await` for debounce
  (completions.rs lines 225-229).

Conclusion (inferred): the spike does not need to write its own bridge. Add
`gpui_tokio` as a git dependency on the same zed source that provides `gpui`,
call `gpui_tokio::init(cx)` (or `init_from_handle` if prisena-core owns the
runtime) once at startup, and wrap every DataFusion call in
`Tokio::spawn_result(cx, ...)`. For streaming result sets, collect record
batches on the tokio side and forward them through an async channel whose
receiver lives in a GPUI `cx.spawn` loop; for one-shot queries the returned
`Task` alone suffices.

## 2. macOS title bar: window options and gpui-component's TitleBar

**gpui side** (all verified in zed clone):

- `WindowOptions` — `crates/gpui/src/platform.rs` line 1794. Fields relevant
  to the spike: `titlebar: Option<TitlebarOptions>`, `window_bounds`,
  `window_min_size`, `window_background: WindowBackgroundAppearance`, `kind:
  WindowKind`, `app_owns_titlebar_drag: bool` (macOS-only: marks the content
  view as app-owned titlebar so AppKit neither drags the window nor delays
  titlebar clicks; for windows that drive dragging themselves via
  `Window::start_window_move`), and `tabbing_identifier: Option<String>`
  (macOS native tab grouping).
- `TitlebarOptions` — `crates/gpui/src/platform.rs` lines 1989-1999, three
  fields: `title: Option<SharedString>`, `appears_transparent: bool` (hides
  the system titlebar so the app can draw its own; macOS and Windows only),
  and `traffic_light_position: Option<Point<Pixels>>` (macOS traffic-light
  inset, measured from the window's top-left).
- Runtime adjustment: `Window::set_traffic_light_position(position)` —
  `crates/gpui/src/window.rs` line 2608 (useful if the bar height changes,
  e.g. fullscreen transitions).
- Native double-click behavior for custom titlebars:
  `Window::titlebar_double_click()` — `crates/gpui/src/window.rs` lines
  5968-5972 (respects the user's macOS zoom/minimize preference).

**gpui-component side** (all verified in
`crates/ui/src/title_bar.rs`):

- `TitleBar::title_bar_options() -> TitlebarOptions` (lines 41-47) returns
  the canonical config for a custom bar: `{ title: None, appears_transparent:
  true, traffic_light_position: Some(point(px(9.0), px(9.0))) }`. Pass it as
  `WindowOptions.titlebar` when opening the window.
- `TITLE_BAR_HEIGHT = px(34.)` (line 14) and, on macOS,
  `TITLE_BAR_LEFT_PADDING = px(80.)` (lines 15-16) — the left padding
  reserves space for the native traffic lights, which remain the OS's own
  controls.
- What the `TitleBar` element provides on top of raw gpui (lines 261-343):
  it is a `RenderOnce` container (`Styled + ParentElement`, so Prisena puts
  arbitrary children in it) that wires: drag-to-move via mouse tracking +
  `window.start_window_move()` (lines 292-309), macOS double-click →
  `window.titlebar_double_click()` (lines 286-288) and Linux double-click →
  `window.zoom_window()`, `WindowControlArea::Drag` tagging for the drag
  region (line 318), and themed borders/background (`title_bar` theme
  tokens, lines 279-281).
- Window control buttons (min/max/restore/close) are rendered **only on
  Windows and Linux**; on macOS (and wasm) `WindowControls` renders an empty
  div because the native traffic lights are used (lines 208-236). An
  `on_close_window` hook exists but is Linux-only (lines 49-59).

Implication for Prisena (inferred): the VS Code-style workbench shell keeps
the native traffic lights and draws everything else itself — same recipe as
today's Tauri shell. If Prisena's bar is taller than 34px, override the
height via `Styled` and nudge `traffic_light_position` accordingly.

## 3. Dock layout save/restore in gpui-component

API surface lives in `crates/ui/src/dock/` (files: `mod.rs` = `DockArea` +
`DockItem` + `DockEvent`, `dock.rs` = edge `Dock`, `panel.rs` = `Panel` trait
+ `PanelRegistry`, `state.rs` = serde types, `tab_panel.rs`,
`stack_panel.rs`, `tiles.rs`, `invalid_panel.rs`). All verified.

- Runtime model: `DockArea::new(id, version: Option<usize>, window, cx)`
  (`mod.rs` line 551) holds a `center: DockItem` plus optional
  `left_dock/right_dock/bottom_dock: Entity<Dock>`. `DockItem` (`mod.rs`
  lines 78-110) is the layout tree: `Split { axis, items, sizes, view:
  Entity<StackPanel> }`, `Tabs { items: Vec<Arc<dyn PanelView>>, active_ix,
  view: Entity<TabPanel> }`, `Panel { view }`, and `Tiles { items, view }`.
  Constructors: `split`/`v_split`/`h_split` (lines 181-214),
  `split_with_sizes` (line 216), `panel` (line 255), `tiles` (line 265),
  `tabs`/`tab` (lines 319-340).
- Serialization types (`state.rs`, verified):
  - `DockAreaState` (lines 8-22): `version: Option<usize>` (serde
    `#[serde(default)]`), `center: PanelState`, and optional
    `left_dock/right_dock/bottom_dock: DockState`. Plain
    `Serialize/Deserialize`, so persistence format is the app's choice
    (upstream examples use pretty JSON on disk).
  - `DockState` (lines 26-31): `{ panel: PanelState, placement:
    DockPlacement, size: Pixels, open: bool }`.
  - `PanelState` (lines 69-73): `{ panel_name: String, children:
    Vec<PanelState>, info: PanelInfo }` — a recursive tree keyed by panel
    name strings.
  - `PanelInfo` (lines 96-109): serde-tagged enum — `stack { sizes, axis }`,
    `tabs { active_index }`, `panel(serde_json::Value)` (**arbitrary
    per-panel JSON blob**, this is where a panel stores its own state), and
    `tiles { metas: Vec<TileMeta> }` with `TileMeta { bounds:
    Bounds<Pixels>, z_index }` (lines 75-79).
- Dump: `DockArea::dump(cx) -> DockAreaState` (`mod.rs` lines 988-1012)
  recursively calls each panel's `Panel::dump(cx) -> PanelState` (trait
  method with a default at `panel.rs` lines 163-165; override it to fill
  `PanelInfo::Panel(json)` with panel-specific state).
- Load: `DockArea::load(state, window, cx) -> Result<()>` (`mod.rs` lines
  959-983) restores `version`, rebuilds the three docks via
  `DockState::to_dock` (`state.rs` lines 46-64) and the center via
  `PanelState::to_item` (`state.rs` lines 171-222), which reconstructs the
  `DockItem` tree and instantiates leaf panels through
  `PanelRegistry::build_panel`.
- Panel registry (`panel.rs`, verified): a GPUI global mapping `panel_name:
  String -> Arc<dyn Fn(WeakEntity<DockArea>, &PanelState, &PanelInfo, &mut
  Window, &mut App) -> Box<dyn PanelView>>` (lines 300-323). Apps call
  `register_panel(cx, panel_name, deserialize_fn)` (lines 363-378) once per
  panel type at startup. `Panel::panel_name()` is documented as a stable
  identifier that "must not be changed" once persisted (`panel.rs` lines
  55-59).
- Invalid-panel handling (verified): `PanelRegistry::build_panel` (lines
  339-357) falls back to `InvalidPanel` for unregistered names.
  `invalid_panel.rs` renders "The `{name}` panel type is not registered in
  PanelRegistry." and — important for forward compatibility — its `dump()`
  returns the preserved `old_state` (lines 30-32), so an unknown panel
  round-trips through save/load without data loss.
- Version handling (verified): the `version` is an app-defined `usize`; the
  library stores and round-trips it (`DockArea::set_version`, `mod.rs` line
  614) but does **not** interpret it. The upstream pattern is in
  `crates/story/examples/dock.rs`: construct with `DockArea::new(id,
  Some(VERSION), ...)` (line 69), and on load compare `state.version !=
  Some(VERSION)` and offer a reset to the default layout (lines 220-246).
- Save trigger (verified): subscribe to `DockEvent::LayoutChanged` (`mod.rs`
  lines 32-40; the doc comment warns it fires on every layout change and
  recommends debouncing). The example debounces with a spawned task and
  writes `serde_json::to_string_pretty(&dock_area.dump(cx))` to a file
  (`dock.rs` example lines 179-211). A deserialization test fixture exists
  at `crates/ui/src/fixtures/layout.json` (used by `state.rs` lines
  225-263).

Fit for Prisena (inferred): this covers the Workbench's VS Code-shaped
persistence needs one-for-one — named panels, per-panel JSON state, edge
docks with size/open flags, tabbed center groups, and an explicit version
gate for layout migrations.

## 4. Completion wiring in gpui-component's editor

The editor is `InputState` in code-editor mode; completions are exposed
through an LSP-shaped provider trait. All verified.

- Entry point: `InputState::new(window, cx).code_editor(language)`
  (`crates/ui/src/input/state.rs` line 603, `language: impl
  Into<SharedString>` — e.g. `"sql"`).
- Provider slot: `InputState.lsp: Lsp` is a **public field** (`state.rs`
  line 441). `Lsp` (`crates/ui/src/input/lsp/mod.rs` lines 37-65) carries
  `completion_provider: Option<Rc<dyn CompletionProvider>>` (line 39) plus
  optional hover / code-action / definition / document-color /
  semantic-tokens providers. Wiring is direct assignment, as in the upstream
  editor example (`crates/story/examples/editor.rs` lines 699-712):

  ```rust
  let mut editor = InputState::new(window, cx).code_editor("sql");
  editor.lsp.completion_provider = Some(provider); // Rc<dyn CompletionProvider>
  ```

  If assigned later at runtime, call `InputState::refresh(cx)` so the change
  takes effect before the next edit (`state.rs` lines 1285-1301).
- The trait to implement: `CompletionProvider` —
  `crates/ui/src/input/lsp/completions.rs` lines 20-88. Two required
  methods:
  - `fn completions(&self, text: &Rope, offset: usize /* bytes */, trigger:
    CompletionContext, window: &mut Window, cx: &mut Context<InputState>)
    -> Task<Result<CompletionResponse>>` — LSP `textDocument/completion`
    shape, using `lsp_types` 0.97 (`lsp-types = { version = "0.97.0",
    features = ["proposed"] }`, workspace `Cargo.toml` line 45).
  - `fn is_completion_trigger(&self, offset: usize, new_text: &str, cx) ->
    bool` — a cheap main-thread gate deciding whether an edit opens/updates
    the menu.

  Optional methods with defaults: `inline_completion(...)` (ghost-text
  suggestions, debounced 300ms by default via
  `inline_completion_debounce()`, lines 16-17 and 51-68) and
  `resolve_completions(...)` (lazy detail resolution, lines 70-77).
- How the editor drives it (verified, completions.rs lines 107-207):
  on every insertion `InputState::handle_completion_trigger` asks
  `is_completion_trigger`; if true it creates/reuses the `CompletionMenu`
  popover (`crates/ui/src/input/popovers/completion_menu.rs`), builds a
  `CompletionContext { trigger_kind: TRIGGER_CHARACTER, trigger_character:
  Some(query) }` where `query` is the text from the trigger start to the
  cursor, awaits the provider's `Task` inside `cx.spawn_in`, and calls
  `menu.show(offset, completions, ...)` (or hides on empty). Menu items are
  plain `lsp_types::CompletionItem`s; insertion honors
  `text_edit`/`insert_text` (see the `completion_item` builder in the
  example, `editor.rs` lines 139-157).
- Reference implementations: `crates/story/examples/editor.rs` line 159
  (`impl CompletionProvider for ExampleLspStore` — computes candidates on
  `cx.background_spawn` and returns `CompletionResponse::Array`) and
  `crates/ui/src/inspector.rs` line 566 (a second in-tree impl).

What Prisena's schema-driven SQL completion concretely requires (inferred
from the verified surface): one struct, e.g. `SqlCompletionProvider`, holding
an in-memory snapshot of the DataFusion catalog (table names → column
names/types from prisena-core), stored as `Rc` and assigned to
`state.lsp.completion_provider`. `is_completion_trigger` returns true on
identifier characters and `.`. `completions()` tokenizes the current
statement around `offset` (the `Rope` is cheap to clone and slice) and
returns keyword/table/column `CompletionItem`s — synchronously via
`Task::ready(Ok(...))` for a cached schema, or via `cx.background_spawn` for
larger work. The provider is `Rc` (main-thread), so if a completion ever
needs live catalog access through DataFusion, fetch it through the
`gpui_tokio` bridge and keep the provider itself reading a cached snapshot.
No LSP server, transport, or extension host is involved.

## 5. tree-sitter-sql: feature flags and language registration

All verified in the gpui-component clone.

- Feature graph in `crates/ui/Cargo.toml`:
  - Base: `tree-sitter = ["dep:tree-sitter", "dep:tree-sitter-json"]` (line
    20), with `tree-sitter = { version = "0.26", optional = true }` (line
    151).
  - SQL: `tree-sitter-sql = ["tree-sitter", "dep:tree-sitter-sequel"]` (line
    88) — the grammar crate is **`tree-sitter-sequel`**, pinned `{ version =
    "0.3.8", optional = true }` (line 179).
  - The umbrella feature `tree-sitter-languages` (lines 23-58) pulls ~35
    grammars including `tree-sitter-sql` (line 51); the spike should enable
    only the specific features it needs rather than the umbrella.
- Language enum: `crates/ui/src/highlighter/languages.rs` — `Sql` variant
  gated on the feature (lines 65-66), canonical name `"sql"` (lines
  154-155), parsed back via `"sql" => Some(Self::Sql)` (lines 238-239). Its
  config tuple (lines 508-513) is `(tree_sitter_sequel::LANGUAGE,
  tree_sitter_sequel::HIGHLIGHTS_QUERY, "", "")` — grammar and highlight
  query both come from the sequel crate; no injections or locals queries.
- Registration mechanics: `crates/ui/src/highlighter/registry.rs` —
  `LanguageConfig { name, language: Option<tree_sitter::Language>,
  injection_languages, highlights, injections, locals }` (lines 60-68,
  constructor `LanguageConfig::new` line 71). `LanguageRegistry::singleton()`
  (lines 489-505) self-initializes from all feature-enabled built-in
  languages; `register(lang, &config)` (line 507) inserts or **overrides** a
  name at runtime; lookup is `language(name)` (line 520) with short-name
  fallback. The editor fetches the grammar at render time via
  `LanguageRegistry::singleton().language(&language)` and
  `parser.set_language(grammar)` (`input/state.rs` lines 2770, 2778).

So the spike enables `gpui-component = { ..., features = ["tree-sitter-sql"]
}` and passes `"sql"` to `code_editor` — nothing else is needed for
highlighting. If a DataFusion-flavored grammar is ever wanted, registering a
custom `LanguageConfig` under `"sql"` overrides the built-in without forking
(inferred from the verified `register` semantics).

## Toolchain signals

- zed pins its toolchain in `rust-toolchain.toml` at the repo root:
  **channel `1.97.1`**, profile `minimal`, components rustfmt / clippy /
  rust-analyzer / rust-src, targets `wasm32-wasip2`,
  `wasm32-unknown-unknown`, `x86_64-unknown-linux-musl`. Verified. (The wasm
  targets matter only for zed's own extension/web builds, not for consuming
  `gpui`/`gpui_tokio` — inferred.)
- gpui-component declares **`edition = "2024"`** in `[workspace.package]`
  (`Cargo.toml` line 28, applied to `crates/ui` via `edition.workspace`).
  There is no `rust-version` key anywhere in the workspace and no
  `rust-toolchain.toml` (verified by search); CI uses plain stable
  (`.github/workflows/ci.yml` line 30, `release-docs.yml` line 26). So the
  only hard MSRV signal is edition 2024, i.e. rustc >= 1.85 (inferred), and
  the practical floor is whatever the pinned zed rev's `gpui` needs — which
  zed itself states as 1.97.1.
- gpui-component's crate version at the surveyed rev is `0.5.2`
  (`Cargo.toml` line 32). Its `gpui` dependency is a **rev-less git
  dependency** on `https://github.com/zed-industries/zed` (line 37), pinned
  only by whichever `Cargo.lock` is in play (currently `cc053a4a...` in its
  own lock). Verified.

## Recommended spike wiring

Everything here is **inferred** — a synthesis of the verified facts above
into the smallest workable plan for `spikes/gpui-workbench/`.

1. **Toolchain**: commit a `rust-toolchain.toml` with `channel = "1.97.1"`
   (zed's own pin). It satisfies gpui-component's edition-2024 floor and is
   the one rustc known-good for building `gpui` at current revs. No wasm
   targets needed.
2. **Dependency pinning**: declare
   `gpui-component = { git = "https://github.com/longbridge/gpui-component", rev = "dfe34172ef454f44475887addd5490adc84d8475" }`
   and declare `gpui` and `gpui_tokio` with the *same rev-less source* that
   gpui-component uses (`git = "https://github.com/zed-industries/zed"`), so
   Cargo unifies all three onto one zed checkout; then commit the spike's
   `Cargo.lock` to freeze that zed commit (start from `cc053a4a...`, the rev
   gpui-component's own lock is tested against, and `cargo update -p gpui
   --precise` if a newer rev is wanted). Adding an explicit `rev = ...` on
   `gpui` while gpui-component's dep is rev-less would create two distinct
   sources and a type-identity conflict, so the lockfile — not a `rev` key —
   is the pin for the zed side.
3. **Runtime bridge**: in `main`, before opening windows:
   `gpui_tokio::init(cx)` (2 tokio workers suffice for DataFusion queries; if
   prisena-core grows its own runtime, switch to `init_from_handle`). Every
   DataFusion call goes through `Tokio::spawn_result(cx, async move { ...
   })`; the returned GPUI `Task` is awaited in `cx.spawn`-style contexts, and
   dropping it cancels the query. Streamed results cross via an async channel
   written on the tokio side.
4. **Window/shell**: open the workbench window with `WindowOptions {
   titlebar: Some(TitleBar::title_bar_options()), ..Default::default() }` and
   render a `TitleBar` (with Prisena's own children) as the first row of the
   root; adjust `traffic_light_position` if the bar deviates from 34px.
5. **Dock layout**: implement `Panel` for each workbench panel with stable
   `panel_name` strings and `dump()` overrides that store panel state as
   `PanelInfo::Panel(json)`; `register_panel` for each at init; build the
   default layout from `DockItem::split*/tabs/panel`; persist on debounced
   `DockEvent::LayoutChanged` via `dump()` + serde_json; restore via `load()`
   guarded by a `DockAreaState.version` check that falls back to the default
   layout on mismatch. Unregistered/legacy panels degrade to `InvalidPanel`
   without corrupting the saved state.
6. **SQL editor**: enable features `["tree-sitter-sql"]` on gpui-component,
   create the editor with `InputState::code_editor("sql")`, implement
   `CompletionProvider` over prisena-core's cached schema snapshot, and
   assign it to `state.lsp.completion_provider`.
