import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { documentBlockBodyKind, documentBlockIsStrip } from "../src/components/document/DocumentRenderer";
import { accountBodyDepth, type AccountBodyKind } from "../src/components/primitives/accountEvidence";
import type { DocumentPage, TargetKind } from "../src/types";
import {
  parquetDocument,
  recordedDocument,
  recordedOverview,
  recordedPage,
  type RecordedDocument,
} from "./documentFixtures";

/**
 * One page, one most-detailed account, stated last (ADR-0077).
 *
 * This is a source-level contract because it is a property of how a page is
 * *composed*, which no rendered page can show: a route that renders two
 * equally-deep collections looks fine in isolation and only reads as two
 * competing instruments once you know one of them should have been a Route.
 *
 * The shell already guarantees the "stated last" half by sorting on depth
 * (`tests/presentation-primitives.test.tsx`). What it cannot see is how many
 * accounts share the deepest rank, because that is the page author's decision.
 */

// A Run's page has no Account Grid page since ADR-0182: its Results, Plan
// and Profile views are full-bleed readings, and its facts are Properties'.
const MODULES = [
  // Not a format module: one page shared by every target kind (ADR-0109).
  // It is here because the grammar is the same grammar, and a page that
  // answers for every format is the one most likely to drift from it.
  "src/components/revision/RevisionAccountPage.tsx",
];

interface PageComposition {
  module: string;
  page: string;
  kinds: AccountBodyKind[];
  /** Whether the page hands the shell a claims band. */
  claims: boolean;
}

/**
 * Every body kind the grammar admits.
 *
 * Declared here rather than inferred from what the modules happen to write, so
 * the parser knows the vocabulary instead of trusting it: a misspelled
 * `bodyKind` used to read as an unknown kind of zero depth, which sorted the
 * card to the top of its page and passed every assertion below in silence.
 */
const BODY_KINDS = new Set<string>([
  "facts",
  "picture",
  "fields",
  "collection",
  "bytes",
  "raw",
  "none",
] satisfies AccountBodyKind[]);

function bodyKind(declared: string, where: string): AccountBodyKind {
  if (!BODY_KINDS.has(declared)) {
    throw new Error(`${where} declares an unknown body kind: ${declared}`);
  }
  return declared as AccountBodyKind;
}

/**
 * Reads each module's page functions and the body kinds they declare.
 *
 * Top-level `function` declarations are the unit because that is exactly how
 * every format module composes a page — one function per route — so a function
 * that declares cards is a page.
 */
function readCompositions(): PageComposition[] {
  const compositions: PageComposition[] = [];
  for (const module of MODULES) {
    const source = readFileSync(module, "utf8");
    const starts = [...source.matchAll(/^(?:export )?function (\w+)/gm)];
    for (const [index, match] of starts.entries()) {
      const from = match.index ?? 0;
      const to = starts[index + 1]?.index ?? source.length;
      const kinds = [...source.slice(from, to).matchAll(/bodyKind="(\w+)"/g)]
        .map(([, kind]) => bodyKind(kind, `${match[1]} (${module})`))
        // A card that states a reason is a footnote, not a candidate for the
        // page's most-detailed account.
        .filter((kind) => kind !== "none");
      if (kinds.length > 0) {
        compositions.push({
          module,
          page: match[1],
          kinds,
          claims: /\n\s+claims=/.test(source.slice(from, to)),
        });
      }
    }
  }
  return compositions;
}

/**
 * Every page a plugin's Worker recorded for the Browser Mock, composed as the
 * one Document renderer composes it: each block is one account whose body
 * `documentBlockBodyKind` declares. A plugin composes its pages in its
 * adapter, so the grammar is checked on what the adapter actually returned.
 */
function recordedDocumentPages(recorded: RecordedDocument, targetKind: TargetKind): DocumentPage[] {
  const overview = recordedOverview(recorded, targetKind);
  const listed = overview.document.pages.filter((page) => page.load === undefined);
  const projected = recorded.index.projections.flatMap((entry) => {
    const value = recorded.projection(entry) as { page?: { id?: unknown } };
    const pageId = value.page?.id;
    return typeof pageId === "string" ? [recordedPage(recorded, entry, pageId, overview)] : [];
  });
  return [...listed, ...projected];
}

/**
 * The recorded documents held to this grammar: the shipping plugin's and the
 * table plugins' as each passes its alignment (D26). The development CSV
 * document's Schema and Sample pages still open on a bare table, a known
 * follow-up, so it is not held to it yet.
 */
const COMPOSED_DOCUMENTS: readonly { readonly module: string; readonly recorded: RecordedDocument; readonly targetKind: TargetKind }[] = [
  { module: "document:parquet", recorded: parquetDocument, targetKind: "parquetFile" },
  { module: "document:delta", recorded: recordedDocument("delta"), targetKind: "deltaTable" },
  { module: "document:paimon", recorded: recordedDocument("paimon"), targetKind: "paimonTable" },
  { module: "document:hudi", recorded: recordedDocument("hudi"), targetKind: "hudiTable" },
];

function documentCompositions(): PageComposition[] {
  return COMPOSED_DOCUMENTS.flatMap(({ module, recorded, targetKind }) => (
    recordedDocumentPages(recorded, targetKind).map((page) => ({
      module,
      page: page.id,
      kinds: page.blocks.map(documentBlockBodyKind).filter((kind) => kind !== "none"),
      // A document page's figures are its claims band; its facts blocks are
      // claims too.
      claims: page.blocks.some((block) => documentBlockIsStrip(block) || documentBlockBodyKind(block) === "facts"),
    }))
  )).filter((composition) => composition.kinds.length > 0);
}

/**
 * Every recorded Parquet page, as the renderer composes it: whether it opens
 * with figures, and how many pictures it draws, in the order its accounts
 * are drawn (figures first, then the grid's accounts by depth).
 */
function layerCompositions(): { page: string; figures: boolean; order: AccountBodyKind[] }[] {
  return recordedDocumentPages(parquetDocument, "parquetFile").map((page) => {
    const drawn = page.blocks.filter((block) => !documentBlockIsStrip(block));
    const order = drawn.map(documentBlockBodyKind).filter((kind) => kind !== "none")
      .map((kind, index) => ({ kind, index }))
      .sort((left, right) => accountBodyDepth(left.kind) - accountBodyDepth(right.kind) || left.index - right.index)
      .map(({ kind }) => kind);
    return { page: page.id, figures: page.blocks.some(documentBlockIsStrip), order };
  });
}

describe("middle-page composition", () => {
  const compositions = [...readCompositions(), ...documentCompositions()];

  test("reads every static page module and every recorded document page", () => {
    // A silent zero here would make every assertion below vacuous.
    expect(compositions.length).toBeGreaterThan(8);
    const modules = new Set(compositions.map((item) => item.module));
    for (const module of MODULES) expect(modules.has(module)).toBe(true);
    expect(modules.has("document:parquet")).toBe(true);
    expect(modules.has("document:delta")).toBe(true);
    expect(modules.has("document:paimon")).toBe(true);
    expect(modules.has("document:hudi")).toBe(true);
    // The Parquet walk's deep pages are all here, not just its landing page.
    expect(compositions.filter((item) => item.module === "document:parquet").map((item) => item.page))
      .toEqual(expect.arrayContaining(["overview", "schema", "row-groups", "row-group:0",
        "column-chunk:0:0", "page:0:0:1"]));
    // A physical Page projected and as its detail read completes it
    // (ADR-0160): both open with its figures and draw its bytes (ADR-0177),
    // while its facts stay the Properties Tool's (ADR-0158).
    expect(compositions.filter((item) => item.page === "page:0:0:1")).toHaveLength(2);
  });

  test("opens every recorded table page with its figures", () => {
    // A table's deeper pages read as Parquet's layer pages do (D26): each
    // opens with a few figures, whatever its picture and details.
    for (const { module, recorded, targetKind } of COMPOSED_DOCUMENTS.filter((entry) => entry.module !== "document:parquet")) {
      const pages = recordedDocumentPages(recorded, targetKind);
      expect(pages.length).toBeGreaterThan(8);
      const bare = pages.filter((page) => !page.blocks.some(documentBlockIsStrip)).map((page) => `${page.id} (${module})`);
      expect(bare).toEqual([]);
    }
  });

  test("opens every layer page with figures, then one picture, then its details", () => {
    // ADR-0177: every Parquet layer page reads as the landing page does — a
    // few figures, one picture of its subject's parts, then its details. A
    // Row Group's and a Column Chunk's picture is their Structure overview;
    // the listing, the Schema, a field and a physical Page draw bars.
    const layers = layerCompositions();
    const layerPages = /^(overview|row-groups|schema|row-group:\d+|column-chunk:\d+:\d+|page:\d+:\d+:\d+|schema-field:.+)$/;
    const held = layers.filter((layer) => layerPages.test(layer.page));
    expect(new Set(held.map((layer) => layer.page.replace(/:.*$/, "")))).toEqual(
      new Set(["overview", "row-groups", "schema", "row-group", "column-chunk", "page", "schema-field"]),
    );
    const offenders = held
      .filter((layer) => !layer.figures || layer.order.filter((kind) => kind === "picture").length !== 1
        || layer.order[0] !== "picture")
      .map((layer) => `${layer.page}: ${layer.figures ? "" : "no figures; "}${layer.order.join(", ")}`);
    expect(offenders).toEqual([]);
  });

  test("gives each page exactly one most-detailed account", () => {
    const offenders = compositions
      .map((composition) => {
        const deepest = Math.max(...composition.kinds.map(accountBodyDepth));
        const atDeepest = composition.kinds.filter(
          (kind) => accountBodyDepth(kind) === deepest,
        );
        return { ...composition, atDeepest };
      })
      // Facts are the shallow floor: four peer ledgers on an Overview are four
      // conclusions, not four competing instruments, and the rule is about the
      // page's deepest rank rather than about its widest.
      .filter((item) => accountBodyDepth(item.atDeepest[0]) > accountBodyDepth("fields"))
      .filter((item) => item.atDeepest.length > 1)
      .map((item) => `${item.page} (${item.module}): ${item.atDeepest.join(", ")}`);

    expect(offenders).toEqual([]);
  });

  test("never opens a page on a bare table", () => {
    // A page whose only card is a collection has nothing between its identity
    // bar and a wall of rows, and every number in those rows is a quantity with
    // no size: `#0 · 401,315 rows · 29.2 MiB` says nothing until the reader
    // knows the file holds 128.4M rows in 9.14 GiB. The claims band is where
    // the whole those rows are parts of belongs. The Row Groups listing
    // states its own figures since ADR-0177; a Run's batches are no longer
    // an Account Grid page but its Results view's Batches (ADR-0182).
    const offenders = compositions
      .filter((composition) => composition.kinds.length === 1)
      .filter((composition) => composition.kinds[0] === "collection")
      .filter((composition) => !composition.claims)
      .map((composition) => `${composition.page} (${composition.module})`);

    expect(offenders).toEqual([]);
  });

  test("gives each page at most one picture", () => {
    // ADR-0087. A picture is the reading the rest of the page is a reading of,
    // so a second one on the same page is a second answer to the same
    // question — and unlike two collections, two matrices do not even look
    // wrong: they look like a dashboard, which is the thing the Account Grid
    // exists instead of.
    //
    // Source-level for the same reason as the rule above it: the count is a
    // property of how the page is composed, and one picture rendered in
    // isolation is indistinguishable from one of two.
    const offenders = compositions
      .filter((composition) => (
        composition.kinds.filter((kind) => kind === "picture").length > 1
      ))
      .map((composition) => `${composition.page} (${composition.module})`);

    expect(offenders).toEqual([]);
  });

  test("never gives a page two accounts of the same deep kind", () => {
    // The sharper form of the same rule: two collections on one page are two
    // tables competing for the reader whatever else the page holds.
    const offenders = compositions
      .filter((composition) => {
        const deep = composition.kinds.filter(
          (kind) => accountBodyDepth(kind) >= accountBodyDepth("collection"),
        );
        return new Set(deep).size < deep.length;
      })
      .map((composition) => `${composition.page} (${composition.module})`);

    expect(offenders).toEqual([]);
  });
});
