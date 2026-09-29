// PROTOTYPE / THROWAWAY. The proposed File tool: the open file's own facts —
// Source, Format, Storage, Encoding and indexes, Open account and the Open's
// caveats — lifted off the Overview page into one dock Tool View. It is drawn
// in ADR-0108's Panel form (no card frames, a tone edge, chips in the head,
// 22px rows) and lays its groups out by its own width: several side by side
// in a wide bottom Panel, one column when docked in a side bar, where it reads
// like an Inspector. Drag its tab to move it; nothing here changes.
import { DocumentBlockBody, documentBlockTitle, type DocumentPageActions } from "../../src/components/document/DocumentRenderer";
import { Tag } from "../../src/components/primitives/Tag";
import { WorkbenchIcon } from "../../src/components/primitives/WorkbenchIcon";
import { targetKindIcon } from "../../src/components/primitives/targetKindIcon";
import { landingPageId } from "../../src/formats/frontend/documentModel";
import { useI18n } from "../../src/i18n";
import type { DocumentBlock } from "../../src/types";
import type { MockDocument } from "../file-view-layout/model";

/** The Overview blocks that are the file's own facts; they leave the page for this tool. */
const FILE_TOOL_TITLES = new Set(["Source", "Format", "Storage", "Encoding and indexes", "Open account"]);

export function isFileToolBlock(block: DocumentBlock): boolean {
  if (block.type === "warnings") return true;
  return block.type === "keyValues" && block.layout !== "metrics" && FILE_TOOL_TITLES.has(block.title ?? "");
}

export function FileTool({ document, actions }: { document: MockDocument; actions: DocumentPageActions }) {
  const { t } = useI18n();
  const overview = document.overview;
  const landing = document.pageOf(landingPageId(overview));
  if (landing === null) return <p className="document-state fvd-state" role="status">Loading…</p>;
  const blocks = landing.blocks.flatMap((block, index) => (isFileToolBlock(block) ? [{ block, index }] : []));
  return (
    <div className="fvd-file-tool">
      <header className="fvd-file-tool__identity">
        <span className="fvd-file-tool__emblem" aria-hidden="true"><WorkbenchIcon name="parquet" /></span>
        <span className="eyebrow">File</span>
        <strong className="fvd-file-tool__name">{overview.sourceName}</strong>
        <code className="fvd-file-tool__path" title={overview.sourcePath}>{overview.sourcePath}</code>
        <code className="fvd-file-tool__revision" title={overview.sourceRevision}>{overview.sourceRevision}</code>
        <Tag tone="positive">Ready</Tag>
      </header>
      <div className="fvd-file-tool__groups fvd-panel-form">
        {blocks.map(({ block, index }) => (
          <DocumentBlockBody
            key={index}
            id={`file-tool-${index}`}
            title={documentBlockTitle(block, t)}
            pageId={landing.id}
            index={index}
            block={block}
            rows={null}
            busy={false}
            actions={actions}
            renderers={{}}
            blockKey={`file-tool/${index}`}
            targetIcon={targetKindIcon(overview.targetKind)}
          />
        ))}
      </div>
    </div>
  );
}
