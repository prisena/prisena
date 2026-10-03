import { memo, useSyncExternalStore, type CSSProperties } from "react";
import { useI18n } from "../../../../../src/i18n";
import { cx } from "../../../../../src/shared/classNames";
import { WorkbenchIcon } from "../../../../../src/components/primitives/WorkbenchIcon";
import {
  LAYOUT_BRANCHES,
  fileShare,
  kindTotal,
  layoutRegionKey,
  layoutStatement,
  layoutTreeKey,
  litRegions,
  regionBytes,
  regionIdentity,
  regionKindKey,
  regionRowGroup,
  regionTitle,
  type LayoutTreeNode,
} from "./quickLookFileLayout";
import type { TipStore } from "./quickLookPointer";
import type { QuickLookFileLayout, QuickLookRegionKind } from "./quickLookTypes";

/**
 * The file's layout (ADR-0156), where the metadata lineage ribbon was: the
 * file to scale in byte order, then the references a reader follows from its
 * tail as a tree, each of the four structures a Column Chunk locates with its
 * share of the file.
 *
 * Every region and tree node is a node of the picture (`data-node`), so the
 * card's one pointer machinery states its tip, pins it, and — for a Row
 * Group's pages or bloom filters — opens its page and points the Tab at it,
 * which lights the same Row Group in the matrix and the Outline. A node of
 * the tree lights what it locates; a Row Group pointed at anywhere lights its
 * regions here.
 */
export const QuickLookLayout = memo(function QuickLookLayout({
  layout,
  highlighted,
  tipStore,
  rowGroupOf,
}: {
  layout: QuickLookFileLayout;
  /** The rested hover or the Tab's pointer, as the card rings it. */
  highlighted: string | null;
  /** The node under the pointer right now, when the card has a live one. */
  tipStore?: TipStore;
  /** The Row Group a node of the picture stands for, if any. */
  rowGroupOf(key: string): number | null;
}) {
  const { t, formats } = useI18n();
  const live = useSyncExternalStore(tipStore?.subscribe ?? NO_SUBSCRIBE, tipStore?.get ?? NO_KEY, tipStore?.get ?? NO_KEY);
  const lit = litRegions(layout, live ?? highlighted, rowGroupOf);
  return (
    <section className="quick-look-layout" aria-label={t("quickLook.layout.title")}>
      <header className="quick-look-layout__head">
        <span className="quick-look-layout__name">{t("quickLook.layout.title")}</span>
        <span className="quick-look-layout__total">{layoutStatement(layout, t, formats)}</span>
      </header>
      <div className={cx("quick-look-layout__strip", lit !== null && "has-lit")} role="group"
        aria-label={t("quickLook.layout.stripLabel", { bytes: formats.number(layout.fileBytes) })}>
        {layout.regions.map((region, index) => {
          const bytes = regionBytes(region);
          const key = layoutRegionKey(index);
          const title = regionTitle(region, t, formats);
          const rowGroup = regionRowGroup(region);
          const name = bytes === null
            ? t("quickLook.layout.pointLabel", { title, at: formats.number(region.start) })
            : t("quickLook.layout.segmentLabel", {
                title,
                bytes: formats.bytes(bytes),
                share: fileShare(bytes, layout, formats),
              });
          const className = cx(
            "quick-look-layout__segment",
            `is-${region.kind}`,
            bytes === null && "is-point",
            lit?.has(index) && "is-lit",
          );
          // A point has no width of its own: it marks where a structure of
          // unknown length begins, over the undeclared bytes after it.
          const style: CSSProperties | undefined = bytes === null ? undefined : { flexGrow: bytes };
          const label = region.kind === "pages" && rowGroup !== null ? formats.number(rowGroup)
            : region.kind === "footer" ? t("quickLook.layout.kind.footer") : null;
          return regionIdentity(region) === null ? (
            <span key={key} className={className} style={style} data-node={key} role="img" aria-label={name}>
              {label !== null && <span className="quick-look-layout__label" aria-hidden="true">{label}</span>}
            </span>
          ) : (
            <button key={key} type="button" className={className} style={style} data-node={key}
              aria-label={t("quickLook.layout.open", { name })}>
              {label !== null && <span className="quick-look-layout__label" aria-hidden="true">{label}</span>}
            </button>
          );
        })}
      </div>
      {/* The column chunks and the four structures they locate are one unit
        * that wraps together, so a narrow picture never hangs the branches
        * off the wrong node. */}
      <div className="quick-look-layout__tree">
        <TreeNode node="tail" kind="tail" label={t("quickLook.layout.kind.tail")} value={formats.bytes(kindTotal(layout, "tail").bytes)} />
        <span className="quick-look-layout__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
        <TreeNode node="footer" kind="footer" label={t("quickLook.layout.kind.footer")}
          value={[
            ...(layout.version === null ? [] : [t("quickLook.layout.version", { version: formats.number(layout.version) })]),
            formats.bytes(layout.footerBytes),
            fileShare(layout.footerBytes, layout, formats),
          ].join(" · ")} />
        <span className="quick-look-layout__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
        <TreeNode node="rowGroups" label={t("quickLook.axisPlural.rowGroup")} value={formats.number(layout.rowGroups)} />
        <span className="quick-look-layout__hub">
          <span className="quick-look-layout__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
          <TreeNode node="columnChunks" label={t("quickLook.layout.columnChunks")} value={formats.number(layout.columnChunks)} />
          <ul className="quick-look-layout__fan">
            {LAYOUT_BRANCHES.map((kind) => {
              const total = kindTotal(layout, kind);
              return (
                <li key={kind}>
                  <button type="button" className="quick-look-layout__node is-branch" data-node={layoutTreeKey(kind)}>
                    <Swatch kind={kind} />
                    <span className="quick-look-layout__branch-name">{t(regionKindKey(kind))}</span>
                    <span className="quick-look-layout__branch-bytes">{formats.bytes(total.bytes)}</span>
                    <span className="quick-look-layout__bar" aria-hidden="true">
                      <i className={`is-${kind}`} style={{ width: `${layout.fileBytes === 0 ? 0 : (total.bytes / layout.fileBytes) * 100}%` }} />
                    </span>
                    <span className="quick-look-layout__branch-share">{fileShare(total.bytes, layout, formats)}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </span>
      </div>
    </section>
  );
});

function TreeNode({ node, kind, label, value }: {
  node: LayoutTreeNode;
  kind?: QuickLookRegionKind;
  label: string;
  value: string;
}) {
  return (
    <button type="button" className="quick-look-layout__node" data-node={layoutTreeKey(node)}>
      <span className="quick-look-layout__node-label">{kind !== undefined && <Swatch kind={kind} />}{label}</span>
      <span className="quick-look-layout__node-value">{value}</span>
    </button>
  );
}

function Swatch({ kind }: { kind: QuickLookRegionKind }) {
  return <i className={`quick-look-layout__swatch is-${kind}`} aria-hidden="true" />;
}

const NO_SUBSCRIBE = () => () => {};
const NO_KEY = () => null;
