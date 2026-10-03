import type { Formatters } from "../../../../../src/format";
import type { MessageKey } from "../../../../../src/i18n";
import type {
  QuickLookAccount,
  QuickLookFileLayout,
  QuickLookIdentity,
  QuickLookRegion,
  QuickLookRegionKind,
} from "./quickLookTypes";
import { rowNodeKey, type QuickLookReadingLine } from "./quickLookModel";

/**
 * The file's layout as the Quick Look draws it (ADR-0156): the pure rules the
 * strip, the reference tree and the node index share.
 *
 * The strip draws every region to scale in byte order; the tree states the
 * references a reader follows from the file's tail — the tail locates the
 * footer, the footer lists the Row Groups, each Row Group its Column Chunks,
 * and each Column Chunk locates its pages, its bloom filter, its column index
 * entry and its offset index entry — with each structure's share of the file.
 */

/** A node of the reference tree, as a reader follows the references from the tail. */
export type LayoutTreeNode =
  | "tail"
  | "footer"
  | "rowGroups"
  | "columnChunks"
  | "pages"
  | "bloomFilters"
  | "columnIndex"
  | "offsetIndex";

/** The four structures each Column Chunk locates: the tree's branches. */
export const LAYOUT_BRANCHES = ["pages", "bloomFilters", "columnIndex", "offsetIndex"] as const satisfies readonly LayoutTreeNode[];

/** What each node of the tree locates, and so lights on the strip. */
const LOCATES: Readonly<Record<LayoutTreeNode, readonly QuickLookRegionKind[]>> = {
  tail: ["tail", "footer"],
  footer: ["footer", "pages", "bloomFilters", "rowGroups", "columnIndex", "offsetIndex"],
  rowGroups: ["pages", "bloomFilters", "rowGroups", "columnIndex", "offsetIndex"],
  columnChunks: ["pages", "bloomFilters", "rowGroups", "columnIndex", "offsetIndex"],
  pages: ["pages", "rowGroups"],
  bloomFilters: ["bloomFilters", "rowGroups"],
  columnIndex: ["columnIndex"],
  offsetIndex: ["offsetIndex"],
};

const REGION_KIND_KEY: Readonly<Record<QuickLookRegionKind, MessageKey>> = {
  magic: "quickLook.layout.kind.magic",
  pages: "quickLook.layout.kind.pages",
  bloomFilters: "quickLook.layout.kind.bloomFilters",
  rowGroups: "quickLook.layout.kind.rowGroups",
  columnIndex: "quickLook.layout.kind.columnIndex",
  offsetIndex: "quickLook.layout.kind.offsetIndex",
  footer: "quickLook.layout.kind.footer",
  tail: "quickLook.layout.kind.tail",
  undeclared: "quickLook.layout.kind.undeclared",
};

/** What says where a region is: the footer field, or the fixed position. */
const LOCATED_BY_KEY: Readonly<Record<QuickLookRegionKind, MessageKey>> = {
  magic: "quickLook.layout.locatedBy.magic",
  pages: "quickLook.layout.locatedBy.pages",
  bloomFilters: "quickLook.layout.locatedBy.bloomFilters",
  rowGroups: "quickLook.layout.locatedBy.rowGroups",
  columnIndex: "quickLook.layout.locatedBy.columnIndex",
  offsetIndex: "quickLook.layout.locatedBy.offsetIndex",
  footer: "quickLook.layout.locatedBy.footer",
  tail: "quickLook.layout.locatedBy.tail",
  undeclared: "quickLook.layout.locatedBy.undeclared",
};

type Translate = (key: MessageKey, values?: Record<string, string>) => string;

export function regionKindKey(kind: QuickLookRegionKind): MessageKey {
  return REGION_KIND_KEY[kind];
}

/** The node key one region answers to: its place in byte order. */
export function layoutRegionKey(index: number): string {
  return `layout:${index}`;
}

/** The node key one node of the reference tree answers to. */
export function layoutTreeKey(node: LayoutTreeNode): string {
  return `layout-tree:${node}`;
}

export function isLayoutKey(key: string): boolean {
  return key.startsWith("layout:") || key.startsWith("layout-tree:");
}

/** A region's bytes, or `null` for a structure placed without a length. */
export function regionBytes(region: QuickLookRegion): number | null {
  return region.end === null ? null : region.end - region.start;
}

/** The one Row Group a region's structures belong to, when it holds one Row Group's. */
export function regionRowGroup(region: QuickLookRegion): number | null {
  const range = region.rowGroups;
  return range !== null && range.first === range.last
    && (region.kind === "pages" || region.kind === "bloomFilters") ? range.first : null;
}

/** The page a region opens: its Row Group's, when it is one Row Group's pages or bloom filters. */
export function regionIdentity(region: QuickLookRegion): QuickLookIdentity | null {
  const rowGroup = regionRowGroup(region);
  return rowGroup === null ? null : { kind: "parquetRowGroup", rowGroup };
}

/**
 * The matrix row each of a Row Group's regions stands for, by region key: the
 * row the card rings while the pointer is on the region, as pointing at the
 * row lights its regions (ADR-0156). A Row Group drawn inside a folded range
 * has no row of its own, so its regions ring nothing.
 */
export function layoutRegionRows(account: QuickLookAccount): ReadonlyMap<string, string> {
  const rows = new Map<number, string>();
  for (const row of account.rows) {
    if (row.identity?.kind === "parquetRowGroup") rows.set(row.identity.rowGroup, rowNodeKey(row));
  }
  const byRegion = new Map<string, string>();
  account.layout?.regions.forEach((region, index) => {
    const rowGroup = regionRowGroup(region);
    const row = rowGroup === null ? undefined : rows.get(rowGroup);
    if (row !== undefined) byRegion.set(layoutRegionKey(index), row);
  });
  return byRegion;
}

/** The Row Group a node of the picture stands for, whatever level it is. */
export function identityRowGroup(identity: QuickLookIdentity | null): number | null {
  if (identity === null) return null;
  switch (identity.kind) {
    case "parquetRowGroup":
    case "parquetColumnChunk":
    case "parquetPage":
      return identity.rowGroup;
    case "parquetColumn":
      return null;
  }
}

/**
 * The regions one key lights: a tree node's every region of what it locates,
 * a region itself, or — for a node that stands for a Row Group, its Column
 * Chunk or its Page, pointed at on the picture or in the Outline — that Row
 * Group's regions. `null` when the key lights nothing here.
 */
export function litRegions(
  layout: QuickLookFileLayout,
  key: string | null,
  rowGroupOf: (key: string) => number | null,
): ReadonlySet<number> | null {
  if (key === null) return null;
  const lit = new Set<number>();
  if (key.startsWith("layout-tree:")) {
    const kinds = LOCATES[key.slice("layout-tree:".length) as LayoutTreeNode] ?? [];
    layout.regions.forEach((region, index) => { if (kinds.includes(region.kind)) lit.add(index); });
  } else if (key.startsWith("layout:")) {
    lit.add(Number(key.slice("layout:".length)));
  } else {
    const rowGroup = rowGroupOf(key);
    if (rowGroup === null) return null;
    layout.regions.forEach((region, index) => {
      const range = region.rowGroups;
      if (range !== null && region.kind !== "columnIndex" && region.kind !== "offsetIndex"
        && range.first <= rowGroup && rowGroup <= range.last) lit.add(index);
    });
  }
  return lit.size === 0 ? null : lit;
}

/**
 * What the layout's head says of the whole file: its bytes, then that every
 * one is declared — or how many are not, and how many structures the footer
 * placed without a length.
 */
export function layoutStatement(layout: QuickLookFileLayout, t: Translate, formats: Formatters): string {
  const undeclared = kindTotal(layout, "undeclared").bytes;
  const unknown = layout.totals.reduce((sum, total) => sum + total.unknownLengths, 0);
  return [
    t("quickLook.layout.fileBytes", { bytes: formats.number(layout.fileBytes) }),
    ...(undeclared === 0 && unknown === 0 ? [t("quickLook.layout.accounted")] : []),
    ...(undeclared === 0 ? [] : [t("quickLook.layout.notDeclared", { bytes: formats.bytes(undeclared) })]),
    ...(unknown === 0 ? [] : [unknown === 1
      ? t("quickLook.layout.lengthsNotDeclaredOne")
      : t("quickLook.layout.lengthsNotDeclared", { count: formats.number(unknown) })]),
  ].join(" · ");
}

/** A share of the file, to one decimal below a tenth and whole above it. */
export function fileShare(bytes: number, layout: QuickLookFileLayout, formats: Formatters): string {
  const fraction = layout.fileBytes === 0 ? 0 : bytes / layout.fileBytes;
  return `${formats.decimal(fraction * 100, fraction < 0.1 ? 1 : 0)}%`;
}

/** What a region is called: its kind, and whose it is when it is one Row Group's or a range of them. */
export function regionTitle(region: QuickLookRegion, t: Translate, formats: Formatters): string {
  const kind = t(regionKindKey(region.kind));
  const range = region.rowGroups;
  if (range === null || region.kind === "columnIndex" || region.kind === "offsetIndex") return kind;
  return range.first === range.last
    ? t("quickLook.layout.ofRowGroup", { kind, rowGroup: formats.number(range.first) })
    : t("quickLook.layout.ofRowGroups", { kind, first: formats.number(range.first), last: formats.number(range.last) });
}

/** The lines a region's tip states: its bytes, its length and share, what it holds and what locates it. */
export function regionLines(
  region: QuickLookRegion,
  layout: QuickLookFileLayout,
  t: Translate,
  formats: Formatters,
): QuickLookReadingLine[] {
  const bytes = regionBytes(region);
  const holds = regionHolds(region, layout, t, formats);
  return [
    bytes === null
      ? { term: t("quickLook.layout.at"), value: formats.number(region.start) }
      : { term: t("quickLook.layout.bytes"), value: t("quickLook.layout.span", {
          start: formats.number(region.start),
          end: formats.number(region.end ?? region.start),
        }) },
    {
      term: t("quickLook.layout.length"),
      value: bytes === null ? t("quickLook.layout.lengthUnknown")
        : `${formats.bytes(bytes)} · ${fileShare(bytes, layout, formats)}`,
    },
    ...(holds === null ? [] : [{ term: t("quickLook.layout.holds"), value: holds }]),
    { term: t("quickLook.layout.locatedBy"), value: t(LOCATED_BY_KEY[region.kind]) },
  ];
}

function regionHolds(
  region: QuickLookRegion,
  layout: QuickLookFileLayout,
  t: Translate,
  formats: Formatters,
): string | null {
  const count = formats.number(region.count);
  const one = region.count === 1;
  switch (region.kind) {
    case "pages":
    case "rowGroups":
      return one ? t("quickLook.layout.holdsChunksOne") : t("quickLook.layout.holdsChunks", { count });
    case "bloomFilters":
      return one ? t("quickLook.layout.holdsFiltersOne") : t("quickLook.layout.holdsFilters", { count });
    case "columnIndex":
    case "offsetIndex":
      return one ? t("quickLook.layout.holdsEntriesOne") : t("quickLook.layout.holdsEntries", { count });
    case "footer":
      return layout.version === null ? null : t("quickLook.layout.holdsFooter", { version: formats.number(layout.version) });
    case "tail":
      return t("quickLook.layout.holdsTail", { footer: formats.number(layout.footerBytes) });
    case "magic":
      return "PAR1";
    case "undeclared":
      return null;
  }
}

/** The bytes, structures and structures of unknown length one kind holds over the whole file. */
export function kindTotal(layout: QuickLookFileLayout, kind: QuickLookRegionKind): { bytes: number; count: number; unknown: number } {
  const total = layout.totals.find((candidate) => candidate.kind === kind);
  return { bytes: total?.bytes ?? 0, count: total?.count ?? 0, unknown: total?.unknownLengths ?? 0 };
}
