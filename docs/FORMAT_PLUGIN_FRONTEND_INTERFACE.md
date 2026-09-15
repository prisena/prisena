# Format-native frontend registration

Status: accepted and implemented for the representative Parquet/Paimon slice
under [ADR-0135](decisions/0135-register-format-native-presentation-in-one-frontend.md)
and [#248](https://github.com/prisena/prisena/issues/248). ADR-0136 and #249 now
supply native package admission and the validated pre-render startup snapshot.
#272 adds the generic bounded private-operation transport and Open/Session
lifecycle calls to the representative Parquet/Paimon modules. ADR-0138 expands
this boundary across all eight formats during their complete worker cutovers;
those migrations are not implemented.

## Scope

Prisena keeps one Vite/React frontend bundle. A **Format Frontend Module** is a
statically imported TypeScript module in that bundle. It is not a remote module,
separately served asset, second React root, public extension SDK, or Rust build
unit.

Fine [Format Capability](FORMAT_PLUGIN_CAPABILITIES.md) IDs control which
format-native routes and operations the admitted package may expose. They do not
define Cargo features, worker processes, executables, or frontend chunks.
Selecting `paimon.manifests`, for example, does not require a distinct Rust or
JavaScript artifact for that one function.

The interface preserves each format's typed routes, DTO decoders, navigation,
Preview and detail semantics, Account Grid and Quick Look interpretation,
semantic marks, copy behavior, and Generator controls. It introduces no
universal Structure tree, evidence DTO, physical-entry model, or generic
renderer.

## Registry boundary

The first production registry exposes the following shape:

```ts
type FormatFunctionDecision = "available" | "notSelected";

interface FormatFunctionSnapshot {
  readonly id: FormatFunctionId;
  readonly owner: ManagedFormatTargetKind;
  readonly decision: FormatFunctionDecision;
}

interface FormatFrontendModuleDescriptor {
  readonly targetKind: ManagedFormatTargetKind;
  readonly functionIds: readonly FormatFunctionId[];
  readonly queryFunctionId: FormatFunctionId | null;
}

interface FormatFrontendModule {
  readonly descriptor: FormatFrontendModuleDescriptor;
  readonly dispatchOperation: typeof dispatchFormatOperation;
  projectRoute(
    route: FileRoute,
    admitted: AdmittedFormatFunctions,
  ): FormatFrontendRouteProjection;
}

interface AdmittedFormatFunctions {
  readonly snapshot: ReadonlyMap<FormatFunctionId, FormatFunctionSnapshot>;
  decision(functionId: FormatFunctionId): FormatFunctionSnapshot;
  requireAvailable(functionId: FormatFunctionId): FormatFunctionSnapshot;
  projectRoute(route: FileRoute): FormatFrontendRouteProjection;
  projectQuery(
    targetKind: ManagedFormatTargetKind,
  ): FormatNativeActionProjection<"query">;
}
```

`bundledFormatFrontends` is an explicit browser/test fixture that admits every
bundled function. It is not a Context default or native fallback. Tests inject
a reduced immutable snapshot through `createReducedFormatFrontendsForTest`.
Every native realm strictly decodes the process-owned startup result before its
first React render, then passes the resulting registry explicitly to
`FormatFrontendProvider`. A detached Editor Window owns a separate realm and
constructs a separate registry from the same serialized terminal; object
identity cannot cross Webviews.

Registration validates every known owner, descriptor, Query function,
dependency edge and selected closure. It rejects unknown or duplicate
functions, dependency cycles, invalid decisions, missing owners, mutable
registration tricks, and route projections that return an undeclared function,
another target, or a stale decision. The registry rebuilds and freezes module
descriptors and returned projections instead of trusting caller-owned objects.

The generic operation adapter serializes one private request to a fixed 8 MiB
JSON string, sends only an operation key and opaque native owner identity,
strictly decodes the common disposition/progress/accounting envelope, then
hands the private response to the owning format decoder. A prepared Open is
read and decoded before its generic commit; decoder failure aborts the candidate.
A rejected Engine Execution payload discards its host-minted Run before the
error escapes. Open abort, Session close, Run discard, and Generation close use
generic host commands; the renderer never supplies an operation class, grant,
claim, Window identity, worker group, or Run identity.

A module projects only its format-native `FileRoute`. Target Revision and
successful Run remain Workbench roots. Workbench Query reads the module's
declared `queryFunctionId` without invoking a format route adapter. This keeps
the common lifecycle out of each format switch.

## Routes and actions are separate

A route projection identifies the one function that owns presentation of that
exact native route:

```ts
interface FormatFrontendRouteProjection {
  readonly targetKind: ManagedFormatTargetKind;
  readonly required: {
    readonly functionId: FormatFunctionId;
    readonly decision: "available" | "notSelected";
  };
}
```

Actions are projected by format-owned helpers rather than a common set of
Preview, Introspect, Quick Look, and Query slots. That distinction keeps a
Parquet Page Introspect, ORC Stream Introspect, and Avro Block Detail as
different operations. It also leaves room for format-specific Reveal, Open as
Target, copy, and Generator actions without forcing every format into the same
shape.

Action projection has four meanings:

| Kind | Meaning |
| --- | --- |
| `function` | A real format-owned Function ID exists; its decision is `available` or `notSelected`. |
| `notProvided` | The requested action has no format-native Function ID, such as CSV Introspect. It carries no synthetic ID. |
| `notApplicable` | The format supports the action class, but the selected route does not present it. A fixed File-Tab Tool may remain as an empty contextual surface; it exposes no matching action. |
| `unresolved` | A Paimon member action still needs the retained child format before it can select the exact parent-owned function. This is not package or source availability. |

Source corruption, an `unknown` retained child format, drift, revocation,
budget results, and failed live reads remain source or operation outcomes in
their existing typed DTOs. They are never converted into `notSelected` or
`notProvided`.

## Workbench and format ownership

The common Workbench continues to own:

- Workspace, Window, Session, Target Revision, Query, Run, Tab, Pane, and Split
  Tree lifecycle;
- the six fixed Tool identities and their placement, visibility, ordering,
  sizing, alignment, and focus behavior;
- stale-completion guards, theme, locale, and native command authority.

A Format Frontend Module owns its target kind's File-Route-to-function mapping
and format-specific action mapping. Existing format code still owns DTO
decoding, TSX, Outline/Breadcrumb construction, Preview/Introspect behavior,
Quick Look subjects, semantic marks, copy, Reveal, and Generator controls.
Shared Account Grid and Tool primitives remain Workbench presentation helpers;
they do not acquire format semantics.

The representative integration consumes the same frozen registry at four
boundaries:

1. Outline and structural quick navigation remove a Parquet or Paimon File
   Route whose required function is not selected. A display ancestor with
   selected descendants remains as a non-navigable context node. Revision stays
   present; Query follows the descriptor; successful Run presentation remains
   immutable.
2. The Editor rejects an unselected File or Query Route before rendering its
   body. Preview, Parquet Page Introspect, ORC Stream Introspect, Avro Block
   Detail, and their Stored payload entries are projected separately.
3. Active Preview and Physical entries Tool content checks the exact applicable
   function without changing the six Tool identities. Route-level
   `notApplicable` removes the action, while ADR-0040's fixed empty Preview Tool
   remains admitted for an ordinary File Tab.
4. Session I/O rechecks the same function before route, Outline child, child
   file-evidence, Quick Look, Preview, Parquet/ORC/Avro structure, or native
   detail dispatch. Query execution rechecks the Workbench descriptor. A
   reduced snapshot therefore produces no native call or partial source-error
   state even for a stale or programmatic action.

The native side remains authoritative. Frontend admission does not replace
Window, Session, Revision, opaque reference, purpose, budget, cancellation,
SQL, drain, publication, or worker-epoch checks.

## Paimon child ownership

Paimon privately and statically composes its Parquet, ORC, and Avro children.
A Paimon child route and action never consult standalone `parquet.*`,
`orc.*`, or `avro.*` decisions.

A nested Paimon Parquet Page route uses
`paimon.child.parquet.structure`; its explicit detail action uses
`paimon.child.parquet.page-introspect`; its Preview uses
`paimon.child.parquet.preview`. A top data-file landing resolves its already
retained `parquet | orc | avro` identity before selecting the matching
parent-owned Preview function. A route that simultaneously claims Parquet
`within` and ORC/Avro `physical`, or contradicts its retained child format,
fails closed.

ORC Stream Introspect and Avro Block Detail keep their separate action kinds,
copy, detail coverage, and Stored payload ownership. A missing ORC or Avro
function removes only its matching action and native call. Top-member identity
resolution shares one bounded in-flight lookup per Tab and Route; a monotonic
per-Tab intent admits only the latest Preview offset and prevents a completion
from surviving navigation away and back.

Paimon Quick Look keeps its current table and nested-Parquet subjects. The
registry does not invent Paimon-owned ORC or Avro Quick Look. Shared TSX helpers
remain implementation reuse inside the one bundle.

## Startup schema decision

[#248's executable schema evaluation](research/format-plugin-contract-schema.md)
accepts one small Rust `JsonSchema` source for #249's public startup envelope.
The excluded spike deterministically derives canonical JSON Schema, SHA-256 over
those exact canonical bytes, and TypeScript from that schema. Independent
processes generate byte-identical artifacts, and either a Rust field change or
enum change changes all three.

The startup function record carries only `available | notSelected`.
`notProvided` is a frontend action result with no Function ID and therefore
does not appear as a function record. The schema digest is one input to the
broader Format Plugin Contract Identity; it does not claim equality of
cancellation, accounting, authority, publication, or platform semantics.

The evaluation rejects adding a release-candidate `tauri-specta` dependency
for this envelope and defers `ts-rs`. It limits generation to the small public
startup contract. Format-native DTOs, private worker messages, TSX props, and
the existing `src/types.ts` stay under their current owners.

## Evidence and limits

The [#250 worker experiment](https://github.com/prisena/prisena/pull/258) now
uses local File seek/prefix capture for fd Open and retains an explicit
multi-gigabyte current-v3 cohort with Query cancellation/drain evidence. It also
shows one executable advertising Parquet and CSV. The
[#263 Paimon extension](https://github.com/prisena/prisena/pull/264) adds Paimon
and its static children to that same worker. These are excluded first-party
experiments, not a production loader.

The [#262 static comparison](https://github.com/prisena/prisena/pull/262) shows
that dependency inversion can keep a small core and shell Fresh after a real
Paimon implementation edit without a worker. Together these results keep
function selection independent from the eventual Rust process/build grouping.

The fine function closure controls advertised routes and operations at startup
and runtime. It does not define compiler units. Packaging maps those functions
onto coarse first-party build groups, initially
`format × {inspect, query, generate}`; one selected function can therefore keep sibling implementation code
compiled without advertising the sibling function. This amends ADR-0134's
earlier statement that the same resolved function closure directly controlled
Rust and frontend compilation. The one frontend bundle remains compiled whole.

This slice registers only standalone Parquet and Paimon, including Paimon's
private ORC/Avro child functions. Standalone ORC, Avro, CSV, Iceberg, Delta,
Hudi, Generator actions, Workspace recognition/Open surfaces, and remaining
operation paths need separate migrations. #249 owns native discovery, exact
startup identity, artifact verification, and mixed-cohort rejection; #272 owns
the generic private transport without claiming a format cutover. Native
WKWebView, packaging, signing, notarization, and
distribution acceptance remain pending. Prisena remains a local macOS
inspection prototype, not a production-ready or official Apache project.
