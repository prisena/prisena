// PROTOTYPE / THROWAWAY. Round four of the File view question. Every variant
// carries the owner's round-three choices (Spec sheet page, Compound rows,
// no Row Groups on the Overview) and this round's two shared changes: the
// metric strip drawn as one line of readings instead of tiles, and fewer
// close parallel lines (no rule under the subject bar or over the grid,
// chips tinted instead of outlined, the Quick Look's controls and ribbon
// without frames). The variants differ only in the tables' colour,
// switchable through ?variant=A|B|C|D. See README.md.
import { useMemo } from "react";
import type { DocumentBlockRenderer } from "../../src/components/document/documentBlockRenderer";
import type { DocumentBlock } from "../../src/types";
import { PrototypeHarness } from "../harness/PrototypeHarness";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { useMockDocument, type MockDocument } from "../file-view-layout/model";
import { DensityWorkbench } from "../file-view-density/DensityWorkbench";
import type { PageOptions } from "../file-view-density/PageView";
import type { TableBlock } from "../file-view-tables/tableConfig";
import { ColorTableCard, type TableColor } from "./ColorTables";

type VariantKey = "A" | "B" | "C" | "D";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "No added colour", stance: "Round three's Compound rows, with this round's readings and line clean-up" },
  { key: "B", name: "Level tones", stance: "Each row's level colour on its identity; the stored size as a bar in that colour" },
  { key: "C", name: "Heat, as in Quick Look", stance: "The stored size tinted on the Quick Look ramp against the table's even share" },
  { key: "D", name: "Bands instead of lines", stance: "Level-tinted row bands and banded spec lines; almost no rules on the page" },
];

const COLOR: Readonly<Record<VariantKey, TableColor>> = { A: "none", B: "levels", C: "heat", D: "bands" };

const KIND = "parquet.prototype-color-table";

/** The page options of one colour; a later page may add its own class. */
export function useColorOptions(color: TableColor, extraClassName = ""): PageOptions {
  return useMemo((): PageOptions => {
    // A table the Physical entries Tool presents stays the product's pointer.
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
      <ColorTableCard color={color} block={(input.payload as { table: TableBlock }).table}
        openLink={input.openLink} blockKey={input.blockKey} />
    );
    return {
      overviewTable: false,
      blockTransform,
      renderers: { [KIND]: render },
      className: `fvc-page is-color-${color}${extraClassName === "" ? "" : ` ${extraClassName}`}`,
    };
  }, [color, extraClassName]);
}

/** One component at one position for every variant, so the dock and page state survive a switch. */
function ColorWorkbench({ document, variant }: { document: MockDocument; variant: VariantKey }) {
  const options = useColorOptions(COLOR[variant]);
  const selected = VARIANTS.find((item) => item.key === variant) ?? VARIANTS[0]!;
  return (
    <DensityWorkbench document={document} density="sheet" title="File view colour"
      variantLabel={`${selected.key} · ${selected.name}`} pageOptions={options} />
  );
}

export function FileViewColorPrototype() {
  const { document, error } = useMockDocument();
  if (error !== null) {
    return (
      <div className="fvd-notice" role="alert">
        <strong>The Browser Mock recording could not be loaded.</strong>
        <p>{error}</p>
        <p>Open this route through the development server: <code>bun run prototype:file-view-color</code>.</p>
      </div>
    );
  }
  if (document === null) return <div className="fvd-notice" role="status">Loading the recorded Parquet document…</div>;
  return (
    <PrototypeHarness variants={VARIANTS}>
      {(variant) => <ColorWorkbench document={document} variant={variant} />}
    </PrototypeHarness>
  );
}
