// PROTOTYPE / THROWAWAY. Round three of the File view question: the page is
// round two's Spec sheet (D), the Overview no longer lists the Row Groups,
// and four table designs are compared over the recorded tables, switchable
// through ?variant=A|B|C|D. See README.md.
import { useMemo } from "react";
import type { DocumentBlockRenderer } from "../../src/components/document/documentBlockRenderer";
import type { DocumentBlock } from "../../src/types";
import { PrototypeHarness } from "../harness/PrototypeHarness";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { useMockDocument, type MockDocument } from "../file-view-layout/model";
import { DensityWorkbench } from "../file-view-density/DensityWorkbench";
import type { PageOptions } from "../file-view-density/PageView";
import { PrototypeTableCard, type TableDesignVariant } from "./tables";
import type { TableBlock } from "./tableConfig";

type VariantKey = "A" | "B" | "C" | "D";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "Current table", stance: "Today's virtual table, for reference" },
  { key: "B", name: "Quiet table", stance: "Every column, calmer: 36px rows, no stripes, tints or pills, a sticky first column" },
  { key: "C", name: "Essentials and details", stance: "Only the lead columns; the rest per row, expanded in place; choose any column" },
  { key: "D", name: "Compound rows", stance: "Related fields share a two-line cell: a dozen fields in four to six columns" },
];

const DESIGN: Readonly<Record<VariantKey, TableDesignVariant | null>> = { A: null, B: "quiet", C: "essentials", D: "compound" };

/** The prototype's own block kind: a table the prototype draws instead of the product. */
const KIND = "parquet.prototype-table";

function useTableOptions(design: TableDesignVariant | null): PageOptions {
  return useMemo((): PageOptions => {
    if (design === null) return { overviewTable: false };
    // A table the Physical entries Tool presents stays the product's: the page
    // draws only its pointer, and the Tool draws the table.
    const blockTransform = (blocks: readonly DocumentBlock[]): readonly DocumentBlock[] => blocks.map((block): DocumentBlock => (
      block.type !== "table" || block.tool === "physical" ? block : {
        type: "custom",
        kind: KIND,
        payload: { table: block },
        ...(block.icon === undefined ? {} : { icon: block.icon }),
        ...(block.tone === undefined ? {} : { tone: block.tone }),
        ...(block.provenance === undefined ? {} : { provenance: block.provenance }),
      }
    ));
    const render: DocumentBlockRenderer = (input) => (
      <PrototypeTableCard variant={design} block={(input.payload as { table: TableBlock }).table}
        openLink={input.openLink} blockKey={input.blockKey} />
    );
    return { overviewTable: false, blockTransform, renderers: { [KIND]: render } };
  }, [design]);
}

/** One component at one position for every variant, so the dock and page state survive a switch. */
function TablesWorkbench({ document, variant }: { document: MockDocument; variant: VariantKey }) {
  const options = useTableOptions(DESIGN[variant]);
  const selected = VARIANTS.find((item) => item.key === variant) ?? VARIANTS[0]!;
  return (
    <DensityWorkbench document={document} density="sheet" title="File view tables"
      variantLabel={`${selected.key} · ${selected.name}`} pageOptions={options} />
  );
}

export function FileViewTablesPrototype() {
  const { document, error } = useMockDocument();
  if (error !== null) {
    return (
      <div className="fvd-notice" role="alert">
        <strong>The Browser Mock recording could not be loaded.</strong>
        <p>{error}</p>
        <p>Open this route through the development server: <code>bun run prototype:file-view-tables</code>.</p>
      </div>
    );
  }
  if (document === null) return <div className="fvd-notice" role="status">Loading the recorded Parquet document…</div>;
  return (
    <PrototypeHarness variants={VARIANTS}>
      {(variant) => <TablesWorkbench document={document} variant={variant} />}
    </PrototypeHarness>
  );
}
