import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { freshMockOverview } from "../src/api/browserFixtures";
import {
  mockAvroBlocks,
  mockAvroHeader,
  mockAvroOverview,
  mockAvroSchema,
  mockAvroStructureFixture,
} from "../src/api/formatBrowserFixtures";
import {
  QUICK_LOOK_LIMITS,
  normalizeQuickLookAccount,
  quickLookKey,
} from "../src/api/quickLookDecode";
import { browserAvroQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { AvroStructureView } from "../src/components/avro/AvroStructureViews";
import {
  avroIdentityLabel,
  avroQuickLookOutlineId,
  avroQuickLookOutlineIds,
  avroQuickLookRoute,
  avroQuickLookSubject,
} from "../src/components/avro/quickLookAvro";
import { useQuickLookPicture } from "../src/components/quicklook/useQuickLookPicture";
import {
  cellsAreLeaves,
  rowNodeKey,
  sumLoads,
  type QuickLookTranslate,
} from "../src/components/quicklook/quickLookModel";
import { projectQuickLookOutlineRing } from "../src/components/workbench/InspectionSessionOutline";
import { createFormatters } from "../src/format";
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import type {
  AvroBlock,
  AvroFileRoute,
  AvroInspectorActions,
  AvroInspectorData,
  InspectionSessionBinding,
  InspectorUiState,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import { avroRoute } from "../src/workbench/inspectionRoute";

/**
 * Avro's half of the Quick Look wiring (ADR-0087).
 *
 * Avro is the one format whose picture crosses a native axis with a classified
 * one: block ranges are the container's own order, and a size band is a reading
 * of the blocks that the card has to say it computed. Everything else is the
 * same three questions the other adapters answer — which node a Route draws
 * for, which Route an identity opens, which Outline node it rings.
 *
 * The accounts come from the Browser Mock rather than from hand-written
 * literals, so the keys the pages look up are exactly the keys a request mints.
 */

const t: QuickLookTranslate = (key, params) => {
  const template: string = en[key];
  if (params === undefined) return template;
  let text = template;
  for (const [name, value] of Object.entries(params)) {
    text = text.replaceAll(`{${name}}`, String(value));
  }
  return text;
};
const formats = createFormatters("en");

const fixture = mockAvroStructureFixture();
const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const allRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const target = browserAvroQuickLookAccount(fixture, targetRequest);

/** A block of a given stored size, so a fixture can span the size bands. */
function block(ordinal: number, storedBytes: number, objectCount: number): AvroBlock {
  return {
    blockReference: `avro-block-tall-${ordinal}`,
    ordinal,
    framingOffset: 240 + ordinal * 64,
    payloadOffset: 243 + ordinal * 64,
    storedBytes,
    objectCount,
    syncOffset: 240 + ordinal * 64 + storedBytes,
  };
}

describe("the Avro Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole file", () => {
    for (const page of ["overview", "header", "schema", "blocks"] as const) {
      expect(avroQuickLookSubject({ page })).toEqual({ kind: "target" });
    }
  });

  test("draws no picture for a Block, because a Block has no members to cross", () => {
    expect(avroQuickLookSubject({ page: "block", block: 0 })).toBeNull();
    expect(avroQuickLookSubject({ page: "block-stored-payload", block: 0 })).toBeNull();
  });

  test("turns an identity into the level it opens, and nothing else", () => {
    expect(avroQuickLookRoute({ kind: "avroBlock", block: 7 }))
      .toEqual({ page: "block", block: 7 });
    expect(avroQuickLookRoute({ kind: "orcStripe", stripe: 1 })).toBeNull();
    expect(avroQuickLookRoute({ kind: "parquetRowGroup", rowGroup: 1 })).toBeNull();
  });

  test("names the Outline node each identity rings", () => {
    expect(avroQuickLookOutlineId({ kind: "avroBlock", block: 7 })).toBe("avro-block:7");
    expect(avroQuickLookOutlineId({ kind: "orcStripe", stripe: 1 })).toBeNull();
  });

  test("names a destination in the reader's words, with the numbers formatted", () => {
    expect(avroIdentityLabel({ kind: "avroBlock", block: 1200 }, t, formats))
      .toBe("Block 1,200");
    expect(avroIdentityLabel({ kind: "orcStripe", stripe: 1 }, t, formats)).toBe("Open");
  });

  test("maps a picture node back to its Outline node by walking the account", () => {
    const nodes = avroQuickLookOutlineIds(target);
    expect(nodes.get(rowNodeKey(target.rows[0]))).toBe("avro-block:0");
    // A size band crossed with every block is a reading, not a node, so it
    // rings nothing.
    expect(nodes.has(`column:${target.columns[0].key}`)).toBe(false);
  });
});

describe("the Browser Mock's Avro account", () => {
  test("decodes through the strict decoder the native payload will use", () => {
    const decoded = normalizeQuickLookAccount(JSON.parse(JSON.stringify(target)));
    expect(decoded.provenance).toBe("accountDerived");
    expect(decoded.subject).toEqual({ kind: "target" });
    expect(decoded.cells.length).toBe(target.cells.length);
  });

  test("answers the Avro Session through the same seam a native read would", async () => {
    const overview = freshMockOverview(mockAvroOverview);
    const answered = await inspectorApi.getQuickLookAccount(
      overview.sessionId,
      targetRequest,
    );
    expect(answered.rowKind).toBe("blockRange");
    expect(answered.columnKind).toBe("sizeBand");
  });

  test("crosses native block ranges with a classified size band", () => {
    // The container writes blocks in order, so the row axis is a layer it wrote.
    expect(target.rowsNative).toBe(true);
    // It writes no size class at all, so the column axis is this account's own
    // reading of the leaves and the card states it as one.
    expect(target.columnsNative).toBe(false);
    expect(target.leafKind).toBe("block");
    expect(target.recordWord).toBe("objects");
    expect(cellsAreLeaves(target)).toBe(true);
    expect(target.columns.every((head) => head.identity === null)).toBe(true);
  });

  test("counts stored bytes and objects, and reconciles every margin", () => {
    expect(target.cells[0].load).toEqual({
      bytes: mockAvroBlocks[0].storedBytes,
      records: mockAvroBlocks[0].objectCount,
      deleteRecords: null,
      leaves: 1,
    });
    target.rows.forEach((head, row) => {
      expect(head.load).toEqual(
        sumLoads(target.cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      );
    });
    target.columns.forEach((head, column) => {
      expect(head.load).toEqual(
        sumLoads(
          target.cells.filter((cell) => cell.column === column).map((cell) => cell.load),
        ),
      );
    });
  });

  test("carries a Block identity where a row and a cell are exactly one block", () => {
    expect(target.rows[0].identity).toEqual({ kind: "avroBlock", block: 0 });
    expect(target.rows[0].folded).toBeNull();
    expect(target.cells[0].identity).toEqual({ kind: "avroBlock", block: 0 });
  });

  test("bands by fixed powers of two, omitting the ones nothing reached", () => {
    // Band 0 is everything under a kibibyte and band k is `[2^(9+k), 2^(10+k))`,
    // which is the rule `prisena-avro`'s projection applies: a picture that
    // banded differently here would be redrawn the moment the native read
    // answered. The mock's one block stores 14 bytes, so the honest answer is
    // one `< 1 KiB` column and no others.
    expect(target.columns.map((head) => head.label)).toEqual(["< 1 KiB"]);

    const spread = browserAvroQuickLookAccount(
      { ...fixture, blocks: [block(0, 6, 1), block(1, 300, 40), block(2, 9_000, 900)] },
      targetRequest,
    );
    expect(spread.columns.map((head) => head.label)).toEqual([
      "< 1 KiB",
      "8–16 KiB",
    ]);
    // Two blocks under a kibibyte are one band, not two, so the second row
    // crosses the same column as the first.
    expect(spread.cells.map((cell) => [cell.row, cell.column]))
      .toEqual([[0, 0], [1, 0], [2, 1]]);
    expect(spread.notes).toEqual([]);
  });

  test("merges the low bands once more than eight are present", () => {
    // Fixed edges cannot both stay fixed and stay under a cap, so the tail worth
    // seeing — the heavy end — keeps its own bands and the low ones collapse
    // into one `< 2^e`, with a note that says how many joined.
    const wide = browserAvroQuickLookAccount(
      {
        ...fixture,
        blocks: Array.from({ length: 12 }, (_, index) => (
          block(index, index === 0 ? 100 : 2 ** (9 + index), 1)
        )),
      },
      targetRequest,
    );

    expect(wide.columns).toHaveLength(8);
    expect(wide.columns[0].label).toBe("< 16 KiB");
    expect(wide.columns.at(-2)?.label).toBe("512 KiB–1 MiB");
    expect(wide.columns.at(-1)?.label).toBe("1–2 MiB");
    // The five smallest blocks all land in the merged band.
    expect(wide.cells.filter((cell) => cell.column === 0)).toHaveLength(5);
    expect(wide.notes).toContain(
      "This file's Data Blocks fall in 12 power-of-two size bands;"
        + " the smallest 5 are drawn as one column"
        + " so the picture keeps at most 8",
    );
  });

  test("states the container's lineage on the target: header then writer schema", () => {
    expect(target.ribbon?.map((head) => head.kind)).toEqual(["header", "writerSchema"]);
    expect(target.ribbon?.[0].bytes).toBe(mockAvroOverview.headerBytes);
    expect(target.ribbon?.[1].bytes).toBe(mockAvroHeader.writerSchemaJson.length);
    // Two memberless heads with `chain` set are drawn joined by an arrow.
    expect(target.ribbon?.every((head) => head.chain)).toBe(true);
  });

  test("rejects a subject an Avro file never declares", () => {
    for (
      const subject of [
        { kind: "orcStripe" as const, stripe: 0 },
        { kind: "parquetRowGroup" as const, rowGroup: 0 },
      ]
    ) {
      expect(() => browserAvroQuickLookAccount(fixture, { subject, detail: "folded" }))
        .toThrow();
      expect(() => browserAvroQuickLookAccount(fixture, { subject, detail: "all" }))
        .toThrow();
    }
  });

  test("elides nothing on a file shorter than the fold, in either state", () => {
    const whole = browserAvroQuickLookAccount(fixture, allRequest);

    expect(target.rows.every((row) => row.folded === null)).toBe(true);
    expect({ ...target, detail: "all" }).toEqual(whole);
  });
});

describe("a tall Avro file under the two states of detail", () => {
  const blocks = Array.from({ length: 320 }, (_, index) => block(index, 64 + index, 4));
  const tall = { ...fixture, blocks };
  const folded = browserAvroQuickLookAccount(tall, targetRequest);
  const whole = browserAvroQuickLookAccount(tall, allRequest);

  test("folds the block axis into 24 ranges and says how many it folded", () => {
    expect(folded.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    expect(folded.rows[0].folded).toBe(13);
    expect(folded.rows[0].label).toBe("#0–#12");
    // A folded head is not a node, so it opens no address.
    expect(folded.rows[0].identity).toBeNull();
    expect(folded.notes).toContain("320 data blocks folded into 24 ranges");
    // A cell holding several blocks is a reading of several, and the contract
    // has no identity for "these blocks".
    expect(folded.cells.every((cell) => cell.load.leaves === 1 || cell.identity === null))
      .toBe(true);
  });

  test("draws every block with its own address when the reader asks for all", () => {
    expect(whole.detail).toBe("all");
    expect(whole.rows).toHaveLength(blocks.length);
    expect(whole.rows.every((row) => row.folded === null)).toBe(true);
    expect(whole.rows[0].identity).toEqual({ kind: "avroBlock", block: 0 });
    // The lineage belongs to the target in both states.
    expect(whole.ribbon?.map((head) => head.kind))
      .toEqual(folded.ribbon?.map((head) => head.kind));
  });

  test("reconciles the margins across both states", () => {
    const weigh = (heads: readonly QuickLookAccount["rows"][number][]) =>
      heads.reduce((total, head) => total + head.load.bytes, 0);

    expect(weigh(folded.rows)).toBe(weigh(whole.rows));
    expect(folded.columns.map((column) => column.load.bytes))
      .toEqual(whole.columns.map((column) => column.load.bytes));
    expect(folded.rows.reduce((total, row) => total + (row.folded ?? 1), 0))
      .toBe(blocks.length);
    expect(folded.coverage).toEqual(whole.coverage);
  });

  test("refuses an un-elided picture past its row bound, naming the axis", () => {
    const refused = browserAvroQuickLookAccount(
      {
        ...fixture,
        blocks: Array.from(
          { length: QUICK_LOOK_LIMITS.allRows + 1 },
          (_unused, index) => block(index, 64 + index, 4),
        ),
      },
      allRequest,
    );

    expect(refused.coverage).toEqual({
      kind: "notRetained",
      axis: "data blocks",
      attempted: QUICK_LOOK_LIMITS.allRows + 1,
      limit: QUICK_LOOK_LIMITS.allRows,
    });
    expect(refused.rows).toEqual([]);
    expect(refused.cells).toEqual([]);
    expect(refused.ribbon).not.toBeNull();
  });
});

// ---------------------------------------------------------------------------
// The pages
// ---------------------------------------------------------------------------

function settled(data: QuickLookAccount, request: QuickLookRequest): QuickLookState {
  return { requestId: "quick-look-fixture", request, data, loading: false, error: null };
}

const data: AvroInspectorData = {
  targetKind: "avroFile",
  overview: mockAvroOverview,
  quickLook: { [quickLookKey(targetRequest)]: settled(target, targetRequest) },
  header: mockAvroHeader,
  schema: { offset: 0, limit: 100, total: mockAvroSchema.length, items: mockAvroSchema },
  blocks: { offset: 0, limit: 100, total: mockAvroBlocks.length, items: mockAvroBlocks },
  blockDetails: {},
  blockDetail: null,
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as AvroInspectorActions;

function useAvroPicture(route: AvroFileRoute, hover: string | null = null) {
  return useQuickLookPicture({
    subject: avroQuickLookSubject(route),
    quickLook: data.quickLook,
    actions,
    expanded: [],
    hoverKey: hover,
    identityLabel: (identity) => avroIdentityLabel(identity, t, formats),
  });
}

function render(route: AvroFileRoute, hover: string | null = null): string {
  function Page() {
    return (
      <AvroStructureView
        data={data}
        actions={actions}
        route={route}
        picture={useAvroPicture(route, hover)}
      />
    );
  }
  return renderToStaticMarkup(<I18nProvider locale="en"><Page /></I18nProvider>);
}

/** Every account card's title, in the order the page states them. */
function cardTitles(markup: string): string[] {
  return [...markup.matchAll(/<article class="account-card [^"]*" aria-label="([^"]*)"/g)]
    .map(([, title]) => title);
}

describe("Avro pages under the Quick Look picture", () => {
  test("opens the Overview with the picture, before every ledger", () => {
    const titles = cardTitles(render({ page: "overview" }));

    expect(titles[0]).toBe("Quick look");
    expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
    // The picture stands above the file's own readings, not among them.
    expect(titles).toContain("Object Container File");
  });

  test("gives a Block and its stored payload no picture at all", () => {
    expect(cardTitles(render({ page: "block", block: 0 }))).not.toContain("Quick look");
    expect(avroQuickLookSubject({ page: "block-stored-payload", block: 0 })).toBeNull();
  });

  test("draws the account's own axes and says the bands are a reading", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("Block ranges ↓");
    expect(markup).toContain("Size bands →");
    // A classified axis is a reading the account computed, and the picture
    // marks it as one rather than letting it read as a layer Avro wrote. The
    // sentence itself moved behind the card's ⓘ (ADR-0087, Phase 11), where
    // `quickLookInfoParagraphs` composes it.
    expect(markup).toContain("quick-look-head is-classified");
    expect(markup).toContain("Metadata lineage");
  });

  test("rings the head the Tab is pointing at", () => {
    const hovered = rowNodeKey(target.rows[0]);

    expect(render({ page: "overview" }, hovered)).toMatch(
      new RegExp(`class="quick-look-rowhead[^"]*is-hover"[^>]*data-node="${hovered}"`),
    );
    expect(render({ page: "overview" })).not.toContain("is-hover");
  });
});

describe("the Outline's end of the Tab's hover", () => {
  function outlineSession(route: AvroFileRoute): InspectionSessionBinding {
    const inspection = { root: "file" as const, file: avroRoute(route) };
    return {
      route: inspection,
      data,
      ui: {
        quickLookExpanded: [],
        quickLookHover: null,
        quickLookRowFilter: {},
      } as unknown as InspectorUiState,
      actions,
    } as unknown as InspectionSessionBinding;
  }

  test("resolves the same pair of nodes in both directions", () => {
    const ring = projectQuickLookOutlineRing(outlineSession({ page: "overview" }));
    const node = rowNodeKey(target.rows[0]);

    expect(ring.outlineIdByNode.get(node)).toBe("avro-block:0");
    expect(ring.nodeByOutlineId.get("avro-block:0")).toBe(node);
  });

  test("rings nothing from a Route with no picture", () => {
    expect(projectQuickLookOutlineRing(outlineSession({ page: "block", block: 0 }))
      .nodeByOutlineId.size).toBe(0);
  });
});
