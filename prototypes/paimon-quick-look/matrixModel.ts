// PROTOTYPE / THROWAWAY. The heat matrix, generalised to every target kind.
//
// A matrix needs two axes whose product cells carry bytes. Three formats have
// two such layers of their own — Paimon partition × bucket, Parquet row group ×
// column, ORC stripe × column — and there a cell IS a node the icicle also
// draws. The others have one layer that crosses the table (a partition, a
// block) and nothing beneath it that crosses too: a Hudi file group never
// spans partitions, an Iceberg partition holds files and nothing else. For
// those the second axis is a *classification* of the leaves — a size band, a
// file role — which is a reading of each file, not a structure the format
// wrote, and the source says so in `columnsNative` and its note. CSV has no
// axis at all and returns null.
//
// The source (axes and the rule that places a leaf) is separated from the
// layout (folding and cells) so a view can open one folded range — lay the
// same source out over that range's members — without rebuilding the axes.
// Browser Mock only.

import { sumLoad, type Load } from "./quickLookModel";
import { shortBytes, type LakeNode, type LakeTable } from "./lakeModel";

export interface MatrixHead {
  key: string;
  label: string;
  short: string;
  /** The structural node this head IS, when the axis is a layer of the format. */
  node: LakeNode | null;
  /** How many heads were folded into this one to keep the axis drawable. */
  folded: number;
  /** The heads a folded head stands for; opening the range lays them out. */
  members?: MatrixHead[];
}

export interface MatrixCell {
  key: string;
  row: MatrixHead;
  column: MatrixHead;
  load: Load;
  /** The structural node the cell IS, when both axes are layers (a bucket, a column chunk). */
  node: LakeNode | null;
  leaves: LakeNode[];
  marks: string[];
}

interface LeafEntry {
  leaf: LakeNode;
  /** The row node and every node between it and the leaf. */
  chain: LakeNode[];
}

export interface MatrixSource {
  rowKind: string;
  columnKind: string;
  rowsNative: boolean;
  columnsNative: boolean;
  leafKind: string;
  /** How the axes were made, in the format's own terms. */
  note: string;
  rowHeads: MatrixHead[];
  columnHeads: MatrixHead[];
  rowLimit: number;
  /** Which column a leaf falls in, or null to leave it out. */
  columnOf(entry: LeafEntry): string | null;
  /** The node a cell IS, when both axes are layers. */
  cellNode?(rowNode: LakeNode, columnKey: string): LakeNode | null;
}

export interface MatrixSpec {
  rowKind: string;
  columnKind: string;
  rowsNative: boolean;
  columnsNative: boolean;
  rows: MatrixHead[];
  columns: MatrixHead[];
  cells: Map<string, MatrixCell>;
  leafKind: string;
  note: string;
}

/**
 * Past this many heads an axis folds consecutive heads into ranges. Columns
 * share the pane's width, so they fold early; rows scroll, so they fold at the
 * icicle's own limit.
 */
export const COLUMN_LIMIT = 48;
export const ROW_LIMIT = 96;
/** Marks that earn a cell its corner flag. */
const FLAG_MARKS = new Set(["DV", "position deletes", "deletes", "pending clean"]);

function makeHead(key: string, label: string, short: string, node: LakeNode | null = null): MatrixHead {
  return { key, label, short, node, folded: 1 };
}

function foldHeads(heads: MatrixHead[], limit: number): MatrixHead[] {
  if (heads.length <= limit) return heads;
  const size = Math.ceil(heads.length / limit);
  const out: MatrixHead[] = [];
  for (let start = 0; start < heads.length; start += size) {
    const members = heads.slice(start, start + size);
    const first = members[0];
    const last = members[members.length - 1];
    out.push({
      key: `${first.key}..${last.key}`,
      label: `${first.short} → ${last.short}`,
      short: `×${members.length}`,
      node: null,
      folded: members.length,
      members,
    });
  }
  return out;
}

function leavesUnder(node: LakeNode): LeafEntry[] {
  if (node.children.length === 0) return [{ leaf: node, chain: [] }];
  const out: LeafEntry[] = [];
  const visit = (current: LakeNode, chain: LakeNode[]) => {
    if (current.children.length === 0) {
      out.push({ leaf: current, chain });
      return;
    }
    const next = [...chain, current];
    for (const child of current.children) visit(child, next);
  };
  visit(node, []);
  return out;
}

function maxBytes(nodes: readonly LakeNode[]): number {
  let max = 1;
  for (const node of nodes) if (node.bytes > max) max = node.bytes;
  return max;
}

/**
 * Five size bands under a power-of-two ceiling above the largest leaf, so the
 * bands are the same for a fixture of kilobyte files and a table of gigabyte
 * ones. Ordered small → large so a small-file problem fills the left columns.
 */
function sizeBandAxis(leaves: readonly LakeNode[], prefix = "band") {
  const top = 2 ** Math.ceil(Math.log2(maxBytes(leaves)));
  const edges = [top / 16, top / 8, top / 4, top / 2];
  const heads = [
    makeHead(`${prefix}:0`, `< ${shortBytes(edges[0])}`, `<${shortBytes(edges[0])}`),
    makeHead(`${prefix}:1`, `${shortBytes(edges[0])} – ${shortBytes(edges[1])}`, `${shortBytes(edges[0])}+`),
    makeHead(`${prefix}:2`, `${shortBytes(edges[1])} – ${shortBytes(edges[2])}`, `${shortBytes(edges[1])}+`),
    makeHead(`${prefix}:3`, `${shortBytes(edges[2])} – ${shortBytes(edges[3])}`, `${shortBytes(edges[2])}+`),
    makeHead(`${prefix}:4`, `≥ ${shortBytes(edges[3])}`, `${shortBytes(edges[3])}+`),
  ];
  const classify = (bytes: number) => {
    let index = 0;
    while (index < edges.length && bytes >= edges[index]) index += 1;
    return `${prefix}:${index}`;
  };
  return { heads, classify };
}

/** "row group 3 · customer_id" → "customer_id"; "stripe 0 · column 1 · order_id" → "order_id". */
function lastSegment(node: LakeNode): string {
  const parts = node.name.split(" · ");
  return parts[parts.length - 1];
}

/** Column heads from the names of one layer, in order of first appearance. */
function nameAxis(rows: readonly LakeNode[], kind: string): MatrixHead[] {
  const seen = new Map<string, MatrixHead>();
  for (const row of rows) {
    for (const child of row.children) {
      if (child.kind !== kind) continue;
      const name = lastSegment(child);
      if (!seen.has(name)) seen.set(name, makeHead(name, name, name.slice(0, 8)));
    }
  }
  return [...seen.values()];
}

export interface MatrixFocus {
  /** Lay out only these row heads (a folded range opened), or every row. */
  rows?: MatrixHead[];
  columns?: MatrixHead[];
}

/** Fold the axes to fit and count every leaf into its cell. */
export function layoutMatrix(source: MatrixSource, focus: MatrixFocus = {}): MatrixSpec {
  const rows = foldHeads(focus.rows ?? source.rowHeads, source.rowLimit);
  const columns = foldHeads(focus.columns ?? source.columnHeads, COLUMN_LIMIT);
  const columnIndex = new Map<string, MatrixHead>();
  for (const column of columns) {
    for (const member of column.members ?? [column]) columnIndex.set(member.key, column);
  }
  const cells = new Map<string, MatrixCell>();
  for (const row of rows) {
    for (const member of row.members ?? [row]) {
      const rowNode = member.node;
      if (!rowNode) continue;
      for (const entry of leavesUnder(rowNode)) {
        const columnKey = source.columnOf(entry);
        if (columnKey === null) continue;
        const column = columnIndex.get(columnKey);
        if (!column) continue;
        const key = `${row.key}|${column.key}`;
        let cell = cells.get(key);
        if (!cell) {
          cell = {
            key,
            row,
            column,
            load: { bytes: 0, records: 0, deleteRecords: 0, fileCount: 0 },
            node: null,
            leaves: [],
            marks: [],
          };
          cells.set(key, cell);
        }
        cell.leaves.push(entry.leaf);
        for (const node of [entry.leaf, ...entry.chain]) {
          for (const mark of node.marks) {
            if (FLAG_MARKS.has(mark) && !cell.marks.includes(mark)) cell.marks.push(mark);
          }
        }
      }
    }
  }
  for (const cell of cells.values()) {
    const single = cell.row.folded === 1 && cell.column.folded === 1 && cell.row.node;
    const native = single && source.cellNode ? source.cellNode(cell.row.node as LakeNode, cell.column.key) : null;
    cell.node = native;
    cell.load = native ? sumLoad([native]) : sumLoad(cell.leaves);
  }
  return {
    rowKind: source.rowKind,
    columnKind: source.columnKind,
    rowsNative: source.rowsNative,
    columnsNative: source.columnsNative,
    rows,
    columns,
    cells,
    leafKind: source.leafKind,
    note: source.note,
  };
}

export function matrixSource(table: LakeTable): MatrixSource | null {
  const root = table.root;
  const partitionHeads = () => root.children.map((node) => makeHead(node.id, node.label, node.short, node));

  switch (table.format) {
    case "csv":
      return null;

    case "paimon": {
      const ids = new Set<string>();
      for (const partition of root.children) {
        for (const bucket of partition.children) ids.add(bucket.short);
      }
      const columnHeads = [...ids]
        .sort((a, b) => Number(a.slice(1)) - Number(b.slice(1)))
        .map((short) => makeHead(short, `bucket ${short.slice(1)}`, short));
      return {
        rowKind: "Partition",
        columnKind: "Bucket",
        rowsNative: true,
        columnsNative: true,
        leafKind: "Data file",
        note: "Both axes are layers of the format: a cell is one bucket coordinate, the same node the icicle's third row draws.",
        rowHeads: partitionHeads(),
        columnHeads,
        rowLimit: ROW_LIMIT,
        columnOf: (entry) => entry.chain.find((node) => node.kind === "Bucket")?.short ?? null,
        cellNode: (rowNode, key) => rowNode.children.find((bucket) => bucket.short === key) ?? null,
      };
    }

    case "parquet":
      return {
        rowKind: "Row group",
        columnKind: "Column",
        rowsNative: true,
        columnsNative: true,
        leafKind: "Page",
        note: "Both axes are layers of the format: a cell is one column chunk — the classic Parquet reading, row groups down and columns across.",
        rowHeads: root.children.map((group) => makeHead(group.id, group.label, group.short, group)),
        columnHeads: nameAxis(root.children, "Column chunk"),
        rowLimit: ROW_LIMIT,
        columnOf: (entry) => {
          const chunk = entry.chain.find((node) => node.kind === "Column chunk");
          return chunk ? lastSegment(chunk) : null;
        },
        cellNode: (rowNode, key) => rowNode.children.find((chunk) => lastSegment(chunk) === key) ?? null,
      };

    case "orc":
      return {
        rowKind: "Stripe",
        columnKind: "Column",
        rowsNative: true,
        columnsNative: true,
        leafKind: "Stream",
        note: "Both axes are layers of the format: a cell is one column of one stripe, its bytes the sum of that column's index and data streams.",
        rowHeads: root.children.map((stripe) => makeHead(stripe.id, stripe.label, stripe.short, stripe)),
        columnHeads: nameAxis(root.children, "Column"),
        rowLimit: ROW_LIMIT,
        columnOf: (entry) => {
          const column = entry.chain.find((node) => node.kind === "Column");
          return column ? lastSegment(column) : null;
        },
        cellNode: (rowNode, key) => rowNode.children.find((column) => lastSegment(column) === key) ?? null,
      };

    case "iceberg": {
      const dataFiles = root.children.flatMap((partition) => partition.children.filter((file) => file.kind === "Data file"));
      const bands = sizeBandAxis(dataFiles);
      return {
        rowKind: "Partition",
        columnKind: "File class",
        rowsNative: true,
        columnsNative: false,
        leafKind: "Data file",
        note: "Iceberg has no second layer under a partition, so the columns are size bands of its data files — a reading of each file, not a layer the format wrote — plus one class for delete files.",
        rowHeads: partitionHeads(),
        columnHeads: [...bands.heads, makeHead("deletes", "delete files", "del")],
        rowLimit: ROW_LIMIT,
        columnOf: (entry) => (entry.leaf.kind === "Delete file" ? "deletes" : bands.classify(entry.leaf.bytes)),
      };
    }

    case "delta": {
      const bands = sizeBandAxis(root.children.flatMap((partition) => partition.children));
      return {
        rowKind: "Partition",
        columnKind: "Size band",
        rowsNative: true,
        columnsNative: false,
        leafKind: "Data file",
        note: "Delta has no second layer under a partition, so the columns are size bands of its files — a reading of each file, not a layer. The small-file problem is the left-hand columns filling up.",
        rowHeads: partitionHeads(),
        columnHeads: bands.heads,
        rowLimit: ROW_LIMIT,
        columnOf: (entry) => bands.classify(entry.leaf.bytes),
      };
    }

    case "hudi":
      return {
        rowKind: "Partition",
        columnKind: "File role",
        rowsNative: true,
        columnsNative: false,
        leafKind: "File",
        note: "Hudi's second layer, the file group, never crosses partitions, so the columns are file roles inside each partition's slices — a reading, not a layer. Compaction debt is the log column outweighing the base column.",
        rowHeads: partitionHeads(),
        columnHeads: [
          makeHead("base", "base files · latest slice", "base"),
          makeHead("log", "log files · latest slice", "log"),
          makeHead("previous", "previous slices · pending clean", "prev"),
        ],
        rowLimit: ROW_LIMIT,
        columnOf: (entry) => {
          const slice = entry.chain.find((node) => node.kind === "File slice");
          if (!slice) return null;
          if (!slice.marks.includes("latest")) return "previous";
          return entry.leaf.marks.includes("base") ? "base" : "log";
        },
      };

    case "avro": {
      const bands = sizeBandAxis(root.children);
      return {
        rowKind: "Block range",
        columnKind: "Size band",
        rowsNative: false,
        columnsNative: false,
        leafKind: "Data block",
        note: "Avro has one layer — blocks in file order — so the rows are ranges of that order and the columns are size bands: a histogram of two readings of the same blocks, not a structure Avro wrote.",
        rowHeads: root.children.map((block) => makeHead(block.id, block.label, block.short, block)),
        columnHeads: bands.heads,
        rowLimit: 24,
        columnOf: (entry) => bands.classify(entry.leaf.bytes),
      };
    }
  }
}

/** The whole table laid out, for callers that never open a range. */
export function matrixFor(table: LakeTable): MatrixSpec | null {
  const source = matrixSource(table);
  return source ? layoutMatrix(source) : null;
}

// ---- the layers beneath the table: what a page's subject crosses -----------------
//
// Owner's rule (2026-09-02): Parquet crosses column chunk × page ordinal; every
// other format crosses the subject's children × a *role* of the leaves. When
// the children are themselves leaves there is nothing beneath them to count
// into a row, so the row is the subject itself: a bucket × its levels, a
// column chunk × its pages, a slice × base or log.

function factOf(node: LakeNode, term: string): string | undefined {
  return node.facts.find(([name]) => name === term)?.[1];
}

interface LayerAxis {
  columnKind: string;
  native: boolean;
  note: string;
  heads: MatrixHead[];
  columnOf(entry: LeafEntry): string | null;
  cellNode?(rowNode: LakeNode, columnKey: string): LakeNode | null;
}

function allLeaves(node: LakeNode): LakeNode[] {
  return leavesUnder(node).map((entry) => entry.leaf);
}

function layerAxis(table: LakeTable, subject: LakeNode): LayerAxis | null {
  const leaves = allLeaves(subject);
  switch (table.format) {
    case "csv":
    case "avro":
      return null;

    case "parquet": {
      // Position in the chunk: the dictionary page first, then data pages in
      // the order the writer laid them down. A cell IS a page.
      let dataPages = 0;
      let dictionary = false;
      const chunks = subject.kind === "Column chunk" ? [subject] : subject.children;
      for (const chunk of chunks) {
        const pages = chunk.children.filter((page) => !page.marks.includes("dictionary"));
        dataPages = Math.max(dataPages, pages.length);
        if (chunk.children.some((page) => page.marks.includes("dictionary"))) dictionary = true;
      }
      const heads = [
        ...(dictionary ? [makeHead("dict", "dictionary page", "dict")] : []),
        ...Array.from({ length: dataPages }, (_, index) => makeHead(`p${index}`, `data page ${index}`, `p${index}`)),
      ];
      const position = (chunk: LakeNode, page: LakeNode) => {
        if (page.marks.includes("dictionary")) return "dict";
        const index = chunk.children.filter((item) => !item.marks.includes("dictionary")).indexOf(page);
        return index === -1 ? null : `p${index}`;
      };
      return {
        columnKind: "Page",
        native: true,
        note: "Both axes are layers of the format: a cell is one page, in the order the writer laid them down; a dictionary page comes first.",
        heads,
        columnOf: (entry) => {
          const chunk = entry.chain.find((node) => node.kind === "Column chunk") ?? subject;
          return position(chunk, entry.leaf);
        },
        cellNode: (rowNode, key) => rowNode.children.find((page) => position(rowNode, page) === key) ?? null,
      };
    }

    case "orc": {
      // A stream kind is structural: one stream per kind per column, index
      // kinds first. A cell IS a stream.
      const seen: string[] = [];
      for (const leaf of leaves) {
        const kind = factOf(leaf, "Kind");
        if (kind && !seen.includes(kind)) seen.push(kind);
      }
      const isIndex = (kind: string) => kind === "ROW_INDEX" || kind.startsWith("BLOOM");
      const ordered = [...seen.filter(isIndex), ...seen.filter((kind) => !isIndex(kind))];
      return {
        columnKind: "Stream kind",
        native: true,
        note: "Both axes are layers of the format: a cell is one stream — index kinds first, then the data kinds a column writes.",
        heads: ordered.map((kind) => makeHead(kind, kind, kind.slice(0, 6))),
        columnOf: (entry) => factOf(entry.leaf, "Kind") ?? null,
        cellNode: (rowNode, key) => rowNode.children.find((stream) => factOf(stream, "Kind") === key) ?? null,
      };
    }

    case "paimon": {
      const levels = new Set<number>();
      for (const leaf of leaves) {
        const mark = leaf.marks.find((item) => /^L\d+$/.test(item));
        if (mark) levels.add(Number(mark.slice(1)));
      }
      return {
        columnKind: "Level",
        native: false,
        note: "Columns are the LSM levels of the data files in each row — a reading of each file, not a layer. L0 is fresh writes; the highest level is fully compacted.",
        heads: [...levels].sort((a, b) => a - b).map((level) => makeHead(`L${level}`, `level ${level}`, `L${level}`)),
        columnOf: (entry) => entry.leaf.marks.find((item) => /^L\d+$/.test(item)) ?? null,
      };
    }

    case "iceberg":
      return {
        columnKind: "File class",
        native: false,
        note: "Columns are the two things an Iceberg partition holds — data files and delete files — a reading of each file, not a layer.",
        heads: [makeHead("data", "data files", "data"), makeHead("deletes", "delete files", "del")],
        columnOf: (entry) => (entry.leaf.kind === "Delete file" ? "deletes" : "data"),
      };

    case "delta":
      return {
        columnKind: "File class",
        native: false,
        note: "Columns are whether a file carries a deletion vector — a reading of each file, not a layer Delta wrote.",
        heads: [makeHead("data", "data files", "data"), makeHead("dv", "with deletion vector", "DV")],
        columnOf: (entry) => (entry.leaf.marks.includes("DV") ? "dv" : "data"),
      };

    case "hudi":
      return {
        columnKind: "File role",
        native: false,
        note: "Columns are file roles inside the slices — base, log, previous slice — a reading, not a layer. Compaction debt is the log column outweighing base.",
        heads: [
          makeHead("base", "base files · latest slice", "base"),
          makeHead("log", "log files · latest slice", "log"),
          makeHead("previous", "previous slices · pending clean", "prev"),
        ],
        columnOf: (entry) => {
          const slice = entry.chain.find((node) => node.kind === "File slice")
            ?? (subject.kind === "File slice" ? subject : undefined);
          if (!slice) return null;
          if (!slice.marks.includes("latest")) return "previous";
          return entry.leaf.marks.includes("base") ? "base" : "log";
        },
      };
  }
}

/**
 * The matrix a layer page draws: the table's own axes at the root, and beneath
 * it the subject's children (or the subject itself, when its children are
 * leaves) crossed with the format's role axis. Null when there is nothing to
 * cross — a leaf, or a format with no roles.
 */
export function matrixSourceFor(table: LakeTable, subject: LakeNode, depth: number): MatrixSource | null {
  if (depth === 0) return matrixSource(table);
  if (subject.children.length === 0) return null;
  const axis = layerAxis(table, subject);
  if (!axis || axis.heads.length === 0) return null;
  const childrenAreLeaves = subject.children.every((child) => child.children.length === 0);
  const rowNodes = childrenAreLeaves ? [subject] : subject.children;
  return {
    rowKind: rowNodes[0].kind,
    columnKind: axis.columnKind,
    rowsNative: true,
    columnsNative: axis.native,
    leafKind: table.leafKind,
    note: axis.note,
    rowHeads: rowNodes.map((node) => makeHead(node.id, node.label, node.short, node)),
    columnHeads: axis.heads,
    rowLimit: ROW_LIMIT,
    columnOf: axis.columnOf,
    cellNode: axis.cellNode,
  };
}
