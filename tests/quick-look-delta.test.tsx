import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { browserSessions, freshMockOverview } from "../src/api/browserFixtures";
import {
  deltaSections,
  mockDeltaCdfFileReference,
  mockDeltaFileReference,
  mockDeltaOverview,
} from "../src/api/deltaBrowserFixtures";
import {
  browserDeltaQuickLookAccount,
  mockDeltaQuickLookFixture,
  type MockDeltaStructureFixture,
} from "../src/api/quickLookBrowserFixtures";
import {
  QUICK_LOOK_LIMITS,
  normalizeQuickLookAccount,
  quickLookKey,
} from "../src/api/quickLookDecode";
import { DeltaOverviewPage } from "../src/components/delta/DeltaStructureViews";
import {
  DELTA_QUICK_LOOK_OUTLINE_IDS,
  deltaQuickLookSubject,
} from "../src/components/delta/quickLookDelta";
import { useQuickLookPicture } from "../src/components/quicklook/useQuickLookPicture";
import { sumLoads } from "../src/components/quicklook/quickLookModel";
import { projectQuickLookOutlineRing } from "../src/components/workbench/InspectionSessionOutline";
import { I18nProvider } from "../src/i18n";
import type {
  DeltaInspectorActions,
  DeltaInspectorData,
  DeltaLogicalFile,
  DeltaPageRequest,
  DeltaTableRoute,
  InspectionSessionBinding,
  InspectorUiState,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import { deltaRoute } from "../src/workbench/inspectionRoute";

/**
 * Delta's half of the Quick Look wiring (ADR-0087).
 *
 * Delta's picture crosses the partition tuples the log declares with the size
 * bands this account computed, and — like Iceberg's and Hudi's — it opens
 * nothing: the contract carries no Delta identity, because a partition here has
 * an Active Files listing and not a page of its own.
 *
 * The accounts come from the Browser Mock rather than from hand-written
 * literals, so the keys the pages look up are exactly the keys a request mints.
 */

const fixture = mockDeltaQuickLookFixture(mockDeltaOverview());
const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const allRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const target = browserDeltaQuickLookAccount(fixture, targetRequest);
const pageRequest: DeltaPageRequest = {
  parentRef: deltaSections.activeFiles,
  cursor: null,
  offset: 0,
  limit: 50,
};

/** One active file in a partition of its own, so a fixture can span the fold. */
function activeFile(
  ordinal: number,
  region: string,
  bytes: number,
  records: number | null = 4,
): DeltaLogicalFile {
  const source = fixture.activeFiles[0];
  if (!source) throw new Error("Mock Delta fixture declares no active file");
  return {
    ...source,
    fileReference: `delta-file-tall-${ordinal}`,
    path: `region=${region}/part-${ordinal}.parquet`,
    declaredBytes: String(bytes),
    numRecords: records === null ? null : String(records),
    partitionValues: { region },
    deletionVector: null,
  };
}

describe("the Delta Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole Version", () => {
    for (
      const page of [
        "overview", "bound-version", "protocol", "metadata", "capabilities",
      ] as const
    ) {
      expect(deltaQuickLookSubject({ page }), `${page} drew the wrong subject`)
        .toEqual({ subject: { kind: "target" } });
    }
    for (
      const page of [
        "log-artifacts", "action-occurrences", "cdf", "active-files",
        "tombstones", "provider-inventory",
      ] as const
    ) {
      expect(
        deltaQuickLookSubject({ page, request: pageRequest }),
        `${page} drew the wrong subject`,
      ).toEqual({ subject: { kind: "target" } });
    }
  });

  test("draws no picture for one artifact, one action or one file's own readings", () => {
    const pages: DeltaTableRoute[] = [
      { page: "log-artifact", artifactRef: "a", request: pageRequest },
      { page: "retained-raw", artifactRef: "a", request: pageRequest },
      { page: "action-occurrence", actionRef: "a", request: pageRequest },
      { page: "tombstone", tombstoneRef: "t", request: pageRequest },
      { page: "partition-values", fileReference: "f", request: pageRequest },
      { page: "statistics", fileReference: "f", request: pageRequest },
      { page: "deletion-vector", fileReference: "f", request: pageRequest },
    ];
    for (const page of pages) {
      expect(deltaQuickLookSubject(page), `${page.page} drew a picture`).toBeNull();
    }
  });

  test("delegates a member file to the Parquet adapter, carrying its reference", () => {
    expect(deltaQuickLookSubject({
      page: "active-file",
      fileReference: mockDeltaFileReference,
      within: { page: "row-group", rowGroup: 2 },
      request: pageRequest,
    })).toEqual({
      subject: { kind: "parquetRowGroup", rowGroup: 2 },
      fileReference: mockDeltaFileReference,
    });
    expect(deltaQuickLookSubject({
      page: "cdf-file",
      actionRef: "action",
      fileReference: mockDeltaCdfFileReference,
      within: { page: "overview" },
      request: pageRequest,
    })).toEqual({
      subject: { kind: "target" },
      fileReference: mockDeltaCdfFileReference,
    });

    // The member's own page, before a physical level is addressed, draws none.
    expect(deltaQuickLookSubject({
      page: "active-file",
      fileReference: mockDeltaFileReference,
      within: null,
      request: pageRequest,
    })).toBeNull();
  });

  test("rings no Outline node, because no Delta node carries an identity", () => {
    expect(DELTA_QUICK_LOOK_OUTLINE_IDS.size).toBe(0);
    expect(target.rows.every((head) => head.identity === null)).toBe(true);
    expect(target.cells.every((cell) => cell.identity === null)).toBe(true);
  });
});

describe("the Browser Mock's Delta account", () => {
  test("decodes through the strict decoder the native payload will use", () => {
    const decoded = normalizeQuickLookAccount(JSON.parse(JSON.stringify(target)));
    expect(decoded.provenance).toBe("accountDerived");
    expect(decoded.subject).toEqual({ kind: "target" });
    expect(decoded.cells.length).toBe(target.cells.length);
  });

  test("answers the Delta Session through the same seam a native read would", async () => {
    // Closed again: `browserSessions` is one registry for the whole test
    // process, and a mock Session left open in it is state the next test picks
    // up.
    const overview = freshMockOverview(mockDeltaOverview());
    const answered = await inspectorApi.getQuickLookAccount(
      overview.sessionId,
      targetRequest,
    ).finally(() => browserSessions.delete(overview.sessionId));
    expect(answered.rowKind).toBe("partition");
    expect(answered.columnKind).toBe("sizeBand");
    expect(answered.leafKind).toBe("file");
    expect(answered.recordWord).toBe("rows");
  });

  test("crosses native partition tuples with a classified size band", () => {
    expect(target.rowsNative).toBe(true);
    expect(target.columnsNative).toBe(false);
    expect(target.rows.map((head) => head.label)).toEqual(["region=west"]);
    expect(target.columns.map((head) => head.label)).toEqual(["1–2 KiB"]);
    expect(target.columns.every((head) => head.identity === null)).toBe(true);
  });

  test("flags a cell whose files carry a deletion vector", () => {
    expect(target.cells[0].flags).toEqual(["deletionVector"]);
    expect(target.cells[0].load).toEqual({
      bytes: 1024,
      records: 3,
      deleteRecords: null,
      leaves: 1,
    });
  });

  test("reconciles every margin with the cells that cross it", () => {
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
    expect(target.coverage).toEqual({ kind: "complete", leaves: 1 });
  });

  test("makes a partition's rows unknown where one file did not count them", () => {
    const mixed = browserDeltaQuickLookAccount(
      {
        ...fixture,
        activeFiles: [activeFile(0, "west", 1_024, 4), activeFile(1, "west", 1_100, null)],
      },
      targetRequest,
    );
    // Null-preserving, as the native `LoadSum` is: one file that declared no
    // count makes the cell's rows unknowable rather than four, because four
    // would read as the partition's whole count and it is not.
    expect(mixed.cells[0].load.records).toBeNull();
    expect(mixed.cells[0].load.leaves).toBe(2);

    const silent = browserDeltaQuickLookAccount(
      { ...fixture, activeFiles: [activeFile(0, "west", 1_024, null)] },
      targetRequest,
    );
    expect(silent.cells[0].load.records).toBeNull();
  });

  test("prints an unpartitioned table's one tuple as `()`, and a null value as NULL", () => {
    const flat = browserDeltaQuickLookAccount(
      {
        ...fixture,
        activeFiles: [{ ...activeFile(0, "west", 1_024), partitionValues: {} }],
      },
      targetRequest,
    );
    expect(flat.rows.map((head) => head.label)).toEqual(["()"]);

    const nulls = browserDeltaQuickLookAccount(
      {
        ...fixture,
        activeFiles: [{ ...activeFile(0, "west", 1_024), partitionValues: { region: null } }],
      },
      targetRequest,
    );
    expect(nulls.rows.map((head) => head.label)).toEqual(["region=NULL"]);
  });

  test("states the log's lineage: pointer, checkpoints, then commits", () => {
    expect(target.ribbon?.map((head) => head.kind))
      .toEqual(["pointer", "checkpointGroup", "commitGroup"]);
    expect(target.ribbon?.[0].label).toBe("_last_checkpoint");
    // This Version's log retains no `_last_checkpoint`, and the head says so
    // rather than being dropped: whether a pointer exists is the first thing a
    // reader of a Delta log wants to know.
    expect(target.ribbon?.[0].lead).toBe("not present");
    expect(target.ribbon?.[1].members.map((member) => member.label))
      .toEqual(["00000000000000000001.checkpoint.parquet"]);
    expect(target.ribbon?.[2].members.map((member) => member.lead)).toEqual(["v1"]);
  });

  test("rejects a subject a Delta Session never declares", () => {
    for (
      const subject of [
        { kind: "orcStripe" as const, stripe: 0 },
        { kind: "parquetColumnChunk" as const, rowGroup: 0, column: 0 },
      ]
    ) {
      expect(() => browserDeltaQuickLookAccount(fixture, { subject, detail: "folded" }))
        .toThrow();
      expect(() => browserDeltaQuickLookAccount(fixture, { subject, detail: "all" }))
        .toThrow();
    }
  });

  test("elides nothing on a Version shorter than the fold, in either state", () => {
    const whole = browserDeltaQuickLookAccount(fixture, allRequest);

    expect(target.rows.every((row) => row.folded === null)).toBe(true);
    expect({ ...target, detail: "all" }).toEqual(whole);
  });
});

describe("a wide Delta Version under the detail and band rules", () => {
  const tall: MockDeltaStructureFixture = {
    ...fixture,
    activeFiles: Array.from({ length: 320 }, (_, index) => (
      activeFile(index, `p${index}`, 1_024 + index)
    )),
  };
  const folded = browserDeltaQuickLookAccount(tall, targetRequest);
  const whole = browserDeltaQuickLookAccount(tall, allRequest);

  test("folds the partition axis into 24 ranges and says how many it folded", () => {
    expect(folded.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    expect(folded.rows[0].folded).toBe(13);
    expect(folded.rows[0].label).toBe("region=p0 … region=p12");
    expect(folded.notes).toContain("320 partitions folded into 24 ranges");
    // A folded head is not a node, and neither is an unfolded one here.
    expect(folded.rows.every((head) => head.identity === null)).toBe(true);
  });

  test("draws every partition tuple when the reader asks for all", () => {
    expect(whole.detail).toBe("all");
    expect(whole.rows).toHaveLength(320);
    expect(whole.rows.every((head) => head.folded === null)).toBe(true);
    expect(whole.rows[0].label).toBe("region=p0");
    expect(whole.ribbon?.map((head) => head.kind))
      .toEqual(folded.ribbon?.map((head) => head.kind));
  });

  test("reconciles the margins across both states", () => {
    const weigh = (heads: readonly QuickLookAccount["rows"][number][]) =>
      heads.reduce((total, head) => total + head.load.bytes, 0);

    expect(weigh(folded.rows)).toBe(weigh(whole.rows));
    expect(folded.columns.map((head) => head.load.bytes))
      .toEqual(whole.columns.map((head) => head.load.bytes));
    expect(folded.rows.reduce((total, head) => total + (head.folded ?? 1), 0)).toBe(320);
    expect(folded.coverage).toEqual(whole.coverage);
  });

  test("refuses an un-elided picture past its row bound, naming the axis", () => {
    const refused = browserDeltaQuickLookAccount(
      {
        ...fixture,
        activeFiles: Array.from(
          { length: QUICK_LOOK_LIMITS.allRows + 1 },
          (_unused, index) => activeFile(index, `p${index}`, 1_024 + index),
        ),
      },
      allRequest,
    );

    expect(refused.coverage).toEqual({
      kind: "notRetained",
      axis: "partitions",
      attempted: QUICK_LOOK_LIMITS.allRows + 1,
      limit: QUICK_LOOK_LIMITS.allRows,
    });
    expect(refused.rows).toEqual([]);
    expect(refused.ribbon).not.toBeNull();
  });

  test("bands active files by the exact powers of two Iceberg and Avro use", () => {
    // One rule for all three formats: band 0 is everything under a kibibyte and
    // band k is `[2^(9+k), 2^(10+k))`. Three copies of the edges would be three
    // pictures that cannot be read against each other.
    const wide = browserDeltaQuickLookAccount(
      {
        ...fixture,
        activeFiles: [
          activeFile(0, "p0", 3),
          activeFile(1, "p1", 900),
          activeFile(2, "p2", 1_024),
          activeFile(3, "p3", 524_288),
        ],
      },
      targetRequest,
    );

    expect(wide.columns.map((head) => head.label))
      .toEqual(["< 1 KiB", "1–2 KiB", "512 KiB–1 MiB"]);
    expect(wide.columns[0].load.leaves).toBe(2);
    expect(wide.notes).toEqual([]);
  });

  test("merges the smallest bands once more than eight are occupied", () => {
    const wide = browserDeltaQuickLookAccount(
      {
        ...fixture,
        activeFiles: Array.from({ length: 12 }, (_, index) => (
          activeFile(index, `p${index}`, index === 0 ? 100 : 2 ** (9 + index))
        )),
      },
      targetRequest,
    );

    expect(wide.columns).toHaveLength(8);
    expect(wide.columns[0].label).toBe("< 16 KiB");
    expect(wide.columns.at(-1)?.label).toBe("1–2 MiB");
    expect(wide.notes).toContain(
      "This Version's active files fall in 12 power-of-two size bands;"
        + " the smallest 5 are drawn as one column"
        + " so the picture keeps at most 8",
    );
  });
});

// ---------------------------------------------------------------------------
// The pages
// ---------------------------------------------------------------------------

function settled(data: QuickLookAccount, request: QuickLookRequest): QuickLookState {
  return { requestId: "quick-look-fixture", request, data, loading: false, error: null };
}

const data: DeltaInspectorData = {
  targetKind: "deltaTable",
  overview: mockDeltaOverview(),
  quickLook: { [quickLookKey(targetRequest)]: settled(target, targetRequest) },
  revisionRoot: null,
  revisionRootPending: false,
  revisionRootError: null,
  currentPage: null,
  currentPageRequest: null,
  currentPagePending: null,
  currentPageError: null,
  outlinePages: {},
  nested: null,
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as DeltaInspectorActions;

function render(route: DeltaTableRoute): string {
  function Page() {
    const asked = deltaQuickLookSubject(route);
    const picture = useQuickLookPicture({
      subject: asked && asked.fileReference === undefined ? asked.subject : null,
      quickLook: data.quickLook,
      actions,
      expanded: [],
      hoverKey: null,
    });
    return <DeltaOverviewPage data={data} picture={picture} onNavigate={() => {}} />;
  }
  return renderToStaticMarkup(<I18nProvider locale="en"><Page /></I18nProvider>);
}

function cardTitles(markup: string): string[] {
  return [...markup.matchAll(/<article class="account-card [^"]*" aria-label="([^"]*)"/g)]
    .map(([, title]) => title);
}

describe("Delta pages under the Quick Look picture", () => {
  test("opens the Overview with the picture, before every ledger", () => {
    const titles = cardTitles(render({ page: "overview" }));

    expect(titles[0]).toBe("Quick look");
    expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
    expect(titles).toContain("Bound Version");
  });

  test("draws the account's own axes and says the bands are a reading", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("Partitions ↓");
    expect(markup).toContain("Size bands →");
    // The sentence moved behind the card's ⓘ (ADR-0087, Phase 11); the
    // picture keeps its own mark on a classified axis.
    expect(markup).toContain("quick-look-head is-classified");
    expect(markup).toContain("Metadata lineage");
  });

  test("builds no picture for a member page, which draws Parquet's own", () => {
    // The member's picture is composed by `ParquetStructureView` under the
    // member's File Reference; a second host here would put two matrices on one
    // page.
    const asked = deltaQuickLookSubject({
      page: "active-file",
      fileReference: mockDeltaFileReference,
      within: { page: "overview" },
      request: pageRequest,
    });
    expect(asked?.fileReference).toBe(mockDeltaFileReference);
    expect(cardTitles(renderToStaticMarkup(
      <I18nProvider locale="en">
        <DeltaOverviewPage data={data} onNavigate={() => {}} />
      </I18nProvider>,
    ))).not.toContain("Quick look");
  });
});

describe("the Outline's end of the Tab's hover", () => {
  function outlineSession(route: DeltaTableRoute): InspectionSessionBinding {
    return {
      route: { root: "file" as const, file: deltaRoute(route) },
      data,
      ui: {
        quickLookExpanded: [],
        quickLookHover: null,
        quickLookRowFilter: {},
      } as unknown as InspectorUiState,
      actions,
    } as unknown as InspectionSessionBinding;
  }

  test("rings nothing on the table's own page or on a member page", () => {
    expect(projectQuickLookOutlineRing(outlineSession({ page: "overview" }))
      .nodeByOutlineId.size).toBe(0);
    expect(projectQuickLookOutlineRing(outlineSession({
      page: "active-file",
      fileReference: mockDeltaFileReference,
      within: { page: "row-groups" },
      request: pageRequest,
    })).outlineIdByNode.size).toBe(0);
  });
});
