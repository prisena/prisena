// PROTOTYPE / THROWAWAY. Three File Tab layouts over one recorded Parquet
// document and one shared selection, switchable through ?variant=A|B|C.
// See README.md for the owner question, the deadline and the archive
// condition. Browser Mock only: no native bridge, source or engine.
import { useMemo, useState } from "react";
import { PrototypeHarness } from "../harness/PrototypeHarness";
import type { PrototypeVariant } from "../PrototypeSwitcher";
import { TARGET, useMockDocument, type NodeIdentity } from "./model";
import type { Selection } from "./shell";
import { VariantA } from "./VariantA";
import { VariantB } from "./VariantB";
import { VariantC } from "./VariantC";

type VariantKey = "A" | "B" | "C";

const VARIANTS: ReadonlyArray<PrototypeVariant<VariantKey>> = [
  { key: "A", name: "Canvas + Inspector", stance: "Persistent map above a table drawer, facts in a right Inspector, file info below" },
  { key: "B", name: "Pinned map", stance: "Today's pages with the Quick Look pinned above them, file info below" },
  { key: "C", name: "Byte-order master", stance: "Wireshark T-layout: structure tree, byte-order master, details beside the table" },
];

export function FileViewLayoutPrototype() {
  const { document, error } = useMockDocument();
  const [selected, setSelected] = useState<NodeIdentity>(TARGET);
  const [hovered, setHovered] = useState<NodeIdentity | null>(null);
  const selection = useMemo((): Selection => ({ selected, hovered, select: setSelected, hover: setHovered }), [hovered, selected]);

  if (error !== null) {
    return (
      <div className="fvp-notice" role="alert">
        <strong>The Browser Mock recording could not be loaded.</strong>
        <p>{error}</p>
        <p>Run this route through the development server: <code>bun run prototype:file-view-layout</code>.</p>
      </div>
    );
  }
  if (document === null) {
    return <div className="fvp-notice" role="status">Loading the recorded Parquet document…</div>;
  }
  return (
    <PrototypeHarness variants={VARIANTS}>
      {(variant) => {
        switch (variant) {
          case "A": return <VariantA document={document} selection={selection} />;
          case "B": return <VariantB document={document} selection={selection} />;
          case "C": return <VariantC document={document} selection={selection} />;
        }
      }}
    </PrototypeHarness>
  );
}
