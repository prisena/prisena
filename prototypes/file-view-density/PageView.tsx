// PROTOTYPE / THROWAWAY. The editor as the product draws it — the Pane's Tab
// strip, the structural crumbs and one page of the Inspection Document drawn
// by the production DocumentRenderer — with two decided changes:
//
// - The Overview no longer carries the file's own facts (they are the File
//   tool's now), so the landing page is the Quick Look, the Row Groups table
//   and the Preview pointer under a one-line subject bar. The Row Groups table
//   joining the Overview is this prototype's suggestion, not a decision.
// - The page's density is the variant: a class on the page content, styled by
//   `file-view-density-prototype.css` over the unchanged production markup.
import { useMemo, type RefObject } from "react";
import { DocumentRenderer, type DocumentPageActions } from "../../src/components/document/DocumentRenderer";
import { crumbVisual } from "../../src/components/document/documentIcons";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { resolveDocumentPage, type ResolvedDocumentPage } from "../../src/formats/frontend/documentModel";
import { renderParquetQuickLook } from "../../src/formats/frontend/parquetQuickLook";
import { cx } from "../../src/shared/classNames";
import type { DocumentBlockRenderer } from "../../src/components/document/documentBlockRenderer";
import type { DocumentBlock } from "../../src/types";
import { tableBlockOf, type MockDocument } from "../file-view-layout/model";
import { isFileToolBlock } from "./FileTool";

export type Density = "cards" | "tight" | "panel" | "sheet";

const RENDERERS: Readonly<Record<string, DocumentBlockRenderer>> = Object.freeze({
  "parquet.quick-look": renderParquetQuickLook,
});

/** What a later round changes about every page it draws; round two passes none. */
export interface PageOptions {
  /** Round two put the Row Groups table on the Overview; round three does not. */
  readonly overviewTable?: boolean;
  /** Rewrites a page's blocks before they are drawn, such as a table into a prototype block. */
  readonly blockTransform?: (blocks: readonly DocumentBlock[]) => readonly DocumentBlock[];
  /** Renderers of the prototype's own custom block kinds. */
  readonly renderers?: Readonly<Record<string, DocumentBlockRenderer>>;
  /** A later round's own class on the page content, for its stylesheet. */
  readonly className?: string;
}

/** The landing page without the file's own facts, with the Row Groups table under its picture when asked. */
function presented(document: MockDocument, resolved: ResolvedDocumentPage, landing: boolean, overviewTable: boolean): {
  resolved: ResolvedDocumentPage;
  landing: boolean;
} {
  if (!landing || resolved.page === null) return { resolved, landing };
  const page = resolved.page;
  const kept = page.blocks.filter((block) => !isFileToolBlock(block));
  const table = overviewTable ? tableBlockOf(document.pageOf("row-groups")) : null;
  const pictureAt = kept.findIndex((block) => block.type === "custom");
  const blocks = table === null ? kept : [...kept.slice(0, pictureAt + 1), table.block, ...kept.slice(pictureAt + 1)];
  const title = document.overview.sourceName;
  const kind = "Parquet file";
  return {
    resolved: { ...resolved, title, kind, page: { ...page, title, kind, blocks } },
    // A subject bar, not the Target header: the path and Revision the header
    // restates are the File tool's now.
    landing: false,
  };
}

/** The page each crumb of a page opens, by position; `null` where no page stands for it. */
function crumbTargets(pageId: string, count: number): (string | null)[] {
  let trail: (string | null)[] = [];
  let match = /^row-group:(\d+)$/.exec(pageId);
  if (match) trail = ["row-groups", pageId];
  match = /^column-chunk:(\d+):(\d+)$/.exec(pageId);
  if (match) trail = ["row-groups", `row-group:${match[1]}`, pageId];
  match = /^page:(\d+):(\d+):(\d+)$/.exec(pageId);
  if (match) trail = ["row-groups", `row-group:${match[1]}`, `column-chunk:${match[1]}:${match[2]}`, pageId];
  match = /^page-detail:(\d+):(\d+):(\d+)$/.exec(pageId);
  if (match) {
    trail = ["row-groups", `row-group:${match[1]}`, `column-chunk:${match[1]}:${match[2]}`,
      `page:${match[1]}:${match[2]}:${match[3]}`, pageId];
  }
  if (pageId.startsWith("schema-field:")) trail = ["schema"];
  if (pageId === "schema" || pageId === "row-groups") trail = [pageId];
  const out = Array.from({ length: count }, (_, index) => trail[index] ?? null);
  if (count > 0) out[count - 1] = pageId;
  return out;
}

function readCostOf(functionId: string | undefined) {
  if (functionId === undefined) return null;
  return functionId === "parquet.page-introspect" || functionId === "parquet.preview" ? "liveRead" : "retainedProjection";
}

export function PageView({ document, route, landing, density, actions, scrollRef, onOpen, options = {} }: {
  document: MockDocument;
  route: string;
  landing: string;
  density: Density;
  actions: DocumentPageActions;
  scrollRef: RefObject<HTMLDivElement | null>;
  onOpen(pageId: string): void;
  options?: PageOptions;
}) {
  const view = document.view;
  const resolved = resolveDocumentPage(view, route);
  const { overviewTable = true, blockTransform, renderers, className } = options;
  const shown = useMemo(() => {
    if (resolved === null) return null;
    const drawn = presented(document, resolved, route === landing, overviewTable);
    const page = drawn.resolved.page;
    if (blockTransform === undefined || page === null) return drawn;
    return { ...drawn, resolved: { ...drawn.resolved, page: { ...page, blocks: blockTransform(page.blocks) } } };
  }, [blockTransform, document, landing, overviewTable, resolved, route]);
  const allRenderers = useMemo(() => ({ ...RENDERERS, ...renderers }), [renderers]);
  const crumbs = useMemo(() => {
    const trail = resolved?.breadcrumbs ?? [];
    const targets = crumbTargets(route, trail.length);
    return [
      { key: "file", label: document.overview.sourceName, icon: "parquet", target: landing as string | null },
      ...trail.map((crumb, index) => ({ key: `${index}:${crumb.label}`, label: crumb.label, icon: crumb.icon ?? null, target: targets[index] ?? null })),
    ];
  }, [document.overview.sourceName, landing, resolved?.breadcrumbs, route]);

  return (
    <div className="fvd-editor">
      <div className="pane-managed-navigation">
        <div className="pane-tab-bar">
          <div className="pane-local-tabs" role="tablist" aria-label="Editor Tabs">
            <div className="workbench-tab is-active">
              <button type="button" role="tab" aria-selected>
                <span className="workbench-tab__icon"><WorkbenchIcon name="parquet" /></span>
                <span className="workbench-tab__name">{document.overview.sourceName}</span>
              </button>
            </div>
            <div className="workbench-tab">
              <button type="button" role="tab" aria-selected={false}>
                <span className="workbench-tab__icon"><WorkbenchIcon name="run" /></span>
                <span className="workbench-tab__name">Run · mock-run-seeded</span>
              </button>
            </div>
          </div>
          <div className="pane-tab-bar__group-handle" aria-hidden="true" />
        </div>
        <div className="session-navigation">
          <div className="session-route-bar">
            <nav className="structural-breadcrumbs" aria-label="Structural breadcrumb">
              <ol>
                {crumbs.map((crumb, index) => {
                  const visual = crumbVisual(crumb.icon);
                  const last = index === crumbs.length - 1;
                  return (
                    <li key={crumb.key}>
                      <button
                        type="button"
                        className={cx("structural-breadcrumbs__item", `is-tone-${visual.tone}`, last && "is-current")}
                        disabled={crumb.target === null}
                        onClick={() => { if (crumb.target !== null) onOpen(crumb.target); }}
                      >
                        <span className="structural-breadcrumbs__item-icon"><WorkbenchIcon name={visual.icon} /></span>
                        <span className="structural-breadcrumbs__item-label">{crumb.label}</span>
                      </button>
                      {!last && (
                        <span className="structural-breadcrumbs__separator" aria-hidden="true"><WorkbenchIcon name="chevron" /></span>
                      )}
                    </li>
                  );
                })}
              </ol>
            </nav>
          </div>
        </div>
      </div>
      <div ref={scrollRef} className="session-page-scroll is-flow fvd-page-scroll">
        <div className={cx("session-page-content is-flow fvd-density", `is-density-${density}`, className)}>
          {shown === null
            ? <p className="document-state fvd-state" role="status">Unknown page</p>
            : (
              <DocumentRenderer
                view={view}
                page={shown.resolved}
                landing={shown.landing}
                actions={actions}
                renderers={allRenderers}
                sessionKey="prototype-session"
                readCost={readCostOf(shown.resolved.load?.functionId)}
              />
            )}
        </div>
      </div>
    </div>
  );
}
