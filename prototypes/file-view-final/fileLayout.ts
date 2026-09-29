// PROTOTYPE / THROWAWAY. The file's layout as its own footer declares it, the
// reading round six's lineage redesign draws.
//
// `fixture-layout.json` stands in for a Worker projection that does not exist
// yet: it was read once from `test-data/prisena-demo.parquet` (the file the
// Browser Mock recordings replay) by a one-off example over parquet 58.4's
// `ColumnChunkMetaData`. Every range below is a footer declaration or the
// file's tail; nothing is measured by reading the regions themselves. The
// derivation is the one the Worker would run over its retained metadata.
import fixture from "./fixture-layout.json";

/** One declared region kind, in the order a Parquet writer lays them out. */
export type RegionKind =
  | "magic"
  | "pages"
  | "bloomFilters"
  | "columnIndex"
  | "offsetIndex"
  | "footer"
  | "tail"
  | "undeclared";

export interface LayoutRegion {
  readonly key: string;
  readonly kind: RegionKind;
  readonly from: number;
  readonly to: number;
  /** The Row Group whose pages or bloom filters the run holds, where it holds one. */
  readonly rowGroup: number | null;
  /** How many column chunks' page runs, filters or index entries the run holds. */
  readonly count: number;
}

export interface KindTotal {
  readonly bytes: number;
  readonly count: number;
  readonly runs: number;
}

export interface FileLayout {
  readonly source: string;
  readonly fileSize: number;
  readonly footerLength: number;
  readonly version: number;
  readonly rowGroups: number;
  readonly columnChunks: number;
  readonly regions: readonly LayoutRegion[];
  readonly totals: Readonly<Record<RegionKind, KindTotal>>;
  /** Where each run of a kind sits relative to the others, as the file shows it. */
  readonly placement: Readonly<Partial<Record<RegionKind, Placement>>>;
}

/** The placements a writer chooses between (parquet-rs `BloomFilterPosition` among them). */
export type Placement =
  | "fromStart"
  | "afterEachRowGroup"
  | "afterLastRowGroup"
  | "afterColumnIndex"
  | "beforeTail"
  | "atEnds"
  | "interleaved";

type Pair = readonly [number, number] | null;
interface FixtureChunk {
  readonly rg: number;
  readonly col: number;
  readonly path: string;
  readonly pages: readonly [number, number];
  readonly bloom: Pair;
  readonly ci: Pair;
  readonly oi: Pair;
}

interface Span { readonly from: number; readonly to: number; readonly rowGroup: number }

/** Adjacent spans as runs: a run keeps one Row Group only while every span in it names the same one. */
function runs(spans: readonly Span[]): { from: number; to: number; rowGroup: number | null; count: number }[] {
  const sorted = [...spans].sort((a, b) => a.from - b.from);
  const out: { from: number; to: number; rowGroup: number | null; count: number }[] = [];
  for (const span of sorted) {
    const last = out[out.length - 1];
    if (last !== undefined && last.to === span.from) {
      last.to = span.to;
      last.count += 1;
      if (last.rowGroup !== span.rowGroup) last.rowGroup = null;
    } else {
      out.push({ from: span.from, to: span.to, rowGroup: span.rowGroup, count: 1 });
    }
  }
  return out;
}

function derive(): FileLayout {
  // JSON arrays type as number[]; the fixture writes every pair as [offset, length].
  const chunks = fixture.chunks as unknown as readonly FixtureChunk[];
  const { fileSize, footerLength, version } = fixture;
  const spans = (pick: (chunk: FixtureChunk) => Pair): Span[] => chunks.flatMap((chunk) => {
    const pair = pick(chunk);
    return pair === null ? [] : [{ from: pair[0], to: pair[0] + pair[1], rowGroup: chunk.rg }];
  });
  const footerFrom = fileSize - 8 - footerLength;
  const declared: Omit<LayoutRegion, "key">[] = [
    { kind: "magic", from: 0, to: 4, rowGroup: null, count: 1 },
    ...runs(spans((chunk) => chunk.pages)).map((run) => ({ kind: "pages" as const, ...run })),
    ...runs(spans((chunk) => chunk.bloom)).map((run) => ({ kind: "bloomFilters" as const, ...run })),
    ...runs(spans((chunk) => chunk.ci)).map((run) => ({ kind: "columnIndex" as const, ...run })),
    ...runs(spans((chunk) => chunk.oi)).map((run) => ({ kind: "offsetIndex" as const, ...run })),
    { kind: "footer", from: footerFrom, to: fileSize - 8, rowGroup: null, count: 1 },
    { kind: "tail", from: fileSize - 8, to: fileSize, rowGroup: null, count: 1 },
  ];
  declared.sort((a, b) => a.from - b.from);
  // Bytes no declaration covers are said as such, never folded into a neighbour.
  const regions: LayoutRegion[] = [];
  let cursor = 0;
  for (const region of declared) {
    if (region.from > cursor) {
      regions.push({ key: `undeclared:${cursor}`, kind: "undeclared", from: cursor, to: region.from, rowGroup: null, count: 0 });
    }
    regions.push({ ...region, key: `${region.kind}:${region.from}` });
    cursor = Math.max(cursor, region.to);
  }
  if (cursor < fileSize) {
    regions.push({ key: `undeclared:${cursor}`, kind: "undeclared", from: cursor, to: fileSize, rowGroup: null, count: 0 });
  }

  const kinds: RegionKind[] = ["magic", "pages", "bloomFilters", "columnIndex", "offsetIndex", "footer", "tail", "undeclared"];
  const totals = Object.fromEntries(kinds.map((kind) => {
    const of = regions.filter((region) => region.kind === kind);
    return [kind, {
      bytes: of.reduce((sum, region) => sum + region.to - region.from, 0),
      count: of.reduce((sum, region) => sum + region.count, 0),
      runs: of.length,
    }];
  })) as Record<RegionKind, KindTotal>;

  const rowGroups = new Set(chunks.map((chunk) => chunk.rg)).size;
  return {
    source: fixture.source,
    fileSize,
    footerLength,
    version,
    rowGroups,
    columnChunks: chunks.length,
    regions,
    totals,
    placement: placements(regions),
  };
}

/** Where each kind's runs sit, read off the order the regions are in. */
function placements(regions: readonly LayoutRegion[]): Partial<Record<RegionKind, Placement>> {
  const at = (index: number) => regions[index];
  const before = (kind: RegionKind) => regions.map((region, index) => ({ region, index }))
    .filter(({ region }) => region.kind === kind);
  const lastPages = regions.reduce((last, region, index) => (region.kind === "pages" ? index : last), -1);
  const lastData = regions.reduce((last, region, index) => (
    region.kind === "pages" || region.kind === "bloomFilters" ? index : last), -1);
  const out: Partial<Record<RegionKind, Placement>> = { pages: "fromStart", footer: "beforeTail", magic: "atEnds" };
  const blooms = before("bloomFilters");
  if (blooms.length > 0) {
    const eachAfter = blooms.every(({ region, index }) => {
      const previous = at(index - 1);
      return previous?.kind === "pages" && region.rowGroup !== null && previous.rowGroup === region.rowGroup;
    });
    const allAfter = blooms.length === 1 && blooms[0]!.index === lastPages + 1;
    out.bloomFilters = eachAfter ? "afterEachRowGroup" : allAfter ? "afterLastRowGroup" : "interleaved";
  }
  const columnIndex = before("columnIndex");
  if (columnIndex.length === 1) out.columnIndex = columnIndex[0]!.index === lastData + 1 ? "afterLastRowGroup" : "interleaved";
  const offsetIndex = before("offsetIndex");
  if (offsetIndex.length === 1) {
    const previous = at(offsetIndex[0]!.index - 1);
    out.offsetIndex = previous?.kind === "columnIndex" ? "afterColumnIndex"
      : offsetIndex[0]!.index === lastData + 1 ? "afterLastRowGroup" : "interleaved";
  }
  return out;
}

let cached: FileLayout | null = null;

/** The fixture's layout, derived once. */
export function fixtureFileLayout(): FileLayout {
  cached ??= derive();
  return cached;
}

/** The Row Group a page id names, for lighting the region that holds it. */
export function rowGroupOfPage(pageId: string | null): number | null {
  if (pageId === null) return null;
  const match = /^(?:row-group|column-chunk|page|page-detail):(\d+)/.exec(pageId);
  return match === null ? null : Number(match[1]);
}
