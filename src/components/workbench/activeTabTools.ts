import type { FormatCapabilities } from "../../formats/frontend";
import {
  documentBlockTool,
  documentPageIdOfRoute,
  landingPageId,
  resolveDocumentPage,
  type ResolvedDocumentPage,
} from "../../formats/frontend/documentModel";
import type {
  DocumentBlock,
  DocumentBlockTool,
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
  /**
   * The name the page's subject bar gives it: the file's name on the landing
   * page, else the page's title — so a Tool names the subject as the page does.
   */
  readonly subjectName: string;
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

/**
 * What the Properties Tool states (ADR-0158): the subject of the page the Tab
 * shows, and the blocks that page leaves to the Tool instead of drawing them
 * — the file's on the landing page, a Row Group's on its page, and so on
 * down.
 *
 * A route whose page states no properties of its own (a listing, a picture,
 * the Query or Revision root) states the file's and says so. A page still
 * being read states nothing yet, rather than another level's properties.
 */
export interface ActivePropertiesContext {
  readonly kind: "properties";
  readonly sessionId: string;
  readonly tabId: string;
  readonly landingPageId: string;
  /** The page whose blocks these are: the routed page, or the landing page. */
  readonly pageId: string;
  /** The subject is the file: these are the landing page's blocks. */
  readonly isFile: boolean;
  /** The routed page states none of its own, so these are the file's. */
  readonly fellBack: boolean;
  /** The routed page is being read: its properties are not here yet. */
  readonly pending: boolean;
  /** The subject's page: its title, the icon and kind it names, its trail. */
  readonly title: string;
  readonly icon: string | null;
  readonly pageKind: string | null;
  readonly crumbs: readonly DocumentBreadcrumb[];
  readonly blocks: readonly ActivePageBlock[];
}

export type ActiveTabToolsProjection =
  | {
      readonly activeTabKind: "none";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly properties: null;
      readonly preview: null;
      readonly physicalEntries: null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "file";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly properties: ActivePropertiesContext;
      readonly preview: ActivePreviewContext | null;
      readonly physicalEntries: ActivePhysicalContext | null;
      readonly runResult: null;
    }
  | {
      readonly activeTabKind: "run";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly properties: null;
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
  "properties",
] as const satisfies readonly WorkbenchViewId[];

const RUN_VIEWS = [
  ...SHELL_VIEWS,
  "runResult",
] as const satisfies readonly WorkbenchViewId[];

/** The active page's identity and projected blocks; none on a non-document route. */
function activePage(session: InspectionSessionBinding): {
  readonly identity: ActivePageIdentity;
  readonly blocks: readonly DocumentBlock[];
  readonly resolved: ResolvedDocumentPage;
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
      // The same rule as the page's subject bar (DocumentRenderer).
      subjectName: pageId === landingPageId(view.overview) ? view.overview.sourceName : resolved.title,
      pageCrumbs: resolved.breadcrumbs,
    },
    blocks: resolved.page?.blocks ?? [],
    resolved,
  };
}

function blocksFor(blocks: readonly DocumentBlock[], tool: Exclude<DocumentBlockTool, "none">): ActivePageBlock[] {
  return blocks.flatMap((block, index) => documentBlockTool(block) === tool ? [{ index, block }] : []);
}

/** The routed page's subject and properties, else the file's. */
function projectProperties(
  session: InspectionSessionBinding,
  page: ReturnType<typeof activePage>,
): ActivePropertiesContext {
  const landing = session.document.overview.document.pages[0]!;
  const common = {
    kind: "properties",
    sessionId: session.tab.sessionId,
    tabId: session.tab.tabId,
    landingPageId: landing.id,
  } as const;
  const routed = page === null || page.identity.pageId === landing.id ? null : page;
  if (routed !== null) {
    const { resolved } = routed;
    const subject = {
      pageId: routed.identity.pageId,
      isFile: false,
      title: resolved.title,
      icon: resolved.icon,
      pageKind: resolved.kind,
      crumbs: resolved.breadcrumbs,
    } as const;
    if (resolved.page === null && resolved.state?.status !== "failed") {
      return { ...common, ...subject, fellBack: false, pending: true, blocks: [] };
    }
    const blocks = blocksFor(routed.blocks, "properties");
    if (blocks.length > 0) return { ...common, ...subject, fellBack: false, pending: false, blocks };
  }
  return {
    ...common,
    pageId: landing.id,
    isFile: true,
    // Only the landing page's own route states the file's properties as its
    // own; anywhere else they stand in for the page's.
    fellBack: page === null ? session.route.root !== "file" : routed !== null,
    pending: false,
    title: landing.title,
    icon: landing.icon ?? null,
    pageKind: landing.kind ?? null,
    crumbs: [],
    blocks: blocksFor(landing.blocks, "properties"),
  };
}

/**
 * Admits Tool Views from the active Tab without moving lifecycle state into
 * the Tool Dock. A File Tab offers the Properties Tool; the Preview Tool when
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
      properties: null,
      preview: null,
      physicalEntries: null,
      runResult: null,
    };
  }
  if (session.tab.kind !== "file") {
    return {
      activeTabKind: "run",
      availableViews: RUN_VIEWS,
      properties: null,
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
    properties: projectProperties(session, page),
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
