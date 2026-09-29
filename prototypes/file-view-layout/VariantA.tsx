// PROTOTYPE / THROWAWAY. Variant A — Canvas + Inspector.
//
// The Quick Look matrix is a persistent canvas in the upper editor under a
// thin byte-order strip; the selected node's children table is a resizable
// drawer below it; the selected node's fact cards sit in a right-hand
// Inspector that follows the selection and can be pinned; the bottom panel
// holds File, Preview, Physical entries and Bytes; the Outline is an
// always-open structure tree on the left, Explorer a tab beside it.
import { useEffect, useState, type CSSProperties } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { TARGET, sameNode, subjectOf, trailOf, contains, type MockDocument, type NodeIdentity } from "./model";
import { BytesPane, Canvas, DetailTable, FileInfo, Inspector, PlaceholderPane } from "./panes";
import { ByteStrip, DockTabs, EditorHeader, Sash, Shell, StructureTree, ToolView, nodeLabel, type Selection, type ShellSizes } from "./shell";

export function VariantA({ document, selection }: { document: MockDocument; selection: Selection }) {
  // A pointer that never left the previous variant's surface is not on this one.
  const { hover } = selection;
  useEffect(() => { hover(null); }, [hover]);
  const [sizes, setSizes] = useState<ShellSizes>({ primary: 250, secondary: 330, panel: 190 });
  const [drawer, setDrawer] = useState(230);
  const [sideTab, setSideTab] = useState("outline");
  const [panelTab, setPanelTab] = useState("file");
  const [pinned, setPinned] = useState<NodeIdentity | null>(null);
  // The canvas shows one level's picture. A selection outside that picture
  // moves the canvas to the selection's ancestor at the same depth, so the
  // level stays put while the map follows the reader.
  const [canvasNode, setCanvasNode] = useState<NodeIdentity>(TARGET);
  useEffect(() => {
    if (contains(canvasNode, selection.selected)) return;
    const depth = trailOf(canvasNode).length;
    const trail = trailOf(selection.selected);
    const candidate = [...trail.slice(0, depth)].reverse().find((step) => subjectOf(step) !== null) ?? TARGET;
    setCanvasNode(candidate);
  }, [canvasNode, selection.selected]);
  const subject = subjectOf(canvasNode) ?? { kind: "target" as const };

  return (
    <Shell
      document={document}
      variantName="A · Canvas + Inspector"
      sizes={sizes}
      onSizes={setSizes}
      primary={
        <DockTabs
          tabs={[{ id: "outline", label: "Outline", icon: "outline" }, { id: "explorer", label: "Explorer", icon: "explorer" }]}
          active={sideTab}
          onSelect={setSideTab}
        >
          {sideTab === "outline"
            ? <StructureTree document={document} selection={selection} mode="structure" />
            : <PlaceholderPane title="No Folder Opened" words="As today: open a local folder to discover supported candidates without reading them yet." />}
        </DockTabs>
      }
      secondary={
        <ToolView title="Inspector" icon="evidence">
          <Inspector document={document} selection={selection} pinned={pinned} onPin={setPinned} />
        </ToolView>
      }
      panel={
        <DockTabs
          tabs={[
            { id: "file", label: "File", icon: "parquet" },
            { id: "preview", label: "Preview", icon: "preview" },
            { id: "physical", label: "Physical entries", icon: "pageData" },
            { id: "bytes", label: "Bytes", icon: "introspect" },
          ]}
          active={panelTab}
          onSelect={setPanelTab}
        >
          {panelTab === "file" && <FileInfo document={document} selection={selection} />}
          {panelTab === "preview" && <PlaceholderPane title="Preview" words="As today: a bounded rows window read on request from the selected node, with its Row Group, Page and Page-row annotations." />}
          {panelTab === "physical" && <PlaceholderPane title="Physical entries" words="As today: the decoded physical entries of an introspected Page." />}
          {panelTab === "bytes" && <BytesPane document={document} selection={selection} />}
        </DockTabs>
      }
    >
      <EditorHeader document={document} node={selection.selected} onSelect={selection.select} />
      <div className="fvp-editor-body fvp-a-body" style={{ "--fvp-drawer": `${drawer}px` } as CSSProperties}>
        <ByteStrip document={document} selection={selection} mode="thin" />
        <Canvas
          document={document}
          subject={subject}
          subjectNode={canvasNode}
          selection={selection}
          onDrill={(node) => setCanvasNode(node)}
          onUp={() => {
            const trail = trailOf(canvasNode);
            setCanvasNode(trail[trail.length - 2] ?? TARGET);
          }}
        />
        <Sash axis="y" className="is-drawer" onDelta={(delta) => setDrawer((current) => Math.min(600, Math.max(36, current - delta)))} />
        <div className="fvp-a-drawer">
          <DetailTable
            document={document}
            node={selection.selected}
            selection={selection}
            title={
              <header className="fvp-drawer__head">
                <WorkbenchIcon name="columns" />
                <strong>{sameNode(selection.selected, TARGET) ? "Row Groups" : `Inside ${nodeLabel(selection.selected, document)}`}</strong>
                <span className="fvp-drawer__hint">Rows follow the selection · drag the edge to resize</span>
              </header>
            }
          />
        </div>
      </div>
    </Shell>
  );
}
