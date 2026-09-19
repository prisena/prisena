import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { freshMockOverview } from "../src/api/browserFixtures";
import {
  mockOrcColumns,
  mockOrcOverview,
  mockOrcSchema,
  mockOrcStreams,
  mockOrcStripes,
  mockOrcStructureFixture,
} from "../src/api/formatBrowserFixtures";
import { QUICK_LOOK_LIMITS, quickLookKey } from "../src/api/quickLookDecode";
import { normalizeQuickLookAccount } from "../src/api/quickLookDecode";
import { browserOrcQuickLookAccount } from "../src/api/quickLookBrowserFixtures";
import { OrcStructureView } from "../src/components/orc/OrcStructureViews";
import {
  orcIdentityLabel,
  orcQuickLookOutlineId,
  orcQuickLookOutlineIds,
  orcQuickLookRoute,
  orcQuickLookSubject,
} from "../src/components/orc/quickLookOrc";
import { useQuickLookPicture } from "../src/components/quicklook/useQuickLookPicture";
import {
  cellKey,
  declaresMetric,
  rowNodeKey,
  sumLoads,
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
import type {
  InspectionSessionBinding,
  InspectorUiState,
  OrcFileRoute,
  OrcInspectorActions,
  OrcInspectorData,
  OrcStripe,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import { orcRoute } from "../src/workbench/inspectionRoute";

/**
 * ORC's half of the Quick Look wiring (ADR-0087).
 *
 * The card knows no format, so everything ORC-specific about a picture is in
 * one adapter and one page composition: which node of the retained arena a
 * Route draws for, which Route an identity opens, which Outline node it rings,
 * and the fact that the picture is the first account on the page rather than a
 * decoration below the ledgers.
 *
 * The accounts come from the Browser Mock rather than from hand-written
 * literals, so the keys the pages look up are exactly the keys a request mints —
 * the one mistake that makes a picture look permanently pending is a fixture
 * that agrees with the test and not with the product.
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

const fixture = mockOrcStructureFixture();

function account(request: QuickLookRequest): QuickLookAccount {
  return browserOrcQuickLookAccount(fixture, request);
}

const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const stripeRequest: QuickLookRequest = {
  subject: { kind: "orcStripe", stripe: 0 },
  detail: "folded",
};
const columnRequest: QuickLookRequest = {
  subject: { kind: "orcColumn", stripe: 0, column: 2 },
  detail: "folded",
};

const target = account(targetRequest);
const stripe = account(stripeRequest);
const column = account(columnRequest);

describe("the ORC Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole file", () => {
    for (const page of ["overview", "schema", "stripes"] as const) {
      expect(orcQuickLookSubject({ page })).toEqual({ kind: "target" });
    }
  });

  test("draws the addressed Stripe's and Column's picture", () => {
    expect(orcQuickLookSubject({ page: "stripe", stripe: 4 }))
      .toEqual({ kind: "orcStripe", stripe: 4 });
    // The Stripe's Stream listing is a reading of the same Stripe, so it draws
    // the same picture the Stripe page does.
    expect(orcQuickLookSubject({ page: "stripe-streams", stripe: 4 }))
      .toEqual({ kind: "orcStripe", stripe: 4 });
    expect(orcQuickLookSubject({ page: "column", stripe: 4, column: 2 }))
      .toEqual({ kind: "orcColumn", stripe: 4, column: 2 });
  });

  test("draws no picture for a Stream, because a Stream has no members to cross", () => {
    expect(orcQuickLookSubject({ page: "stream", stripe: 0, stream: 3 })).toBeNull();
    expect(orcQuickLookSubject({
      page: "stream-entries",
      stripe: 0,
      stream: 3,
      family: "rowIndex",
    })).toBeNull();
    expect(orcQuickLookSubject({
      page: "stream-stored-payload",
      stripe: 0,
      stream: 3,
    })).toBeNull();
  });

  test("turns an identity into the level it opens, and nothing else", () => {
    expect(orcQuickLookRoute({ kind: "orcStripe", stripe: 4 }))
      .toEqual({ page: "stripe", stripe: 4 });
    expect(orcQuickLookRoute({ kind: "orcColumn", stripe: 4, column: 2 }))
      .toEqual({ page: "column", stripe: 4, column: 2 });
    expect(orcQuickLookRoute({ kind: "orcStream", stripe: 4, stream: 5 }))
      .toEqual({ page: "stream", stripe: 4, stream: 5 });
    // An identity another format's adapter owns opens nothing here.
    expect(orcQuickLookRoute({ kind: "avroBlock", block: 1 })).toBeNull();
    expect(orcQuickLookRoute({ kind: "parquetRowGroup", rowGroup: 1 })).toBeNull();
  });

  test("names the Outline node each identity rings", () => {
    expect(orcQuickLookOutlineId({ kind: "orcStripe", stripe: 4 })).toBe("orc-stripe:4");
    expect(orcQuickLookOutlineId({ kind: "orcColumn", stripe: 4, column: 2 }))
      .toBe("orc-column:4:2");
    expect(orcQuickLookOutlineId({ kind: "orcStream", stripe: 4, stream: 5 }))
      .toBe("orc-stream:4:5");
    expect(orcQuickLookOutlineId({ kind: "avroBlock", block: 1 })).toBeNull();
  });

  test("names a destination in the reader's words, with the numbers formatted", () => {
    expect(orcIdentityLabel({ kind: "orcStripe", stripe: 1200 }, t, formats))
      .toBe("Stripe 1,200");
    expect(orcIdentityLabel({ kind: "orcColumn", stripe: 4, column: 2 }, t, formats))
      .toBe("Stripe 4 · column 2");
    expect(orcIdentityLabel({ kind: "orcStream", stripe: 4, stream: 5 }, t, formats))
      .toBe("Stripe 4 · stream 5");
    expect(orcIdentityLabel({ kind: "avroBlock", block: 1 }, t, formats)).toBe("Open");
  });

  test("maps a picture node back to its Outline node by walking the account", () => {
    // A head key is minted by the projection, so the map is built from what the
    // account carries rather than from the shape of its text.
    const targetNodes = orcQuickLookOutlineIds(target);
    expect(targetNodes.get(rowNodeKey(target.rows[0]))).toBe("orc-stripe:0");
    expect(targetNodes.get(cellKey(target.rows[0], target.columns[2])))
      .toBe("orc-column:0:2");
    // One column id crossed with every stripe is not one node, so it rings none.
    expect(targetNodes.has(`column:${target.columns[2].key}`)).toBe(false);

    const stripeNodes = orcQuickLookOutlineIds(stripe);
    expect(stripeNodes.get(rowNodeKey(stripe.rows[2]))).toBe("orc-column:0:2");
    // A Stripe's cells are its Streams, each with an address of its own.
    expect([...stripeNodes.values()].filter((id) => id.startsWith("orc-stream:")))
      .toHaveLength(6);
  });
});

describe("the Browser Mock's ORC accounts", () => {
  test("decode through the strict decoder the native payload will use", () => {
    for (const value of [target, stripe, column]) {
      const decoded = normalizeQuickLookAccount(JSON.parse(JSON.stringify(value)));
      expect(decoded.provenance).toBe("accountDerived");
      expect(decoded.subject).toEqual(value.subject);
      expect(decoded.cells.length).toBe(value.cells.length);
    }
  });

  test("answers the ORC Session through the same seam a native read would", async () => {
    // Not the fixture builder but the API's own dispatch: a Session whose
    // target is ORC has to reach the ORC accounts, and nothing else.
    const overview = freshMockOverview(mockOrcOverview);
    const answered = await inspectorApi.getQuickLookAccount(
      overview.sessionId,
      targetRequest,
    );
    expect(answered.rowKind).toBe("stripe");
    expect(answered.coverage).toEqual({ kind: "complete", leaves: 6 });
  });

  test("crosses Stripes with the schema's Columns, counting Streams as leaves", () => {
    expect(target.rowKind).toBe("stripe");
    expect(target.columnKind).toBe("column");
    // Both axes are layers ORC wrote, so neither is a classification.
    expect(target.rowsNative).toBe(true);
    expect(target.columnsNative).toBe(true);
    expect(target.leafKind).toBe("stream");
    expect(target.recordWord).toBe("rows");
    // One column of one stripe: bytes are its index and data streams summed.
    expect(target.cells).toHaveLength(3);
    expect(target.cells[2].load).toEqual({
      bytes: mockOrcStreams
        .filter((item) => item.columnId === 2)
        .reduce((total, item) => total + item.length, 0),
      records: null,
      deleteRecords: null,
      leaves: 3,
    });
    // A column head is the schema's own field name where the type tree gave one.
    expect(target.columns.map((head) => head.label)).toEqual(["#0", "id", "name"]);
  });

  test("declares no rows anywhere, and says so", () => {
    // An ORC column declares no row count of its own — the Stripe does — and a
    // head may not carry a reading its cells lack. The card states whose
    // reading is missing rather than drawing a matrix of empty cells in silence.
    expect(target.cells.every((cell) => cell.load.records === null)).toBe(true);
    expect(target.rows.every((row) => row.load.records === null)).toBe(true);
    expect(declaresMetric(target, "records")).toBe(false);
    expect(declaresMetric(target, "bytes")).toBe(true);
    expect(target.notes).toContain(
      "a column of a stripe declares no row count, so this picture omits rows",
    );
    expect(declaresMetric(stripe, "records")).toBe(false);
    expect(stripe.notes).toContain(
      "a stream declares no row count, so this picture omits rows",
    );
  });

  test("reconciles every margin with the cells it crosses", () => {
    for (const value of [target, stripe, column]) {
      value.rows.forEach((head, row) => {
        expect(head.load).toEqual(
          sumLoads(value.cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
        );
      });
      value.columns.forEach((head, index) => {
        expect(head.load).toEqual(
          sumLoads(
            value.cells.filter((cell) => cell.column === index).map((cell) => cell.load),
          ),
        );
      });
    }
  });

  test("carries a Column identity per cell on the target, and a Stream on a Stripe", () => {
    expect(target.rows[0].identity).toEqual({ kind: "orcStripe", stripe: 0 });
    expect(target.cells.map((cell) => cell.identity)).toEqual([
      { kind: "orcColumn", stripe: 0, column: 0 },
      { kind: "orcColumn", stripe: 0, column: 1 },
      { kind: "orcColumn", stripe: 0, column: 2 },
    ]);
    expect(target.columns.every((head) => head.identity === null)).toBe(true);

    expect(stripe.cells.every((cell) => cell.identity?.kind === "orcStream")).toBe(true);
    expect(stripe.rows[2].identity).toEqual({ kind: "orcColumn", stripe: 0, column: 2 });
    // A kind crossed with every column is a layer, not a node with a page.
    expect(stripe.columns.every((head) => head.identity === null)).toBe(true);
  });

  test("orders a Stripe's Stream kinds index-first, as the Stripe stores them", () => {
    expect(stripe.rowKind).toBe("column");
    expect(stripe.columnKind).toBe("streamKind");
    expect(stripe.columns.map((head) => head.label)).toEqual([
      "ROW_INDEX",
      "DATA",
      "LENGTH",
    ]);
    // A layer beneath the target inherits no lineage.
    expect(stripe.ribbon).toBeNull();
    expect(column.ribbon).toBeNull();
  });

  test("draws one Column as one row against its own Stream kinds", () => {
    expect(column.rows).toHaveLength(1);
    expect(column.rows[0].label).toBe("name");
    expect(column.rows[0].identity).toEqual({ kind: "orcColumn", stripe: 0, column: 2 });
    // Only the kinds this column's own Streams were written on: a kind nothing
    // reached would read as a gap in the file rather than a layer it never had.
    expect(column.columns.map((head) => head.label)).toEqual([
      "ROW_INDEX",
      "DATA",
      "LENGTH",
    ]);
    expect(column.cells).toHaveLength(3);
  });

  test("states the container's lineage on the target, and only there", () => {
    expect(target.ribbon?.map((head) => head.kind)).toEqual([
      "postscript",
      "fileFooter",
      "stripeStatistics",
    ]);
    const statistics = target.ribbon?.[2];
    expect(statistics?.members.map((member) => member.label)).toEqual(["#0"]);
    expect(statistics?.bytes).toBe(mockOrcStripes[0].footerBytes);
  });

  test("rejects a subject this Session's file never declared", () => {
    expect(() => account({ subject: { kind: "orcStripe", stripe: 7 }, detail: "folded" }))
      .toThrow();
    expect(() => account({
      subject: { kind: "orcColumn", stripe: 0, column: 9 },
      detail: "all",
    })).toThrow();
    // A subject another format owns is a request that got lost, not a node with
    // no picture.
    expect(() => account({
      subject: { kind: "parquetRowGroup", rowGroup: 0 },
      detail: "folded",
    })).toThrow();
  });

  test("elides nothing on a file shorter than the fold, in either state", () => {
    const whole = account({ ...targetRequest, detail: "all" });

    expect(target.rows.every((row) => row.folded === null)).toBe(true);
    expect(target.columns.every((column) => column.folded === null)).toBe(true);
    expect({ ...target, detail: "all" }).toEqual(whole);
  });
});

describe("a tall ORC file under the two states of detail", () => {
  /** 320 stripes, each with one DATA stream on column 1. */
  const stripes: OrcStripe[] = Array.from({ length: 320 }, (_, ordinal) => ({
    stripeReference: `orc-stripe-tall-${ordinal}`,
    ordinal,
    offset: 3 + ordinal * 32,
    indexBytes: 0,
    dataBytes: 8 + ordinal,
    footerBytes: 4,
    rows: 10,
    columnCount: 1,
    streamCount: 1,
  }));
  const tall = {
    ...fixture,
    schema: [mockOrcSchema[1]],
    stripes,
    columns: stripes.map((item) => ({
      columnReference: `orc-column-tall-${item.ordinal}`,
      stripeOrdinal: item.ordinal,
      columnId: 1,
      encoding: "DIRECT_V2",
    })),
    streams: stripes.map((item) => ({
      streamReference: `orc-stream-tall-${item.ordinal}`,
      stripeOrdinal: item.ordinal,
      streamOrdinal: 0,
      columnId: 1,
      kind: "DATA",
      offset: item.offset,
      length: item.dataBytes,
      section: "data" as const,
    })),
  };
  const folded = browserOrcQuickLookAccount(tall, targetRequest);
  const whole = browserOrcQuickLookAccount(tall, { ...targetRequest, detail: "all" });

  test("folds the stripe axis into 24 ranges and says how many it folded", () => {
    expect(stripes.length).toBeGreaterThan(QUICK_LOOK_LIMITS.foldedRows);
    expect(folded.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    expect(folded.rows[0].folded).toBe(13);
    // A folded head is not a node, so it opens no address and offers no gesture.
    expect(folded.rows[0].identity).toBeNull();
    expect(folded.rows[0].label).toBe("#0–#12");
    expect(folded.notes).toContain("320 stripes folded into 24 ranges");
    // A folded cell that covers more than one stripe's streams opens nothing.
    expect(folded.cells.every((cell) => cell.identity === null)).toBe(true);
  });

  test("draws every stripe with its own address when the reader asks for all", () => {
    expect(whole.detail).toBe("all");
    expect(whole.rows).toHaveLength(stripes.length);
    expect(whole.rows.every((row) => row.folded === null)).toBe(true);
    expect(whole.rows[0].identity).toEqual({ kind: "orcStripe", stripe: 0 });
    // The lineage belongs to the target in both states.
    expect(whole.ribbon?.map((head) => head.kind)).toEqual(folded.ribbon?.map((h) => h.kind));
  });

  test("reconciles the margins across both states", () => {
    const weigh = (heads: readonly QuickLookAccount["rows"][number][]) =>
      heads.reduce((total, head) => total + head.load.bytes, 0);

    expect(weigh(folded.rows)).toBe(weigh(whole.rows));
    expect(folded.columns.map((column) => column.load.bytes))
      .toEqual(whole.columns.map((column) => column.load.bytes));
    expect(folded.rows.reduce((total, row) => total + (row.folded ?? 1), 0))
      .toBe(stripes.length);
  });

  test("refuses an un-elided picture past its own row bound, naming the axis", () => {
    const taller = Array.from(
      { length: QUICK_LOOK_LIMITS.allRows + 1 },
      (_unused, ordinal) => ({ ...stripes[0], stripeReference: `s-${ordinal}`, ordinal }),
    );
    const refused = browserOrcQuickLookAccount(
      {
        ...tall,
        stripes: taller,
        columns: taller.map((item) => ({
          columnReference: `c-${item.ordinal}`,
          stripeOrdinal: item.ordinal,
          columnId: 1,
          encoding: "DIRECT_V2",
        })),
        streams: taller.map((item) => ({
          streamReference: `st-${item.ordinal}`,
          stripeOrdinal: item.ordinal,
          streamOrdinal: 0,
          columnId: 1,
          kind: "DATA",
          offset: item.offset,
          length: item.dataBytes,
          section: "data" as const,
        })),
      },
      { ...targetRequest, detail: "all" },
    );

    expect(refused.coverage).toEqual({
      kind: "notRetained",
      axis: "stripes",
      attempted: QUICK_LOOK_LIMITS.allRows + 1,
      limit: QUICK_LOOK_LIMITS.allRows,
    });
    // A refusal draws nothing: the folded picture is what stands in its place.
    expect(refused.rows).toEqual([]);
    expect(refused.cells).toEqual([]);
    // The lineage is not the picture, and it fits whatever the matrix could not.
    expect(refused.ribbon).not.toBeNull();
  });
});

// ---------------------------------------------------------------------------
// The pages
// ---------------------------------------------------------------------------

function settled(data: QuickLookAccount, request: QuickLookRequest): QuickLookState {
  return { requestId: "quick-look-fixture", request, data, loading: false, error: null };
}

const quickLook: Record<string, QuickLookState> = {
  [quickLookKey(targetRequest)]: settled(target, targetRequest),
  [quickLookKey(stripeRequest)]: settled(stripe, stripeRequest),
  [quickLookKey(columnRequest)]: settled(column, columnRequest),
};

const data: OrcInspectorData = {
  targetKind: "orcFile",
  overview: mockOrcOverview,
  quickLook,
  schema: { offset: 0, limit: 100, total: mockOrcSchema.length, items: mockOrcSchema },
  stripes: { offset: 0, limit: 100, total: mockOrcStripes.length, items: mockOrcStripes },
  columns: {
    0: { offset: 0, limit: 100, total: mockOrcColumns.length, items: mockOrcColumns },
  },
  streams: {
    "0:all": { offset: 0, limit: 100, total: mockOrcStreams.length, items: mockOrcStreams },
    "0:2": {
      offset: 0,
      limit: 100,
      total: 3,
      items: mockOrcStreams.filter((item) => item.columnId === 2),
    },
  },
  streamDetails: {},
  streamDetail: null,
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as OrcInspectorActions;

/**
 * The picture as the Route host builds it, which is the only place the subject,
 * the two keys and the Tab.s choice meet.
 *
 * A hook rather than a component, so the node a page receives is the card
 * itself: the Account Grid sorts on the body kind the element declares, and a
 * card behind a wrapper declares nothing.
 */
function useOrcPicture(route: OrcFileRoute, hover: string | null = null) {
  return useQuickLookPicture({
    subject: orcQuickLookSubject(route),
    quickLook: data.quickLook,
    actions,
    expanded: [],
    hoverKey: hover,
    identityLabel: (identity) => orcIdentityLabel(identity, t, formats),
  });
}

function render(route: OrcFileRoute, hover: string | null = null): string {
  function Page() {
    return (
      <OrcStructureView
        data={data}
        actions={actions}
        route={route}
        picture={useOrcPicture(route, hover)}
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

describe("ORC pages under the Quick Look picture", () => {
  test("opens the Overview, the Stripe and the Column with the picture first", () => {
    for (
      const route of [
        { page: "overview" } as const,
        { page: "stripe", stripe: 0 } as const,
        { page: "column", stripe: 0, column: 2 } as const,
      ]
    ) {
      const titles = cardTitles(render(route));
      expect(titles[0], `${route.page} does not open with the picture`).toBe("Quick look");
      expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
      // The picture stands above the file's own readings, not among them.
      expect(titles.length).toBeGreaterThan(1);
    }
  });

  test("gives a Stream and its two leaves no picture at all", () => {
    for (
      const route of [
        { page: "stream", stripe: 0, stream: 3 } as const,
        { page: "stream-entries", stripe: 0, stream: 3, family: "rowIndex" } as const,
      ]
    ) {
      expect(cardTitles(render(route))).not.toContain("Quick look");
    }
    expect(orcQuickLookSubject({ page: "stream-stored-payload", stripe: 0, stream: 3 }))
      .toBeNull();
  });

  test("draws the account's own axes rather than a shape the page assumed", () => {
    // The corners are the addressed account's own axis words, which is the
    // whole subject → key → account chain resolved end to end: a host that
    // looked the target's account up would draw stripes and columns here.
    const markup = render({ page: "stripe", stripe: 0 });
    expect(markup).toContain("Columns ↓");
    expect(markup).toContain("Stream kinds →");

    const overview = render({ page: "overview" });
    expect(overview).toContain("Stripes ↓");
    expect(overview).toContain("Columns →");
    // The lineage ribbon is the target's alone.
    expect(overview).toContain("Metadata lineage");
    expect(markup).not.toContain("Metadata lineage");
  });

  test("rings the head the Tab is pointing at", () => {
    // One Tab, one hovered id. The Outline sets the same key from its own row
    // through `projectQuickLookOutlineRing`, so both light the same node.
    const hovered = rowNodeKey(column.rows[0]);
    const route: OrcFileRoute = { page: "column", stripe: 0, column: 2 };

    expect(render(route, hovered)).toMatch(
      new RegExp(`class="quick-look-rowhead[^"]*is-hover"[^>]*data-node="${hovered}"`),
    );
    expect(render(route)).toContain(`data-node="${hovered}" `);
    expect(render(route)).not.toContain("is-hover");
  });
});

describe("the Outline's end of the Tab's hover", () => {
  /** Enough of a Tab for the ring projection: a Route and the Session's accounts. */
  function outlineSession(
    route: OrcFileRoute,
    hover: string | null,
  ): InspectionSessionBinding {
    const inspection = { root: "file" as const, file: orcRoute(route) };
    return {
      tab: {
        tabId: "file-tab",
        kind: "file",
        route: inspection,
        sessionId: mockOrcOverview.sessionId,
        targetKind: "orcFile",
        sourceName: mockOrcOverview.sourceName,
        sourcePath: mockOrcOverview.sourcePath,
        sourceRevision: mockOrcOverview.sourceRevision,
        fileSize: mockOrcOverview.fileSize,
        modifiedAt: mockOrcOverview.modifiedAt,
        openedAt: mockOrcOverview.modifiedAt,
        duplicateOrdinal: 1,
        presentation: { state: "live" as const },
        resourceReport: "notReported" as const,
        hasError: false,
        closing: false,
      },
      route: inspection,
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
        quickLookExpanded: [],
        quickLookHover: hover,
        quickLookRowFilter: {},
      },
      actions,
    } as unknown as InspectionSessionBinding;
  }

  const route: OrcFileRoute = { page: "column", stripe: 0, column: 2 };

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

  /** The class list of one Outline row, found by the node id it carries. */
  function outlineRowClass(markup: string, nodeId: string): string {
    const match = new RegExp(`id="[^"]*${nodeId}" class="([^"]*)"`).exec(markup);
    expect(match, `the Outline draws no row for ${nodeId}`).not.toBeNull();
    return match?.[1] ?? "";
  }

  test("rings the Outline row the hovered picture head addresses", () => {
    // The Column's picture is one row: the column itself, whose identity is the
    // Outline's `orc-column:0:2`.
    const hovered = rowNodeKey(column.rows[0]);
    expect(orcQuickLookOutlineIds(column).get(hovered)).toBe("orc-column:0:2");

    const markup = outlineMarkup(hovered);
    expect(outlineRowClass(markup, "orc-column:0:2")).toContain("is-quick-look-hover");
    expect(outlineRowClass(markup, "orc-stripe:0")).not.toContain("is-quick-look-hover");
  });

  test("rings nothing when the Tab points at no node, or at a foreign one", () => {
    expect(outlineRowClass(outlineMarkup(null), "orc-column:0:2"))
      .not.toContain("is-quick-look-hover");
    // A key from another subject's picture is not this account's node, so it
    // lights nothing rather than lighting the row that happens to share a
    // coordinate.
    expect(outlineRowClass(outlineMarkup("row:stripe:0"), "orc-column:0:2"))
      .not.toContain("is-quick-look-hover");
  });

  test("resolves the same pair of nodes in both directions", () => {
    // The pointer crosses both ways, and only the reverse map is reachable from
    // a row: an Outline row knows its own id and has to find the picture node it
    // stands for. A static render cannot fire a pointer, so the projection the
    // handler reads is asserted here instead.
    const ring = projectQuickLookOutlineRing(outlineSession(route, null));
    const node = rowNodeKey(column.rows[0]);

    expect(ring.outlineIdByNode.get(node)).toBe("orc-column:0:2");
    expect(ring.nodeByOutlineId.get("orc-column:0:2")).toBe(node);
    // A Route with no picture rings nothing at all.
    expect(projectQuickLookOutlineRing(outlineSession(
      { page: "stream", stripe: 0, stream: 3 },
      null,
    )).nodeByOutlineId.size).toBe(0);
  });

  test("rings the Stripe's Streams from the Stripe's own picture", () => {
    const ring = projectQuickLookOutlineRing(outlineSession({ page: "stripe", stripe: 0 }, null));
    const node = cellKey(stripe.rows[1], stripe.columns[1]);

    // The Stripe's cells are Streams, and each one names the Outline address a
    // reader would reach by walking. Whether the Outline has that row on screen
    // is the Outline's own disclosure rule; the ring names it either way.
    expect(ring.outlineIdByNode.get(node)).toBe("orc-stream:0:3");
  });
});
