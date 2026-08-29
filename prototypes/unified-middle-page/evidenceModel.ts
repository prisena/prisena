// PROTOTYPE / THROWAWAY. The unified middle-page evidence grammar under test.
//
// Plan: three structurally different unified middle-page grammars — A Evidence
// Spine (single-column narrative), B Containment Navigator (in-page tree +
// canvas), C Account Grid (uniform card dashboard) — each rendering the SAME
// cross-format evidence model (Parquet / Paimon / ORC / CSV / Run) inside the
// production Workbench frame, switchable via ?variant= on
// /unified-middle-page-prototype.html.
//
// The grammar is derived from what the data already agrees on across every
// format (src/types.ts): identity+revision, headline claims with a declared
// whole, evidence sections that always carry coverage + provenance, and a
// page-level boundary account. Only the page composition differs per variant.

import type { WorkbenchIconName } from "../../src/components/primitives/WorkbenchIcon";

/** Structure tone — maps onto the existing `--level-*` frame tokens. */
export type Tone =
  | "file"
  | "schema"
  | "unit" // row group / stripe / block
  | "slice" // column chunk / stream
  | "page"
  | "manifest"
  | "data-file"
  | "snapshot"
  | "run"
  | "data";

/**
 * Coverage is mandatory on every section: a bound that was hit is not a
 * collection of size zero, and absence always carries a reason.
 */
export type Coverage =
  | { status: "complete"; retained: number; of?: number }
  | { status: "window"; offset: number; limit: number; total: number }
  | { status: "sample"; sampledBytes: number; totalBytes: number; truncated: boolean }
  | { status: "notRetained"; reason: string }
  | { status: "unavailable"; reason: string }
  | { status: "conflict"; reason: string };

/** Where a section's evidence came from (PaimonProvenanceClass, generalized). */
export type Provenance =
  | "sourceArtifact"
  | "decoderNative"
  | "accountDerived"
  | "observedRead"
  | "browserMock";

/** One term/value fact. `magnitude.of` is the declared whole that licenses a bar. */
export interface Fact {
  term: string;
  value: string;
  rank?: "lead" | "support" | "trace";
  kind?: "text" | "code" | "status-ok" | "status-warn" | "missing";
  magnitude?: { value: number; of: number };
}

export interface FactGroup {
  title?: string;
  facts: Fact[];
}

export interface FieldNode {
  name: string;
  type: string;
  detail?: string;
  marks?: string[]; // e.g. PK, PARTITION, REQUIRED
  children?: FieldNode[];
}

export interface CollectionColumn {
  key: string;
  label: string;
  align?: "left" | "right";
}

export interface CollectionRow {
  id: string;
  cells: string[];
  state?: "ok" | "warn" | "conflict";
  /** Drill target: another PageNode in the same case. */
  drill?: string;
}

export type SectionBody =
  | { kind: "facts"; groups: FactGroup[] }
  | {
      kind: "collection";
      itemTone: Tone;
      columns: CollectionColumn[];
      rows: CollectionRow[];
    }
  | { kind: "fields"; fields: FieldNode[] }
  | { kind: "bytes"; hex: string }
  | { kind: "raw"; language: "json" | "sql"; text: string; authority: "authoritative" | "derived" };

export interface Section {
  id: string;
  tone: Tone;
  icon: WorkbenchIconName;
  title: string;
  /** The user question this section answers — usable as onboarding copy. */
  question?: string;
  coverage: Coverage;
  provenance: Provenance;
  body: SectionBody;
}

export interface Claim {
  id: string;
  icon: WorkbenchIconName;
  tone: Tone;
  label: string;
  value: string;
  /** Declared whole, e.g. "of 512.4 MiB uncompressed". */
  of?: string;
  drill?: string;
}

export interface Boundary {
  reads?: Fact[];
  warnings: string[];
}

export interface PageNode {
  id: string;
  tone: Tone;
  icon: WorkbenchIconName;
  /** Eyebrow, e.g. "Parquet file · bound revision". */
  kindLabel: string;
  name: string;
  address?: string;
  claims: Claim[];
  sections: Section[];
  boundary?: Boundary;
  /** Containment children (PageNode ids) shown by the Navigator tree. */
  children?: string[];
  childrenLabel?: string;
}

export interface InspectionCase {
  id: string;
  tabLabel: string;
  icon: WorkbenchIconName;
  statusLine: string;
  rootId: string;
  pages: Record<string, PageNode>;
}

/** Walk parents up from a page to the case root (for breadcrumbs). */
export function containmentChain(kase: InspectionCase, pageId: string): PageNode[] {
  const parentOf = new Map<string, string>();
  for (const page of Object.values(kase.pages)) {
    for (const child of page.children ?? []) parentOf.set(child, page.id);
  }
  const chain: PageNode[] = [];
  let cursor: string | undefined = pageId;
  while (cursor) {
    const page = kase.pages[cursor];
    if (!page) break;
    chain.unshift(page);
    cursor = parentOf.get(cursor);
  }
  return chain;
}

export function coverageLabel(coverage: Coverage): string {
  switch (coverage.status) {
    case "complete":
      return coverage.of !== undefined && coverage.of !== coverage.retained
        ? `${coverage.retained.toLocaleString("en-US")} of ${coverage.of.toLocaleString("en-US")}`
        : `complete · ${coverage.retained.toLocaleString("en-US")}`;
    case "window": {
      const end = Math.min(coverage.offset + coverage.limit, coverage.total);
      return `window ${coverage.offset.toLocaleString("en-US")}–${(end - 1).toLocaleString("en-US")} of ${coverage.total.toLocaleString("en-US")}`;
    }
    case "sample":
      return `${formatBytes(coverage.sampledBytes)} sampled of ${formatBytes(coverage.totalBytes)}${coverage.truncated ? " · truncated" : ""}`;
    case "notRetained":
      return `not retained · ${coverage.reason}`;
    case "unavailable":
      return `unavailable · ${coverage.reason}`;
    case "conflict":
      return `conflict · ${coverage.reason}`;
  }
}

export function coverageState(coverage: Coverage): "ok" | "bounded" | "warn" | "danger" {
  switch (coverage.status) {
    case "complete":
      return "ok";
    case "window":
      return "bounded";
    case "sample":
      return coverage.truncated ? "bounded" : "ok";
    case "notRetained":
      return "warn";
    case "unavailable":
      return "warn";
    case "conflict":
      return "danger";
  }
}

export const PROVENANCE_LABEL: Record<Provenance, string> = {
  sourceArtifact: "source artifact",
  decoderNative: "decoder native",
  accountDerived: "account derived",
  observedRead: "observed read",
  browserMock: "browser mock",
};

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GiB`;
}
