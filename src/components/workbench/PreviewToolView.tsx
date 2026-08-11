import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import { parquetPreviewScopeForRoute } from "../../workbench/previewScope";
import { ParquetPageDecodedEntriesView } from "../parquet/ParquetDetailInspector";
import { ParquetInlinePreview } from "../parquet/ParquetPageViews";
import { DataActionButton } from "../primitives/DataActionButton";
import { Spinner } from "../primitives/Spinner";
import { useWorkbenchLayout } from "../WorkbenchProjectionContext";
import {
  ActivePageDetailContextRail,
  ActivePreviewContextRail,
} from "./ActiveDataContextRail";
import {
  projectActivePageDetailContext,
  projectActivePreviewContext,
} from "./activeTabTools";
import { DataToolFrame } from "./DataToolFrame";

type PreviewToolMode = "data" | "physical";

/**
 * File-Tab-only projection of its bounded Preview window and, on a physical
 * Page Route, the separately owned Page Detail positions. It never resolves a
 * Session's Latest successful Run or merges the two evidence lifecycles.
 */
export function PreviewToolView() {
  const { t } = useI18n();
  const { paneMap, activePaneId } = useWorkbenchLayout();
  const session = paneMap.get(activePaneId)?.activeSession ?? null;
  const context = projectActivePreviewContext(session);
  const pageDetailContext = projectActivePageDetailContext(session);
  const previewScope = session?.tab.kind === "file"
    ? parquetPreviewScopeForRoute(session.route)
    : null;
  const [preferredMode, setPreferredMode] = useState<PreviewToolMode>("data");
  const dataTabRef = useRef<HTMLButtonElement>(null);
  const physicalTabRef = useRef<HTMLButtonElement>(null);
  const previewScopeKey = context?.preview.scopeKey ?? null;
  const pageDetailKey = pageDetailContext
    ? `${pageDetailContext.subjectKey}:${pageDetailContext.page.rowGroup}:${pageDetailContext.page.column}:${pageDetailContext.page.ordinal}`
    : null;
  const hasPreview = context !== null;
  useEffect(() => {
    setPreferredMode(hasPreview ? "data" : "physical");
  }, [hasPreview, pageDetailKey, previewScopeKey]);

  if (session?.tab.kind !== "file") {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t("preview.toolEmptyTitle")}</strong>
        <p>{t("preview.toolEmptyMessage")}</p>
      </div>
    );
  }

  const previewBusy = session.ui.busy === "preview";
  const previewAction = previewScope
    ? {
        busy: previewBusy,
        disabled: session.ui.busy !== null && !previewBusy,
        onInvoke: () => void session.actions.loadPreview(previewScope, 0),
      }
    : null;

  if (!context && !pageDetailContext) {
    return (
      <div className="data-tool-view is-empty" aria-label={t("preview.toolAriaLabel")}>
        <strong>{t(previewAction
          ? "preview.toolReadyTitle"
          : "preview.toolEmptyTitle")}</strong>
        <p>{t(previewAction
          ? "preview.toolReadyMessage"
          : "preview.toolEmptyMessage")}</p>
        {previewAction && (
          <DataActionButton
            kind="preview"
            busy={previewAction.busy}
            disabled={previewAction.disabled}
            onInvoke={previewAction.onInvoke}
          />
        )}
      </div>
    );
  }

  const mode: PreviewToolMode = preferredMode === "physical" && pageDetailContext
    ? "physical"
    : context
      ? "data"
      : "physical";
  const hasModeTabs = Boolean(context && pageDetailContext);
  const physicalPreviewAction = context ? null : previewAction;
  const selectMode = (next: PreviewToolMode, focus = false) => {
    setPreferredMode(next);
    if (focus) {
      (next === "data" ? dataTabRef : physicalTabRef).current?.focus();
    }
  };
  const handleModeKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    let next: PreviewToolMode | null = null;
    if (event.key === "ArrowLeft" || event.key === "Home") next = "data";
    if (event.key === "ArrowRight" || event.key === "End") next = "physical";
    if (!next) return;
    event.preventDefault();
    selectMode(next, true);
  };

  return (
    <div className="data-tool-view is-preview" aria-label={t("preview.toolAriaLabel")}>
      <DataToolFrame
        resizeLabel={t("dataTool.resizeContext")}
        rail={mode === "data" && context
          ? (
              <ActivePreviewContextRail
                context={context}
                onPageChange={(offset) => void session.actions.loadPreview(
                  context.preview.scope,
                  offset,
                )}
                onDismiss={session.actions.dismissPreview}
              />
            )
          : pageDetailContext
            ? (
                <ActivePageDetailContextRail
                  context={pageDetailContext}
                  previewAction={physicalPreviewAction ?? undefined}
                />
              )
            : null}
      >
        <div className="preview-tool-surface">
          {hasModeTabs && (
            <div
              className="preview-tool-surface__tabs"
              role="tablist"
              aria-label={t("preview.modesAriaLabel")}
            >
              <button
                ref={dataTabRef}
                id="preview-tool-data-tab"
                type="button"
                role="tab"
                aria-selected={mode === "data"}
                aria-controls="preview-tool-mode-panel"
                tabIndex={mode === "data" ? 0 : -1}
                onClick={() => selectMode("data")}
                onKeyDown={handleModeKeyDown}
              >
                {t("preview.dataRowsTab")}
              </button>
              <button
                ref={physicalTabRef}
                id="preview-tool-physical-tab"
                type="button"
                role="tab"
                aria-selected={mode === "physical"}
                aria-controls="preview-tool-mode-panel"
                tabIndex={mode === "physical" ? 0 : -1}
                onClick={() => selectMode("physical")}
                onKeyDown={handleModeKeyDown}
              >
                {t("preview.physicalEntriesTab")}
              </button>
            </div>
          )}
          <div
            id={hasModeTabs ? "preview-tool-mode-panel" : undefined}
            className="data-tool-view__grid data-tool-view__grid--preview"
            role={hasModeTabs ? "tabpanel" : undefined}
            aria-labelledby={hasModeTabs
              ? mode === "data"
                ? "preview-tool-data-tab"
                : "preview-tool-physical-tab"
              : undefined}
          >
            {mode === "data" && context
              ? (
                  <ParquetInlinePreview
                    state={context.preview}
                    actions={session.actions}
                    height="fill"
                    showRowGroupColumn={context.showRowGroupColumn}
                  />
                )
              : pageDetailContext
                ? <PageDetailToolContent context={pageDetailContext} />
                : null}
          </div>
        </div>
      </DataToolFrame>
    </div>
  );
}

function PageDetailToolContent({
  context,
}: {
  context: NonNullable<ReturnType<typeof projectActivePageDetailContext>>;
}) {
  const { t } = useI18n();
  const state = context.detailState;
  if (state.loading) {
    return (
      <div className="preview-tool-surface__state" role="status">
        <Spinner />
        <span>{t("pages.detailLoading")}</span>
      </div>
    );
  }
  if (state.error) {
    return (
      <div className="preview-tool-surface__state is-error" role="alert">
        <strong>{t("pages.detailFailed")}</strong>
        <span>{state.error}</span>
      </div>
    );
  }
  return state.data
    ? <ParquetPageDecodedEntriesView detail={state.data} height="fill" />
    : null;
}
