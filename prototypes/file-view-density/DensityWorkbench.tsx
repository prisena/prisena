// PROTOTYPE / THROWAWAY. The whole window on the production Tool Dock: the
// real layout reducer and projection, the real dock host (drag any tab —
// Explorer, Outline, File, Preview — to another region; resize, collapse and
// move the Panel as in the app), the real title-row layout controls and
// Status Bar. The File tool sits in the Evidence View's slot. Dock and page
// state live here, above the variant, so switching variants keeps both.
import { useCallback, useEffect, useMemo, useReducer, useRef, useState, type ReactNode } from "react";
import type { DocumentPageActions } from "../../src/components/document/DocumentRenderer";
import { AppearanceMenu } from "../../src/components/overlays/AppearanceMenu";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { ActivityBar } from "../../src/components/workbench/ActivityBar";
import { AppChrome } from "../../src/components/workbench/AppChrome";
import { StatusBar } from "../../src/components/workbench/StatusBar";
import { WorkbenchDockHost } from "../../src/components/workbench/WorkbenchDockHost";
import { WorkbenchLayoutControls } from "../../src/components/workbench/WorkbenchLayoutControls";
import { landingPageId } from "../../src/formats/frontend/documentModel";
import { parquetPageDescriptor } from "../../src/formats/frontend/parquetQuickLook";
import type { DocumentPageDescriptor } from "../../src/types";
import {
  WORKBENCH_VIEW_IDS,
  createWorkbenchLayout,
  projectWorkbenchLayout,
  transitionWorkbenchLayout,
  type WorkbenchLayoutProjection,
  type WorkbenchLayoutState,
  type WorkbenchLayoutTransition,
  type WorkbenchViewId,
} from "../../src/workbenchLayout";
import { documentPagePointer } from "../../src/workbench/documentPointer";
import { nodeOfPageId, type MockDocument } from "../file-view-layout/model";
import { FileTool } from "./FileTool";
import { PageOutline } from "./PageOutline";
import { PageView, type Density, type PageOptions } from "./PageView";
import { useEvidenceInView } from "./readout";

const AVAILABLE_VIEWS: readonly WorkbenchViewId[] = ["workspaceExplorer", "activeTabOutline", "evidence", "preview"];
const MINIMUM_VIEWPORT = { width: 576, height: 422 };

function reduceDock(state: WorkbenchLayoutState, transition: WorkbenchLayoutTransition): WorkbenchLayoutState {
  const outcome = transitionWorkbenchLayout(state, transition);
  return outcome.ok ? outcome.state : state;
}

function project(state: WorkbenchLayoutState, viewport: { width: number; height: number }): WorkbenchLayoutProjection {
  const measured = { ...viewport, activityBarVisible: true };
  const first = projectWorkbenchLayout(state, measured, AVAILABLE_VIEWS, WORKBENCH_VIEW_IDS);
  if (first.ok) return first.projection;
  const bounded = projectWorkbenchLayout(state, {
    activityBarVisible: true,
    width: Math.max(MINIMUM_VIEWPORT.width, viewport.width),
    height: Math.max(MINIMUM_VIEWPORT.height, viewport.height),
  }, AVAILABLE_VIEWS, WORKBENCH_VIEW_IDS);
  if (bounded.ok) return bounded.projection;
  const fallback = projectWorkbenchLayout(createWorkbenchLayout(), MINIMUM_VIEWPORT, AVAILABLE_VIEWS, WORKBENCH_VIEW_IDS);
  if (fallback.ok) return fallback.projection;
  throw new Error("The default Workbench Layout could not be projected");
}

export function DensityWorkbench({ document, density, variantLabel, title = "File view density", pageOptions, pageReads }: {
  document: MockDocument;
  density: Density;
  variantLabel: string;
  /** The title row's name for the prototype round. */
  title?: string;
  pageOptions?: PageOptions;
  /** A later round's own reads beside the page's, given the dock's one way to show a Tool View. */
  pageReads?: (reveal: (view: WorkbenchViewId) => void) => ReactNode;
}) {
  const landing = landingPageId(document.overview);
  const [route, setRoute] = useState(landing);
  const [previewAsk, setPreviewAsk] = useState<string | null>(null);
  const pointer = documentPagePointer("prototype-file-tab");
  const { ensurePage, view } = document;

  // The Overview's Row Groups table is that listing page's table.
  useEffect(() => { ensurePage("row-groups"); }, [ensurePage]);

  const open = useCallback((pageId: string, descriptor?: DocumentPageDescriptor) => {
    const node = nodeOfPageId(pageId, document.overview);
    const known = descriptor ?? view.descriptors[pageId]
      ?? (node !== null && node.kind !== "target" ? parquetPageDescriptor(node) : undefined);
    ensurePage(pageId, known);
    setRoute(pageId);
  }, [document.overview, ensurePage, view.descriptors]);

  const [dock, dispatch] = useReducer(reduceDock, undefined, createWorkbenchLayout);
  const rootRef = useRef<HTMLDivElement>(null);
  const [viewport, setViewport] = useState({ width: 1440, height: 920 });
  useEffect(() => {
    const element = rootRef.current;
    if (element === null) return undefined;
    const update = () => {
      const bounds = element.getBoundingClientRect();
      if (bounds.width > 0 && bounds.height > 0) setViewport({ width: bounds.width, height: bounds.height });
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const projection = useMemo(() => project(dock, viewport), [dock, viewport]);

  const actions = useMemo((): DocumentPageActions => ({
    canRead: () => true,
    waitFor: () => null,
    readPage: () => open(route),
    pageTable: () => undefined,
    loadRows: () => undefined,
    // A read into Preview shows the Preview tool, as the product does.
    readPreview: () => {
      setPreviewAsk("the current page's rows");
      dispatch({ type: "view.reveal", view: "preview" });
    },
    openLink: (target, label) => {
      if (target.kind === "page") open(target.pageId);
      else if (target.kind === "deferredPage") open(target.page.id, target.page);
      else {
        setPreviewAsk(label);
        dispatch({ type: "view.reveal", view: "preview" });
      }
    },
    project: (operation) => document.project(operation),
    rows: () => Promise.reject(new Error("Rows windows are not part of this prototype")),
    pointer,
  }), [document, open, pointer, route]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const inView = useEvidenceInView(scrollRef, `${route}/${density}`);
  const explorerVisible = projection.regions.primarySidebar.visible;

  return (
    <div className="app-root fvd-root">
      <div ref={rootRef} className="inspector-workbench fvd-workbench">
        <AppChrome
          center={
            <div className="fvd-command-center" role="status" aria-live="polite">
              <WorkbenchIcon name="parquet" />
              <strong>{title}</strong>
              <span>{variantLabel}</span>
              <span className="fvd-readout" title="Fact rows and metric tiles, and table rows, wholly visible in the page right now">
                {inView.facts} facts · {inView.tableRows} table rows in view
              </span>
            </div>
          }
          actions={
            <>
              <WorkbenchLayoutControls projection={projection} onTransition={dispatch} />
              <AppearanceMenu />
            </>
          }
        />
        <WorkbenchDockHost
          state={dock}
          projection={projection}
          onTransition={dispatch}
          activity={
            <ActivityBar
              activeActivity="explorer"
              explorerVisible={explorerVisible}
              primarySidebarVisible={projection.regions.primarySidebar.requestedVisible}
              onSelectActivity={() => undefined}
              onToggleExplorer={() => dispatch(explorerVisible
                ? { type: "region.toggle", region: "primarySidebar" }
                : { type: "view.reveal", view: "workspaceExplorer" })}
              onTogglePrimarySidebar={() => dispatch({ type: "region.toggle", region: "primarySidebar" })}
              onOpenSettings={() => undefined}
            />
          }
          editor={
            <PageView
              document={document}
              route={route}
              landing={landing}
              density={density}
              actions={actions}
              scrollRef={scrollRef}
              onOpen={(pageId) => open(pageId)}
              options={pageOptions}
            />
          }
          renderView={(viewId) => {
            switch (viewId) {
              case "workspaceExplorer":
                return (
                  <div className="fvd-placeholder">
                    <strong>No Folder Opened</strong>
                    <p>As today. Every tab here can be dragged to another region.</p>
                  </div>
                );
              case "activeTabOutline":
                return <PageOutline document={document} current={route} landing={landing} pointer={pointer} onOpen={open} />;
              case "evidence":
                return <FileTool document={document} actions={actions} />;
              case "preview":
                return (
                  <div className="fvd-placeholder">
                    <strong>Preview</strong>
                    <p>{previewAsk === null
                      ? "As today: a bounded rows window read on request. Not part of this prototype."
                      : `Would read ${previewAsk} here. Rows windows are not part of this prototype.`}</p>
                  </div>
                );
              default:
                return null;
            }
          }}
        />
        <StatusBar overview={document.overview} queryRunning={false} browserPreview />
      </div>
      {pageReads?.((view) => dispatch({ type: "view.reveal", view }))}
    </div>
  );
}
