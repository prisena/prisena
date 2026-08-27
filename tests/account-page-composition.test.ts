import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { accountBodyDepth, type AccountBodyKind } from "../src/components/primitives/accountEvidence";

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
  "src/components/csv/CsvStructureViews.tsx",
  "src/components/run/RunAccountPages.tsx",
  "src/components/avro/AvroStructureViews.tsx",
  "src/components/orc/OrcStructureViews.tsx",
  "src/components/paimon/PaimonStructureViews.tsx",
  "src/components/paimon/PaimonCurrentRevisionViews.tsx",
  "src/components/parquet/ParquetAccountPages.tsx",
];

interface PageComposition {
  module: string;
  page: string;
  kinds: AccountBodyKind[];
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
        .map(([, kind]) => kind as AccountBodyKind)
        // A card that states a reason is a footnote, not a candidate for the
        // page's most-detailed account.
        .filter((kind) => kind !== "none");
      if (kinds.length > 0) {
        compositions.push({ module, page: match[1], kinds });
      }
    }
  }
  return compositions;
}

describe("middle-page composition", () => {
  const compositions = readCompositions();

  test("reads every format module's pages", () => {
    // A silent zero here would make every assertion below vacuous.
    expect(compositions.length).toBeGreaterThan(25);
    expect(new Set(compositions.map((item) => item.module)).size).toBe(MODULES.length);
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
