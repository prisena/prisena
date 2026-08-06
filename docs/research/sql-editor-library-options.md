# SQL editor library options for Prisena

Status: research recommendation, 2026-08-05. No dependency or production
behavior has changed as a result of this note.

## Decision summary

Prisena should run a **time-boxed CodeMirror 6 integration spike first** and
keep Monaco Editor as a measured comparison, not install Monaco by default.

The recommendation is narrower than “CodeMirror is a better editor”:

1. Prisena needs a focused SQL draft editor for one fixed DataFusion table,
   `data`, rather than a general-purpose IDE or VS Code extension host.
2. The official `@codemirror/lang-sql` package supplies SQL parsing,
   highlighting, keyword completion, selectable dialects, and schema/table/
   column completion when the host provides a schema. That maps directly to
   the already-loaded Parquet schema and fixed `data` binding.
   [`@codemirror/lang-sql` API](https://codemirror.net/docs/ref/#lang-sql)
3. Monaco's model, editing, navigation, and accessibility surface is richer
   and closer to VS Code, but its bundled SQL language is basic language
   support rather than DataFusion-aware IntelliSense. Prisena would still need
   to register and maintain its own completion and diagnostic providers.
   [Monaco maintainer explanation of language-service scope](https://github.com/microsoft/monaco-editor/discussions/3872),
   [Monaco provider API](https://microsoft.github.io/monaco-editor/typedoc/modules/languages.html)
4. Monaco language services use Web Workers. That is a manageable engineering
   task, but it adds a production-custom-protocol, WKWebView, Vite asset, and
   CSP gate which CodeMirror's core editor and SQL language do not require.
   [Monaco README](https://github.com/microsoft/monaco-editor),
   [Vite Worker integration](https://vite.dev/guide/features.html#web-workers)

Do not replace the current editor solely on the basis of a browser demo. The
spike passes only if the locked production build works in the native macOS
Tauri WebView, under the proposed restrictive CSP, with VoiceOver and Chinese
IME, and stays within an explicit lazy-chunk and interaction budget.

## Current repository baseline

[`src/components/SqlEditor.tsx`](../../src/components/SqlEditor.tsx) currently
uses one controlled `<textarea>` as the editable and submitted value. A
Prisena-owned tokenizer renders an `aria-hidden` highlighting layer and line
numbers behind it. It provides:

- a small, dependency-free and naturally accessible editing control;
- controlled `value` / `onChange` ownership in the Session reducer;
- basic SQL token coloring and synchronized scrolling; and
- no Worker, model registry, provider lifecycle, or editor-specific CSP.

It does not provide structured parsing, schema completion, diagnostics, bracket
matching, multiple cursors, a find/replace UI, editor commands, or persistent
undo/view state across Query Route unmounts. The tokenizer is presentation only
and intentionally cannot be treated as a DataFusion parser.

The surrounding `QueryEditor` currently passes only `value`, `onChange`, and an
accessible label. The Session owns `sqlDraft`; a successful Run creates an
immutable Run Tab and must not transfer ownership of the draft to the editor.
This reducer boundary should remain unchanged.

The build is Vite 6 and React 19. No editor dependency is installed. The native
application targets macOS and
[`src-tauri/tauri.conf.json`](../../src-tauri/tauri.conf.json) currently has
`csp: null`. Tauri documents that CSP protection is enabled only when configured
and recommends a policy restricted to trusted local assets. It also warns
against remote script/CDN content. Any editor must therefore be bundled locally
and pass the separate CSP-hardening work rather than depending on the current
absence of a policy.
[Tauri CSP guide](https://v2.tauri.app/security/csp/)

## Candidate comparison

| Criterion | Keep Prisena textarea | CodeMirror 6 | Monaco Editor |
| --- | --- | --- | --- |
| Product fit | Sufficient for small drafts and basic highlighting. | Focused, modular code editor; host selects only needed extensions. | Full standalone VS Code-derived editor, strongest general editing surface. |
| SQL highlighting | Prisena tokenizer; not a parser. | Official Lezer-based SQL language package. | Bundled basic SQL language/tokenizer. |
| SQL completion | Must be built entirely by Prisena. | Official SQL package includes keyword and schema-aware completion. | Completion API is strong, but Prisena must provide DataFusion schema completions. |
| Diagnostics | Plain error below editor; no ranges. | `@codemirror/lint` can display host-supplied diagnostics. | `setModelMarkers` and provider APIs can display host-supplied diagnostics. |
| Undo/session model | Native textarea history is lost on unmount and hard to retain explicitly. | `EditorState` and the history state field can be retained per Session. | `ITextModel` owns text, language, and edit history; URI gives a natural Session identity. |
| Find, brackets, commands | Application work. | Official modular extensions/keymaps. | Broad built-in editor command surface. |
| Theme | Already uses Prisena CSS tokens. | Host-defined `EditorView.theme`; can use Prisena tokens. | `defineTheme` / `setTheme`, plus built-in light, dark, and high-contrast themes. |
| Accessibility | Native textarea is the best-understood baseline. | Accessible content DOM and configurable attributes; must be tested with VoiceOver and custom keymaps. | Extensive accessibility options/help and screen-reader mode; integrator obligations are explicit. |
| Worker/CSP surface | None. | No Worker for the core editor/SQL parser; future LSP or expensive lint may add one. | Worker bootstrap and production asset policy are required. |
| Loading/bundle risk | Lowest. | Explicit small packages and lazy Query Route chunk; easier to constrain. | Larger dependency graph, language assets, editor CSS, and Worker chunks; requires stronger measurement gates. |
| License | Repository-owned code. | MIT. | MIT, with a shipped third-party notices file. |
| Recommended role | Always keep as failure/loading/test fallback. | **First production-oriented spike.** | Comparison spike only if VS Code-level behavior is a product requirement. |

The size descriptions above are architectural, not unverified download-size
claims. Exact minified and gzip deltas must be measured from Prisena's locked
production build; registry “unpacked size” is not the user-visible initial or
lazy-transfer cost.

### 2026-08-05 registry and isolated-build snapshot

A disposable, isolated Vite 6.4.1 build was used to make the package-risk
comparison concrete. This was **not a Prisena integration** and does not replace
the acceptance measurements above:

| Spike | Emitted lazy payload |
| --- | --- |
| `monaco-editor` 0.56.0, editor API plus SQL definition | editor JS 2,667.12 kB minified / 690.32 kB gzip; SQL JS 10.16 / 3.77 kB; CSS 79.52 / 12.53 kB |
| CodeMirror, `basicSetup` plus `@codemirror/lang-sql` | JS 424.79 kB minified / 138.78 kB gzip |
| CodeMirror, explicit line numbers/history/highlighting/brackets/completion/search/keymaps plus SQL | JS 383.35 kB minified / 125.18 kB gzip (19 modules) |

For scale only, the current Prisena production report emits a main JavaScript
file around 637 kB and CSS around 164 kB before either editor is integrated.
The isolated Monaco chunk is therefore not a marginal addition even when it is
lazy; CodeMirror also has a material cost and must still clear a declared
budget.

The npm registry metadata snapshot reported `monaco-editor` 0.56.0 as MIT with
an unpacked package size of 97,911,464 bytes. The directly relevant CodeMirror
packages were also MIT: `@codemirror/view` 6.43.8 at 1,252,378 bytes unpacked,
`@codemirror/state` 6.7.1 at 436,235 bytes, and
`@codemirror/lang-sql` 6.10.0 at 146,145 bytes. Unpacked package size includes
sources, types, maps, and other files that bundlers may not ship, so it is a
supply-chain/install-footprint observation, not a runtime transfer claim.
[npm registry: `monaco-editor`](https://registry.npmjs.org/monaco-editor/0.56.0),
[npm registry: `@codemirror/view`](https://registry.npmjs.org/@codemirror%2fview/6.43.8),
[npm registry: `@codemirror/state`](https://registry.npmjs.org/@codemirror%2fstate/6.7.1),
[npm registry: `@codemirror/lang-sql`](https://registry.npmjs.org/@codemirror%2flang-sql/6.10.0)

The Monaco 0.56 package also changed export paths relative to older examples.
Its SQL entry registers a lazy basic-language definition; source inspection
found no SQL completion provider. This reinforces two gates: use only the
versioned public API for the exact locked version, and budget Prisena's own
schema completion provider if Monaco is reconsidered.

## Feature analysis

### SQL language, completion, and diagnostics

CodeMirror's SQL package accepts a dialect and a nested schema, with optional
`defaultTable`, `defaultSchema`, and uppercase-keyword configuration. It already
defines Standard SQL, PostgreSQL, MySQL, MariaDB, MSSQL, SQLite, Cassandra, and
PL/SQL dialects. Its completion can therefore expose `data` and the current
Parquet leaf fields without inventing a second SQL parser.
[`@codemirror/lang-sql` API](https://codemirror.net/docs/ref/#lang-sql)

That support is still not DataFusion semantic validation. Prisena should label
completion as editor assistance, not engine evidence. Authoritative validation
continues to come from the real read-only DataFusion execution path. A future
backend validation contract could return bounded, typed ranges which the
adapter projects into CodeMirror diagnostics; the editor must not parse backend
error strings to fabricate source ranges.

Monaco exposes completion-provider and marker APIs, so the same host catalog
and future typed diagnostic contract can be adapted to it. Monaco's built-in
full language services are limited to a small set of web languages; its SQL
language should not be described as SQL IntelliSense or a DataFusion language
server.
[Monaco language APIs](https://microsoft.github.io/monaco-editor/typedoc/modules/languages.html),
[Monaco editor APIs](https://microsoft.github.io/monaco-editor/typedoc/modules/editor.html)

The current textarea can gain a separate completion popover, but doing so would
require Prisena to own text-range tracking, popup positioning, keyboard/focus
semantics, ARIA announcements, filtering, and IME interactions. That is exactly
the maintenance surface an editor library is meant to hide.

### Document, undo, and view-state ownership

Monaco explicitly models an open document with an `ITextModel`. The model owns
content, language, and edit history and has a unique URI. Editors can swap
models; an `ICodeEditor` can save and restore cursor/scroll view state. Models,
editors, listeners, and providers require explicit disposal.
[Monaco model concepts](https://github.com/microsoft/monaco-editor#concepts),
[`ITextModel`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.ITextModel.html),
[`ICodeEditor`](https://microsoft.github.io/monaco-editor/typedoc/interfaces/editor_editor_api.editor.ICodeEditor.html)

CodeMirror separates immutable `EditorState` from `EditorView`. The history
extension is a state field, and official APIs expose undo/redo, history depth,
and history serialization. A retained state can be attached to a new view after
a Route remount.
[CodeMirror system guide](https://codemirror.net/docs/guide/),
[CodeMirror reference](https://codemirror.net/docs/ref/#commands.history)

For either library, this state is a **transient editing aid**, not a second
durable SQL truth:

- `session.sqlDraft` in the reducer remains authoritative for execution and
  native lifetime;
- every editor transaction publishes the new string through `onChange`;
- attaching an editor reconciles its document against the reducer value;
- a registry may retain selection, scroll, and undo history by Session ID while
  the Session lives; and
- the registry releases the editor document only after the final File/Run Tab
  reference closes and the Session lifecycle has released it.

Do not create one model per Run Tab. A Run snapshot contains immutable executed
SQL evidence and should use the existing read-only highlighted presentation,
not a live editor model.

### Theme and accessibility

CodeMirror themes are extensions and can style editor parts with normal CSS
rules; the official theme API also marks a theme as dark so default extensions
can adapt. `EditorView.cspNonce` can attach a nonce to CodeMirror's dynamically
created style element, but runtime styles and positioned editor UI still need
verification under Tauri's final policy. Prisena should generate two small
editor themes from semantic tokens and update them when `data-theme` changes,
without copying an unrelated editor skin.
[CodeMirror styling example](https://codemirror.net/examples/styling/)

Monaco supplies built-in light, dark, and high-contrast themes and APIs for
defining and selecting custom themes.
[`defineTheme`](https://microsoft.github.io/monaco-editor/typedoc/functions/editor.defineTheme.html),
[`setTheme`](https://microsoft.github.io/monaco-editor/typedoc/functions/editor.setTheme.html)

Monaco's official integrator guide requires an `ariaLabel`, keyboard bindings
for contributed actions, a high-contrast decision, and appropriate screen-reader
support/help. It also documents limitations around wrapped lines for screen
readers. Those obligations are evidence that accessibility is a supported
surface, not proof that Prisena's configuration is accessible.
[Monaco accessibility guide](https://github.com/microsoft/monaco-editor/wiki/Accessibility-Guide-for-Integrators)

CodeMirror's core and extension changelog records ongoing screen-reader and
completion-tree fixes, and its view permits accessible content attributes.
It likewise needs real VoiceOver verification rather than an assumption based
on generated ARIA.
[CodeMirror reference](https://codemirror.net/docs/ref/),
[CodeMirror changelog](https://codemirror.net/docs/changelog/)

For both candidates, the native textarea remains the fallback if initialization
fails. The spike must exercise keyboard-only editing, VoiceOver, reduced motion,
visible focus, high contrast, zoom, Chinese IME composition, copy/paste, and
macOS system shortcuts. Do not bind Tab to completion by default: keyboard users
must have a discoverable way to move focus out of the editor.

## Vite loading and Worker constraints

The editor implementation should be dynamically imported only when a File Tab
enters Query. Vite turns dynamic imports into separate production chunks.
[Vite dynamic imports and chunking](https://vite.dev/guide/features.html#glob-import)

For CodeMirror, import explicit packages rather than the umbrella `basicSetup`
until the desired feature list is fixed:

```text
@codemirror/state
@codemirror/view
@codemirror/commands
@codemirror/language
@codemirror/search
@codemirror/autocomplete
@codemirror/lang-sql
```

This keeps the dependency decision auditable. The spike may remove packages
whose features are not accepted. Do not add `@codemirror/lint` in the first
slice: Prisena has no typed source-range diagnostic contract yet. Add it only
after native validation can return bounded typed ranges without parsing backend
error strings in the WebView.

Monaco's ESM build is the supported direction; its older AMD build is deprecated.
The integration must define `MonacoEnvironment.getWorker` and let Vite construct
locally bundled Worker assets. Vite recommends the standards-shaped form
`new Worker(new URL(..., import.meta.url), { type: "module" })` and emits a
separate production Worker chunk by default.
[Monaco installation contract](https://github.com/microsoft/monaco-editor#installing),
[Vite Web Workers](https://vite.dev/guide/features.html#web-workers)

Do not use a CDN, the Tauri localhost plugin, an inline `data:` Worker, or a
third-party Monaco Vite wrapper merely to make the first demo run. The spike
must demonstrate that the direct ESM/public API integration is sufficient.
Only `monaco.d.ts` is Monaco's versioned public API; importing `vs/*` internals
would make the result a rejection.
[Monaco public API statement](https://github.com/microsoft/monaco-editor#installing)

## Tauri macOS, WKWebView, and CSP

Tauri uses Wry as its operating-system WebView abstraction rather than shipping
one browser runtime. Browser-mock success therefore cannot establish native
compatibility, and behavior can vary with the macOS/WebKit version available
on the supported machine.
[Tauri architecture](https://github.com/tauri-apps/tauri/blob/dev/ARCHITECTURE.md),
[Wry](https://github.com/tauri-apps/wry)

Development loads Prisena from `http://localhost:1420`; production uses Tauri's
default custom protocol. Tauri's localhost plugin exists specifically to replace
that production protocol and carries an official security warning, so it must
not be introduced to accommodate an editor Worker.
[Tauri localhost plugin](https://v2.tauri.app/plugin/localhost/),
[Tauri WebView URL behavior](https://v2.tauri.app/reference/javascript/api/namespacewebview/)

The final CSP must control Worker scripts with `worker-src`. Under CSP Level 3,
the browser falls back through `child-src`, `script-src`, and `default-src` when
`worker-src` is absent. A `blob:` Worker requires explicit permission for that
source; `'self'` alone should not be assumed to cover it.
[CSP Level 3](https://www.w3.org/TR/CSP/#directive-worker-src),
[MDN Worker CSP summary](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/worker-src)

The preferred production result is a same-origin emitted Worker asset with a
narrow `worker-src 'self'`-equivalent policy for Tauri's production origin. If
Monaco works only after adding `blob:`, record that relaxation and its threat
tradeoff explicitly; do not disable CSP or
`dangerousDisableAssetCspModification`. Tauri can inject hashes/nonces for
bundled assets and recommends keeping the policy as restrictive as possible.
[Tauri CSP guide](https://v2.tauri.app/security/csp/),
[Tauri security configuration](https://v2.tauri.app/reference/config/#securityconfig)

## Proposed Prisena adapter seam

The presentation should depend on a small Prisena contract, not CodeMirror or
Monaco types:

```ts
export interface SqlCompletionColumn {
  name: string;
  detail?: string;
}

export interface SqlCompletionTable {
  name: string; // currently always "data"
  columns: readonly SqlCompletionColumn[];
}

export interface SqlEditorProps {
  documentId: string; // opaque frontend Session identity, never a source path
  value: string;      // reducer-owned SQL draft
  ariaLabel: string;
  compact?: boolean;
  readOnly?: boolean;
  completionTables: readonly SqlCompletionTable[];
  onChange(value: string): void;
  onRun?(): void;
}

export interface SqlEditorDocumentRegistry {
  release(documentId: string): void;
}
```

Recommended module shape:

```text
src/components/sql-editor/
  SqlEditor.tsx              stable React facade + fallback/error boundary
  SqlEditorAdapter.ts        Prisena-only contracts
  LazyCodeMirrorEditor.tsx   dynamic import boundary
  codeMirrorAdapter.ts       all CodeMirror imports and lifecycle
  sqlCompletionCatalog.ts    pure Parquet-schema projection
  textareaFallback.tsx       current accessible implementation
```

The facade should render a lightweight loading state without losing input,
then attach the library to the same reducer value. An initialization failure
must render the textarea and report a developer-visible error without blocking
query execution. Library objects and CSS classes must not escape the adapter.

`sqlCompletionCatalog.ts` should be a pure projection from already-normalized
schema evidence. It must cap fields, preserve exact field names, and never
perform native I/O. Completion is unavailable until schema evidence is loaded;
an empty catalog must not be presented as proof that a file has no columns.

## Spike acceptance gates

Run one CodeMirror branch/spike first. Build the Monaco comparison only if the
stakeholder identifies a concrete missing interaction which is important enough
to justify its larger integration surface.

### Functional gates

- SQL input remains reducer-controlled and query execution receives the exact
  visible text.
- `data` plus loaded Parquet fields appear in completion; quoted or unusual
  field names insert valid identifiers.
- Standard SQL coloring, comments, strings, bracket matching, find/replace,
  undo/redo, line numbers, and expected macOS selection shortcuts work.
- Leaving and returning to Query in the same Session retains selection, scroll,
  and undo history; closing the final referencing Tab releases the document.
- Two independent Sessions never share text, history, completion schema, or
  view state.
- A successful Run leaves the File Tab in Query and creates a Run Tab without
  mutating older Run evidence.
- Initialization failure and unsupported-runtime simulation preserve an
  editable textarea fallback and Run capability.

### Native and security gates

- Native Tauri development and a production-style bundled app both initialize
  on the repository's minimum supported macOS/WebKit baseline.
- No editor code or language asset is fetched from the network.
- The final CSP is enabled and restrictive; the console has no CSP, Worker,
  custom-protocol, or source-map load failure.
- If a Worker exists, its production URL and lifetime are observable, it is
  terminated on final release, and no `blob:` relaxation is accepted silently.
- No Tauri capability, filesystem permission, localhost plugin, network access,
  or new native command is added for the editor.

### Performance and packaging gates

Capture numbers before and after from the same locked production build and
hardware. Set the numerical pass/fail budgets before reviewing the result:

- initial app JavaScript minified and gzip delta;
- Query-only lazy JavaScript/CSS and Worker chunk sizes;
- cold time from first Query activation to editable/focused editor;
- warm remount time;
- typing latency and long-task count for representative 1 KiB, 50 KiB, and
  250 KiB drafts;
- retained heap after opening/closing 25 Sessions and returning to the original
  Tab count; and
- number of editor models/states, views, Workers, listeners, and observers after
  final Session release.

A regression cannot be waived because the initial app still “feels fast.” The
Query lazy chunk must not be pulled by Overview, structure inspection, or a Run
Tab.

### Accessibility and input gates

- Keyboard-only: enter editor, invoke completion/find, run query, and leave the
  editor without a pointer or keyboard trap.
- VoiceOver on macOS: label, current line, selection, completion list, diagnostic,
  and find results are announced intelligibly.
- Chinese Pinyin IME: composition is not committed early or duplicated; Escape,
  Enter, and completion do not steal active composition.
- 200% zoom and 1080 × 700: editor controls remain reachable with visible focus.
- Light, dark, system, high-contrast/increased-contrast, and reduced-motion
  modes retain readable selection, caret, diagnostics, and completion focus.

## Automated and manual test matrix

| Layer | Required coverage |
| --- | --- |
| Pure unit | Parquet schema → bounded completion catalog; exact names and quoting; no evidence means unavailable rather than empty proof. |
| Adapter unit | External value reconciliation; transaction → one `onChange`; cleanup is idempotent; no cross-Session state; fallback on rejected dynamic import. |
| Reducer tests | Editor replacement changes no Session/Run ownership; final Tab close remains the sole release decision. |
| React tests | Accessible label, loading UI, fallback textarea, compact sizing, read-only Run rendering, theme update. |
| Browser mock | Lazy chunk only on Query; completion, find, undo, keyboard escape, two Sessions, light/dark, both supported viewport sizes. |
| Native Tauri | Development and bundled production origin; custom-protocol assets; CSP; Worker if applicable; VoiceOver; IME; console clean. |
| Lifecycle/performance | Repeated mount/unmount, 25-Session release loop, heap/model/Worker counts, cold/warm timings, bundle report. |

Browser automation is useful for deterministic editing behavior but cannot
replace the native WKWebView, VoiceOver, and IME checks.

## License and supply-chain notes

Monaco Editor is MIT-licensed and ships `ThirdPartyNotices.txt`; retain the
license and applicable notices in distributable attributions.
[Monaco license](https://github.com/microsoft/monaco-editor/blob/main/LICENSE.txt),
[Monaco third-party notices](https://github.com/microsoft/monaco-editor/blob/main/ThirdPartyNotices.txt)

CodeMirror and its SQL language package are MIT-licensed. Review every exact
package and transitive dependency added to `bun.lock`, rather than assuming the
umbrella project license covers future optional extensions.
[`@codemirror/lang-sql` license](https://github.com/codemirror/lang-sql/blob/main/LICENSE)

The official CodeMirror SQL repository was archived after moving to the
maintainer's new source host in April 2026. The package and CodeMirror changelog
continue to be the relevant maintained artifacts; the move should be recorded
in dependency review rather than misreported as package abandonment.
[`@codemirror/lang-sql` repository notice](https://github.com/codemirror/lang-sql),
[CodeMirror changelog](https://codemirror.net/docs/changelog/)

Pin exact versions during the spike, preserve `bun.lock`, and run the existing
locked build/tests. Do not add a React wrapper unless it demonstrably improves
lifecycle correctness; the direct editor API behind a Prisena adapter is a
smaller and more stable dependency boundary.

## Recommended rollout

1. Record the spike's numeric bundle, startup, memory, CSP, accessibility, and
   native-WKWebView budgets before installing anything.
2. Add the CodeMirror packages with exact versions in a disposable spike and
   implement the Prisena adapter plus textarea fallback.
3. Project the current normalized Parquet schema into CodeMirror's official SQL
   completion config; do not add a parser or native command.
4. Pass automated gates, then native development and bundled-production gates
   under an enabled CSP.
5. Compare the accepted result with the existing textarea. If it meets the
   product need, graduate it and remove duplicated tokenizer/editor styling only
   after fallback policy is settled.
6. **Do not build Monaco merely for visual parity.** Reconsider it only when a
   real SQL-IDE requirement remains unmet, such as a required VS Code command,
   multi-cursor workflow, or future language-service integration. Then build a
   Monaco comparison for that named capability. Apply the identical acceptance
   gates and reject any result that imports Monaco internals or requires
   weakening Tauri security.
7. If neither library clears the gates, keep the textarea. The current editor is
   a valid low-risk baseline, not a temporary failure state.

## Sources

- [Monaco Editor official repository, README, concepts, and license](https://github.com/microsoft/monaco-editor)
- [Monaco Editor public API](https://microsoft.github.io/monaco-editor/typedoc/)
- [Monaco accessibility guide for integrators](https://github.com/microsoft/monaco-editor/wiki/Accessibility-Guide-for-Integrators)
- [CodeMirror system guide](https://codemirror.net/docs/guide/)
- [CodeMirror reference manual](https://codemirror.net/docs/ref/)
- [CodeMirror extension catalog](https://codemirror.net/docs/extensions/)
- [`@codemirror/lang-sql` official API](https://codemirror.net/docs/ref/#lang-sql)
- [`@codemirror/lang-sql` repository migration snapshot](https://github.com/codemirror/lang-sql)
- [Vite features: dynamic loading and Web Workers](https://vite.dev/guide/features.html)
- [Tauri architecture](https://github.com/tauri-apps/tauri/blob/dev/ARCHITECTURE.md)
- [Tauri CSP guide](https://v2.tauri.app/security/csp/)
- [Tauri v2 configuration reference](https://v2.tauri.app/reference/config/)
- [Tauri localhost plugin security warning](https://v2.tauri.app/plugin/localhost/)
- [Content Security Policy Level 3](https://www.w3.org/TR/CSP/)
