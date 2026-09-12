import { useMemo, useSyncExternalStore, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { QuickLookLoad, QuickLookRibbonHead } from "../../types";
import { QuickLookRibbon, RibbonHeadChip } from "../quicklook/QuickLookRibbon";
import { ribbonMemberNodeKey, ribbonNodeKey } from "../quicklook/quickLookModel";
import { type TipStore } from "../quicklook/quickLookPointer";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { cx } from "../../shared/classNames";
import { paimonLineageTree } from "./paimonLineageModel";

/**
 * One bound Snapshot scopes peer metadata and active-file readings (ADR-0129).
 * Metadata edges join only declared artifacts. The distribution stays a child
 * projection with its own grid and interaction owner; this bounded map can
 * highlight ancestry without rerendering that grid on every pointed node.
 */
export function PaimonRevisionMap({
  ribbon,
  hoverKey,
  pinnedKey,
  pointer,
  total,
  children,
  metadataDestinations,
}: {
  ribbon: readonly QuickLookRibbonHead[] | null;
  hoverKey: string | null;
  pinnedKey: string | null;
  pointer: TipStore;
  total: QuickLookLoad;
  children: ReactNode;
  metadataDestinations?: ReadonlyMap<string, string | null>;
}) {
  const { t, formats } = useI18n();
  // Only this bounded metadata map subscribes to immediate hover. The large
  // matrix remains memoized and the Tab still receives only a rested node.
  const pointedKey = useSyncExternalStore(pointer.subscribe, pointer.get, pointer.get);
  const activeKey = pointedKey ?? hoverKey ?? pinnedKey;
  const tree = useMemo(() => paimonLineageTree(ribbon), [ribbon]);
  if (tree === null) {
    return <>
      {ribbon !== null && ribbon.length > 0 && <QuickLookRibbon ribbon={ribbon} hoverKey={activeKey} />}
      {children}
    </>;
  }
  const rootKey = ribbonNodeKey(tree.root);
  const activeBranch = tree.branches.find((head) => ribbonNodeKey(head) === activeKey
    || head.members.some((member) => ribbonMemberNodeKey(head, member) === activeKey));
  const arrow = (
    <span className="quick-look-ribbon__arrow" aria-hidden="true">
      {t("quickLook.chainArrow")}
    </span>
  );
  return (
    <div
      className="paimon-picture-revision-map"
      aria-label={t("paimon.picture.revisionStructure")}
      role="group"
    >
      <div className={cx("paimon-picture-revision-scope", activeKey !== null && "is-related")}>
        <span className="paimon-picture-revision-scope__label">{t("paimon.picture.boundSnapshot")}</span>
        <div className="paimon-picture-revision-scope__node">
          <RibbonHeadChip head={tree.root} hoverKey={activeKey} destinations={metadataDestinations} />
        </div>
        <dl className="paimon-picture-revision-scope__facts">
          <div><dt>{t("paimon.picture.files")}</dt><dd>{formats.number(total.leaves)}</dd></div>
          <div><dt>{t("paimon.picture.bytes")}</dt><dd>{formats.bytes(total.bytes)}</dd></div>
        </dl>
      </div>
      <div className="paimon-picture-revision-body">
        <section className="paimon-picture-revision-metadata" aria-label={t("quickLook.ribbon")}>
          <div className="paimon-picture-revision-section-title"><WorkbenchIcon name="manifest" />{t("quickLook.ribbon")}</div>
          <ul className="paimon-picture-lineage__branches">
            {tree.branches.map((head) => (
              <li className={cx("paimon-picture-lineage__branch", (head === activeBranch || activeKey === rootKey) && "is-related")} key={head.key}>
                <RibbonHeadChip head={head} hoverKey={activeKey} between={arrow} destinations={metadataDestinations} />
              </li>
            ))}
          </ul>
        </section>
        <section className="paimon-picture-revision-distribution" aria-label={t("paimon.picture.matrix")}>
          <div className="paimon-picture-revision-section-title"><WorkbenchIcon name="bucket" />{t("paimon.picture.matrix")}</div>
          {children}
        </section>
      </div>
    </div>
  );
}
