import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { documentBlockBodyKind } from "../src/components/document/DocumentRenderer";
import { accountBodyDepth, type AccountBodyKind } from "../src/components/primitives/accountEvidence";
import type { DocumentPage } from "../src/types";
import {
  parquetDocument,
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

const MODULES = [
  "src/components/run/RunAccountPages.tsx",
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
function recordedDocumentPages(recorded: RecordedDocument, targetKind: "parquetFile"): DocumentPage[] {
  const overview = recordedOverview(recorded, targetKind);
  const listed = overview.document.pages.filter((page) => page.load === undefined);
  const projected = recorded.index.projections.flatMap((entry) => {
    const value = recorded.projection(entry) as { page?: { id?: unknown } };
    const pageId = value.page?.id;
    return typeof pageId === "string" ? [recordedPage(recorded, entry, pageId, overview)] : [];
  });
  return [...listed, ...projected];
}

function documentCompositions(): PageComposition[] {
  // The shipping plugin's pages. The development CSV document's Schema and
  // Sample pages still open on a bare table, a known follow-up, so it is not
  // held to this grammar yet.
  return recordedDocumentPages(parquetDocument, "parquetFile").map((page) => ({
    module: "document:parquet",
    page: page.id,
    kinds: page.blocks.map(documentBlockBodyKind).filter((kind) => kind !== "none"),
    // A document page has no claims band; its facts blocks are its claims.
    claims: page.blocks.some((block) => documentBlockBodyKind(block) === "facts"),
  })).filter((composition) => composition.kinds.length > 0);
}

describe("middle-page composition", () => {
  const compositions = [...readCompositions(), ...documentCompositions()];

  test("reads every static page module and every recorded document page", () => {
    // A silent zero here would make every assertion below vacuous.
    expect(compositions.length).toBeGreaterThan(8);
    const modules = new Set(compositions.map((item) => item.module));
    for (const module of MODULES) expect(modules.has(module)).toBe(true);
    expect(modules.has("document:parquet")).toBe(true);
    // The Parquet walk's deep pages are all here, not just its landing page.
    expect(compositions.filter((item) => item.module === "document:parquet").map((item) => item.page))
      .toEqual(expect.arrayContaining(["overview", "schema", "row-groups", "row-group:0",
        "column-chunk:0:0", "page:0:0:1", "page-detail:0:0:1"]));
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
    // the whole those rows are parts of belongs.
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

  test("never names an operation a waiting account cannot run", () => {
    // ADR-0081: an `onDemand` coverage states the operation that would admit
    // it, and that name is the way to invoke it. A `reason` naming an operation
    // with no `admit` beside it is the exact failure ADR-0080 was written about
    // — a card that says what the reader has to do and offers no way to do it.
    //
    // Source-level because it is a property of how a coverage is *composed*: a
    // rendered chip without the control looks like an ordinary status pill.
    const offenders: string[] = [];
    for (const module of MODULES) {
      const source = readFileSync(module, "utf8");
      // Each `kind: "onDemand"` literal, up to the brace that closes it.
      for (const match of source.matchAll(/kind: "onDemand",?\s*\n?[^}]*\}/g)) {
        const literal = match[0];
        // Only the ones naming an operation the product can run. A bound that
        // was hit, naming another subject's operation, is prose about that
        // subject, not this account's own wait.
        if (!/introspectToAdmit/.test(literal)) continue;
        if (/admit:/.test(literal)) continue;
        const line = source.slice(0, match.index ?? 0).split("\n").length;
        offenders.push(`${module}:${line}`);
      }
    }

    expect(offenders).toEqual([]);
  });
});
