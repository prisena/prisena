// PROTOTYPE / THROWAWAY. Variant C — Byte-order master, T-layout.
//
// A Wireshark-shaped window: the structure tree on the left, a large
// byte-order layout as the master view (the file, then the selected Row
// Group, then the selected Column Chunk, each zoomed to scale), and under it
// Details (the selected node's fact cards) beside its children table; no
// right sidebar; the bottom panel holds File, Preview and Bytes.
import { useEffect, useState, type CSSProperties } from "react";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { TARGET, sameNode, type MockDocument, type NodeIdentity } from "./model";
import { BytesPane, DetailTable, FileInfo, Inspector, PlaceholderPane } from "./panes";
import { ByteStrip, DockTabs, EditorHeader, Sash, Shell, StructureTree, ToolView, nodeLabel, type Selection, type ShellSizes } from "./shell";

export function VariantC({ document, selection }: { document: MockDocument; selection: Selection }) {
  // A pointer that never left the previous variant's surface is not on this one.
  const { hover } = selection;
  useEffect(() => { hover(null); }, [hover]);
  const [sizes, setSizes] = useState<ShellSizes>({ primary: 270, secondary: 0, panel: 170 });
  const [master, setMaster] = useState(210);
  const [details, setDetails] = useState(380);
  const [panelTab, setPanelTab] = useState("file");
  const [pinned, setPinned] = useState<NodeIdentity | null>(null);

  return (
    <Shell
      document={document}
      variantName="C · Byte-order master"
      sizes={sizes}
      onSizes={setSizes}
      primary={
        <ToolView title="Structure" icon="outline">
          <StructureTree document={document} selection={selection} mode="structure" />
        </ToolView>
      }
      secondary={null}
      panel={
        <DockTabs
          tabs={[
            { id: "file", label: "File", icon: "parquet" },
            { id: "preview", label: "Preview", icon: "preview" },
            { id: "bytes", label: "Bytes", icon: "introspect" },
          ]}
          active={panelTab}
          onSelect={setPanelTab}
        >
          {panelTab === "file" && <FileInfo document={document} selection={selection} />}
          {panelTab === "preview" && <PlaceholderPane title="Preview" words="As today: a bounded rows window read on request from the selected node." />}
          {panelTab === "bytes" && <BytesPane document={document} selection={selection} />}
        </DockTabs>
      }
    >
      <EditorHeader document={document} node={selection.selected} onSelect={selection.select} />
      <div className="fvp-editor-body fvp-c-body" style={{ "--fvp-c-master": `${master}px`, "--fvp-c-details": `${details}px` } as CSSProperties}>
        <div className="fvp-c-master">
          <ByteStrip document={document} selection={selection} mode="master" />
        </div>
        <Sash axis="y" className="is-master" onDelta={(delta) => setMaster((current) => Math.min(520, Math.max(90, current + delta)))} />
        <div className="fvp-c-split">
          <div className="fvp-c-details">
            <header className="fvp-drawer__head">
              <WorkbenchIcon name="evidence" />
              <strong>Details</strong>
            </header>
            <Inspector document={document} selection={selection} pinned={pinned} onPin={setPinned} className="is-flat" />
          </div>
          <Sash axis="x" className="is-details" onDelta={(delta) => setDetails((current) => Math.min(720, Math.max(240, current + delta)))} />
          <div className="fvp-c-table">
            <DetailTable
              document={document}
              node={selection.selected}
              selection={selection}
              title={
                <header className="fvp-drawer__head">
                  <WorkbenchIcon name="columns" />
                  <strong>{sameNode(selection.selected, TARGET) ? "Row Groups" : `Inside ${nodeLabel(selection.selected, document)}`}</strong>
                </header>
              }
            />
          </div>
        </div>
      </div>
    </Shell>
  );
}
