import { useI18n } from "../../i18n";
import type { QuickLookRibbonHead } from "../../types";
import { QuickLookRibbon, RibbonHeadChip } from "../quicklook/QuickLookRibbon";
import { paimonLineageTree } from "./paimonLineageModel";

/**
 * The target's metadata lineage drawn as the tree it is (ADR-0128, owner
 * review of 2026-09-12): the snapshot at the root, one branch per head it
 * names — schema, base and delta manifest lists, index manifest — and each
 * branch's retained artifacts as its leaves, after an arrow.
 *
 * The chips, their keys and their bars are the shared ribbon's own, so the
 * Tab's hover, the Outline ring and every reading stay exactly what the row
 * layout gave; only the arrangement says who refers to whom. A ribbon that is
 * not rooted at a snapshot falls back to that row rather than inventing a root.
 */
export function PaimonLineageTree({
  ribbon,
  hoverKey,
}: {
  ribbon: readonly QuickLookRibbonHead[] | null;
  hoverKey: string | null;
}) {
  const { t } = useI18n();
  const tree = paimonLineageTree(ribbon);
  if (tree === null) {
    return ribbon !== null && ribbon.length > 0
      ? <QuickLookRibbon ribbon={ribbon} hoverKey={hoverKey} />
      : null;
  }
  const arrow = (
    <span className="quick-look-ribbon__arrow" aria-hidden="true">
      {t("quickLook.chainArrow")}
    </span>
  );
  return (
    <div
      className="quick-look-ribbon paimon-picture-lineage"
      aria-label={t("quickLook.ribbon")}
      role="group"
    >
      <div className="paimon-picture-lineage__root">
        <RibbonHeadChip head={tree.root} hoverKey={hoverKey} between={arrow} />
      </div>
      {tree.branches.length > 0 && (
        <ul className="paimon-picture-lineage__branches">
          {tree.branches.map((head) => (
            <li className="paimon-picture-lineage__branch" key={head.key}>
              <RibbonHeadChip head={head} hoverKey={hoverKey} between={arrow} />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
