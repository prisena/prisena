import { capturedCopyAccessKey, isRemoteLiveSource } from "../../workbench/sourceAccessPresentation";
import { PerformanceProfiler } from "../../performance/PerformanceProfiler";
import { Component, useMemo, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import { FailureDetails, failureHeadline } from "../workbench/FailureDetails";
import {
  documentBlockIsPicture,
  documentBlockTool,
  documentPageBytesBlock,
  type ResolvedDocumentPage,
} from "../../formats/frontend/documentModel";
import type { DocumentOperationClass } from "../../formats/frontend/types";
import type {
  DocumentBlock,
  DocumentBlockTone,
  DocumentByteView,
  DocumentBytesWindow,
  DocumentLinkTarget,
  DocumentOperationRef,
  DocumentReadRefusal,
  DocumentRowsState,
  DocumentRowsWindow,
  DocumentSessionView,
  DocumentTableColumn,
  DocumentTreeNode,
  DocumentValue,
} from "../../types";
import { documentRowsKey } from "../../workbench/documentState";
import { DETACHED_PAGE_POINTER, type DocumentPagePointer } from "../../workbench/documentPointer";
import type { DocumentBytesPlaces } from "../../workbench/documentBytesPlace";
import type { DocumentBytesSelectionPort } from "../../workbench/documentBytesSelection";
import {
  DETACHED_PRESENTATION_MEMORY,
  scopePresentationMemory,
  type PresentationMemory,
} from "../../shared/presentationMemory";
import type { Formatters } from "../../format";
import { AccountCard } from "../primitives/AccountCard";
import { AccountAction } from "../primitives/AccountAction";
import { AccountBoundary, AccountGridPage, AccountSubjectBar } from "../primitives/AccountGridPage";
import type { OverviewDetailTone } from "../primitives/OverviewDetailCard";
import { OverviewMetricStrip } from "../primitives/OverviewMetrics";
import { AccountFacts } from "../primitives/StructureLedger";
import { Spinner } from "../primitives/Spinner";
import { Tag } from "../primitives/Tag";
import type { AccountBodyKind, AccountClaim, AccountCoverage, AccountProvenance } from "../primitives/accountEvidence";
import type { EvidenceRank } from "../primitives/structureEvidence";
import { WorkbenchIcon, type WorkbenchIconName } from "../primitives/WorkbenchIcon";
import { targetKindIcon } from "../primitives/targetKindIcon";
import { AccountCollection } from "../table/AccountCollection";
import { Pager } from "../table/Pager";
import type { VirtualColumn } from "../table/VirtualTable";
import type { DocumentBlockRenderInput, DocumentBlockRenderer } from "./documentBlockRenderer";
import { documentColumnTint, documentColumnWidth } from "./documentColumns";
import { DocumentBars } from "./DocumentBars";
import { DocumentBytesPreview, DocumentFlow } from "./DocumentBytes";
import { DocumentRowsGrid, DocumentRowsNotes } from "./DocumentRowsGrid";
import { DocumentTreeTableCard, treeTableRowsIdentity } from "./DocumentTreeTable";
import { DocumentIconGlyph } from "./documentMarks";
import { useDocumentWorkbenchReads, WorkbenchPageRead } from "./documentWorkbenchReads";
import { boundIcon, cardVisual, metricFallback, metricVisual, type DocumentVisual } from "./documentIcons";
import {
  DocumentLinkWaitScope,
  DocumentPageAction,
  DocumentValueView,
  documentDetailDrawing,
  documentDetailText,
  documentEvidenceValue,
  documentLinkDestination,
  documentReadRefusalCopy,
  documentValueSortKey,
  documentValueText,
  type DocumentLinkOpener,
  type DocumentLinkWait,
} from "./documentValues";

/**
 * The one renderer of Inspection Document pages (ADR-0155 decision 5).
 *
 * A page is an Account Grid page: the landing page opens with the target's
 * identity bar, every other page with its own subject bar and crumbs, and
 * each block is one account card. Key-value blocks are the grid's facts, or
 * in the `metrics` layout the page's metric strip above the cards; tables,
 * tree-tables and trees are its collections (a tree-table discloses, filters
 * and sorts its nested rows, `DocumentTreeTable.tsx`); a link value opens the
 * page it names or reads
 * its rows into the Preview Tool; a table that is a window of a longer
 * population steps through the plugin's own `more` and `previous`. A block a
 * Tool presents is omitted from the page, and a `custom`
 * block draws only through the renderer its producer declares. Loading,
 * failure, absence, "not read yet" and "waits for the running Query" always
 * say which they are: a live read the Session's own Query holds back is
 * drawn disabled with its reason, and a refused read says it was refused.
 *
 * Every card, tile, crumb and subject bar draws the icon its document names,
 * with the tone of the level that icon stands for; a name this build does not
 * bind falls back to the kind's own icon (`documentIcons.ts`).
 */
export interface DocumentPageActions {
  /** Project the page (its Retry, or the explicit read of a page that reads the source). */
  readonly readPage?: () => void;
  /** Run the detail read the projected page names (ADR-0160): its Read, or its Retry. */
  readonly readDetail?: () => void;
  /**
   * Whether the producer can serve one operation now. Present exactly when
   * the Session can read; an operation it refuses is explained, not offered.
   */
  readonly canRead?: (operation: DocumentOperationRef) => boolean;
  /** Step a table through its plugin's `more` or `previous` window. */
  readonly pageTable?: (blockIndex: number, direction: "more" | "previous") => void;
  /** Read one window of an inline `rows` block. */
  readonly loadRows?: (blockIndex: number, offset: number) => void;
  /** Read a `preview` rows block into the Preview Tool. */
  readonly readPreview?: (blockIndex: number) => void;
  readonly openLink?: DocumentLinkOpener;
  /** A custom block's retained projection. */
  readonly project?: (operation: DocumentOperationRef) => Promise<unknown>;
  /** A custom block's live rows read. */
  readonly rows?: (operation: DocumentOperationRef, offset: number, limit: number) => Promise<DocumentRowsWindow>;
  /** One window of a `bytes` block's view (ADR-0178), as the reader browses to it. */
  readonly bytes?: (view: DocumentByteView, window: number) => Promise<DocumentBytesWindow>;
  /**
   * Why one operation the producer serves cannot run now: the Session's own
   * Query holds its Worker lane and live reads wait (retained projections
   * never do). Absent or `null` when it may run. A waiting read is drawn
   * disabled with its reason rather than offered.
   */
  readonly waitFor?: (operation: DocumentOperationRef) => DocumentReadRefusal | null;
  /** The page the reader points at in the Tab, shared with the Outline; presentation only. */
  readonly pointer?: DocumentPagePointer;
  /** Where the page's Bytes page lands, kept for the Tab (ADR-0178); presentation only. */
  readonly bytesPlace?: DocumentBytesPlaces;
  /**
   * Where the page's Bytes page states its selection for the Selected bytes
   * Tool, and hears the Tool ask for one (ADR-0178); presentation only.
   */
  readonly bytesSelection?: DocumentBytesSelectionPort;
  /**
   * Every remembered presentation choice (ADR-0173). A custom block receives
   * only its kind's part; presentation only, present whether or not the
   * Session can read.
   */
  readonly memory?: PresentationMemory;
}

/** Whether the page offers one operation's read: the Session reads and the producer serves it. */
function offers(actions: DocumentPageActions, operation: DocumentOperationRef): boolean {
  return actions.canRead?.(operation) ?? false;
}

/** Why one operation's read waits now, or `null`. */
function waits(actions: DocumentPageActions, operation: DocumentOperationRef | null | undefined): DocumentReadRefusal | null {
  return operation ? actions.waitFor?.(operation) ?? null : null;
}

/**
 * Why following a link would wait: a rows read, or a page the Session has not
 * delivered whose projection is a live read. A listed page opens by route,
 * which never starts a live read.
 */
function linkWaits(actions: DocumentPageActions, view: DocumentSessionView): DocumentLinkWait | null {
  if (!actions.waitFor) return null;
  return (target) => {
    switch (target.kind) {
      case "rows":
        return waits(actions, target.operation);
      case "deferredPage":
        return view.pages[target.page.id]?.status === "loaded" ? null : waits(actions, target.page.load);
      case "page":
        return null;
    }
  };
}

/** The Session can read, but its producer cannot serve this operation now. */
function refuses(actions: DocumentPageActions, operation: DocumentOperationRef): boolean {
  return actions.canRead !== undefined && !actions.canRead(operation);
}

/**
 * Whether following a link would ask the producer for a read it cannot serve
 * now: a rows read, or a page it has not delivered whose projection it cannot
 * serve. A listed page opens by route and reads nothing.
 */
function linkRefused(actions: DocumentPageActions, target: DocumentLinkTarget): boolean {
  switch (target.kind) {
    case "rows":
      return refuses(actions, target.operation);
    case "deferredPage":
      return refuses(actions, target.page.load);
    case "page":
      return false;
  }
}

const NO_PROJECTION = () => Promise.reject(new Error("This Session cannot project that operation now"));
const NO_ROWS = () => Promise.reject(new Error("This Session cannot read rows now"));
const NO_LINK = () => undefined;

export function DocumentRenderer(props: Parameters<typeof DocumentRendererContent>[0]) {
  return <PerformanceProfiler region="Document"><DocumentRendererContent {...props} /></PerformanceProfiler>;
}

function DocumentRendererContent({
  view,
  page: resolved,
  landing,
  actions,
  renderers,
  sessionKey,
  readCost,
}: {
  view: DocumentSessionView;
  page: ResolvedDocumentPage;
  landing: boolean;
  actions: DocumentPageActions;
  /** The producer's renderers of its own `custom` block kinds. */
  renderers: Readonly<Record<string, DocumentBlockRenderer>>;
  /** Scopes custom block keys to their Session. */
  sessionKey: string;
  /** What projecting this page costs, by the producer's directory; null when it states none. */
  readCost: DocumentOperationClass | null;
}) {
  const { t, formats } = useI18n();
  const overview = view.overview;
  const pageVisual = cardVisual(resolved.icon, PAGE_VISUAL);
  // The facts the page states beside its title, such as a Page's kind after its mark.
  const tags = resolved.page?.tags ?? [];
  const kind = resolved.kind ?? t(landing ? "document.landingKind" : "document.pageKind");
  // The landing page is the file's own page, so its bar names the file. Its
  // address — the path and the Revision the Session is bound to — is the
  // Properties Tool's now (ADR-0156, ADR-0158); only how the bytes are
  // reached stays in view here, because a remote or cleartext read is what a
  // reader must not miss.
  const remoteAccess = landing && overview.sourceAccess?.kind === "remote" ? overview.sourceAccess : null;
  const copyAccess = capturedCopyAccessKey(overview.sourceAccess);
  // The bar names the subject and nothing the crumbs above already say: their
  // trail is the page's address, so the bar carries no second copy of it.
  const name = landing ? overview.sourceName : resolved.title;
  const identity = (
    <AccountSubjectBar
      icon={pageVisual.icon}
      tone={pageVisual.tone}
      {...(kindRepeatsTitle(kind, name) ? {} : { kind })}
      name={name}
      badges={tags.length === 0 ? undefined : (
        <span className="document-page-tags">
          {tags.map((tag, index) => <DocumentValueView key={index} value={tag} />)}
        </span>
      )}
      tags={copyAccess ? <Tag tone="neutral">{t(copyAccess)}</Tag> : remoteAccess === null ? undefined : (
        <Tag tone={remoteAccess.httpWarning ? "warning" : "accent"}>
          {t(remoteAccess.httpWarning ? "source.httpCleartext" : "source.remoteGuarded")}
        </Tag>
      )}
    />
  );
  const page = resolved.page;
  const state = resolved.state;
  // The grid's own children, so it orders every block card by its depth and
  // sees how many accounts the page holds; a wrapper would hide both.
  const accounts: ReactNode[] = [];
  // The page's metric strips, drawn as the grid's claims band.
  const claims: AccountClaim[] = [];
  // What the reads that produced the page could not settle, at its foot.
  const boundaries: ReactNode[] = [];
  const pageTitle = (pageId: string) => overview.document.pages.find((candidate) => candidate.id === pageId)?.title;
  const linkWait = useMemo(() => linkWaits(actions, view), [actions, view]);
  // The reads the page offers from its identity bar, and the Workbench's.
  const pageActions = page?.actions ?? [];
  const workbench = useDocumentWorkbenchReads();
  if (page === null) {
    accounts.push(
      <UnprojectedPageCard key="unprojected" resolved={resolved} readCost={readCost} actions={actions}
        pageIcon={pageVisual.icon} />,
    );
  } else {
    // A detail read that has not completed the page says so on its own card.
    const windowRead = state?.status !== "failed" || state.detail !== true;
    if (page.detail !== undefined) {
      accounts.push(
        <DetailReadCard key="detail" operation={page.detail} state={state} actions={actions}
          pageIcon={pageVisual.icon} remote={isRemoteLiveSource(overview.sourceAccess)} />,
      );
    }
    if (state?.status === "failed" && state.refusal === undefined && windowRead) {
      // The blocks below are the window this page last delivered.
      accounts.push(
        <AccountCard key="window-failure" id="document-window-failure" icon="error" tone="page"
          title={t("document.windowFailed")} bodyKind="facts" wide
          coverage={{ kind: "unavailable", reason: t("document.pageFailed") }}>
          <div className="document-state is-failed" role="alert">
            <span className="document-state__evidence">{failureHeadline(state.error, t)}</span>
            <FailureDetails failure={state.error} />
          </div>
        </AccountCard>,
      );
    } else if (state?.status === "failed" && state.refusal !== undefined && windowRead
      && waits(actions, resolved.load) !== null) {
      // Refused while the Query runs; once it ends the page is simply as delivered.
      const copy = documentReadRefusalCopy(state.refusal);
      accounts.push(
        <AccountCard key="window-refused" id="document-window-refused" icon={pageVisual.icon} tone="page"
          title={t("document.windowRefused")} bodyKind="facts" wide
          coverage={{ kind: "onDemand", reason: t(copy.short) }}>
          <p className="document-state" role="status">{t("document.readRefused")}</p>
        </AccountCard>,
      );
    }
    if (page.blocks.length === 0) {
      accounts.push(
        <AccountCard key="empty" id="document-empty" icon={pageVisual.icon} tone={pageVisual.tone} title={page.title}
          bodyKind="none" coverage={{ kind: "notApplicable", reason: t("document.pageEmpty") }} />,
      );
    }
    page.blocks.forEach((block, index) => {
      // Tools own these blocks. Their entry points are in the subject bar;
      // repeating them as empty sections adds no evidence to the page.
      if (documentBlockTool(block) !== "none") return;
      if (documentBlockIsStrip(block)) {
        claims.push(...documentMetricClaims(`${page.id}/${index}`, block, t, formats, actions.openLink, pageTitle, linkWait));
        return;
      }
      if (documentBlockIsBoundary(block)) {
        boundaries.push(<AccountBoundary key={`${page.id}/${index}`} scope={block.scope} warnings={block.items} />);
        return;
      }
      accounts.push(
        <DocumentBlockCard
          key={`${page.id}/${index}`}
          id={`document-${page.id}-${index}`}
          pageId={page.id}
          index={index}
          block={block}
          rows={view.rows[documentRowsKey(page.id, index)] ?? null}
          busy={state?.status === "loading" && state.detail !== true}
          actions={actions}
          renderers={renderers}
          blockKey={`${sessionKey}/${page.id}/${index}`}
          targetIcon={targetKindIcon(overview.targetKind)}
        />,
      );
    });
  }
  // The page's reads, in the order a reader reaches for them (ADR-0156): its
  // own data reads, then the Workbench's Query and Properties, then the
  // pages it opens. They are the page's actions, one row of buttons of one
  // width, so the order in the DOM is the order on screen.
  const pageRead = (action: DocumentValue, index: number): ReactNode[] => action.kind !== "link" ? [] : [
    <DocumentPageAction key={`${index}:${action.label}`} label={action.label} target={action.target}
      icon={action.icon} openLink={actions.openLink} refused={linkRefused(actions, action.target)} />,
  ];
  const reads = [
    ...pageActions.flatMap((action, index) => action.kind === "link" && action.target.kind === "rows" ? pageRead(action, index) : []),
    ...(workbench?.showPhysicalEntries && page?.blocks.some((block) => documentBlockTool(block) === "physical") ? [
      <WorkbenchPageRead key="physical" tone="page" icon="pageData" label={t("physical.title")}
        description={t("document.readPhysicalDescription")} onActivate={workbench.showPhysicalEntries} />,
    ] : []),
    ...(workbench?.openBytes && page !== null && documentPageBytesBlock(page) !== undefined ? [
      <WorkbenchPageRead key="bytes" tone="data" icon="bytes" label={t("document.readBytes")}
        description={t("document.readBytesDescription")} onActivate={workbench.openBytes} />,
    ] : []),
    ...(workbench?.openQuery ? [
      <WorkbenchPageRead key="query" tone="data" icon="query" label={t("document.readQuery")}
        description={t("document.readQueryDescription")} onActivate={workbench.openQuery} />,
    ] : []),
    // Properties reads the page's own subject, so its icon takes the page's
    // colour.
    ...(workbench?.showProperties ? [
      <WorkbenchPageRead key="properties" tone={pageVisual.tone} icon="properties" label={t("document.readProperties")}
        description={t("document.readPropertiesDescription")} onActivate={workbench.showProperties} />,
    ] : []),
    ...pageActions.flatMap((action, index) => action.kind === "link" && action.target.kind !== "rows" ? pageRead(action, index) : []),
  ];
  return (
    <DocumentLinkWaitScope value={linkWait}>
      <AccountGridPage className="document-page" identity={identity} claims={claims}
        actions={reads.length === 0 ? undefined : (
          <span className="document-page-actions control-row" role="group" aria-label={t("document.pageActions")}>
            {reads}
          </span>
        )}
        boundary={boundaries.length === 0 ? undefined : <>{boundaries}</>}>
        {accounts}
      </AccountGridPage>
    </DocumentLinkWaitScope>
  );
}

type ScopedWarningsBlock = Extract<DocumentBlock, { type: "warnings" }> & { readonly scope: string };

/**
 * Whether the page draws this block as its boundary account, at its foot: a
 * `warnings` block that names the read whose caveats it holds, and that no
 * Tool presents instead.
 */
export function documentBlockIsBoundary(block: DocumentBlock): block is ScopedWarningsBlock {
  return block.type === "warnings" && block.scope !== undefined && documentBlockTool(block) === "none";
}

/** A page's own icon when it names none: a document page. */
export const PAGE_VISUAL: DocumentVisual<OverviewDetailTone> = { icon: "page", tone: "page" };

/**
 * Whether a page's kind would only repeat its title — a listing page called
 * "Row Groups" of the kind "Row groups", or "Row Group #0" of the kind "Row
 * group", the kind and its ordinal — so its eyebrow says nothing new
 * (ADR-0175). A name that merely begins with the kind's words, such as a file
 * called "Parquet file 2024.parquet", keeps its eyebrow.
 */
export function kindRepeatsTitle(kind: string, title: string): boolean {
  const words = (text: string) => text.trim().replace(/\s+/g, " ").toLocaleLowerCase();
  const [said, named] = [words(kind), words(title)];
  return said === named || named.startsWith(`${said} #`);
}

type KeyValuesBlock = Extract<DocumentBlock, { type: "keyValues" }>;

/**
 * Whether the page draws this block as its metric strip, above the cards: a
 * `keyValues` block in the `metrics` layout that the Physical entries Tool
 * does not present instead.
 */
export function documentBlockIsStrip(block: DocumentBlock): block is KeyValuesBlock {
  return block.type === "keyValues" && block.layout === "metrics" && documentBlockTool(block) !== "physical";
}

/**
 * One metric strip's tiles: each row's icon (else the block's) in the tone of
 * the level it names, its value read through the i18n formatters, its label
 * and its detail, a compression ratio in it drawn beside its band. A link
 * value is the tile's way in, named by where it leads, unless following it
 * would wait for the Session's running Query.
 */
export function documentMetricClaims(
  key: string,
  block: KeyValuesBlock,
  t: ReturnType<typeof useI18n>["t"],
  formats: Formatters,
  openLink?: DocumentLinkOpener,
  pageTitle?: (pageId: string) => string | undefined,
  linkWait?: DocumentLinkWait | null,
): AccountClaim[] {
  const fallback = metricFallback(block.icon);
  return block.rows.map((row, position): AccountClaim => {
    const visual = metricVisual(row.icon, fallback);
    const value = row.value;
    const detail = documentDetailText(row, formats);
    const { caption, badge } = documentDetailDrawing(row, formats);
    return {
      id: `${key}/${position}`,
      icon: visual.icon,
      tone: visual.tone,
      label: row.label,
      value: documentValueText(value, t, formats),
      ...(detail === undefined ? {} : { of: detail }),
      ...(caption === undefined ? {} : { ofContent: caption }),
      ...(badge === undefined ? {} : { badge }),
      ...(value.kind === "link" && openLink && (linkWait?.(value.target) ?? null) === null
        ? {
            action: {
              label: documentLinkDestination(value.target, value.label, t, pageTitle),
              onActivate: () => openLink(value.target, value.label),
            },
          }
        : {}),
    };
  });
}

/** A page with nothing projected yet: loading, failed, or waiting to be asked. */
export function UnprojectedPageCard({ resolved, readCost, actions, pageIcon }: {
  resolved: ResolvedDocumentPage;
  readCost: DocumentOperationClass | null;
  actions: DocumentPageActions;
  /** The icon the page names, drawn on the card that stands in for it. */
  pageIcon: WorkbenchIconName;
}) {
  const { t } = useI18n();
  const state = resolved.state;
  const wait = waits(actions, resolved.load);
  if (state?.status === "loading") {
    return (
      <AccountCard id="document-unprojected" icon={pageIcon} tone="page" title={resolved.title}
        bodyKind="facts" coverage={{ kind: "pending" }} wide>
        <div className="document-state" role="status" aria-busy="true">
          <Spinner /> <span>{t(readCost === "retainedProjection" ? "document.pageLoading" : "document.pageReading")}</span>
        </div>
      </AccountCard>
    );
  }
  if (state?.status === "failed" && state.refusal === undefined) {
    return (
      <AccountCard id="document-unprojected" icon="error" tone="page" title={resolved.title}
        bodyKind="facts" coverage={{ kind: "unavailable", reason: t("document.pageFailed") }} wide>
        <div className="document-state is-failed" role="alert">
          <p className="document-state__evidence">{failureHeadline(state.error, t)}</p>
          <FailureDetails failure={state.error} />
          {actions.readPage && (
            <AccountAction kind="retry" label={t("document.retry")} onInvoke={actions.readPage} />
          )}
        </div>
      </AccountCard>
    );
  }
  const live = readCost !== "retainedProjection";
  const refused = resolved.load !== null && refuses(actions, resolved.load);
  // A refusal is moot once the Query ends: the page is then simply not read.
  const refusal = state?.status === "failed" && wait !== null ? state.refusal ?? null : null;
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  return (
    <AccountCard id="document-unprojected" icon={pageIcon} tone="page" title={resolved.title}
      bodyKind="facts" wide
      coverage={refused
        ? { kind: "unavailable", reason: t("document.readUnavailableShort") }
        : waitCopy !== null
          ? { kind: "onDemand", reason: t(waitCopy.short) }
          : { kind: "onDemand", reason: t(live ? "document.pageReadLive" : "document.pageReadRetained") }}>
      <div className="document-state" role="status">
        <p>{t(actions.readPage
          ? (live ? "document.pageReadLive" : "document.pageReadRetained")
          : refused ? "document.readUnavailable" : "document.pageNotReadable")}</p>
        {waitCopy !== null && <p>{t(refusal !== null ? "document.readRefused" : waitCopy.full)}</p>}
        {actions.readPage && (
          <button type="button" className="document-action" onClick={actions.readPage}
            disabled={waitCopy !== null} title={waitCopy === null ? undefined : t(waitCopy.full)}>
            <WorkbenchIcon name={pageIcon} />
            {t("document.pageRead")}
          </button>
        )}
      </div>
    </AccountCard>
  );
}

/**
 * What a page's detail read (ADR-0160) has not brought yet, on the page it
 * completes: reading, failed, waiting for the Session's running Query, or not
 * read — on a remote source only when the reader asks, as navigation there
 * performs no network I/O.
 */
export function DetailReadCard({ operation, state, actions, pageIcon, remote }: {
  operation: DocumentOperationRef;
  state: ResolvedDocumentPage["state"];
  actions: DocumentPageActions;
  pageIcon: WorkbenchIconName;
  remote: boolean;
}) {
  const { t } = useI18n();
  const title = t("document.detailTitle");
  if (state?.status === "loading" && state.detail === true) {
    return (
      <AccountCard id="document-detail" icon={pageIcon} tone="page" title={title}
        bodyKind="facts" coverage={{ kind: "pending" }} wide>
        <div className="document-state" role="status" aria-busy="true">
          <Spinner /> <span>{t("document.detailReading")}</span>
        </div>
      </AccountCard>
    );
  }
  if (state?.status === "failed" && state.detail === true && state.refusal === undefined) {
    return (
      <AccountCard id="document-detail" icon="error" tone="page" title={title}
        bodyKind="facts" coverage={{ kind: "unavailable", reason: t("document.detailFailed") }} wide>
        <div className="document-state is-failed" role="alert">
          <p className="document-state__evidence">{failureHeadline(state.error, t)}</p>
          <FailureDetails failure={state.error} />
          {actions.readDetail && (
            <AccountAction kind="retry" label={t("document.retry")} onInvoke={actions.readDetail} />
          )}
        </div>
      </AccountCard>
    );
  }
  const refused = refuses(actions, operation);
  const wait = waits(actions, operation);
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  // A refusal is moot once the Query ends: the detail is then simply not read.
  const refusal = state?.status === "failed" && state.detail === true && wait !== null ? state.refusal ?? null : null;
  const unread = remote ? "document.detailRemote" : "document.detailOnOpen";
  return (
    <AccountCard id="document-detail" icon={pageIcon} tone="page" title={title} bodyKind="facts" wide
      coverage={refused
        ? { kind: "unavailable", reason: t("document.readUnavailableShort") }
        : waitCopy !== null
          ? { kind: "onDemand", reason: t(waitCopy.short) }
          : { kind: "onDemand", reason: t(unread) }}>
      <div className="document-state" role="status">
        <p>{t(actions.readDetail ? unread : refused ? "document.readUnavailable" : "document.pageNotReadable")}</p>
        {waitCopy !== null && <p>{t(refusal !== null ? "document.readRefused" : waitCopy.full)}</p>}
        {actions.readDetail && (
          <button type="button" className="document-action" onClick={actions.readDetail}
            disabled={waitCopy !== null} title={waitCopy === null ? undefined : t(waitCopy.full)}>
            <WorkbenchIcon name={pageIcon} />
            {t("document.detailRead")}
          </button>
        )}
      </div>
    </AccountCard>
  );
}

/**
 * A block's card icon and tone: the icon its document names, in the tone of
 * the level it stands for, else its kind's own (the icons this renderer drew
 * before documents named any).
 */
export function documentBlockVisual(
  block: DocumentBlock,
  targetIcon: WorkbenchIconName,
): DocumentVisual<OverviewDetailTone> {
  const visual = cardVisual(block.icon, defaultBlockVisual(block, targetIcon));
  // A block may state its card's tone when it is not its icon's level's.
  return block.tone === undefined ? visual : { icon: visual.icon, tone: BLOCK_TONE[block.tone] };
}

const BLOCK_TONE: Readonly<Record<DocumentBlockTone, OverviewDetailTone>> = {
  file: "file",
  data: "data",
  schema: "schema",
};

/** What a block's reading rests on: its own statement, else its kind's default. */
export function blockProvenance(block: DocumentBlock, fallback: AccountProvenance): AccountProvenance {
  return block.provenance ?? fallback;
}

function defaultBlockVisual(block: DocumentBlock, targetIcon: WorkbenchIconName): DocumentVisual<OverviewDetailTone> {
  switch (block.type) {
    case "keyValues":
    case "badges":
      return { icon: "evidence", tone: "file" };
    case "warnings":
      return { icon: "error", tone: "file" };
    case "code":
    case "custom":
      return { icon: "evidence", tone: "data" };
    case "bytes":
      return { icon: "pageData", tone: "data" };
    case "tree":
    case "table":
    case "treeTable":
      return { icon: "schema", tone: "schema" };
    case "rows":
      return { icon: targetIcon, tone: "data" };
  }
}

/** What a block is called: its own title, else the words for its kind. */
export function documentBlockTitle(block: DocumentBlock, t: ReturnType<typeof useI18n>["t"]): string {
  switch (block.type) {
    case "keyValues": return block.title ?? t("document.blockFacts");
    case "table": return block.title ?? t("document.blockTable");
    case "treeTable": return block.title ?? t("document.blockTreeTable");
    case "tree": return block.title ?? t("document.blockTree");
    case "code": return block.title ?? t("document.blockCode");
    case "bytes": return block.title ?? t("document.blockBytes");
    case "badges": return t("document.blockBadges");
    case "warnings": return t("document.blockWarnings");
    case "rows": return block.title ?? t("document.blockRows");
    case "custom": return t("document.blockCustom");
  }
}

/**
 * The body a block's account has on its page, which places it in the page's
 * descent like every other Account Grid account (ADR-0076): conclusions, the
 * listings behind them, the bytes behind those, then footnotes. A block a Tool
 * presents instead leaves no section here, and a custom
 * block is its producer's own picture, as a `bars` or `series` block is the
 * page's picture drawn as bars (ADR-0177).
 */
export function documentBlockBodyKind(block: DocumentBlock): AccountBodyKind {
  if (documentBlockTool(block) !== "none") return "none";
  if (documentBlockIsPicture(block)) return "picture";
  switch (block.type) {
    case "keyValues":
    case "badges":
    case "warnings":
      return "facts";
    case "tree":
      return "fields";
    case "table":
    case "treeTable":
    case "rows":
      return "collection";
    case "code":
      return "raw";
    case "bytes":
      return "bytes";
    case "custom":
      return "picture";
  }
}

export function DocumentBlockCard({
  id,
  pageId,
  index,
  block,
  rows,
  busy,
  actions,
  renderers,
  blockKey,
  targetIcon,
}: {
  /** The block's account id on its page, read by the grid to find the page's deepest account. */
  id: string;
  pageId: string;
  index: number;
  block: DocumentBlock;
  rows: DocumentRowsState | null;
  /** The page is being projected again; its tables wait for the next window. */
  busy: boolean;
  actions: DocumentPageActions;
  renderers: Readonly<Record<string, DocumentBlockRenderer>>;
  blockKey: string;
  targetIcon: ReturnType<typeof targetKindIcon>;
}) {
  const { t } = useI18n();
  const title = documentBlockTitle(block, t);
  if (documentBlockTool(block) !== "none") return null;
  return <DocumentBlockBody id={id} title={title} pageId={pageId} index={index} block={block} rows={rows}
    busy={busy} actions={actions} renderers={renderers} blockKey={blockKey} targetIcon={targetIcon} />;
}

/** The page grid orders a block card by the body its block declares. */
DocumentBlockCard.accountBody = (props: unknown): AccountBodyKind => {
  const block = (props as { readonly block?: DocumentBlock } | null)?.block;
  return block === undefined ? "none" : documentBlockBodyKind(block);
};

/**
 * A block as its own account card, wherever it is presented: on its page, or
 * in the Tool that presents it instead.
 */
interface DocumentBlockBodyProps {
  id: string;
  title: string;
  pageId: string;
  index: number;
  block: DocumentBlock;
  rows: DocumentRowsState | null;
  busy: boolean;
  actions: DocumentPageActions;
  renderers: Readonly<Record<string, DocumentBlockRenderer>>;
  blockKey: string;
  targetIcon: ReturnType<typeof targetKindIcon>;
}

// Like a tree-table's row identity, this belongs only to mounted presentation.
// Immutable decoded blocks keep their identity across ordinary renders and
// owner/Editor projections. A replacement must not inherit another block's
// React state merely because it occupies the same position. Weak keys keep no
// delivered evidence alive after its owners release it.
const BLOCK_IDENTITIES = new WeakMap<DocumentBlock, number>();
let nextBlockIdentity = 0;

export function DocumentBlockBody(props: DocumentBlockBodyProps) {
  let identity = BLOCK_IDENTITIES.get(props.block);
  if (identity === undefined) {
    identity = ++nextBlockIdentity;
    BLOCK_IDENTITIES.set(props.block, identity);
  }
  const blockKey = `${props.blockKey}/${identity}`;
  return <DocumentBlockContents key={blockKey} {...props} blockKey={blockKey} />;
}

function DocumentBlockContents({
  id, title, pageId, index, block, rows, busy, actions, renderers, blockKey, targetIcon,
}: DocumentBlockBodyProps) {
  const { t, formats } = useI18n();
  const { icon, tone } = documentBlockVisual(block, targetIcon);
  switch (block.type) {
    case "keyValues":
      // A strip a Tool presents is still a strip: its tiles inside the card.
      if (block.layout === "metrics") {
        return (
          <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="facts"
            coverage={{ kind: "complete", retained: block.rows.length }} provenance={blockProvenance(block, "decoderNative")}>
            <OverviewMetricStrip
              metrics={documentMetricClaims(`${pageId}/${index}`, block, t, formats, actions.openLink).map((claim) => ({
                id: claim.id,
                icon: claim.icon,
                tone: claim.tone,
                label: claim.label,
                value: claim.value,
                detail: claim.of ?? "",
                detailContent: claim.ofContent,
                badge: claim.badge,
                action: claim.action,
              }))}
            />
          </AccountCard>
        );
      }
      if (documentBlockIsPicture(block)) {
        // The page's picture: one reading across its subject's parts, wide
        // under a slim head like every picture, listing or byte sample.
        return (
          <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="picture" wide
            coverage={{ kind: "complete", retained: block.rows.length }} provenance={blockProvenance(block, "decoderNative")}>
            <DocumentBars block={block} label={title} openLink={actions.openLink} />
          </AccountCard>
        );
      }
      if (block.layout === "flow") {
        return (
          <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="facts"
            coverage={{ kind: "complete", retained: block.rows.length }} provenance={blockProvenance(block, "decoderNative")}>
            <DocumentFlow block={block} label={title} openLink={actions.openLink} />
          </AccountCard>
        );
      }
      return (
        <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="facts"
          coverage={{ kind: "complete", retained: block.rows.length }} provenance={blockProvenance(block, "decoderNative")}>
          <AccountFacts
            label={title}
            rows={block.rows.map((row) => ({
              term: row.label,
              value: documentEvidenceValue(row.value, t, formats, actions.openLink),
              ...documentRowGlyph(row, formats),
            }))}
          />
        </AccountCard>
      );
    case "badges":
      return (
        <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="facts"
          coverage={{ kind: "complete", retained: block.items.length }} provenance={blockProvenance(block, "decoderNative")}>
          <ul className="document-badges" aria-label={title}>
            {block.items.map((item, badge) => (
              <li key={`${badge}:${item.label}`} className={`document-badge is-${item.tone}`}>{item.label}</li>
            ))}
          </ul>
        </AccountCard>
      );
    case "warnings":
      return (
        <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="facts"
          coverage={{ kind: "complete", retained: block.items.length }} provenance={blockProvenance(block, "decoderNative")}>
          <ul className="document-warnings" role="list" aria-label={title}>
            {block.items.map((warning, item) => <li key={item}>{warning}</li>)}
          </ul>
        </AccountCard>
      );
    case "code":
      return (
        <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="raw"
          coverage={{ kind: "complete", retained: 1 }} provenance={blockProvenance(block, "decoderNative")}>
          <pre className="document-code" data-language={block.language} tabIndex={0} aria-label={title}>
            <code>{block.text}</code>
          </pre>
        </AccountCard>
      );
    case "bytes":
      // A preview of what the page's Bytes page browses whole (ADR-0178).
      return (
        <DocumentBytesPreview id={id} title={title} block={block} visual={{ icon, tone }}
          provenance={blockProvenance(block, "sourceArtifact")} places={actions.bytesPlace} />
      );
    case "tree":
      return (
        <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="fields"
          coverage={{ kind: "complete", retained: countTree(block.root) }} provenance={blockProvenance(block, "decoderNative")}>
          <ul className="document-tree" role="tree" aria-label={title}>
            <DocumentTreeItem node={block.root} depth={1} openLink={actions.openLink} />
          </ul>
        </AccountCard>
      );
    case "table":
      return <DocumentTableCard id={id} title={title} block={block} index={index} busy={busy} actions={actions}
        visual={{ icon, tone }} />;
    case "treeTable":
      // A re-projected block is a new tree: its disclosure and filter start afresh.
      return <DocumentTreeTableCard key={treeTableRowsIdentity(block.rows)} id={id} title={title} block={block}
        index={index} busy={busy} actions={actions} visual={{ icon, tone }} />;
    case "rows":
      return <DocumentRowsCard id={id} title={title} block={block} index={index} rows={rows}
        actions={actions} visual={{ icon, tone }} />;
    case "custom": {
      const render = renderers[block.kind];
      // Where the picture is not drawn, the block's own fallback stands in,
      // else an explained placeholder.
      const standIn = (reason: string) => (block.fallback?.length
        ? block.fallback.map((fallback, place) => (
          <DocumentBlockBody key={place} id={`${id}-fallback-${place}`} title={documentBlockTitle(fallback, t)}
            pageId={pageId} index={place} block={fallback} rows={null} busy={busy} actions={actions}
            renderers={renderers} blockKey={`${blockKey}/fallback/${place}`} targetIcon={targetIcon} />
        ))
        : <AccountCard id={id} icon={icon} tone={tone} title={title} bodyKind="none"
          coverage={{ kind: "notImplemented", reason }} />);
      if (!render) return standIn(t("document.customUnknown", { kind: block.kind }));
      // The renderer draws its own account; the page only hands it its I/O.
      // It runs inside its own child, so a failure replaces this block only.
      return (
        <CustomBlockBoundary standIn={standIn(t("document.customFailed", { kind: block.kind }))}>
          <div className="document-custom" data-custom-kind={block.kind} data-page-id={pageId}>
            <CustomBlockPicture render={render} input={{
              payload: block.payload,
              blockKey,
              live: actions.project !== undefined,
              project: actions.project ?? NO_PROJECTION,
              rows: actions.rows ?? NO_ROWS,
              openLink: actions.openLink ?? NO_LINK,
              pointer: actions.pointer ?? DETACHED_PAGE_POINTER,
              memory: scopePresentationMemory(actions.memory ?? DETACHED_PRESENTATION_MEMORY, block.kind),
            }} />
          </div>
        </CustomBlockBoundary>
      );
    }
  }
}

// Tools use the same depth order and window sizing as a Document page.
DocumentBlockBody.accountBody = (props: unknown): AccountBodyKind => {
  const block = (props as { readonly block?: DocumentBlock } | null)?.block;
  return block === undefined ? "none" : documentBlockBodyKind({ ...block, tool: "none" });
};

/**
 * A key-value row's icon beside its term, its detail as the term's
 * description, and its rank: the fact a reader reaches for first, or only
 * when something looks wrong.
 */
/** The producer's renderer, called during this child's own render. */
function CustomBlockPicture({ render, input }: { render: DocumentBlockRenderer; input: DocumentBlockRenderInput }) {
  return <>{render(input)}</>;
}

/**
 * A custom renderer that throws while drawing replaces only its own block,
 * with the block's fallback or an explained placeholder; the page's other
 * accounts stay. A replacement block mounts a fresh boundary. Exported for
 * tests, which render without a DOM.
 */
export class CustomBlockBoundary extends Component<{ standIn: ReactNode; children: ReactNode }, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError(): { failed: boolean } {
    return { failed: true };
  }

  render(): ReactNode {
    return this.state.failed ? this.props.standIn : this.props.children;
  }
}

function documentRowGlyph(
  row: KeyValuesBlock["rows"][number],
  formats: Formatters,
): { icon?: WorkbenchIconName; description?: string; rank?: EvidenceRank } {
  const icon = boundIcon(row.icon);
  const detail = documentDetailText(row, formats);
  return {
    ...(icon === null ? {} : { icon }),
    ...(detail === undefined ? {} : { description: detail }),
    ...(row.rank === undefined ? {} : { rank: row.rank }),
  };
}

function countTree(node: DocumentTreeNode): number {
  return 1 + (node.children ?? []).reduce((sum, child) => sum + countTree(child), 0);
}

function DocumentTreeItem({ node, depth, openLink }: {
  node: DocumentTreeNode;
  depth: number;
  openLink?: DocumentLinkOpener;
}) {
  const value = node.value;
  const children = node.children ?? [];
  return (
    <li role="treeitem" aria-level={depth} aria-expanded={children.length > 0 ? true : undefined}
      aria-selected={false} className="document-tree__item">
      <span className="document-tree__label"><DocumentIconGlyph name={node.icon} />{node.label}</span>
      {value && <span className="document-tree__value"><DocumentValueView value={value} openLink={openLink} /></span>}
      {children.length > 0 && (
        <ul role="group">
          {children.map((child, index) => (
            <DocumentTreeItem key={`${index}:${child.label}`} node={child} depth={depth + 1} openLink={openLink} />
          ))}
        </ul>
      )}
    </li>
  );
}

type TableBlock = Extract<DocumentBlock, { type: "table" }>;
type IndexedRow = { readonly index: number; readonly cells: readonly DocumentValue[] };

function DocumentTableCard({ id, title, block, index, busy, actions, visual }: {
  id: string;
  title: string;
  block: TableBlock;
  index: number;
  busy: boolean;
  actions: DocumentPageActions;
  visual: DocumentVisual<OverviewDetailTone>;
}) {
  const { t, formats } = useI18n();
  const offset = block.offset ?? 0;
  const shown = block.rows.length;
  const total = block.total ?? offset + shown;
  const items = useMemo(
    () => block.rows.map((cells, row): IndexedRow => ({ index: offset + row, cells })),
    [block.rows, offset],
  );
  const openLink = actions.openLink;
  // One reading per cell (ADR-0175): each column its own, in the order the
  // producer lists them, the row's way in first and frozen while the table
  // scrolls sideways.
  const columns = useMemo((): VirtualColumn<IndexedRow>[] => block.columns.map((column, position) => ({
    key: `${position}:${column.id}`,
    label: column.label,
    ...documentColumnTint(column),
    // As wide as what the column holds, so a wide window shows more of itself;
    // the frozen leading column starts narrower, so a narrow Pane keeps room
    // for the columns that scroll beside it.
    width: documentColumnWidth(column.label, block.rows.map((row) => row[position]), t, formats,
      position === 0 ? 240 : column.kind === "list" ? 360 : 280),
    minWidth: 72,
    maxWidth: block.tool === "physical" && position === block.columns.length - 1 ? 1600 : 480,
    grow: position === block.columns.length - 1 ? 1 : undefined,
    align: magnitudeKind(column.kind) ? "end" : undefined,
    sortValue: (row) => documentValueSortKey(row.cells[position]!),
    accessibilityLabel: column.label,
    render: (row) => <DocumentValueView value={row.cells[position]!} openLink={openLink} />,
  })), [block, formats, openLink, t]);
  const windowed = offset > 0 || total > shown;
  const coverage: AccountCoverage = windowed
    ? { kind: "window", offset, limit: Math.max(shown, 1), total }
    : { kind: "complete", retained: shown };
  const pageTable = actions.pageTable;
  // Each direction is its own operation; one the producer cannot serve is not offered.
  const more = block.more && offers(actions, block.more) ? block.more : null;
  const previous = block.previous && offers(actions, block.previous) ? block.previous : null;
  // A window whose paging is a live read waits while the Session's Query runs.
  const pagingWait = waits(actions, more) ?? waits(actions, previous);
  const pager = pageTable && (more || previous)
    ? (
      <Pager
        offset={offset}
        limit={Math.max(shown, 1)}
        total={total}
        itemCount={shown}
        previousOffset={previous ? Math.max(0, offset - Math.max(shown, 1)) : null}
        nextOffset={more ? offset + shown : null}
        disabled={busy || pagingWait !== null}
        subject={title}
        compact
        onPageChange={(target) => pageTable(index, target < offset ? "previous" : "more")}
      />
    )
    : undefined;
  return (
    <AccountCard id={id} icon={visual.icon} tone={visual.tone} title={title} bodyKind="collection"
      coverage={coverage} provenance={blockProvenance(block, "decoderNative")} actions={pager} wide>
      {/* The collection is the body's own child, busy included: the card's
        * narrow-pane and status-strip rules find it there, and a wrapper made
        * the body a scroller that hid a one-row table under its header. */}
      {shown > 0 ? (
        <AccountCollection
          ariaLabel={title}
          page={{ offset, limit: shown, total, items }}
          columns={columns}
          rowKey={(row) => row.index}
          emptyLabel={t("document.tableEmpty")}
          busy={busy}
          frozenColumns={1}
        />
      ) : <p className="document-state" role="status">{t("document.tableEmpty")}</p>}
    </AccountCard>
  );
}

/** A value set against the end edge so magnitudes compare down a column. */
function magnitudeKind(kind: DocumentTableColumn["kind"]): boolean {
  return kind === "number" || kind === "bytes" || kind === "duration" || kind === "compressionRatio";
}

type RowsBlock = Extract<DocumentBlock, { type: "rows" }>;

/** The columns a rows read will carry, stated before anything is read. */
function RowsHint({ block }: { block: RowsBlock }): ReactNode {
  const { t, formats } = useI18n();
  const hint = block.columnsHint ?? [];
  return (
    <>
      <p>
        {hint.length > 0
          ? t("document.rowsHint", { count: formats.number(hint.length) })
          : t("document.rowsNotRead")}
      </p>
      {hint.length > 0 && (
        <ul className="document-rows__hint" aria-label={t("document.rowsHintAria")}>
          {hint.slice(0, 24).map((column) => <li key={column.id}>{column.label}</li>)}
          {hint.length > 24 && <li>{t("document.rowsHintMore", { count: formats.number(hint.length - 24) })}</li>}
        </ul>
      )}
    </>
  );
}

function DocumentRowsCard({ id, title, block, index, rows, actions, visual }: {
  id: string;
  title: string;
  block: RowsBlock;
  index: number;
  rows: DocumentRowsState | null;
  actions: DocumentPageActions;
  visual: DocumentVisual<OverviewDetailTone>;
}) {
  const { t } = useI18n();
  const data = rows?.data ?? null;
  const read = offers(actions, block.operation) ? actions.loadRows : undefined;
  const refused = refuses(actions, block.operation);
  const load = (offset: number) => read?.(index, offset);
  // Every rows read is a live read: it waits while the Session's Query runs.
  const wait = waits(actions, block.operation);
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  // A refused read is not a failure of the source, and once the Query ends
  // the window is simply not read (or as last delivered).
  const refusal = rows?.refusal !== undefined && waitCopy !== null ? rows.refusal : null;
  const failure = rows?.refusal === undefined ? rows?.error ?? null : null;
  const waiting = waitCopy === null ? null : (
    <p className="document-state__wait">{t(refusal !== null ? "document.readRefused" : waitCopy.full)}</p>
  );
  let coverage: AccountCoverage;
  let body: ReactNode;
  if (data !== null) {
    const shown = data.table.numRows;
    const known = data.total ?? data.offset + shown;
    // An unknown population is at least one row longer than a full window.
    const reachable = data.total ?? (shown >= data.limit ? known + 1 : known);
    coverage = shown === 0 && known === 0
      ? { kind: "complete", retained: 0 }
      : { kind: "window", offset: data.offset, limit: data.limit, total: known };
    body = (
      <div className="document-rows" aria-busy={rows?.loading ? true : undefined}>
        <DocumentRowsGrid
          window={data}
          openLink={actions.openLink}
          ariaLabel={title}
          height={Math.min(Math.max(shown, 3), 12) * 32 + 34}
          windowControls={read && (
            <Pager
              offset={data.offset}
              limit={data.limit}
              total={reachable}
              totalIsExact={data.total !== null}
              itemCount={shown}
              disabled={rows?.loading === true || waitCopy !== null}
              subject={t("document.rowsSubject")}
              onPageChange={load}
            />
          )}
        />
        {failure && <div className="document-state is-failed" role="alert">
          <p className="document-state__evidence">{failureHeadline(failure, t)}</p>
          <FailureDetails failure={failure} />
        </div>}
        {waiting}
        <DocumentRowsNotes window={data} />
      </div>
    );
  } else if (rows?.loading) {
    coverage = { kind: "pending" };
    body = (
      <div className="document-state" role="status" aria-busy="true">
        <Spinner /> <span>{t("document.rowsLoading")}</span>
      </div>
    );
  } else {
    coverage = failure
      ? { kind: "unavailable", reason: t("document.rowsFailed") }
      : refused
        ? { kind: "unavailable", reason: t("document.readUnavailableShort") }
        : waitCopy !== null
          ? { kind: "onDemand", reason: t(waitCopy.short) }
          : { kind: "onDemand", reason: t("document.rowsOnDemand") };
    body = (
      <div className={failure ? "document-state is-failed" : "document-state"}
        role={failure ? "alert" : "status"}>
        {failure && <>
          <p className="document-state__evidence">{failureHeadline(failure, t)}</p>
          <FailureDetails failure={failure} />
        </>}
        <RowsHint block={block} />
        {refused && <p>{t("document.readUnavailable")}</p>}
        {waiting}
        {read && (
          failure
            ? (
              <AccountAction kind="retry" label={t("document.retry")} onInvoke={() => load(0)}
                disabled={waitCopy !== null} title={waitCopy === null ? undefined : t(waitCopy.full)} />
            )
            : (
              <button type="button" className="document-action is-read" onClick={() => load(0)}
                disabled={waitCopy !== null} title={waitCopy === null ? undefined : t(waitCopy.full)}>
                <WorkbenchIcon name="preview" />
                <span className="document-action__label">{t("document.rowsRead")}</span>
              </button>
            )
        )}
      </div>
    );
  }
  return (
    <AccountCard id={id} icon={visual.icon} tone={visual.tone} title={title} bodyKind="collection"
      coverage={coverage} provenance={blockProvenance(block, "observedRead")} wide>
      {body}
    </AccountCard>
  );
}
