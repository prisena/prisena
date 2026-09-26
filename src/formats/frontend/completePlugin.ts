import type { ReactNode } from "react";
import type { FileOverview, FileRoute, InspectionRoute, PluginRunSnapshot } from "../../types";
import type {
  FormatFilePresentationInput, FormatFileStateContribution, FormatFrontendModule,
  FormatSessionStateContribution, FormatStructureTransitionOutcome
} from "./types";
import type { ParquetPluginCapabilities, PluginRunPresentation, PluginRunResultPresentation } from "./pluginCapabilities";

/** Public same-build authoring interface. Native/realm values still need validation. */
export const COMPLETE_FRONTEND_VERSION = "prisena-complete-frontend-v1" as const;

type StateRead<Hook, State> = Hook extends (value: unknown, ...args: infer Args) => infer Result
  ? (value: NoInfer<State>, ...args: Args) => Result : never;
type SessionReads<State> = { [Key in Exclude<keyof FormatSessionStateContribution,
  "create" | "transitionQuickLook" | "discardPending" | "transitionStructure" | "navigateStructure">]?:
  StateRead<NonNullable<FormatSessionStateContribution[Key]>, State> };
export type PluginSessionState<State> = SessionReads<State> & {
  create(overview: FileOverview): State;
  transitionQuickLook?(value: NoInfer<State>, action: unknown, closing: boolean): State;
  discardPending?(value: NoInfer<State>): State;
  transitionStructure?(value: NoInfer<State>, action: unknown,
    context: Parameters<NonNullable<FormatSessionStateContribution["transitionStructure"]>>[2]):
    (Omit<FormatStructureTransitionOutcome, "value"> & { readonly value: State }) | undefined;
  navigateStructure?(value: NoInfer<State>, route: InspectionRoute): State;
};
type FileReads<State> = { [Key in "readQuickLookUi" | "readPreview" | "readPageDetail"]?:
  StateRead<NonNullable<FormatFileStateContribution[Key]>, State> };
type FileWrites<State> = { [Key in Exclude<keyof FormatFileStateContribution,
  "create" | keyof FileReads<State>>]?: NonNullable<FormatFileStateContribution[Key]> extends
  (value: unknown, ...args: infer Args) => unknown
  ? (value: NoInfer<State>, ...args: Args) => State | undefined : never };
export type PluginFileState<State> = FileReads<State> & FileWrites<State> & { create(): State };

export interface PluginSourceFileInput {
  readonly source: Readonly<{ tabId: string; sourceName: string; sourcePath: string; sourceRevision: string }>;
  readonly route: FileRoute;
  onNavigate(route: InspectionRoute): void;
}

type Navigation = Pick<FormatFrontendModule, "routeLabel" | "projectSectionRoute" |
  "projectNavigation" | "projectOutline" | "outlineAncestorIds" | "outlineLoadIsAvailable" |
  "outlineRouteAllowsExpansion" | "projectBreadcrumbs">;
type FileView = { readonly kind: "source"; render(input: PluginSourceFileInput): ReactNode }
  | { readonly kind: "parquet"; render(input: FormatFilePresentationInput): ReactNode };

/** No Workspace, raw invoke, cross-format actions or required empty I/O. */
export interface CompletePluginFrontend<SessionState, FileState> {
  readonly definitionVersion: typeof COMPLETE_FRONTEND_VERSION;
  readonly sessionState?: PluginSessionState<SessionState>;
  readonly fileState?: PluginFileState<FileState>;
  readonly file: {
    readonly view: FileView;
    projectRoute?: FormatFrontendModule["projectRoute"];
    acceptPrivateFileRoute?: FormatFrontendModule["acceptPrivateFileRoute"];
    readonly navigation?: Navigation;
  };
  readonly metadata?: Pick<FormatFrontendModule, "projectData" | "createScopedSessionIO" |
    "projectQuickLook" | "projectQuickLookOutlineIds" | "projectPageIntrospect">;
  readonly preview?: Required<Pick<FormatFrontendModule, "projectPreview" | "readScopedPreview">>;
  readonly query?: Required<Pick<FormatFrontendModule, "defaultQuery" | "queryCompletionFields">>;
}

export function defineCompleteFrontend<SessionState, FileState>(
  definition: Omit<CompletePluginFrontend<SessionState, FileState>, "definitionVersion">,
): Readonly<CompletePluginFrontend<SessionState, FileState>> {
  return Object.freeze({ ...definition, definitionVersion: COMPLETE_FRONTEND_VERSION });
}

export function renderCompleteFile<S, F>(definition: CompletePluginFrontend<S, F>,
  input: FormatFilePresentationInput): ReactNode {
  return definition.file.view.kind === "parquet" ? definition.file.view.render(input)
    : definition.file.view.render({ source: input.session.tab, route: input.route, onNavigate: input.onNavigate });
}

export type TypedPluginRun<Result> = Omit<PluginRunSnapshot, "privateResult"> & { readonly privateResult: Result };
export type TypedRunPresentation<Result> = Omit<PluginRunPresentation, "run"> & { run: TypedPluginRun<Result> };
export type TypedResultPresentation<Result> = Omit<PluginRunResultPresentation, "run"> & { run: TypedPluginRun<Result> };
type Query = NonNullable<ParquetPluginCapabilities["query"]>;
export interface PluginQuery<Result> {
  readonly pages: Query["pages"];
  decode(payload: unknown, context: Parameters<Query["decode"]>[1]): Result;
  /** Revalidates retained/serialized private content at presentation ingress. */
  read(value: unknown): Result;
  offeredPages(result: NoInfer<Result>): readonly string[];
  render(input: TypedRunPresentation<NoInfer<Result>>): ReactNode;
  renderResult(input: TypedResultPresentation<NoInfer<Result>>): ReturnType<Query["renderResult"]>;
  evidenceRows(run: TypedPluginRun<NoInfer<Result>>, t: Parameters<Query["evidenceRows"]>[1]): ReturnType<Query["evidenceRows"]>;
  renderOutlineDetail?(run: TypedPluginRun<NoInfer<Result>>, page: Parameters<NonNullable<Query["renderOutlineDetail"]>>[1],
    selection: Parameters<NonNullable<Query["renderOutlineDetail"]>>[2]): ReactNode;
  renderLoading: Query["renderLoading"];
}

/** Wire validation is explicit; all renderers see one associated result type. */
export function definePluginQuery<Result>(query: PluginQuery<Result>): Query {
  const validated = new WeakMap<object, Result>();
  const read = (value: unknown): Result => {
    if (typeof value === "object" && value !== null && validated.has(value)) return validated.get(value)!;
    const result = query.read(value);
    if (typeof value === "object" && value !== null) validated.set(value, result);
    return result;
  };
  const run = (value: PluginRunSnapshot): TypedPluginRun<Result> => ({ ...value, privateResult: read(value.privateResult) });
  return Object.freeze({
    pages: query.pages, renderLoading: query.renderLoading,
    decode: (payload: unknown, context: Parameters<Query["decode"]>[1]) => {
      const result = query.decode(payload, context);
      if (typeof result === "object" && result !== null) validated.set(result, result);
      return result;
    },
    offeredPages: (value: unknown) => query.offeredPages(read(value)),
    render: (input: PluginRunPresentation) => query.render({ ...input, run: run(input.run) }),
    renderResult: (input: PluginRunResultPresentation) => query.renderResult({ ...input, run: run(input.run) }),
    evidenceRows: (value: PluginRunSnapshot, t: Parameters<Query["evidenceRows"]>[1]) => query.evidenceRows(run(value), t),
    ...(query.renderOutlineDetail ? {
      renderOutlineDetail: (value: PluginRunSnapshot,
        page: Parameters<NonNullable<Query["renderOutlineDetail"]>>[1],
        selection: Parameters<NonNullable<Query["renderOutlineDetail"]>>[2]) => query.renderOutlineDetail!(run(value), page, selection)
    } : {}),
  });
}

/** Literal declaration lists can be checked during authoring; registry admission
 * still checks the actual selected manifest after build-time capability pruning. */
export type PluginCapabilitiesFor<Names extends readonly import("./pluginCapabilities").PluginCapabilityName[]> =
  { [Name in Names[number]]-?: NonNullable<ParquetPluginCapabilities[Name]> }
  & { [Name in Exclude<keyof ParquetPluginCapabilities, Names[number]>]?: never };
export function definePluginCapabilities<const Names extends readonly import("./pluginCapabilities").PluginCapabilityName[]>(
  names: "open" extends Names[number] ? Names : never,
  implementation: PluginCapabilitiesFor<NoInfer<Names>>,
): Readonly<PluginCapabilitiesFor<Names>> {
  void names;
  return Object.freeze(implementation);
}
