// PROTOTYPE / THROWAWAY. The File view as the owner settled it over rounds
// one to six, on one page with no variants: today's page structure and a
// draggable, width-adaptive File tool (round one); the Spec sheet page with no
// Row Groups on the Overview (round two); Compound-row tables (round three);
// readings instead of tiles, fewer close lines and banded tables (round four);
// one rule between sections, bands inside them (round five); figures and reads
// behind their level's edge; the reads as Preview data, Query, File details
// and Introspect in at most two rows; the Quick Look titled "Structure
// overview" with the file's layout drawn to scale and its references as a
// tree; and no rows pointer on the landing page (round six). See README.md,
// the implementation brief.
import { useMemo } from "react";
import type { DocumentBlock } from "../../src/types";
import type { PageOptions } from "../file-view-density/PageView";
import { PrototypeHarness } from "../harness/PrototypeHarness";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { useMockDocument, type MockDocument } from "../file-view-layout/model";
import { DensityWorkbench } from "../file-view-density/DensityWorkbench";
import { useColorOptions } from "../file-view-color/FileViewColorPrototype";
import { quickLookWithLayout } from "./QuickLookBlock";
import { PageReads } from "./PageReads";

const FINAL: ReadonlyArray<PrototypeVariant<"F">> = [
  { key: "F", name: "Final candidate", stance: "Every settled choice on one page" },
];

/**
 * The landing page's rows pointer: the file's own rows, which its subject
 * bar's Preview data already reads. Pages below the file keep theirs.
 */
function isFileRowsPointer(block: DocumentBlock): boolean {
  if (block.type !== "rows") return false;
  const request = block.operation.request as { readonly scope?: { readonly kind?: unknown } } | null;
  return request?.scope?.kind === "file";
}

function FinalWorkbench({ document }: { document: MockDocument }) {
  const colour = useColorOptions("bands", "fvf-page");
  const options = useMemo((): PageOptions => ({
    ...colour,
    blockTransform: (blocks) => (colour.blockTransform?.(blocks) ?? blocks).filter((block) => !isFileRowsPointer(block)),
    renderers: { ...colour.renderers, "parquet.quick-look": quickLookWithLayout },
  }), [colour]);
  return (
    <DensityWorkbench document={document} density="sheet" title="File view"
      variantLabel="Final candidate" pageOptions={options}
      pageReads={(reveal) => <PageReads reveal={reveal} />} />
  );
}

export function FileViewFinalPrototype() {
  const { document, error } = useMockDocument();
  if (error !== null) {
    return (
      <div className="fvd-notice" role="alert">
        <strong>The Browser Mock recording could not be loaded.</strong>
        <p>{error}</p>
        <p>Open this route through the development server: <code>bun run prototype:file-view-final</code>.</p>
      </div>
    );
  }
  if (document === null) return <div className="fvd-notice" role="status">Loading the recorded Parquet document…</div>;
  // One variant: the harness keeps its baseline (focus ring, clipped-text
  // recovery) and draws no switcher.
  return <PrototypeHarness variants={FINAL}>{() => <FinalWorkbench document={document} />}</PrototypeHarness>;
}
