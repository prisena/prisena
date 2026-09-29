// PROTOTYPE / THROWAWAY. The Quick Look block as the product draws it, with
// the file's layout (round six) drawn inside its picture where the ribbon was.
// The card is titled "Structure overview" in this prototype (main.tsx
// patches the catalog).
//
// The production card owns its body, so the prototype finds the picture's
// `.quick-look` element under the block's own `data-block-key` and portals
// the layout into it; the stylesheet orders it first and hides the ribbon.
// Production would render the layout in `QuickLookCard` itself, from a layout
// the Worker projects (see README.md), not from a DOM lookup.
import { useLayoutEffect, useState } from "react";
import { createPortal } from "react-dom";
import type { DocumentBlockRenderer, DocumentBlockRenderInput } from "../../src/components/document/documentBlockRenderer";
import { decodeQuickLookSeed } from "../../src/components/quicklook/quickLookDecode";
import { renderParquetQuickLook } from "../../src/formats/frontend/parquetQuickLook";
import { FileLayoutView } from "./FileLayoutView";

/** The picture's body under one block, as it appears and whenever it is replaced. */
function usePictureBody(blockKey: string): HTMLElement | null {
  const [body, setBody] = useState<HTMLElement | null>(null);
  useLayoutEffect(() => {
    const selector = `.quick-look-block[data-block-key="${CSS.escape(blockKey)}"]`;
    const find = () => {
      const block = document.querySelector<HTMLElement>(selector);
      const next = block?.querySelector<HTMLElement>(".quick-look:not(.is-lineage-only)") ?? null;
      setBody((current) => (current === next ? current : next));
      return block;
    };
    const block = find();
    const observer = new MutationObserver(() => { find(); });
    observer.observe(block ?? document.body, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [blockKey]);
  return body;
}

function QuickLookWithLayout({ input }: { input: DocumentBlockRenderInput }) {
  // The layout is the file's own, so only the target's picture draws it.
  const target = decodeQuickLookSeed(input.payload)?.kind === "target";
  const body = usePictureBody(input.blockKey);
  return (
    <>
      {renderParquetQuickLook(input)}
      {target && body !== null && createPortal(<FileLayoutView input={input} />, body)}
    </>
  );
}

/** The `parquet.quick-look` renderer with the file's layout. */
export const quickLookWithLayout: DocumentBlockRenderer = (input) => (
  <QuickLookWithLayout key={input.blockKey} input={input} />
);
