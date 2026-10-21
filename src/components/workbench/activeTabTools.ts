import type { FormatCapabilities } from "../../formats/frontend";
import {
  documentBlockTool,
  documentPageBytesBlock,
  documentPageIdOfRoute,
  landingPageId,
  resolveDocumentPage,
  type DocumentBytesBlock,
  type ResolvedDocumentPage,
} from "../../formats/frontend/documentModel";
import type {
  DocumentBlock,
  DocumentBlockTool,
  DocumentPreviewSlot,
  InspectionSessionBinding,
  QueryRun,
  QueryRunExecution,
} from "../../types";
import type { WorkbenchViewId } from "../../workbenchLayout";
import { runStateIsPending } from "../../workbench/runRecords";

/** One block of the active page, by its position on the page. */
export interface ActivePageBlock {
  readonly index: number;
  readonly block: DocumentBlock;
}

/** The page the active File Tab shows, as far as its Session projected it. */
interface ActivePageIdentity {
  readonly sessionId: string;
  readonly tabId: string;
  readonly pageId: string;
  readonly pageTitle: string;
  /**
   * The name the page's subject bar gives it: the file's name on the landing
   * page, else the page's title — so a Tool names the subject as the page does.
   */
  readonly subjectName: string;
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
 * What the Selected bytes Tool states the selection against (ADR-0178): the page
 * whose Bytes page the Tab shows, and that page's one `bytes` block. Where
 * the selection is comes from the page itself (`documentBytesSelection`).
 */
export interface ActiveSelectedBytesContext extends ActivePageIdentity {
  readonly kind: "selectedBytes";
  readonly block: DocumentBytesBlock;
}

/**
 * What the Properties Tool states (ADR-0158): the subject of the page the Tab
 * shows, and the blocks that page leaves to the Tool instead of drawing them
 * — the file's on the landing page, a Row Group's on its page, and so on
 * down.
 *
 * A route whose page states no properties of its own (a listing, a picture,
 * the Query or Revision root) states the file's, under the file's name
 * (ADR-0175). A page still being read states nothing yet, rather than
 * another level's properties.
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
  /** The routed page is being read: its properties are not here yet. */
  readonly pending: boolean;
  /** The subject's page: its title and the icon and kind it names. */
  readonly title: string;
  readonly icon: string | null;
  readonly pageKind: string | null;
  readonly blocks: readonly ActivePageBlock[];
}

/**
 * What the Properties Tool states on a Run Tab (ADR-0182 decision 3): its
 * subject is the Run, the same on every view of the Run's page and never
 * following a selection on it.
 */
export interface ActiveRunPropertiesContext {
  readonly kind: "runProperties";
  readonly sessionId: string;
  readonly tabId: string;
  /** The accepted Run the Tab holds, whatever its state. */
  readonly execution: QueryRunExecution;
  /**
   * The Run's delivered evidence, once it succeeded; `null` before, for any
   * other end, and for a snapshot that is not this Tab's own Run.
   */
  readonly run: QueryRun | null;
}

export type ActiveTabToolsProjection =
  | {
      readonly activeTabKind: "none";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly properties: null;
      readonly preview: null;
      readonly physicalEntries: null;
      readonly selectedBytes: null;
    }
  | {
      readonly activeTabKind: "file";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly properties: ActivePropertiesContext;
      readonly preview: ActivePreviewContext | null;
      readonly physicalEntries: ActivePhysicalContext | null;
      readonly selectedBytes: ActiveSelectedBytesContext | null;
    }
  | {
      readonly activeTabKind: "run";
      readonly availableViews: readonly WorkbenchViewId[];
      readonly properties: ActiveRunPropertiesContext;
      readonly preview: null;
      readonly physicalEntries: null;
      readonly selectedBytes: null;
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
  "properties",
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
      pageId,
      pageTitle: resolved.title,
      // The same rule as the page's subject bar (DocumentRenderer).
      subjectName: pageId === landingPageId(view.overview) ? view.overview.sourceName : resolved.title,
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
    } as const;
    if (resolved.page === null && resolved.state?.status !== "failed") {
      return { ...common, ...subject, pending: true, blocks: [] };
    }
    const blocks = blocksFor(routed.blocks, "properties");
    if (blocks.length > 0) return { ...common, ...subject, pending: false, blocks };
  }
  // The landing page's own route, and any route whose page states none of
  // its own, state the file's.
  return {
    ...common,
    pageId: landing.id,
    isFile: true,
    pending: false,
    title: landing.title,
    icon: landing.icon ?? null,
    pageKind: landing.kind ?? null,
    blocks: blocksFor(landing.blocks, "properties"),
  };
}

/**
 * Admits Tool Views from the active Tab without moving lifecycle state into
 * the Tool Dock. A File Tab offers the Properties Tool; the Preview Tool when
 * its producer declares data Preview (ADR-0040 keeps it in place on pages
 * with nothing to preview); the Physical entries Tool only while the page it
 * shows has blocks that Tool presents; and the Selected bytes Tool only while
 * it shows a page's Bytes page with the page's bytes (ADR-0178). A Run Tab
 * offers Properties, whose subject is its Run, and its Results and Plan
 * operator Tools once its own evidence has arrived. The editor's transient
 * publication further determines whether the operator Tool has a selection.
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
      selectedBytes: null,
    };
  }
  if (session.tab.kind === "run") {
    const properties = projectRunProperties(session, session.tab);
    const delivered = !runStateIsPending(properties.execution.state)
      && (properties.run !== null
        || session.runSnapshot == null && session.runEvidence != null);
    return {
      activeTabKind: "run",
      availableViews: delivered
        ? [...RUN_VIEWS, "runResults", "planOperator"]
        : RUN_VIEWS,
      properties,
      preview: null,
      physicalEntries: null,
      selectedBytes: null,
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
  const selectedBytes = projectSelectedBytes(session, page);
  return {
    activeTabKind: "file",
    availableViews: [
      ...FILE_VIEWS,
      ...(previewDeclared ? ["preview" as const] : []),
      ...(physicalEntries ? ["physicalEntries" as const] : []),
      ...(selectedBytes ? ["selectedBytes" as const] : []),
    ],
    properties: projectProperties(session, page),
    preview,
    physicalEntries,
    selectedBytes,
  };
}

/**
 * The Run a Run Tab's Properties states: the Tab's own accepted Run, with its
 * delivered evidence only when that evidence is exactly this Tab's Run under
 * the producer the Tab froze. A mismatched snapshot fails closed, so a newer
 * Session result never reads as an older Run Tab's.
 */
function projectRunProperties(
  session: InspectionSessionBinding,
  tab: Extract<InspectionSessionBinding["tab"], { kind: "run" }>,
): ActiveRunPropertiesContext {
  const run = session.runSnapshot ?? null;
  const own = run !== null
    && run.runId === tab.runId
    && run.providerId === (tab.producer?.workerGroupId ?? null);
  return {
    kind: "runProperties",
    sessionId: tab.sessionId,
    tabId: tab.tabId,
    execution: tab.execution,
    run: own ? run : null,
  };
}

/** The page whose Bytes page the Tab shows, while that page holds its bytes. */
function projectSelectedBytes(
  session: InspectionSessionBinding,
  page: ReturnType<typeof activePage>,
): ActiveSelectedBytesContext | null {
  if (page === null || session.route.root !== "file" || session.route.file.view !== "bytes") return null;
  const block = page.resolved.page === null ? undefined : documentPageBytesBlock(page.resolved.page);
  return block === undefined ? null : { kind: "selectedBytes", ...page.identity, block };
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
