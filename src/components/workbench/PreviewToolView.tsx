import type { ReactNode } from "react";
import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import { sameOperation } from "../../workbench/documentState";
import { useFormatCapabilities } from "../../formats/frontend";
import type { DocumentPreviewSlot, InspectionSessionBinding } from "../../types";
import {
  documentOperationReadable,
  documentReadWait,
  documentSessionCanRead,
  useDocumentProducer,
} from "../document/DocumentFileView";
import { DocumentRowsGrid, DocumentScopeTrail, documentRowsNotes } from "../document/DocumentRowsGrid";
import { MarkedWords } from "../document/documentMarks";
import { documentReadRefusalCopy } from "../document/documentValues";
import { ContextRail, type ContextRailFact } from "../primitives/ContextRail";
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

/**
 * The File Tab's one replace-in-place Preview window (ADR-0040): the rows of
 * the active page's `preview` block, or of a `rows` link it followed, read
 * only on the reader's action, and never while the Session's own Query holds
 * its Worker lane: the Tool then says the read waits, and a read refused
 * meanwhile says it was refused. The window's per-row annotations are its
 * metadata columns; its notes and bounds are its rail.
 */
export function PreviewToolView() {
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const capabilities = useFormatCapabilities();
  const tools = projectActiveTabTools(session, capabilities);
  const context = tools.activeTabKind === "file" ? tools.preview : null;
  if (!session || session.tab.kind !== "file" || !context) {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t("preview.toolEmptyTitle")}</strong>
        <p>{t("preview.toolEmptyMessage")}</p>
      </div>
    );
  }
  if (context.slot === null) return <PreviewReady session={session} context={context} />;
  return <PreviewWindow session={session} context={context} slot={context.slot} />;
}

/** Nothing read into the Tool for this page yet: what it can read, and the action. */
function PreviewReady({ session, context }: {
  session: InspectionSessionBinding;
  context: ActivePreviewContext;
}) {
  const { t } = useI18n();
  const { capabilities, module } = useDocumentProducer(session);
  const readable = documentSessionCanRead(session);
  const busy = session.ui.busy === "preview";
  if (context.blocks.length === 0) {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t("preview.toolEmptyTitle")}</strong>
        <p>{t("preview.toolNothing")}</p>
      </div>
    );
  }
  // A read the producer cannot serve now is explained, not offered.
  const offered = context.blocks.filter(({ block }) => (
    block.type === "rows" && documentOperationReadable(session, capabilities, module, block.operation)
  ));
  // Every Preview read is a live read; it waits while the Session's Query runs.
  const wait = offered.reduce<ReturnType<typeof documentReadWait>>((found, { block }) => (
    found ?? (block.type === "rows" ? documentReadWait(session, capabilities, block.operation) : null)
  ), null);
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  return (
    <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
      <strong>{t("preview.toolReadyTitle")}</strong>
      <p>{t("preview.toolReadyMessage")}</p>
      {readable && offered.length < context.blocks.length && <p>{t("document.readUnavailable")}</p>}
      {waitCopy !== null && <p role="status">{t(waitCopy.full)}</p>}
      {offered.length > 0 && (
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
  );
}

function PreviewWindow({ session, context, slot }: {
  session: InspectionSessionBinding;
  context: ActivePreviewContext;
  slot: DocumentPreviewSlot;
}) {
  const { t } = useI18n();
  const { metadataColumnsVisible, metadataVisible } = useFileDataToolPresentation();
  const { capabilities, module } = useDocumentProducer(session);
  const source = slot.operation;
  const readable = documentOperationReadable(session, capabilities, module, source);
  const wait = documentReadWait(session, capabilities, source);
  const waitCopy = wait === null ? null : documentReadRefusalCopy(wait);
  // A refused read is not a failure of the source; once the Query ends the
  // window is simply not read, and reading it again is offered.
  const refused = slot.rows.refusal !== undefined;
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
    <div className="data-tool-view is-preview" aria-label={t("preview.toolAriaLabel")}>
      <FileDataToolFrame
        view="preview"
        rail={<PreviewContextRail context={context} slot={slot} pager={pager}
          onDismiss={session.actions.dismissPreview} />}
      >
        <div className="data-tool-view__grid data-tool-view__grid--preview">
          {data ? (
            <div className={waiting === null ? "preview-tool-surface" : "preview-tool-surface is-waiting"}>
              {waiting}
              <DocumentRowsGrid
                window={data}
                ariaLabel={slot.title}
                height="fill"
                showAnnotations={metadataColumnsVisible}
                // The rail states this window and carries its Pager. Hidden, it
                // takes both away — so the grid states its own, and only then.
                windowControls={metadataVisible ? undefined : pager}
              />
            </div>
          ) : slot.rows.loading ? (
            <WorkbenchLoadingState
              className="is-preview"
              title={t("preview.title")}
              message={t("preview.loading")}
            />
          ) : refused ? (
            <div className="preview-tool-surface__state" role="status">
              <strong>{t("preview.title")}</strong>
              <span>{t(waitCopy !== null ? "document.readRefused" : "preview.toolReadyMessage")}</span>
              {readable && (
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
              {slot.rows.error && <span>{slot.rows.error}</span>}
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
export function PreviewContextRail({ context, slot, pager, onDismiss }: {
  context: ActivePreviewContext;
  slot: DocumentPreviewSlot;
  pager: ReactNode;
  onDismiss(): void;
}) {
  const { t, formats } = useI18n();
  const data = slot.rows.data;
  // A one-column window is one column's values: it names the column and its
  // type, after the type's Data Type family mark.
  const column = data?.columns.length === 1 ? data.columns[0]! : null;
  const facts: ContextRailFact[] = [
    {
      label: t("preview.scope"),
      value: data
        ? {
            kind: "rendered",
            label: `${slot.title}: ${[context.sourceName, ...data.scope.map((segment) => segment.label)].join(" / ")}`,
            // The rows the reader asked for, then what they are rows of, each
            // level under its own icon.
            content: (
              <span className="preview-scope">
                <span className="preview-scope__title">{slot.title}</span>
                <DocumentScopeTrail sourceName={context.sourceName} sourceIcon="dataFile" scope={data.scope}
                  label={t("preview.scope")} />
              </span>
            ),
          }
        : { kind: "text", value: slot.title },
    },
    { label: t("preview.window"), value: { kind: "text", value: windowLabel(slot, t, formats.number) } },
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
      ...notesFact(documentRowsNotes(data, t, formats.number), t("preview.notes")),
    ] : []),
    { label: t("evidence.revision"), value: { kind: "code", value: context.sourceRevision } },
  ];
  return (
    <ContextRail
      ariaLabel={t("preview.context")}
      icon="preview"
      title={t("preview.title")}
      sourceName={context.sourceName}
      facts={facts}
      dismiss={{ label: t("preview.close"), onDismiss }}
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
