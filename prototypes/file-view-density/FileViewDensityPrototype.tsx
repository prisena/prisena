// PROTOTYPE / THROWAWAY. Round two of the File view question: the current
// page structure is kept, the file's own facts move to a File tool in the
// dock, and four page densities are compared over one recorded Parquet
// document, switchable through ?variant=A|B|C|D. See README.md.
import { PrototypeHarness } from "../harness/PrototypeHarness";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { useMockDocument } from "../file-view-layout/model";
import { DensityWorkbench } from "./DensityWorkbench";
import type { Density } from "./PageView";

type VariantKey = "A" | "B" | "C" | "D";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "Current cards", stance: "Today's Account Grid cards, for reference" },
  { key: "B", name: "Tight cards", stance: "Same cards: provenance in the head, 24px rows, no floor, packed columns, 8px margins" },
  { key: "C", name: "Panel form", stance: "ADR-0108's Panel form on the page: no frames, a tone edge, 22px rows, tables to the edge" },
  { key: "D", name: "Spec sheet", stance: "One line per account: its label on the left, its facts flowing across the width" },
];

const DENSITY: Readonly<Record<VariantKey, Density>> = { A: "cards", B: "tight", C: "panel", D: "sheet" };

export function FileViewDensityPrototype() {
  const { document, error } = useMockDocument();
  if (error !== null) {
    return (
      <div className="fvd-notice" role="alert">
        <strong>The Browser Mock recording could not be loaded.</strong>
        <p>{error}</p>
        <p>Open this route through the development server: <code>bun run prototype:file-view-density</code>.</p>
      </div>
    );
  }
  if (document === null) return <div className="fvd-notice" role="status">Loading the recorded Parquet document…</div>;
  return (
    <PrototypeHarness variants={VARIANTS}>
      {(variant) => {
        const selected = VARIANTS.find((item) => item.key === variant) ?? VARIANTS[0]!;
        return <DensityWorkbench document={document} density={DENSITY[variant]} variantLabel={`${selected.key} · ${selected.name}`} />;
      }}
    </PrototypeHarness>
  );
}
