// PROTOTYPE / THROWAWAY. Variant B — Pinned map.
//
// Today's page model, with the Quick Look pinned as a collapsible strip that
// never scrolls away above the page; Explorer on the left and the Outline on
// the right as today; the bottom panel becomes File. The smallest change.
import { useCallback, useEffect, useMemo, useState } from "react";
import { DocumentRenderer } from "../../src/components/document/DocumentRenderer";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { landingPageId, resolveDocumentPage } from "../../src/formats/frontend/documentModel";
import { parquetPageDescriptor } from "../../src/formats/frontend/parquetQuickLook";
import type { DocumentPageDescriptor } from "../../src/types";
import { TARGET, nodeOfPageId, pageIdOf, parentOf, subjectOf, type MockDocument, type NodeIdentity } from "./model";
import { Canvas, FileInfo, PlaceholderPane, usePageActions } from "./panes";
import { DockTabs, EditorHeader, Shell, StructureTree, ToolView, type Selection, type ShellSizes } from "./shell";

export function VariantB({ document, selection }: { document: MockDocument; selection: Selection }) {
  // A pointer that never left the previous variant's surface is not on this one.
  const { hover } = selection;
  useEffect(() => { hover(null); }, [hover]);
  const [sizes, setSizes] = useState<ShellSizes>({ primary: 250, secondary: 250, panel: 190 });
  const [panelTab, setPanelTab] = useState("file");
  const [pinnedOpen, setPinnedOpen] = useState(true);
  // The route is a page, as today; selecting a node opens its page.
  const [pageId, setPageId] = useState<string>(() => pageIdOf(selection.selected, document.overview));
  const [descriptor, setDescriptor] = useState<DocumentPageDescriptor | null>(null);
  const { ensurePage } = document;
  const { select } = selection;
  useEffect(() => { setPageId(pageIdOf(selection.selected, document.overview)); setDescriptor(null); }, [document.overview, selection.selected]);
  useEffect(() => {
    const node = nodeOfPageId(pageId, document.overview);
    ensurePage(pageId, descriptor ?? (node !== null && node.kind !== "target" ? parquetPageDescriptor(node) : undefined));
  }, [descriptor, document.overview, ensurePage, pageId]);
  const openPage = useCallback((id: string, page?: DocumentPageDescriptor) => { setPageId(id); setDescriptor(page ?? null); }, []);
  const actions = usePageActions(document, select, openPage);
  const resolved = resolveDocumentPage(document.view, pageId);
  const landing = pageId === landingPageId(document.overview);
  // The strip shows the picture of the page's node, or of its container when
  // the node has none (a physical Page shows its Column Chunk).
  const pageNode = nodeOfPageId(pageId, document.overview) ?? selection.selected;
  const stripNode: NodeIdentity = subjectOf(pageNode) !== null ? pageNode : (parentOf(pageNode) ?? TARGET);
  const subject = subjectOf(stripNode) ?? { kind: "target" as const };
  const renderers = useMemo(() => ({
    "parquet.quick-look": () => <p className="document-state fvp-state">This page's Quick Look is pinned above the page.</p>,
  }), []);

  return (
    <Shell
      document={document}
      variantName="B · Pinned map"
      sizes={sizes}
      onSizes={setSizes}
      primary={
        <ToolView title="Explorer" icon="explorer">
          <PlaceholderPane title="No Folder Opened" words="As today: open a local folder to discover supported candidates without reading them yet." />
        </ToolView>
      }
      secondary={
        <ToolView title="Outline" icon="outline">
          <StructureTree document={document} selection={selection} mode="outline" />
        </ToolView>
      }
      panel={
        <DockTabs
          tabs={[{ id: "file", label: "File", icon: "parquet" }, { id: "preview", label: "Preview", icon: "preview" }]}
          active={panelTab}
          onSelect={setPanelTab}
        >
          {panelTab === "file" && <FileInfo document={document} selection={selection} />}
          {panelTab === "preview" && <PlaceholderPane title="Preview" words="As today: a bounded rows window read on request from the current page." />}
        </DockTabs>
      }
    >
      <EditorHeader document={document} node={pageNode} onSelect={select} />
      <div className="fvp-editor-body fvp-b-body">
        <div className={pinnedOpen ? "fvp-pinned is-open" : "fvp-pinned"}>
          <button type="button" className="fvp-pinned__toggle" aria-expanded={pinnedOpen} onClick={() => setPinnedOpen((open) => !open)}>
            <span className={pinnedOpen ? "is-expanded" : ""}><WorkbenchIcon name="chevron" /></span>
            <strong>Quick look</strong>
            <small>pinned · never scrolls away</small>
          </button>
          {pinnedOpen && (
            <Canvas document={document} subject={subject} subjectNode={stripNode} selection={selection} compact />
          )}
        </div>
        <div className="session-page-scroll fvp-b-page">
          {resolved === null
            ? <p className="document-state fvp-state">Unknown page</p>
            : (
              <DocumentRenderer
                view={document.view}
                page={resolved}
                landing={landing}
                actions={actions}
                renderers={renderers}
                sessionKey="prototype"
                readCost={resolved.load === null ? null : resolved.load.functionId === "parquet.page-introspect" ? "liveRead" : "retainedProjection"}
              />
            )}
        </div>
      </div>
    </Shell>
  );
}
