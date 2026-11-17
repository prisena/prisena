import { useEffect, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import { FailureDetails, failureHeadline } from "./FailureDetails";
import { pageWindow } from "../../shared/paging";
import { sameOperation } from "../../workbench/documentState";
import { useFormatCapabilities } from "../../formats/frontend";
import type { DocumentPreviewSlot, InspectionSessionBinding } from "../../types";
import {
  documentOperationReadable,
  documentReadRunsUnasked,
  documentReadWait,
  documentSessionCanRead,
  useDocumentProducer,
} from "../document/DocumentFileView";
import { DocumentRowsGrid, documentRowsNotes } from "../document/DocumentRowsGrid";
import { MarkedWords } from "../document/documentMarks";
import { DocumentLink, documentReadRefusalCopy, type DocumentLinkOpener } from "../document/documentValues";
import { ContextRail, type ContextRailFact } from "../primitives/ContextRail";
import { MiddleCutText } from "../primitives/PathText";
import type { EvidenceValue } from "../primitives/structureEvidence";
import { storageMarkFor } from "../primitives/storageMarkAdapter";
import { Tag } from "../primitives/Tag";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { Pager } from "../table/Pager";
import { useWorkbenchLayout } from "./WorkbenchProjectionContext";
import { projectActiveTabTools, type ActivePreviewContext } from "./activeTabTools";
import {
  FileDataToolFrame,
  useFileDataToolPresentation,
} from "./FileDataToolPresentation";
import { WorkbenchLoadingState } from "./WorkbenchLoadingState";
import { ToolPage } from "./ToolPage";

/**
 * The File Tab's one replace-in-place Preview window (ADR-0040): the rows of
 * the active page's `preview` block, or of a `rows` link it followed. While
 * the reader sees the Tool it reads the page's rows on its own when the
 * Session reads a local source, and on its Read when it reads a remote one
 * (ADR-0179); never while the Session's own Query holds its Worker lane: the
 * Tool then says the read waits, and a read refused meanwhile says it was
 * refused. The window's per-row annotations are its metadata columns; its
 * notes and bounds are its rail.
 */
export function PreviewToolView({ shown }: {
  /** The reader sees the Tool: its region is open and the Tool is its selected or expanded View. */
  shown: boolean;
}) {
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const capabilities = useFormatCapabilities();
  const tools = projectActiveTabTools(session, capabilities);
  const context = tools.activeTabKind === "file" ? tools.preview : null;
  if (!session || session.tab.kind !== "file" || !context) {
    return (
      <div className="data-tool-view" role="region" aria-label={t("preview.toolAriaLabel")}>
        <ToolPage icon="preview" title={t("preview.title")}>
          <div className="tool-page__empty">
            <p>{t("preview.toolEmptyTitle")}</p>
          </div>
        </ToolPage>
      </div>
    );
  }
  if (context.slot === null) return <PreviewReady session={session} context={context} shown={shown} />;
  return <PreviewWindow session={session} context={context} slot={context.slot} shown={shown} />;
}

/**
 * Asks the Session I/O for the read the Tool owes its page while the reader
 * sees it (ADR-0179); the I/O decides, as it does every read. The ask waits
 * one task: the Workbench's leases open in its owner's effect, which runs
 * after this one when the Workbench mounts with a page already shown.
 */
function useOwedPreviewRead(session: InspectionSessionBinding, context: ActivePreviewContext, owed: boolean) {
  const { ensurePreview } = session.actions;
  const { tabId, pageId } = context;
  useEffect(() => {
    if (!owed) return;
    const ask = window.setTimeout(() => void ensurePreview(), 0);
    return () => window.clearTimeout(ask);
  }, [ensurePreview, owed, pageId, tabId]);
}

/**
 * The Tool as it starts reading its page's rows: drawn as the window it is
 * about to hold is while that reads, so nothing moves when the read starts.
 */
function PreviewReading({ context, scope }: {
  context: ActivePreviewContext;
  /** What the rows are: the page's rows block names them. */
  scope: string;
}) {
  const { t } = useI18n();
  return (
    <div className="data-tool-view is-preview" role="region" aria-label={t("preview.toolAriaLabel")}>
      <FileDataToolFrame
        view="preview"
        kind={t("preview.title")}
        title={context.subjectName}
        rail={<ContextRail ariaLabel={t("preview.context")} facts={[
          { label: t("preview.scope"), value: { kind: "text", value: scope } },
          { label: t("preview.window"), value: { kind: "text", value: t("preview.loading") } },
        ]} />}
      >
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          <WorkbenchLoadingState className="is-preview" title={t("preview.title")} message={t("preview.loading")} />
        </div>
      </FileDataToolFrame>
    </div>
  );
}

/**
 * Nothing read into the Tool for this page yet. On a local source the Tool
 * reads the page's rows as soon as the reader sees it, or once the Session's
 * Query ends; on a remote one it offers the read.
 */
function PreviewReady({ session, context, shown }: {
  session: InspectionSessionBinding;
  context: ActivePreviewContext;
  shown: boolean;
}) {
  const { t } = useI18n();
  const { capabilities, module } = useDocumentProducer(session);
  const readable = documentSessionCanRead(session);
  const busy = session.ui.busy === "preview";
  // A read the producer cannot serve now is explained, not offered.
  const offered = context.blocks.filter(({ block }) => (
    block.type === "rows" && documentOperationReadable(session, capabilities, module, block.operation)
  ));
  // Every Preview read is a live read; it waits while the Session's Query runs.
  const wait = offered.reduce<ReturnType<typeof documentReadWait>>((found, { block }) => (
    found ?? (block.type === "rows" ? documentReadWait(session, capabilities, block.operation) : null)
  ), null);
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  // A page holds at most one `preview` block.
  const own = offered[0]?.block;
  const unasked = own?.type === "rows" && documentReadRunsUnasked(session, capabilities, own.operation);
  const owed = unasked && waitCopy === null;
  useOwedPreviewRead(session, context, shown && owed);
  if (context.blocks.length === 0) {
    return (
      <div className="data-tool-view" role="region" aria-label={t("preview.toolAriaLabel")}>
        <ToolPage icon="preview" kind={t("preview.title")} title={context.subjectName}>
          <div className="tool-page__empty">
            <p>{t("preview.toolNothing")}</p>
          </div>
        </ToolPage>
      </div>
    );
  }
  if (owed) return <PreviewReading context={context} scope={own.title ?? context.pageTitle} />;
  return (
    <div className="data-tool-view" role="region" aria-label={t("preview.toolAriaLabel")}>
      {/* The read's own words say what it reads (ADR-0175): the page offers
        * its reads and nothing that explains them. */}
      <ToolPage icon="preview" kind={t("preview.title")} title={context.subjectName}>
        <div className="tool-page__empty">
          {readable && offered.length < context.blocks.length && <p>{t("document.readUnavailable")}</p>}
          {waitCopy !== null && <p role="status">{t(waitCopy.full)}</p>}
          {offered.length > 0 && !unasked && (
            <div className="data-tool-view__actions">
              {offered.map(({ index, block }) => (
                <button
                  key={index}
                  type="button"
                  className="document-action"
                  disabled={busy || waitCopy !== null}
                  title={waitCopy === null ? undefined : t(waitCopy.full)}
                  onClick={() => void session.actions.readPreview(context.pageId, { kind: "block", blockIndex: index }, 0)}
                >
                  <WorkbenchIcon name="preview" />
                  {t("preview.readBlock", {
                    title: block.type === "rows" && block.title ? block.title : context.pageTitle,
                  })}
                </button>
              ))}
            </div>
          )}
        </div>
      </ToolPage>
    </div>
  );
}

function PreviewWindow({ session, context, slot, shown }: {
  session: InspectionSessionBinding;
  context: ActivePreviewContext;
  slot: DocumentPreviewSlot;
  shown: boolean;
}) {
  const { t } = useI18n();
  const { metadataColumnsVisible, metadataVisible } = useFileDataToolPresentation();
  const { capabilities, module } = useDocumentProducer(session);
  const source = slot.operation;
  const readable = documentOperationReadable(session, capabilities, module, source);
  const wait = documentReadWait(session, capabilities, source);
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  // A refused read is not a failure of the source; once the Query ends the
  // window is simply not read. On a local source a window refused before any
  // row arrived is read again on its own (ADR-0179); elsewhere reading it
  // again is offered.
  const refused = slot.rows.refusal !== undefined;
  const rereads = refused && slot.rows.data === null && !slot.rows.loading
    && documentReadRunsUnasked(session, capabilities, source);
  const owed = rereads && readable && waitCopy === null;
  useOwedPreviewRead(session, context, shown && owed);
  // The window reads the same operation again at another offset.
  const page = (offset: number) => {
    const block = context.blocks.find(({ block: candidate }) => (
      candidate.type === "rows" && sameOperation(candidate.operation, source)
    ));
    void session.actions.readPreview(
      context.pageId,
      block ? { kind: "block", blockIndex: block.index } : { kind: "link", operation: source, title: slot.title },
      offset,
    );
  };
  const data = slot.rows.data;
  const pager = data && readable
    ? <PreviewPager slot={slot} onPageChange={page} waiting={waitCopy !== null} />
    : undefined;
  const waiting = waitCopy === null ? null : (
    <p className="preview-tool-surface__wait" role="status">
      {t(refused ? "document.readRefused" : waitCopy.full)}
    </p>
  );
  return (
    <div className="data-tool-view is-preview" role="region" aria-label={t("preview.toolAriaLabel")}>
      {/* The page whose window this is names the Tool page, whichever read
        * opened it; the window's own title heads its scope in the rail. */}
      <FileDataToolFrame
        view="preview"
        kind={t("preview.title")}
        title={context.subjectName}
        rail={<PreviewContextRail context={context} slot={slot} pager={pager}
          openLink={(target, label) => session.actions.openDocumentLink(context.pageId, target, label)} />}
      >
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          {data ? (
            <div className={waiting === null ? "preview-tool-surface" : "preview-tool-surface is-waiting"}>
              {waiting}
              <DocumentRowsGrid
                window={data}
                performanceKind="preview"
                openLink={(target, label) => session.actions.openDocumentLink(context.pageId, target, label)}
                ariaLabel={slot.title}
                height="fill"
                showAnnotations={metadataColumnsVisible}
                // The rail states this window and carries its Pager. Hidden, it
                // takes both away — so the grid states its own, and only then.
                windowControls={metadataVisible ? undefined : pager}
              />
            </div>
          ) : slot.rows.loading || owed ? (
            <WorkbenchLoadingState
              className="is-preview"
              title={t("preview.title")}
              message={t("preview.loading")}
            />
          ) : refused ? (
            <div className="preview-tool-surface__state" role="status">
              <strong>{t("preview.title")}</strong>
              {waitCopy !== null && <span>{t(rereads ? waitCopy.full : "document.readRefused")}</span>}
              {readable && !rereads && (
                <button type="button" className="document-action" onClick={() => page(slot.rows.offset)}
                  disabled={waitCopy !== null} title={waitCopy === null ? undefined : t(waitCopy.full)}>
                  <WorkbenchIcon name="preview" />
                  {t("document.previewReadAgain")}
                </button>
              )}
            </div>
          ) : (
            <div className="preview-tool-surface__state is-error" role="alert">
              <strong>{t("preview.failed")}</strong>
              {slot.rows.error && <>
                <span>{failureHeadline(slot.rows.error, t)}</span>
                <FailureDetails failure={slot.rows.error} />
              </>}
              {waiting}
              {readable && (
                <button type="button" className="document-action" onClick={() => page(slot.rows.offset)}
                  disabled={waitCopy !== null} title={waitCopy === null ? undefined : t(waitCopy.full)}>
                  <WorkbenchIcon name="refresh" />
                  {t("document.retry")}
                </button>
              )}
            </div>
          )}
        </div>
      </FileDataToolFrame>
    </div>
  );
}

/** The window's Pager: steps through the same read at another offset. */
export function PreviewPager({ slot, onPageChange, waiting = false }: {
  slot: DocumentPreviewSlot;
  onPageChange(offset: number): void;
  /** The read waits for the Session's running Query. */
  waiting?: boolean;
}) {
  const { t } = useI18n();
  const data = slot.rows.data;
  if (!data) return null;
  const shown = data.table.numRows;
  const known = data.total ?? data.offset + shown;
  const reachable = data.total ?? (shown >= data.limit ? known + 1 : known);
  return (
    <Pager
      offset={data.offset}
      limit={data.limit}
      total={reachable}
      totalIsExact={data.total !== null}
      itemCount={shown}
      disabled={slot.rows.loading || waiting}
      subject={t("preview.title")}
      compact
      onPageChange={onPageChange}
    />
  );
}

/** The window's rail: what it reads, its bounds and notes, its navigation. */
export function PreviewContextRail({ context, slot, pager, openLink }: {
  context: ActivePreviewContext;
  slot: DocumentPreviewSlot;
  pager: ReactNode;
  /** Opens a page the window's rows name, such as one of its Row Groups. */
  openLink?: DocumentLinkOpener;
}) {
  const { t, formats } = useI18n();
  const data = slot.rows.data;
  // A one-column window is one column's values: it names the column and its
  // type, after the type's Data Type family mark.
  const column = data?.columns.length === 1 ? data.columns[0]! : null;
  // The Session's Revision is the Properties Tool's, and a window the Pager
  // states needs no Window fact; the rail states what only it can (ADR-0175).
  const pagerShown = data !== null && pager !== undefined && pager !== null;
  const facts: ContextRailFact[] = [
    { label: t("preview.scope"), value: previewScopeValue(context, slot) },
    ...(pagerShown ? [] : [
      { label: t("preview.window"), value: { kind: "text" as const, value: windowLabel(slot, t, formats.number) } },
    ]),
    ...(data ? [
      {
        label: t("preview.columns"),
        value: {
          kind: "text" as const,
          value: t("preview.columnCapture", {
            captured: formats.number(data.capturedColumns),
            total: formats.number(data.totalColumns),
          }),
        },
      },
      // The pages the window's rows fall in, each a way in, by the annotation
      // that names them (a window's Row Groups).
      ...data.annotations.flatMap((annotation) => (annotation.targets ?? []).length === 0 ? [] : [{
        label: t("preview.inWindow", { label: annotation.label }),
        value: {
          kind: "rendered" as const,
          label: (annotation.targets ?? []).map((target) => target.page.title).join(", "),
          content: (
            <span className="preview-window-targets">
              {(annotation.targets ?? []).map((target) => (
                <DocumentLink key={target.value} label={target.page.title}
                  target={{ kind: "deferredPage", page: target.page }} icon={annotation.icon} openLink={openLink} />
              ))}
            </span>
          ),
        },
      }]),
      // A bound the capture reached is a state, not a note.
      ...(data.byteLimited ? [{
        label: t("preview.capture"),
        value: { kind: "status" as const, label: t("preview.byteLimited"), tone: "warning" as const },
      }] : []),
      ...(column ? [
        { label: t("preview.column"), value: { kind: "code" as const, value: column.name } },
        {
          label: t("preview.dataType"),
          value: {
            kind: "rendered" as const,
            label: column.type,
            content: (
              <span className="preview-data-type">
                <WorkbenchIcon name="columnChunk" />
                <MarkedWords text={column.type} mark={storageMarkFor("data-type", column.typeFamily)} />
              </span>
            ),
          },
        },
      ] : []),
      ...notesFact(documentRowsNotes(data, t, formats.number, { withWarnings: false, withByteLimit: false }), t("preview.notes")),
      ...warningsFact(data.warnings, t("preview.warningsLabel"), t("preview.warnings", { count: formats.number(data.warnings.length) })),
    ] : []),
  ];
  return (
    <ContextRail
      ariaLabel={t("preview.context")}
      facts={facts}
      navigation={data ? (
        <div className="data-tool-view__context-navigation">
          <Tag tone={data.evidenceOrigin === "native" ? "neutral" : "warning"}>
            {t(data.evidenceOrigin === "native" ? "preview.nativeEvidence" : "preview.browserMock")}
          </Tag>
          {pager}
        </div>
      ) : undefined}
    />
  );
}

/**
 * What a window's rows are. A read of the page's own rows block — or of the
 * same rows through the page's subject bar — is named by that block, which
 * says what its rows are ("Logical rows of this Row Group"). A read through
 * a link to another subject, such as a Page's rows from its Column Chunk's
 * listing, names that subject by the window's scope trail, cut in its middle
 * so its last level stays read (ADR-0175).
 */
function previewScopeValue(context: ActivePreviewContext, slot: DocumentPreviewSlot): EvidenceValue {
  const own = context.blocks.find(({ block }) => (
    block.type === "rows" && sameOperation(block.operation, slot.operation)
  ));
  if (own?.block.type === "rows") return { kind: "text", value: own.block.title ?? context.pageTitle };
  const labels = (slot.rows.data?.scope ?? []).map((segment) => segment.label);
  const last = labels.at(-1);
  if (last === undefined) return { kind: "text", value: slot.title };
  const trail = labels.join(" / ");
  return {
    kind: "rendered",
    label: trail,
    content: <MiddleCutText head={labels.slice(0, -1).join(" / ")} tail={labels.length > 1 ? ` / ${last}` : last} title={trail} />,
  };
}

function windowLabel(
  slot: DocumentPreviewSlot,
  t: ReturnType<typeof useI18n>["t"],
  formatNumber: (value: number) => string,
): string {
  const data = slot.rows.data;
  if (!data) {
    if (slot.rows.loading) return t("preview.loading");
    // A refused read read nothing; it did not fail.
    return t(slot.rows.refusal !== undefined ? "document.rowsOnDemand" : "preview.failed");
  }
  const window = pageWindow({
    offset: data.offset,
    limit: data.limit,
    total: data.total ?? data.offset + data.table.numRows,
    itemCount: data.table.numRows,
  });
  if (window.isEmpty) return t("preview.windowEmpty");
  return t(data.total === null ? "preview.windowOpen" : "preview.windowOf", {
    first: formatNumber(window.first),
    last: formatNumber(window.last),
    total: formatNumber(data.total ?? 0),
  });
}

/**
 * The window's caveats as one fact: a warning-toned disclosure, closed until
 * the reader asks, apart from the notes that only describe the rows.
 */
function warningsFact(warnings: readonly string[], label: string, summary: string): ContextRailFact[] {
  if (warnings.length === 0) return [];
  return [{
    label,
    value: {
      kind: "rendered",
      label: warnings.join(" · "),
      content: (
        <details className="evidence-warnings">
          <summary>{summary}</summary>
          <ul>
            {warnings.map((warning, index) => <li key={index}>{warning}</li>)}
          </ul>
        </details>
      ),
    },
  }];
}

/** The window's notes as one fact, each note its own line. */
function notesFact(notes: readonly string[], label: string): ContextRailFact[] {
  if (notes.length === 0) return [];
  return [{
    label,
    value: {
      kind: "rendered",
      label: notes.join(" · "),
      content: (
        <ul className="document-rows__notes is-rail">
          {notes.map((note, index) => <li key={index}>{note}</li>)}
        </ul>
      ),
    },
  }];
}
