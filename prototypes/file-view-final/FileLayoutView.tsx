// PROTOTYPE / THROWAWAY. The file's layout, drawn where the Quick Look's
// metadata lineage ribbon was (round six; the owner chose variant B, the
// byte map and the reference tree).
//
// The ribbon drew "Footer → Column index → Offset index → Bloom filters" as a
// chain. That chain is not the structure: the file's tail locates the footer,
// the footer lists the row groups, each row group its column chunks, and each
// column chunk locates its own pages, bloom filter, column index entry and
// offset index entry. This view draws the file to scale in byte order from its
// footer's declarations (`fileLayout.ts`), then those references as a tree
// with each structure's share of the file.
//
// Hovering a node lights what it locates; hovering a Row Group's run points
// the Tab at its page, so the matrix and the Outline light it too, and a
// pointer from either lights the run here. A Row Group's pages open its page.
import { useMemo, useState, useSyncExternalStore, type CSSProperties, type ReactNode } from "react";
import { useI18n } from "../../src/i18n";
import { cx } from "../../src/shared/classNames";
import { parquetPageDescriptor } from "../../src/formats/frontend/parquetQuickLook";
import type { DocumentBlockRenderInput } from "../../src/components/document/documentBlockRenderer";
import {
  fixtureFileLayout,
  rowGroupOfPage,
  type FileLayout,
  type LayoutRegion,
  type RegionKind,
} from "./fileLayout";

/** A node of the references, as a reader follows them from the tail. */
type NodeKey = "tail" | "footer" | "rowGroups" | "columnChunks" | "pages" | "bloomFilters" | "columnIndex" | "offsetIndex";

/** What each node locates, and so lights on the strip. */
const LOCATES: Readonly<Record<NodeKey, readonly RegionKind[]>> = {
  tail: ["tail", "footer"],
  footer: ["footer", "pages", "bloomFilters", "columnIndex", "offsetIndex"],
  rowGroups: ["pages", "bloomFilters", "columnIndex", "offsetIndex"],
  columnChunks: ["pages", "bloomFilters", "columnIndex", "offsetIndex"],
  pages: ["pages"],
  bloomFilters: ["bloomFilters"],
  columnIndex: ["columnIndex"],
  offsetIndex: ["offsetIndex"],
};

const LEAVES = ["pages", "bloomFilters", "columnIndex", "offsetIndex"] as const;

const KIND_LABEL: Readonly<Record<RegionKind, string>> = {
  magic: "Magic",
  pages: "Pages",
  bloomFilters: "Bloom filters",
  columnIndex: "Column index",
  offsetIndex: "Offset index",
  footer: "Footer",
  tail: "Tail",
  undeclared: "Not declared",
};

/** The footer field (or the fixed position) that says where a region is. */
const LOCATED_BY: Readonly<Record<RegionKind, string>> = {
  magic: "Fixed: the first 4 bytes",
  pages: "ColumnMetaData.dictionary_page_offset · data_page_offset",
  bloomFilters: "ColumnMetaData.bloom_filter_offset · bloom_filter_length",
  columnIndex: "ColumnChunk.column_index_offset · column_index_length",
  offsetIndex: "ColumnChunk.offset_index_offset · offset_index_length",
  footer: "The tail: footer length (4 bytes), then PAR1",
  tail: "Fixed: the last 8 bytes",
  undeclared: "Nothing: no declaration covers these bytes",
};

/** What a node of the references carries: its class and the hover that lights what it locates. */
interface NodeProps {
  readonly className: string | undefined;
  onMouseEnter(): void;
  onMouseLeave(): void;
  onFocus(): void;
  onBlur(): void;
}

interface Tip { readonly region: LayoutRegion; readonly x: number; readonly y: number }

export function FileLayoutView({ input }: { input: DocumentBlockRenderInput }) {
  const { formats } = useI18n();
  const layout = fixtureFileLayout();
  const { pointer, openLink, live } = input;
  const pointed = useSyncExternalStore(pointer.subscribe, pointer.current, pointer.current);
  const pointedRowGroup = rowGroupOfPage(pointed);
  const [tip, setTip] = useState<Tip | null>(null);
  const [node, setNode] = useState<NodeKey | null>(null);

  const lit = useMemo((): ReadonlySet<string> | null => {
    if (node !== null) {
      const kinds = LOCATES[node];
      return new Set(layout.regions.filter((region) => kinds.includes(region.kind)).map((region) => region.key));
    }
    if (tip !== null) return new Set([tip.region.key]);
    if (pointedRowGroup !== null) {
      return new Set(layout.regions.filter((region) => region.rowGroup === pointedRowGroup).map((region) => region.key));
    }
    return null;
  }, [layout, node, pointedRowGroup, tip]);

  const share = (bytes: number) => `${formats.decimal((bytes / layout.fileSize) * 100, bytes / layout.fileSize < 0.1 ? 1 : 0)}%`;
  const enter = (region: LayoutRegion, element: HTMLElement) => {
    const rect = element.getBoundingClientRect();
    setTip({ region, x: Math.min(Math.max(rect.left + rect.width / 2, 170), window.innerWidth - 170), y: rect.top });
    if (region.rowGroup !== null) pointer.point(`row-group:${region.rowGroup}`);
  };
  const leave = (region: LayoutRegion) => {
    setTip((current) => (current?.region.key === region.key ? null : current));
    if (region.rowGroup !== null && pointer.current() === `row-group:${region.rowGroup}`) pointer.point(null);
  };
  const open = (rowGroup: number) => {
    if (!live) return;
    openLink({ kind: "deferredPage", page: parquetPageDescriptor({ kind: "parquetRowGroup", rowGroup }) }, `Row Group #${rowGroup}`);
  };
  const nodeProps = (key: NodeKey): NodeProps => ({
    className: cx("fvf-node", node === key && "is-hover"),
    onMouseEnter: () => setNode(key),
    onMouseLeave: () => setNode((current) => (current === key ? null : current)),
    onFocus: () => setNode(key),
    onBlur: () => setNode((current) => (current === key ? null : current)),
  });
  const undeclared = layout.totals.undeclared.bytes;

  return (
    <section className="fvf-lineage" aria-label="File layout">
      <header className="fvf-lineage__head">
        <span className="fvf-lineage__name">File layout</span>
        <span className="fvf-lineage__total">
          {formats.number(layout.fileSize)} B · {undeclared === 0
            ? "every byte accounted for"
            : `${formats.bytes(undeclared)} not declared`}
        </span>
      </header>
      <Strip layout={layout} lit={lit} onEnter={enter} onLeave={leave} onOpen={open} share={share} />
      {/* The column chunks and the four structures they locate are one hub
        * that wraps as a unit, so a narrow pane never hangs the branches off
        * the wrong node. */}
      <div className="fvf-tree">
        <TreeNode props={nodeProps("tail")} kind="tail" label="Tail" value={formats.bytes(8)} />
        <Arrow />
        <TreeNode props={nodeProps("footer")} kind="footer" label="Footer"
          value={`v${layout.version} · ${formats.bytes(layout.footerLength)} · ${share(layout.footerLength)}`} />
        <Arrow />
        <TreeNode props={nodeProps("rowGroups")} label="Row groups" value={formats.number(layout.rowGroups)} />
        <span className="fvf-tree__hub">
          <Arrow />
          <TreeNode props={nodeProps("columnChunks")} label="Column chunks" value={formats.number(layout.columnChunks)} />
          <ul className="fvf-tree__fan">
            {LEAVES.map((kind) => {
              const bytes = layout.totals[kind].bytes;
              return (
                <li key={kind}>
                  <button type="button" {...nodeProps(kind)}>
                    <Swatch kind={kind} />
                    <span className="fvf-leaf__name">{KIND_LABEL[kind]}</span>
                    <span className="fvf-leaf__bytes">{formats.bytes(bytes)}</span>
                    <span className="fvf-leaf__bar" aria-hidden="true">
                      <i className={`is-${kind}`} style={{ width: `${(bytes / layout.fileSize) * 100}%` }} />
                    </span>
                    <span className="fvf-leaf__share">{share(bytes)}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </span>
      </div>
      {tip !== null && <RegionTip tip={tip} layout={layout} share={share} />}
    </section>
  );
}

function Strip({ layout, lit, onEnter, onLeave, onOpen, share }: {
  layout: FileLayout;
  lit: ReadonlySet<string> | null;
  onEnter(region: LayoutRegion, element: HTMLElement): void;
  onLeave(region: LayoutRegion): void;
  onOpen(rowGroup: number): void;
  share(bytes: number): string;
}) {
  const { formats } = useI18n();
  return (
    <div className={cx("fvf-strip", lit !== null && "has-lit")} role="group"
      aria-label={`The file in byte order, ${formats.number(layout.fileSize)} bytes`}>
      {layout.regions.map((region) => {
        const bytes = region.to - region.from;
        const style: CSSProperties = { flexGrow: bytes };
        const drill = region.kind === "pages" && region.rowGroup !== null;
        const label = drill ? String(region.rowGroup) : region.kind === "footer" ? "Footer" : null;
        const name = `${regionTitle(region)}, ${formats.bytes(bytes)} (${share(bytes)}), bytes ${formats.number(region.from)} to ${formats.number(region.to)}`;
        const handlers = {
          onMouseEnter: (event: { currentTarget: HTMLElement }) => onEnter(region, event.currentTarget),
          onMouseLeave: () => onLeave(region),
        };
        const className = cx("fvf-seg", `is-${region.kind}`, lit?.has(region.key) && "is-lit");
        return drill ? (
          <button key={region.key} type="button" className={className} style={style} aria-label={`Open ${name}`}
            onClick={() => onOpen(region.rowGroup!)}
            onFocus={(event) => onEnter(region, event.currentTarget)} onBlur={() => onLeave(region)} {...handlers}>
            {label !== null && <span className="fvf-seg__label">{label}</span>}
          </button>
        ) : (
          <span key={region.key} className={className} style={style} role="img" aria-label={name} {...handlers}>
            {label !== null && <span className="fvf-seg__label">{label}</span>}
          </span>
        );
      })}
    </div>
  );
}

function regionTitle(region: LayoutRegion): string {
  if (region.kind === "pages" && region.rowGroup !== null) return `Row Group #${region.rowGroup} · pages`;
  if (region.kind === "bloomFilters" && region.rowGroup !== null) return `Row Group #${region.rowGroup} · bloom filters`;
  return KIND_LABEL[region.kind];
}

function RegionTip({ tip, layout, share }: { tip: Tip; layout: FileLayout; share(bytes: number): string }) {
  const { formats } = useI18n();
  const { region } = tip;
  const bytes = region.to - region.from;
  const holds = region.kind === "pages" ? `${formats.number(region.count)} column chunks`
    : region.kind === "bloomFilters" ? `${formats.number(region.count)} filters`
    : region.kind === "columnIndex" || region.kind === "offsetIndex" ? `${formats.number(region.count)} entries, one per column chunk`
    : region.kind === "footer" ? `FileMetaData v${layout.version}`
    : region.kind === "tail" ? `Footer length ${formats.number(layout.footerLength)}, then PAR1`
    : region.kind === "magic" ? "PAR1" : null;
  return (
    <div className="quick-look-tip fvf-lineage__tip" role="status"
      style={{ transform: `translate(${tip.x}px, ${tip.y - 8}px) translate(-50%, -100%)` }}>
      <span className="quick-look-tip__kind">{KIND_LABEL[region.kind]}</span>
      <strong>{regionTitle(region)}</strong>
      <dl>
        <div><dt>Bytes</dt><dd>{formats.number(region.from)} – {formats.number(region.to)}</dd></div>
        <div><dt>Length</dt><dd>{formats.bytes(bytes)} · {share(bytes)}</dd></div>
        {holds !== null && <div><dt>Holds</dt><dd>{holds}</dd></div>}
        <div><dt>Located by</dt><dd className="is-locator">{LOCATED_BY[region.kind]}</dd></div>
      </dl>
    </div>
  );
}

function TreeNode({ props, kind, label, value }: {
  props: NodeProps;
  kind?: RegionKind;
  label: string;
  value: string;
}) {
  return (
    <button type="button" {...props}>
      <span className="fvf-tree__label">{kind !== undefined && <Swatch kind={kind} />}{label}</span>
      <span className="fvf-tree__value">{value}</span>
    </button>
  );
}

function Swatch({ kind }: { kind: RegionKind }): ReactNode {
  return <i className={cx("fvf-swatch", `is-${kind}`)} aria-hidden="true" />;
}

function Arrow(): ReactNode {
  return <span className="fvf-arrow" aria-hidden="true">→</span>;
}
