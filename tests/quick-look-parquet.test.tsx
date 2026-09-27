import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { browserParquetQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { QUICK_LOOK_LIMITS, quickLookKey } from "../src/api/quickLookDecode";
import { ParquetStructureView } from "../src/components/parquet/ParquetAccountPages";
import {
  parquetIdentityLabel,
  parquetQuickLookOutlineId,
  parquetQuickLookOutlineIds,
  parquetQuickLookRoute,
  parquetQuickLookSubject,
} from "../src/components/parquet/quickLookParquet";
import { QuickLookCard } from "../src/components/quicklook/QuickLookCard";
import {
  cellKey,
  columnNodeKey,
  quickLookMountRequest,
  rowNodeKey,
  type QuickLookTranslate,
} from "../src/components/quicklook/quickLookModel";
import { inspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationLabels";
import {
  InspectionSessionOutline,
  projectQuickLookOutlineRing,
} from "../src/components/workbench/InspectionSessionOutline";
import { createFormatters } from "../src/format";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
import { I18nProvider } from "../src/i18n";
import { en } from "../src/i18n/en";
import {
  makeMockColumnChunks,
  makeMockParquetPages,
  mockOverview,
  mockParquetStructureFixture,
  mockRowGroups,
  type MockParquetStructureFixture,
} from "../src/mockData";
import type {
  InspectionSessionBinding,
  InspectorUiState,
  ParquetFileRoute,
  ParquetInspectorData,
  QuickLookAccount,
  QuickLookIdentity,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import { parquetRoute } from "../src/formats/frontend/parquetFileRoute";

/**
 * Parquet's half of the Quick Look wiring (ADR-0087).
 *
 * The card knows no format, so everything Parquet-specific about a picture is
 * in one adapter and one page composition: which node of the retained arena a
 * Route draws for, which Route an identity opens, which Outline node it rings,
 * and the fact that the picture is the first account on the page rather than a
 * decoration below the ledgers.
 *
 * The accounts come from the Browser Mock through `inspectorApi`, not from
 * hand-written literals, so the keys the pages look up are exactly the keys a
 * request mints — the one mistake that makes a picture look permanently
 * pending is a fixture that agrees with the test and not with the product.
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

const chunks = makeMockColumnChunks(0);
const pages = makeMockParquetPages(0, 6);

async function account(request: QuickLookRequest): Promise<QuickLookAccount> {
  return inspectorApi.getQuickLookAccount(mockOverview.sessionId, request);
}

const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const rowGroupRequest: QuickLookRequest = {
  subject: { kind: "parquetRowGroup", rowGroup: 0 },
  detail: "folded",
};
const columnChunkRequest: QuickLookRequest = {
  subject: { kind: "parquetColumnChunk", rowGroup: 0, column: 6 },
  detail: "folded",
};

const target = await account(targetRequest);
const rowGroup = await account(rowGroupRequest);
const columnChunk = await account(columnChunkRequest);
// The mock file has 320 Row Groups, so its folded target axis is 24 ranges and
// the un-elided one is every Row Group with its own address.
const allRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const all = await account(allRequest);

function settled(data: QuickLookAccount, request: QuickLookRequest): QuickLookState {
  return { requestId: "quick-look-fixture", request, data, loading: false, error: null };
}

const quickLook: Record<string, QuickLookState> = {
  [quickLookKey(targetRequest)]: settled(target, targetRequest),
  [quickLookKey(allRequest)]: settled(all, allRequest),
  [quickLookKey(rowGroupRequest)]: settled(rowGroup, rowGroupRequest),
  [quickLookKey(columnChunkRequest)]: settled(columnChunk, columnChunkRequest),
};

const data: ParquetInspectorData = {
  targetKind: "parquetFile",
  overview: mockOverview,
  quickLook,
  rowGroups: mockRowGroups.slice(0, 4),
  rowGroupOffset: 0,
  rowGroupLimit: 4,
  rowGroupTotal: mockRowGroups.length,
  columnPaths: {},
  columnChunks: {
    0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
  },
  pages: {
    "0:6": {
      status: "available",
      rowGroup: 0,
      column: 6,
      offset: 0,
      limit: 100,
      total: pages.length,
      items: pages,
      warnings: [],
    },
  },
  pageDetail: null,
  preview: null,
  query: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as Parameters<typeof ParquetStructureView>[0]["actions"];

function render(
  route: ParquetFileRoute,
  hover: string | null = null,
  /**
   * The host's way of opening a picture node. Absent by default, because most
   * of these tests read what a page draws rather than where it can go — and a
   * head opens nothing on a page that cannot navigate.
   */
  onOpenQuickLookIdentity?: (identity: QuickLookIdentity) => void,
) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <ParquetStructureView
        data={data}
        route={route}
        actions={actions}
        ownerKey="file-tab-a"
        subjectKey="session"
        quickLookHover={hover}
        onOpenQuickLookIdentity={onOpenQuickLookIdentity}
      />
    </I18nProvider>,
  );
}

/** Every account card's title, in the order the page states them. */
function cardTitles(markup: string): string[] {
  return [...markup.matchAll(/<article class="account-card [^"]*" aria-label="([^"]*)"/g)]
    .map(([, title]) => title);
}

describe("the Parquet Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole file", () => {
    for (const page of ["overview", "schema", "row-groups"] as const) {
      expect(parquetQuickLookSubject({ page })).toEqual({ kind: "target" });
    }
    expect(parquetQuickLookSubject({ page: "schema-field", fieldId: "f" }))
      .toEqual({ kind: "target" });
    expect(parquetQuickLookSubject({ page: "row-group", rowGroup: 3 }))
      .toEqual({ kind: "parquetRowGroup", rowGroup: 3 });
    expect(parquetQuickLookSubject({ page: "column-chunk", rowGroup: 3, column: 2 }))
      .toEqual({ kind: "parquetColumnChunk", rowGroup: 3, column: 2 });
  });

  test("draws no picture for a leaf, because a leaf has no members to cross", () => {
    const page = { page: "page", rowGroup: 3, column: 2, parquetPage: 1 } as const;
    expect(parquetQuickLookSubject(page)).toBeNull();
    expect(parquetQuickLookSubject({ ...page, page: "page-stored-payload" })).toBeNull();
  });

  test("turns an identity into the level it opens, and nothing else", () => {
    expect(parquetQuickLookRoute({ kind: "parquetRowGroup", rowGroup: 7 }))
      .toEqual({ page: "row-group", rowGroup: 7 });
    expect(parquetQuickLookRoute({ kind: "parquetColumnChunk", rowGroup: 7, column: 4 }))
      .toEqual({ page: "column-chunk", rowGroup: 7, column: 4 });
    expect(parquetQuickLookRoute({
      kind: "parquetPage",
      rowGroup: 7,
      column: 4,
      page: 2,
    })).toEqual({ page: "page", rowGroup: 7, column: 4, parquetPage: 2 });
    // A leaf column is not an arena node, but it has a page of its own: the
    // Schema field's, addressed by the column's dotted path and never by the
    // ordinal the head was drawn at (ADR-0087, Phase 10).
    expect(parquetQuickLookRoute({
      kind: "parquetColumn",
      column: 1,
      fieldId: "pickup_at",
    })).toEqual({ page: "schema-field", fieldId: "pickup_at" });
    expect(parquetQuickLookRoute({
      kind: "parquetColumn",
      column: 6,
      fieldId: "payment.type",
    })).toEqual({ page: "schema-field", fieldId: "payment.type" });
  });

  test("names the Outline node each identity rings", () => {
    expect(parquetQuickLookOutlineId({ kind: "parquetRowGroup", rowGroup: 7 }))
      .toBe("row-group:7");
    expect(parquetQuickLookOutlineId({
      kind: "parquetColumnChunk",
      rowGroup: 7,
      column: 4,
    })).toBe("column:7:4");
    expect(parquetQuickLookOutlineId({
      kind: "parquetPage",
      rowGroup: 7,
      column: 4,
      page: 2,
    })).toBe("page:7:4:2");
    // The Outline's Schema section mints its field rows from the same id, so a
    // hovered column head rings the field whose page the head opens.
    expect(parquetQuickLookOutlineId({
      kind: "parquetColumn",
      column: 6,
      fieldId: "payment.type",
    })).toBe("schema-field:payment.type");
  });

  test("names a destination in the reader's words, with the numbers formatted", () => {
    expect(parquetIdentityLabel({ kind: "parquetRowGroup", rowGroup: 1200 }, t, formats))
      .toBe("Row Group 1,200");
    expect(parquetIdentityLabel(
      { kind: "parquetColumnChunk", rowGroup: 7, column: 4 },
      t,
      formats,
    )).toBe("Row Group 7 · column 4");
    // The path and not the ordinal: "column 6" names a position on this
    // picture, and the reader is being sent to a page that knows nothing of it.
    expect(parquetIdentityLabel(
      { kind: "parquetColumn", column: 6, fieldId: "payment.type" },
      t,
      formats,
    )).toBe("Column payment.type");
  });

  test("maps a picture node back to its Outline node by walking the account", () => {
    // A head key is minted by the projection, so the map is built from what the
    // account carries rather than from the shape of its text.
    const nodes = parquetQuickLookOutlineIds(all);
    expect(nodes.get(rowNodeKey(all.rows[0]))).toBe("row-group:0");
    expect(nodes.get(cellKey(all.rows[0], all.columns[6]))).toBe("column:0:6");
    // The column heads are nodes too now: each one is the Schema field whose
    // page it opens, and the mock's second leaf column is `pickup_at`.
    expect(nodes.get(columnNodeKey(all.columns[1]))).toBe("schema-field:pickup_at");
    expect(nodes.get("column:column:1")).toBe("schema-field:pickup_at");

    // A folded range stands for several Row Groups, so it addresses none.
    expect(target.rows[0].folded).toBeGreaterThan(1);
    expect(parquetQuickLookOutlineIds(target).get(rowNodeKey(target.rows[0])))
      .toBeUndefined();

    // A Row Group's own picture crosses its Column Chunks with page positions,
    // so its cells are the physical Pages beneath them.
    const chunkNodes = parquetQuickLookOutlineIds(rowGroup);
    expect(chunkNodes.get(rowNodeKey(rowGroup.rows[6]))).toBe("column:0:6");
    expect([...chunkNodes.values()].some((id) => id.startsWith("page:0:6:"))).toBe(true);
  });
});

// The mount-time ask is format-free and lives with the model; Parquet's page
// host is the one that reads it.
describe("the picture a page still owes on mount", () => {
  test("asks for nothing the Session already holds, whatever state it is in", () => {
    const subject = targetRequest.subject;
    expect(quickLookMountRequest(subject, "folded", settled(target, targetRequest)))
      .toBeNull();
    expect(quickLookMountRequest(subject, "folded", {
      requestId: "quick-look-9",
      request: targetRequest,
      data: null,
      loading: true,
      error: null,
    })).toBeNull();
    // A failure is the reader's to retry, not a mount's.
    expect(quickLookMountRequest(subject, "folded", {
      requestId: "quick-look-9",
      request: targetRequest,
      data: null,
      loading: false,
      error: "the projection was refused",
    })).toBeNull();
  });

  test("asks for either state of detail the Route pass never saw", () => {
    expect(quickLookMountRequest(targetRequest.subject, "folded", undefined))
      .toEqual(targetRequest);
    // The Route never asks for the un-elided account at all, so a page returned
    // to with the Tab's choice still remembered has to ask for it itself.
    expect(quickLookMountRequest(rowGroupRequest.subject, "all", undefined))
      .toEqual({ ...rowGroupRequest, detail: "all" });
    expect(quickLookMountRequest(null, "folded", undefined)).toBeNull();
    // ...and nothing is owed once it has landed.
    expect(quickLookMountRequest(targetRequest.subject, "all", settled(all, allRequest)))
      .toBeNull();
  });
});

describe("a Parquet file wide enough to fold its column axis", () => {
  /**
   * A hundred and twenty leaf columns, which is the one axis long enough to
   * fold every range across.
   *
   * A synthetic fixture rather than a wider seeded mock: `mockOverview`'s
   * twelve columns are the Browser Mock's whole demo file, and widening it
   * would change every Parquet reading the workbench draws to exercise one
   * bound. The mock's own arithmetic is unchanged — only the leaf field list is
   * this test's.
   */
  const COLUMNS = 120;
  const wide: MockParquetStructureFixture = {
    ...mockParquetStructureFixture,
    rowGroups: mockRowGroups.slice(0, 4),
    leafFields: Array.from(
      { length: COLUMNS },
      (_unused, index) => [`c${index}`, "INT32", "number", "Int32", "number"] as const,
    ),
  };
  const folded = browserParquetQuickLookAccount(wide, targetRequest);
  const whole = browserParquetQuickLookAccount(wide, allRequest);

  test("folds the column axis into 48 ranges and counts every member behind them", () => {
    expect(folded.columns).toHaveLength(QUICK_LOOK_LIMITS.foldedColumns);
    expect(folded.columns[0].folded).toBe(2);
    expect(folded.columns[0].label).toBe("c0 … c1");
    expect(folded.columns.reduce((total, head) => total + (head.folded ?? 1), 0))
      .toBe(COLUMNS);
    // A folded head is not a node, so it opens no address.
    expect(folded.columns[0].identity).toBeNull();
    expect(folded.notes).toContain(`${COLUMNS} columns folded into 48 ranges`);
    // The rows are short here, so that axis folds nothing at all.
    expect(folded.rows.every((row) => row.folded === null)).toBe(true);
    expect(folded.notes.some((note) => note.includes("Row Groups folded"))).toBe(false);

    expect(whole.columns).toHaveLength(COLUMNS);
    expect(whole.columns.every((column) => column.folded === null)).toBe(true);
  });

  test("weighs the same layer in both states", () => {
    const weigh = (heads: readonly QuickLookAccount["columns"][number][]) =>
      heads.reduce((total, head) => total + head.load.bytes, 0);

    expect(weigh(folded.columns)).toBe(weigh(whole.columns));
    expect(weigh(folded.rows)).toBe(weigh(whole.rows));
    expect(folded.cells.reduce((total, cell) => total + cell.load.leaves, 0))
      .toBe(whole.cells.reduce((total, cell) => total + cell.load.leaves, 0));
  });

  function picture(expanded: boolean) {
    return renderToStaticMarkup(
      <I18nProvider locale="en">
        <QuickLookCard
          folded={settled(folded, targetRequest)}
          all={settled(whole, allRequest)}
          expanded={expanded}
          onExpand={() => undefined}
          hoverKey={null}
          onHover={() => undefined}
        />
      </I18nProvider>,
    );
  }

  /** One line of the column totals per drawn column head. */
  function totalLines(markup: string): number {
    return (markup.match(/class="quick-look-columns__line[ "]/g) ?? []).length;
  }

  test("scrolls the un-elided picture sideways rather than eliding a column", () => {
    const markup = picture(true);

    // Scrolling is not elision: the wrapper scrolls and every column head the
    // account carries is drawn inside it. One margin head is left in the grid
    // now, and it is the rows'. Every column is compact until the reader
    // expands one — the 32px cell floor and `1fr` — so the template is one
    // repeat and the head prints its trailing segment ellipsized.
    expect(markup).toContain('class="quick-look-scroll"');
    expect((markup.match(/class="quick-look-head[ "]/g) ?? []).length).toBe(COLUMNS + 1);
    expect(markup).toContain(`repeat(${COLUMNS}, minmax(32px, 1fr))`);
  });

  test("lists one column total per drawn head, in both states of detail", () => {
    // The list is the column margin, so it has exactly the shape of the axis it
    // reads: the folded picture's 48 ranges, and every one of the 120 columns
    // once the whole layer is drawn. It elides nothing of its own and it never
    // scrolls — the grid above it is what carries a picture too wide for the
    // card (ADR-0087, Phases 7 and 9).
    expect(totalLines(picture(false))).toBe(QUICK_LOOK_LIMITS.foldedColumns);
    expect(totalLines(picture(true))).toBe(COLUMNS);

    // A folded line says how many columns it stands for, and the whole list
    // sits outside the scrolling wrapper.
    const first = picture(false);
    expect(first).toContain(
      `class="quick-look-columns__fold">Stands for ${folded.columns[0].folded} Columns</span>`,
    );
    expect(first.indexOf('class="quick-look-columns"'))
      .toBeGreaterThan(first.indexOf('class="quick-look-ring is-head"'));
  });
});

describe("Parquet pages under the Quick Look picture", () => {
  test("opens the Overview with the picture, before every ledger", () => {
    const titles = cardTitles(render({ page: "overview" }));

    expect(titles[0]).toBe("Quick look");
    expect(titles).toContain("Format");
    expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
  });

  test("opens a Row Group and a Column Chunk with their own pictures", () => {
    expect(cardTitles(render({ page: "row-group", rowGroup: 0 }))[0]).toBe("Quick look");
    expect(cardTitles(render({ page: "column-chunk", rowGroup: 0, column: 6 }))[0])
      .toBe("Quick look");
  });

  test("draws the account's own axes rather than a shape the page assumed", () => {
    const markup = render({ page: "row-group", rowGroup: 0 });

    expect(markup).toContain("Columns ↓");
    expect(markup).toContain("Page positions →");
    // The chunk the mock fixture writes at ordinal 6, as its own verbatim path.
    expect(markup).toContain(chunks[6].path);
  });

  test("states why a physical Page has no picture, and asks for nothing", () => {
    const markup = render({ page: "page", rowGroup: 0, column: 6, parquetPage: 0 });
    const cards = [...markup.matchAll(
      /<article class="account-card ([^"]*)" aria-label="([^"]*)"/g,
    )].map(([, classes, title]) => ({ title, footnote: classes.includes("is-body-none") }));
    const quickLook = cards.findIndex((card) => card.title === "Quick look");

    // A settled `notApplicable` card is a footnote: it sorts after every
    // account that has a body instead of leading the page.
    expect(quickLook).toBeGreaterThan(0);
    expect(cards.slice(0, quickLook).some((card) => card.footnote)).toBe(false);
    expect(markup).toContain("not applicable · a Page has no members to cross");
    // No body at all: a reason is the whole account here.
    expect(markup).not.toContain("quick-look-grid");
  });

  test("gives a Stored payload leaf no picture at all", () => {
    const markup = render({
      page: "page-stored-payload",
      rowGroup: 0,
      column: 6,
      parquetPage: 0,
    });

    expect(cardTitles(markup)).not.toContain("Quick look");
  });

  test("opens a leaf column's own page from its total line, and expands its head", () => {
    // The Browser Mock's target picture gives every column head the Schema
    // field it stands for. The head's own click spells the name out instead of
    // opening it (Phase 10.4) — the page moved into an open button that appears
    // inside the expanded head — while the line beneath the grid, which is the
    // same node, still opens the column outright.
    const overview = render({ page: "overview" }, null, () => undefined);
    const pickup = target.columns[1];

    expect(pickup.identity).toEqual({
      kind: "parquetColumn",
      column: 1,
      fieldId: "pickup_at",
    });
    expect(target.columns.every((column) => column.identity !== null)).toBe(true);
    // The head is the grid's own `columnheader` and its own control: the
    // trailing segment on one line, the whole name in the tooltip, and the
    // collapsed state stated for a reader who cannot see the width change. It
    // held a nested toggle button until the picture grew one roving tab stop,
    // which a focusable control inside a cell is what breaks (Phase 13).
    expect(overview).toContain(
      `<div class="quick-look-head" role="columnheader" data-node="${columnNodeKey(pickup)}"`
        + ' data-matrix-row="-1" data-matrix-column="1" data-action="toggle-column"'
        + ' tabindex="-1" aria-expanded="false"'
        + ' aria-label="Expand pickup_at" title="pickup_at">'
        + '<span class="quick-look-head__label">pickup_at</span></div>',
    );
    // Nothing is expanded until a reader asks, so no head carries the open
    // button and no head carries a mark of any kind.
    expect(overview).not.toContain("quick-look-head__open");
    expect(overview).not.toContain("quick-look-head__segment");
    expect(overview).toContain(
      `class="quick-look-columns__line is-drill" data-node="${columnNodeKey(pickup)}"`
        + ' aria-label="Open pickup_at"',
    );
  });

  test("leaves a Row Group's page positions unopenable, head and line alike", () => {
    // A Row Group's columns are page positions rather than leaf columns: a
    // position is a reading of where a Page sits, not a node with a page. Their
    // heads still expand — a name is a name — and they carry no open button
    // when they do, which is the account's own answer and not the host's.
    const markup = render({ page: "row-group", rowGroup: 0 }, null, () => undefined);

    expect(rowGroup.columns.every((column) => column.identity === null)).toBe(true);
    expect(markup).not.toContain("quick-look-head is-drill");
    expect(markup).not.toContain("quick-look-head__open");
    expect(markup).not.toContain("quick-look-columns__line is-drill");
    // The Column Chunks down the side of the same picture still open theirs.
    expect(markup).toContain("quick-look-rowhead is-drill");
  });

  test("rings the head the Tab is pointing at", () => {
    const hovered = rowNodeKey(rowGroup.rows[6]);
    const markup = render({ page: "row-group", rowGroup: 0 }, hovered);

    expect(markup).toContain(`data-node="${hovered}" `);
    expect(markup).toMatch(
      new RegExp(`class="quick-look-rowhead[^"]*is-hover"[^>]*data-node="${hovered}"`),
    );
  });
});

function outlineSession(
  route: ParquetFileRoute,
  hover: string | null,
): InspectionSessionBinding {
  return {
    tab: {
      tabId: "file-tab",
      kind: "file",
      route: { root: "file", file: parquetRoute(route) },
      sessionId: "session-1",
      targetKind: "parquetFile",
      sourceName: mockOverview.sourceName,
      sourcePath: mockOverview.sourcePath,
      sourceRevision: mockOverview.sourceRevision,
      fileSize: mockOverview.fileSize,
      modifiedAt: mockOverview.modifiedAt,
      openedAt: mockOverview.modifiedAt,
      duplicateOrdinal: 1,
      presentation: { state: "live" as const },
      resourceReport: "notReported" as const,
      hasError: false,
      closing: false,
    },
    route: { root: "file", file: parquetRoute(route) },
    data,
    latestRun: null,
    ui: {
      activeSection: "structure" as InspectorUiState["activeSection"],
      selectedRowGroup: 0,
      selectedColumn: null,
      queryDraft: "",
      busy: null,
      error: null,
      errorCategory: null,
      quickLookExpanded: [] as string[],
      quickLookHover: hover,
      quickLookRowFilter: {},
    },
    actions,
  } as unknown as InspectionSessionBinding;
}

/** The class list of one Outline row, found by the node id it carries. */
function outlineRowClass(markup: string, nodeId: string): string {
  const match = new RegExp(`id="[^"]*${nodeId}" class="([^"]*)"`).exec(markup);
  expect(match, `the Outline draws no row for ${nodeId}`).not.toBeNull();
  return match?.[1] ?? "";
}

describe("the Outline's end of the Tab's hover", () => {
  const route: ParquetFileRoute = { page: "column-chunk", rowGroup: 0, column: 6 };

  function outlineMarkup(hover: string | null) {
    const session = outlineSession(route, hover);
    return renderToStaticMarkup(
      <I18nProvider locale="en">
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeFormatFrontends)}>
          <InspectionSessionOutline
            session={session}
            labels={inspectionNavigationLabels(session, t)}
            onNavigate={() => undefined}
          />
        </FormatFrontendProvider>
      </I18nProvider>,
    );
  }

  test("rings the Outline row the hovered picture head addresses", () => {
    // The Column Chunk's picture is one row: the chunk itself, whose identity
    // is the Outline's `column:0:6`.
    const hovered = rowNodeKey(columnChunk.rows[0]);
    expect(parquetQuickLookOutlineIds(columnChunk).get(hovered)).toBe("column:0:6");

    const markup = outlineMarkup(hovered);
    expect(outlineRowClass(markup, "column:0:6")).toContain("is-quick-look-hover");
    expect(outlineRowClass(markup, "column:0:5")).not.toContain("is-quick-look-hover");
  });

  test("rings nothing when the Tab points at no node, or at a foreign one", () => {
    expect(outlineRowClass(outlineMarkup(null), "column:0:6"))
      .not.toContain("is-quick-look-hover");
    // A key from another subject's picture is not this account's node, so it
    // lights nothing rather than lighting the row that happens to share a
    // coordinate.
    expect(outlineRowClass(outlineMarkup("row:rowGroup:0"), "column:0:6"))
      .not.toContain("is-quick-look-hover");
  });

  test("resolves the same pair of nodes in both directions", () => {
    // The pointer crosses in both directions, and only the reverse map is
    // reachable from a row: an Outline row knows its own id and has to find the
    // picture node it stands for. A static render cannot fire a pointer, so the
    // projection the handler reads is asserted here instead.
    const ring = projectQuickLookOutlineRing(outlineSession(route, null));
    const node = rowNodeKey(columnChunk.rows[0]);

    expect(ring.outlineIdByNode.get(node)).toBe("column:0:6");
    expect(ring.nodeByOutlineId.get("column:0:6")).toBe(node);
    // A Route with no picture rings nothing at all.
    expect(projectQuickLookOutlineRing(outlineSession(
      { page: "page", rowGroup: 0, column: 6, parquetPage: 0 },
      null,
    )).nodeByOutlineId.size).toBe(0);
  });

  test("keeps the Route's own row current beside the ring", () => {
    const markup = outlineMarkup(rowNodeKey(columnChunk.rows[0]));
    const classes = outlineRowClass(markup, "column:0:6");

    expect(classes).toContain("is-current");
    expect(markup).toContain('aria-current="location"');
  });
});
