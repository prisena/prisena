import { useMemo, useSyncExternalStore, type MouseEvent, type ReactNode } from "react";
import { useI18n } from "../../i18n";
import type { QuickLookLoad, QuickLookRibbonHead } from "../../types";
import { QuickLookRibbon, RibbonHeadChip } from "../quicklook/QuickLookRibbon";
import { ribbonNodeKey, withinHead } from "../quicklook/quickLookModel";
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
  onOpenMetadata,
}: {
  ribbon: readonly QuickLookRibbonHead[] | null;
  hoverKey: string | null;
  pinnedKey: string | null;
  pointer: TipStore;
  /**
   * The bound revision's own Active files and Stored bytes (ADR-0129), or
   * `null` where the card holds no reading of them at all — a layout the Open
   * budget cut retains its lineage and no crossing, and a scope strip that
   * printed the margin of no rows would state a confident zero for a revision
   * it could not read (Phase 13, V7).
   */
  total: QuickLookLoad | null;
  children: ReactNode;
  metadataDestinations?: ReadonlyMap<string, string | null>;
  /**
   * Where a metadata chip goes, when this map is the layout of a shared picture
   * whose own delegation would otherwise pin or drill the chip instead.
   *
   * The handler sits on the two regions that hold chips rather than on the map,
   * because the map also wraps the picture's grid and totals: a click it
   * answered there would never reach the one delegated path that owns them.
   */
  onOpenMetadata?(nodeKey: string): boolean;
}) {
  const { t, formats } = useI18n();
  // A chip whose destination this map opened is a click the picture around it
  // must not see a second time; one it cannot open falls through to the
  // picture's own rules, exactly as it did when the matrix owned both.
  const openMetadata = (event: MouseEvent<HTMLElement>) => {
    const key = event.target instanceof Element
      ? event.target.closest<HTMLElement>("[data-node]")?.dataset.node ?? null
      : null;
    if (key !== null && onOpenMetadata?.(key)) event.stopPropagation();
  };
  // Only this bounded metadata map subscribes to immediate hover. The large
  // matrix remains memoized and the Tab still receives only a rested node.
  const pointedKey = useSyncExternalStore(pointer.subscribe, pointer.get, pointer.get);
  const activeKey = pointedKey ?? hoverKey ?? pinnedKey;
  const tree = useMemo(() => paimonLineageTree(ribbon), [ribbon]);
  // One arrow element for the map's whole life. A fresh element per render is a
  // new `between` prop on every branch, which is a prop change every memoised
  // chip has to re-render for — and this map re-renders on every pointer
  // crossing in the matrix beside it (ADR-0129).
  const arrow = useMemo(() => (
    <span className="quick-look-ribbon__arrow" aria-hidden="true">
      {t("quickLook.chainArrow")}
    </span>
  ), [t]);
  if (tree === null) {
    return <>
      {ribbon !== null && ribbon.length > 0 && (
        <div className="paimon-picture-lineage-flat" onClick={openMetadata}>
          <QuickLookRibbon ribbon={ribbon} hoverKey={activeKey} />
        </div>
      )}
      {children}
    </>;
  }
  const rootKey = ribbonNodeKey(tree.root);
  return (
    <div
      className="paimon-picture-revision-map"
      aria-label={t("paimon.picture.revisionStructure")}
      role="group"
    >
      <div
        className={cx("paimon-picture-revision-scope", activeKey !== null && "is-related")}
        onClick={openMetadata}
      >
        <span className="paimon-picture-revision-scope__label">{t("paimon.picture.boundSnapshot")}</span>
        <div className="paimon-picture-revision-scope__node">
          {/* Every chip is handed only the part of the active key that names
            * it, so a crossing re-renders the branch the pointer left and the
            * one it entered rather than the whole lineage (Phase 13). */}
          <RibbonHeadChip
            head={tree.root}
            hoverKey={withinHead(activeKey, tree.root)}
            destinations={metadataDestinations}
          />
        </div>
        {total !== null && (
          <dl className="paimon-picture-revision-scope__facts">
            <div><dt>{t("paimon.picture.files")}</dt><dd>{formats.number(total.leaves)}</dd></div>
            <div><dt>{t("paimon.picture.bytes")}</dt><dd>{formats.bytes(total.bytes)}</dd></div>
          </dl>
        )}
      </div>
      <div className="paimon-picture-revision-body">
        <section
          className="paimon-picture-revision-metadata"
          aria-label={t("quickLook.ribbon")}
          onClick={openMetadata}
        >
          <div className="paimon-picture-revision-section-title"><WorkbenchIcon name="manifest" />{t("quickLook.ribbon")}</div>
          <ul className="paimon-picture-lineage__branches">
            {tree.branches.map((head) => {
              const within = withinHead(activeKey, head);
              return (
                <li
                  className={cx(
                    "paimon-picture-lineage__branch",
                    (within !== null || activeKey === rootKey) && "is-related",
                  )}
                  key={head.key}
                >
                  <RibbonHeadChip
                    head={head}
                    hoverKey={within}
                    between={arrow}
                    destinations={metadataDestinations}
                  />
                </li>
              );
            })}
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
