import type { ReactNode } from "react";
import type { FileOverview, FileRoute, InspectionRoute } from "../../types";
import type {
  FormatFilePresentationInput, FormatFileStateContribution, FormatFrontendModule,
  FormatSessionStateContribution, FormatStructureTransitionOutcome
} from "./types";
import type { ContributedCapabilityName, PluginCapabilities } from "./pluginCapabilities";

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
/**
 * A `source` view sees only its source identity; a `session` view receives the
 * whole Session presentation input (data, actions and live capabilities).
 */
type FileView = { readonly kind: "source"; render(input: PluginSourceFileInput): ReactNode }
  | { readonly kind: "session"; render(input: FormatFilePresentationInput): ReactNode };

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
  return definition.file.view.kind === "session" ? definition.file.view.render(input)
    : definition.file.view.render({ source: input.session.tab, route: input.route, onNavigate: input.onNavigate });
}

/** Literal declaration lists can be checked during authoring; registry admission
 * still checks the actual selected manifest after build-time capability pruning.
 * Query is declared but contributes nothing: the Workbench presents every Run. */
export type PluginCapabilitiesFor<Names extends readonly import("./pluginCapabilities").PluginCapabilityName[]> =
  { [Name in Extract<Names[number], ContributedCapabilityName>]-?: NonNullable<PluginCapabilities[Name]> }
  & { [Name in Exclude<keyof PluginCapabilities, Names[number]>]?: never };
export function definePluginCapabilities<const Names extends readonly import("./pluginCapabilities").PluginCapabilityName[]>(
  names: "open" extends Names[number] ? Names : never,
  implementation: PluginCapabilitiesFor<NoInfer<Names>>,
): Readonly<PluginCapabilitiesFor<Names>> {
  void names;
  return Object.freeze(implementation);
}
