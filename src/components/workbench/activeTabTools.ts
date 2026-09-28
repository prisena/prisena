import type { FormatCapabilities } from "../../formats/frontend";
import {
  documentBlockTool,
  documentPageIdOfRoute,
  resolveDocumentPage,
} from "../../formats/frontend/documentModel";
import type {
  DocumentBlock,
  DocumentBreadcrumb,
  DocumentPreviewSlot,
  InspectionSessionBinding,
} from "../../types";
import type { WorkbenchViewId } from "../../workbenchLayout";
import {
  projectActiveRunContext,
  type ActiveRunContext,
} from "./activeRunContext";

/** One block of the active page, by its position on the page. */
export interface ActivePageBlock {
  readonly index: number;
  readonly block: DocumentBlock;
}

/** The page the active File Tab shows, as far as its Session projected it. */
interface ActivePageIdentity {
  readonly sessionId: string;
  readonly tabId: string;
  readonly sourceName: string;
  readonly sourceRevision: string;
  readonly pageId: string;
  readonly pageTitle: string;
  /** The page's trail, each crumb with its level's icon. */
  readonly pageCrumbs: readonly DocumentBreadcrumb[];
}

/**
 * The Preview Tool's one window of the active File Tab: the page's `preview`
 * rows blocks it can read, and the Tab's slot when it belongs to this page.
 */
export interface ActivePreviewContext extends ActivePageIdentity {
  readonly kind: "filePreview";
  readonly blocks: readonly ActivePageBlock[];
  readonly slot: DocumentPreviewSlot | null;
}

/** The active page's blocks the Physical entries Tool presents instead of the page. */
export interface ActivePhysicalContext extends ActivePageIdentity {
  readonly kind: "physicalEntries";
  readonly blocks: readonly ActivePageBlock[];
}

/** The active page's blocks the Evidence Tool states beside the page. */
export interface ActiveEvidenceContext extends ActivePageIdentity {
  readonly kind: "pageEvidence";
  readonly blocks: readonly ActivePageBlock[];
}

export type ActiveTabToolsProjection =
  | {
      readonly activeTabKind: "none";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly evidence: null;
      readonly preview: null;
      readonly physicalEntries: null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "file";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly evidence: ActiveEvidenceContext | null;
      readonly preview: ActivePreviewContext | null;
      readonly physicalEntries: ActivePhysicalContext | null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "run";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly evidence: null;
      readonly preview: null;
      readonly physicalEntries: null;
      readonly runResult: ActiveRunContext | null;
    };

const SHELL_VIEWS = [
  "workspaceExplorer",
  "activeTabOutline",
] as const satisfies readonly WorkbenchViewId[];

const FILE_VIEWS = [
  ...SHELL_VIEWS,
  "evidence",
] as const satisfies readonly WorkbenchViewId[];

const RUN_VIEWS = [
  ...SHELL_VIEWS,
  "runResult",
] as const satisfies readonly WorkbenchViewId[];

/** The active page's identity and projected blocks; none on a non-document route. */
function activePage(session: InspectionSessionBinding): {
  readonly identity: ActivePageIdentity;
  readonly blocks: readonly DocumentBlock[];
} | null {
  if (session.tab.kind !== "file" || session.route.root !== "file") return null;
  const view = session.document;
  const pageId = documentPageIdOfRoute(session.route.file, view.overview, view.descriptors);
  const resolved = pageId === null ? null : resolveDocumentPage(view, pageId);
  if (!resolved || pageId === null) return null;
  return {
    identity: {
      sessionId: session.tab.sessionId,
      tabId: session.tab.tabId,
      sourceName: session.tab.sourceName,
      sourceRevision: session.tab.sourceRevision,
      pageId,
      pageTitle: resolved.title,
      pageCrumbs: resolved.breadcrumbs,
    },
    blocks: resolved.page?.blocks ?? [],
  };
}

function blocksFor(blocks: readonly DocumentBlock[], tool: "evidence" | "preview" | "physical"): ActivePageBlock[] {
  return blocks.flatMap((block, index) => documentBlockTool(block) === tool ? [{ index, block }] : []);
}

/**
 * Admits Tool Views from the active Tab without moving lifecycle state into
 * the Tool Dock. A File Tab offers the Evidence Tool; the Preview Tool when
 * its producer declares data Preview (ADR-0040 keeps it in place on pages
 * with nothing to preview); and the Physical entries Tool only while the
 * page it shows has blocks that Tool presents. A Run Tab offers only its
 * immutable result.
 */
export function projectActiveTabTools(
  session: InspectionSessionBinding | null,
  formatCapabilities: FormatCapabilities,
): ActiveTabToolsProjection {
  if (!session) {
    return {
      activeTabKind: "none",
      availableViews: SHELL_VIEWS,
      evidence: null,
      preview: null,
      physicalEntries: null,
      runResult: null,
    };
  }
  if (session.tab.kind !== "file") {
    return {
      activeTabKind: "run",
      availableViews: RUN_VIEWS,
      evidence: null,
      preview: null,
      physicalEntries: null,
      runResult: projectActiveRunContext(session),
    };
  }
  const producer = session.producer ?? session.document.overview.worker ?? null;
  const capabilities = producer ? formatCapabilities.forProvider(producer) : formatCapabilities;
  let previewDeclared = false;
  try {
    previewDeclared = capabilities.frontendModule(session.tab.targetKind)
      .descriptor.capabilities.includes("dataPreview");
  } catch {
    previewDeclared = false;
  }
  const page = activePage(session);
  const preview = previewDeclared && page ? projectPreview(session, page) : null;
  const physical = page ? blocksFor(page.blocks, "physical") : [];
  const evidence = page ? blocksFor(page.blocks, "evidence") : [];
  const physicalEntries = page && physical.length > 0
    ? { kind: "physicalEntries" as const, ...page.identity, blocks: physical }
    : null;
  return {
    activeTabKind: "file",
    availableViews: [
      ...FILE_VIEWS,
      ...(previewDeclared ? ["preview" as const] : []),
      ...(physicalEntries ? ["physicalEntries" as const] : []),
    ],
    evidence: page ? { kind: "pageEvidence", ...page.identity, blocks: evidence } : null,
    preview,
    physicalEntries,
    runResult: null,
  };
}

function projectPreview(
  session: InspectionSessionBinding,
  page: NonNullable<ReturnType<typeof activePage>>,
): ActivePreviewContext {
  const slot = session.document.preview;
  return {
    kind: "filePreview",
    ...page.identity,
    blocks: blocksFor(page.blocks, "preview"),
    slot: slot !== null && slot.pageId === page.identity.pageId ? slot : null,
  };
}
