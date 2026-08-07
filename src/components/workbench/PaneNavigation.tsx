import { memo, type RefObject } from "react";
import { useI18n } from "../../i18n";
import type {
  ColumnChunkPage,
  FileRoute,
  InspectionRoute,
  InspectionSessionBinding,
  InspectionTabBinding,
  PaneId,
  ParquetFileRoute,
  ParquetPagePage,
  SchemaField,
} from "../../types";
import {
  addressedParquetPage,
  paimonRoute,
  parquetRoute,
  parquetRoutePage,
} from "../../workbench/inspectionRoute";
import { parquetPageCollectionKey } from "../../workbench/previewScope";
import { findSchemaTrace } from "../../workbench/schemaTrace";
import { parquetPageKindLabel } from "../parquet/ParquetDetailInspector";
import {
  DropdownMenu,
  DropdownMenuItem,
} from "../overlays/DropdownMenu";
import { SortableWorkspaceTab } from "../WorkspaceTabDnd";
import {
  useWorkbenchActions,
  useWorkbenchPane,
} from "../WorkbenchProjectionContext";

export const PaneNavigation = memo(function PaneNavigation({
  outlineId,
  outlineOpen,
  outlineToggleRef,
  onToggleOutline,
  onNavigate,
}: {
  outlineId: string;
  outlineOpen: boolean;
  outlineToggleRef: RefObject<HTMLButtonElement | null>;
  onToggleOutline(): void;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const {
    pane,
    paneCount,
    paneIndex,
    opening,
    runningSessionId,
    otherPaneId,
  } = useWorkbenchPane();
  const workspaceActions = useWorkbenchActions();
  const session = pane.activeSession;

  return (
    <div className="pane-managed-navigation">
      <div className="pane-tab-bar">
        <div
          className="pane-local-tabs"
          role="tablist"
          aria-label={t("workspace.columnTabsAria", { column: paneIndex + 1 })}
        >
          {pane.tabs.map((tab, index) => (
            <WorkbenchTab
              key={tab.tabId}
              tab={tab}
              tabs={pane.tabs}
              index={index}
              active={tab.tabId === pane.activeTabId}
              closeDisabled={opening || tab.closing || tab.sessionId === runningSessionId}
              paneId={pane.id}
              onActivate={() => workspaceActions.activateTab(pane.id, tab.tabId)}
              onMove={(targetIndex) => (
                workspaceActions.moveTab(tab.tabId, pane.id, targetIndex)
              )}
              onActivateTab={(tabId) => workspaceActions.activateTab(pane.id, tabId)}
              onClose={() => void workspaceActions.closeTab(tab.tabId)}
            />
          ))}
        </div>
        {session && (
          <div className="pane-tab-bar__actions">
            {pane.tabs.length > 1 && (
              <DropdownMenu
                label={t("workspace.allTabsAria", { column: paneIndex + 1 })}
                contentClassName="pane-tab-overflow"
                trigger={(
                  <button
                    type="button"
                    className="pane-tab-overflow__trigger"
                    aria-label={t("workspace.allTabs")}
                    title={t("workspace.allTabs")}
                  >
                    ⋯
                  </button>
                )}
              >
                {pane.tabs.map((tab) => {
                  const title = workbenchTabTitle(tab, t);
                  const active = tab.tabId === pane.activeTabId;
                  return (
                    <DropdownMenuItem
                      key={tab.tabId}
                      className={`pane-tab-overflow__item${active ? " is-active" : ""}`}
                      onSelect={() => workspaceActions.activateTab(pane.id, tab.tabId)}
                    >
                      <span aria-hidden="true">{tabGlyph(tab)}</span>
                      <strong>{title}</strong>
                      {active && <i aria-hidden="true">✓</i>}
                    </DropdownMenuItem>
                  );
                })}
              </DropdownMenu>
            )}
            {paneCount === 1 && pane.tabs.length > 1 ? (
              <button
                type="button"
                title={t("workspace.moveToNewColumn")}
                onClick={() => workspaceActions.moveTabToNewColumn(session.tab.tabId)}
              >
                Ⅱ
              </button>
            ) : otherPaneId ? (
              <button
                type="button"
                title={t("workspace.moveToOtherColumn")}
                onClick={() => workspaceActions.moveTab(session.tab.tabId, otherPaneId)}
              >
                ⇥
              </button>
            ) : null}
          </div>
        )}
      </div>
      {session ? (
        <SessionNavigation
          session={session}
          opening={opening}
          runningSessionId={runningSessionId}
          outlineId={outlineId}
          outlineOpen={outlineOpen}
          outlineToggleRef={outlineToggleRef}
          onToggleOutline={onToggleOutline}
          onNavigate={onNavigate}
          onOpenLatest={(target) => {
            void workspaceActions.openLatestRevision(session.tab.tabId, target);
          }}
        />
      ) : <div className="pane-empty-breadcrumb" />}
    </div>
  );
});

function WorkbenchTab({
  tab,
  tabs,
  index,
  active,
  closeDisabled,
  paneId,
  onActivate,
  onMove,
  onActivateTab,
  onClose,
}: {
  tab: InspectionTabBinding;
  tabs: readonly InspectionTabBinding[];
  index: number;
  active: boolean;
  closeDisabled: boolean;
  paneId: PaneId;
  onActivate(): void;
  onMove(targetIndex: number): void;
  onActivateTab(tabId: string): void;
  onClose(): void;
}) {
  const { formats, t } = useI18n();
  const title = workbenchTabTitle(tab, t);
  const tooltip = [
    title,
    tab.sourcePath,
    `${t("workspace.targetRevision")}: ${tab.sourceRevision}`,
    `${t("overview.fileSize")}: ${formats.bytes(tab.fileSize)}`,
    `${t("workspace.modifiedAt")}: ${formats.sourceDateTime(tab.modifiedAt)}`,
    `${t("workspace.openedAt")}: ${formats.sourceDateTime(tab.openedAt)}`,
  ].join("\n");
  return (
    <SortableWorkspaceTab
      tabId={tab.tabId}
      paneId={paneId}
      index={index}
      title={title}
    >
      {({ ref, handleRef, dragging, dropTarget }) => (
        <div
          ref={ref}
          data-workspace-tab={tab.tabId}
          data-workspace-tab-pane={paneId}
          data-workspace-tab-index={index}
          data-workspace-tab-title={title}
          className={`workbench-tab ${active ? "is-active" : ""} ${dragging ? "is-dragging" : ""} ${dropTarget ? "is-drop-target" : ""}`}
        >
          <button
            ref={handleRef}
            type="button"
            role="tab"
            id={inspectionTabId(tab.tabId)}
            aria-controls={inspectionPanelId(tab.tabId)}
            aria-selected={active}
            aria-keyshortcuts="ArrowLeft ArrowRight Home End Alt+Shift+ArrowLeft Alt+Shift+ArrowRight"
            tabIndex={active ? 0 : -1}
            title={tooltip}
            onClick={onActivate}
            onKeyDown={(event) => {
              if (
                event.altKey
                && event.shiftKey
                && (event.key === "ArrowLeft" || event.key === "ArrowRight")
              ) {
                event.preventDefault();
                onMove(index + (event.key === "ArrowLeft" ? -1 : 1));
                window.requestAnimationFrame(() => {
                  document.getElementById(inspectionTabId(tab.tabId))?.focus();
                });
                return;
              }
              const nextIndex = nextWorkbenchTabIndex(event.key, index, tabs.length);
              if (nextIndex === null) return;
              event.preventDefault();
              const nextTab = tabs[nextIndex];
              onActivateTab(nextTab.tabId);
              document.getElementById(inspectionTabId(nextTab.tabId))?.focus();
            }}
          >
            <span className="workbench-tab__icon" aria-hidden="true">{tabGlyph(tab)}</span>
            <span className="workbench-tab__name">{title}</span>
            {tab.hasError && (
              <span
                className="workbench-tab__error"
                aria-label={t("workspace.tabHasError")}
                title={t("workspace.tabHasError")}
              >
                !
              </span>
            )}
            {tab.kind === "file" && tab.duplicateOrdinal > 1 && (
              <span className="workbench-tab__duplicate">#{tab.duplicateOrdinal}</span>
            )}
          </button>
          <button
            type="button"
            className="workbench-tab__close"
            aria-label={t("workspace.closeTab", { name: title })}
            disabled={closeDisabled}
            title={closeDisabled ? t("workspace.closeBusy") : undefined}
            onClick={(event) => {
              event.stopPropagation();
              onClose();
            }}
          >
            ×
          </button>
        </div>
      )}
    </SortableWorkspaceTab>
  );
}

export function nextWorkbenchTabIndex(
  key: string,
  currentIndex: number,
  tabCount: number,
): number | null {
  if (tabCount <= 0 || currentIndex < 0 || currentIndex >= tabCount) return null;
  switch (key) {
    case "ArrowLeft":
      return (currentIndex - 1 + tabCount) % tabCount;
    case "ArrowRight":
      return (currentIndex + 1) % tabCount;
    case "Home":
      return 0;
    case "End":
      return tabCount - 1;
    default:
      return null;
  }
}

type Translate = ReturnType<typeof useI18n>["t"];

export function workbenchTabTitle(
  tab: InspectionTabBinding,
  t: Translate,
): string {
  return tab.kind === "file"
    ? tab.sourceName
    : t("workspace.runTabTitle", { runId: runDisplayId(tab.runId) });
}

function runDisplayId(runId: string): string {
  return runId.replace(/^run\s*[·:#-]?\s*/i, "") || runId;
}

function tabGlyph(tab: InspectionTabBinding): string {
  return tab.kind === "file" ? "P" : "R";
}

function SessionNavigation({
  session,
  opening,
  runningSessionId,
  outlineId,
  outlineOpen,
  outlineToggleRef,
  onToggleOutline,
  onNavigate,
  onOpenLatest,
}: {
  session: InspectionSessionBinding;
  opening: boolean;
  runningSessionId: string | null;
  outlineId: string;
  outlineOpen: boolean;
  outlineToggleRef: RefObject<HTMLButtonElement | null>;
  onToggleOutline(): void;
  onNavigate(route: InspectionRoute): void;
  onOpenLatest(target: "current" | "other-column"): void;
}) {
  const { formats, t } = useI18n();
  const blocked = opening || runningSessionId !== null;
  return (
    <div className="session-navigation">
      <div className="session-route-bar">
        <button
          ref={outlineToggleRef}
          type="button"
          className="inspection-session-outline__toggle"
          aria-controls={outlineId}
          aria-expanded={outlineOpen}
          onClick={onToggleOutline}
        >
          <span aria-hidden="true">☷</span>
          <span>{t("workspace.openOutline")}</span>
        </button>
        <Breadcrumbs session={session} onNavigate={onNavigate} />
        <div className="session-root-bar__context">
          <span
            className="session-revision-badge"
            title={session.tab.sourceRevision}
          >
            {t("workspace.revisionAt", {
              time: formats.sourceTime(session.tab.modifiedAt),
            })}
          </span>
          {session.tab.kind === "file" && (
            <>
              <button
                type="button"
                disabled={blocked}
                title={t("workspace.openLatestCurrentHelp")}
                onClick={() => onOpenLatest("current")}
              >
                ↻ <span>{t("workspace.openLatest")}</span>
              </button>
              <button
                type="button"
                disabled={blocked}
                title={t("workspace.openLatestOtherHelp")}
                onClick={() => onOpenLatest("other-column")}
              >
                Ⅱ＋ <span>{t("workspace.openLatestOther")}</span>
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

interface BreadcrumbItem {
  key: string;
  label: string;
  tone:
    | "file"
    | "schema"
    | "manifest"
    | "data-file"
    | "row-group"
    | "column-chunk"
    | "page"
    | "query"
    | "run";
  route?: InspectionRoute;
}

function Breadcrumbs({
  session,
  onNavigate,
}: {
  session: InspectionSessionBinding;
  onNavigate(route: InspectionRoute): void;
}) {
  const { t } = useI18n();
  const items = breadcrumbItems(session, t);
  return (
    <nav className="structural-breadcrumbs" aria-label={t("workspace.breadcrumbAria")}>
      <ol>
        {items.map((item, index) => {
          const current = index === items.length - 1;
          return (
            <li key={item.key}>
              {index > 0 && <span aria-hidden="true">›</span>}
              {current || !item.route ? (
                <span
                  className={`is-tone-${item.tone}`}
                  aria-current={current ? "page" : undefined}
                >
                  {item.label}
                </span>
              ) : (
                <button
                  type="button"
                  className={`is-tone-${item.tone}`}
                  onClick={() => onNavigate(item.route!)}
                >
                  {item.label}
                </button>
              )}
            </li>
          );
        })}
      </ol>
    </nav>
  );
}

function breadcrumbItems(
  session: InspectionSessionBinding,
  t: Translate,
): BreadcrumbItem[] {
  const route = session.route;
  if (session.tab.kind === "run" && route.root === "run") {
    const runRoot: InspectionRoute = { root: "run", page: "summary" };
    const items: BreadcrumbItem[] = [{
      key: "run",
      label: workbenchTabTitle(session.tab, t),
      tone: "run",
      route: runRoot,
    }];
    if (route.page !== "summary") {
      const labels = {
        plans: t("nav.plans"),
        results: t("nav.results"),
        arrow: t("nav.arrow"),
      };
      items.push({ key: route.page, label: labels[route.page], tone: "run" });
    }
    return items;
  }

  const fileRoot: InspectionRoute = {
    root: "file",
    file: session.data.targetKind === "paimonTable"
      ? paimonRoute({ page: "overview" })
      : parquetRoute({ page: "overview" }),
  };
  const items: BreadcrumbItem[] = [
    { key: "source", label: session.tab.sourceName, tone: "file", route: fileRoot },
  ];
  if (route.root === "query") {
    return [...items, {
      key: "query",
      label: t("workspace.rootQuery"),
      tone: "query",
    }];
  }
  if (route.root === "run") return items;

  if (session.data.targetKind === "paimonTable") {
    return paimonBreadcrumbItems(session, route, items, t);
  }

  const file = parquetRoutePage(route.file);
  if (!file) return items;
  if (file.page === "overview") {
    items.push({ key: "overview", label: t("nav.overview"), tone: "file" });
    return items;
  }
  if (file.page === "schema" || file.page === "schema-field") {
    return [...items, ...schemaBreadcrumbItems(
      file,
      session.data.overview?.schema ?? [],
      parquetRoute,
      t,
    )];
  }
  return [
    ...items,
    ...parquetLevelBreadcrumbItems(
      file,
      session.data.columnChunks,
      session.data.pages,
      parquetRoute,
      t,
    ),
  ];
}

/**
 * The Schema and Schema-field trail. Shared by a standalone Parquet Route and
 * a Paimon table's own Schema Route, which carries no field drill-in.
 */
function schemaBreadcrumbItems(
  file: Extract<ParquetFileRoute, { page: "schema" | "schema-field" }>,
  schema: SchemaField[],
  buildRoute: (page: ParquetFileRoute) => FileRoute,
  t: Translate,
): BreadcrumbItem[] {
  const items: BreadcrumbItem[] = [{
    key: "schema",
    label: t("nav.schema"),
    tone: "schema",
    route: { root: "file", file: buildRoute({ page: "schema" }) },
  }];
  if (file.page !== "schema-field") return items;
  const trace = findSchemaTrace(schema, file.fieldId) ?? [];
  trace.forEach((field) => items.push({
    key: `field:${field.id}`,
    label: field.name,
    tone: "schema",
    route: {
      root: "file",
      file: buildRoute({ page: "schema-field", fieldId: field.id }),
    },
  }));
  return items;
}

/**
 * The Row Groups / Row Group / Column Chunk / Page trail. Shared by a
 * standalone Parquet Route and a Paimon data file's nested Parquet levels —
 * `buildRoute` is what tells the two apart, since a nested Route must keep
 * naming the manifest and entry it drilled in from.
 */
function parquetLevelBreadcrumbItems(
  file: ParquetFileRoute,
  columnChunks: Record<number, ColumnChunkPage>,
  pages: Record<string, ParquetPagePage>,
  buildRoute: (page: ParquetFileRoute) => FileRoute,
  t: Translate,
): BreadcrumbItem[] {
  if (
    file.page !== "row-groups"
    && file.page !== "row-group"
    && file.page !== "column-chunk"
    && file.page !== "page"
  ) {
    return [];
  }
  const items: BreadcrumbItem[] = [{
    key: "row-groups",
    label: t("nav.rowGroups"),
    tone: "row-group",
    route: { root: "file", file: buildRoute({ page: "row-groups" }) },
  }];
  if (file.page === "row-groups") return items;

  items.push({
    key: `rg:${file.rowGroup}`,
    label: t("inspector.rowGroup", { rowGroup: file.rowGroup }),
    tone: "row-group",
    route: {
      root: "file",
      file: buildRoute({ page: "row-group", rowGroup: file.rowGroup }),
    },
  });
  if (file.page === "row-group") return items;

  const column = columnChunks[file.rowGroup]?.items.find(
    (item) => item.ordinal === file.column,
  );
  items.push({
    key: `column:${file.column}`,
    label: column?.path ?? t("pages.columnOrdinal", { column: file.column }),
    tone: "column-chunk",
    route: {
      root: "file",
      file: buildRoute({
        page: "column-chunk",
        rowGroup: file.rowGroup,
        column: file.column,
      }),
    },
  });
  if (file.page === "column-chunk") return items;

  const parquetPage = pages[
    parquetPageCollectionKey(file.rowGroup, file.column)
  ]?.items.find((item) => item.ordinal === file.parquetPage);
  items.push({
    key: `page:${file.parquetPage}`,
    tone: "page",
    label: parquetPage
      ? t("pages.pageBreadcrumb", {
          ordinal: file.parquetPage,
          kind: parquetPageKindLabel(parquetPage.kind, t),
        })
      : t("workspace.outlinePage", { ordinal: file.parquetPage }),
  });
  return items;
}

/**
 * The Paimon-native trail: Overview, Snapshot, Schema, Manifests, one
 * Manifest, one Data file, and — once the Route has drilled in — that file's
 * own nested Parquet trail, reusing the same helper a standalone file uses.
 */
function paimonBreadcrumbItems(
  session: InspectionSessionBinding,
  route: Extract<InspectionRoute, { root: "file" }>,
  items: BreadcrumbItem[],
  t: Translate,
): BreadcrumbItem[] {
  if (session.data.targetKind !== "paimonTable" || route.file.kind !== "paimonTable") {
    return items;
  }
  const page = route.file.page;
  const data = session.data;

  if (page.page === "overview") {
    items.push({ key: "overview", label: t("nav.overview"), tone: "file" });
    return items;
  }
  if (page.page === "snapshot") {
    items.push({ key: "snapshot", label: t("paimon.snapshotTitle"), tone: "file" });
    return items;
  }
  if (page.page === "schema") {
    items.push({ key: "schema", label: t("paimon.schemaTitle"), tone: "schema" });
    return items;
  }

  const manifestsRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "manifests" }),
  };
  items.push({
    key: "manifests",
    label: t("paimon.manifestsTitle"),
    tone: "manifest",
    route: manifestsRoute,
  });
  if (page.page === "manifests") return items;

  const manifestLabel = data.manifests?.items.find(
    (item) => item.reference === page.manifest,
  )?.fileName ?? page.manifest;
  const manifestRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ page: "manifest", manifest: page.manifest }),
  };
  items.push({
    key: `manifest:${page.manifest}`,
    label: manifestLabel,
    tone: "manifest",
    route: manifestRoute,
  });
  if (page.page === "manifest") return items;

  const entryLabel = data.manifestEntries[page.manifest]?.items.find(
    (item) => item.ordinal === page.entry,
  )?.fileName ?? t("paimon.dataFileTitle");
  const dataFileRoute: InspectionRoute = {
    root: "file",
    file: paimonRoute({ ...page, within: null }),
  };
  items.push({
    key: `entry:${page.entry}`,
    label: entryLabel,
    tone: "data-file",
    route: dataFileRoute,
  });

  const within = addressedParquetPage(route);
  if (!within || !data.nested) return items;
  return [
    ...items,
    ...parquetLevelBreadcrumbItems(
      within,
      data.nested.columnChunks,
      data.nested.pages,
      (nestedPage) => paimonRoute({ ...page, within: nestedPage }),
      t,
    ),
  ];
}

export function inspectionTabId(tabId: string): string {
  return `inspection-tab-${tabId}`;
}

export function inspectionPanelId(tabId: string): string {
  return `inspection-panel-${tabId}`;
}
