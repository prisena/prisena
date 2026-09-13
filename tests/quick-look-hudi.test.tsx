import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { browserSessions, freshMockOverview } from "../src/api/browserFixtures";
import { mockHudiFileRef, mockHudiOverview } from "../src/api/hudiBrowserFixtures";
import {
  browserHudiQuickLookAccount,
  mockHudiQuickLookFixture,
  type MockHudiStructureFixture,
} from "../src/api/quickLookBrowserFixtures";
import {
  QUICK_LOOK_LIMITS,
  normalizeQuickLookAccount,
  quickLookKey,
} from "../src/api/quickLookDecode";
import { HudiOverviewPage } from "../src/components/hudi/HudiStructureViews";
import {
  HUDI_QUICK_LOOK_OUTLINE_IDS,
  hudiQuickLookSubject,
} from "../src/components/hudi/quickLookHudi";
import { useQuickLookPicture } from "../src/components/quicklook/useQuickLookPicture";
import { sumLoads } from "../src/components/quicklook/quickLookModel";
import { projectQuickLookOutlineRing } from "../src/components/workbench/InspectionSessionOutline";
import { I18nProvider } from "../src/i18n";
import type {
  HudiArtifact,
  HudiFileGroup,
  HudiFileSlice,
  HudiInspectorActions,
  HudiInspectorData,
  HudiPageRequest,
  HudiPartition,
  HudiTableRoute,
  HudiTimelineOccurrence,
  InspectionSessionBinding,
  InspectorUiState,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import { hudiRoute } from "../src/workbench/inspectionRoute";

/**
 * Hudi's half of the Quick Look wiring (ADR-0087).
 *
 * Hudi's picture crosses the partition paths the table wrote with the role each
 * file plays in its file group — the active slice's base file, the active
 * slice's logs, and everything a newer slice superseded. Like Iceberg's and
 * Delta's it opens nothing: the contract carries no Hudi identity, so not even
 * the `hudi-partition:` ids the Outline already mints are rung.
 *
 * The accounts come from the Browser Mock rather than from hand-written
 * literals, so the keys the pages look up are exactly the keys a request mints.
 */

const fixture = mockHudiQuickLookFixture(mockHudiOverview());
const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const allRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const target = browserHudiQuickLookAccount(fixture, targetRequest);
const pageRequest: HudiPageRequest = {
  kind: "partitions",
  parentRef: null,
  offset: 0,
  limit: 50,
};

/** One partition holding one file group, so a fixture can span the fold. */
function partitionAt(ordinal: number): {
  partition: HudiPartition;
  group: HudiFileGroup;
  slices: HudiFileSlice[];
  artifacts: HudiArtifact[];
} {
  const source = fixture.artifacts[0];
  if (!source) throw new Error("Mock Hudi fixture declares no artifact");
  const path = `region=p${ordinal}`;
  const fileId = `file-${ordinal}`;
  const active = `hudi-slice-${ordinal}-active`;
  const older = `hudi-slice-${ordinal}-older`;
  const artifact = (nodeRef: string, kind: HudiArtifact["artifactKind"], bytes: number) => ({
    ...source,
    nodeRef,
    artifactKind: kind,
    relativePath: `${path}/${nodeRef}`,
    fileId,
    bytes: String(bytes),
  });
  return {
    partition: { nodeRef: `hudi-partition-${ordinal}`, path, fileGroupCount: "1" },
    group: {
      nodeRef: `hudi-group-${ordinal}`,
      partitionPath: path,
      fileId,
      activeSliceRef: active,
    },
    slices: [
      {
        nodeRef: active,
        partitionPath: path,
        fileId,
        creationInstant: "20260830010101",
        baseArtifactRef: `hudi-base-${ordinal}`,
        logArtifactRefs: [`hudi-log-${ordinal}`],
      },
      {
        nodeRef: older,
        partitionPath: path,
        fileId,
        creationInstant: "20260830010000",
        baseArtifactRef: `hudi-previous-${ordinal}`,
        logArtifactRefs: [],
      },
    ],
    artifacts: [
      artifact(`hudi-base-${ordinal}`, "baseFile", 1_024 + ordinal),
      artifact(`hudi-log-${ordinal}`, "logFile", 64),
      artifact(`hudi-previous-${ordinal}`, "baseFile", 512),
    ],
  };
}

/** A fixture of `count` partitions, each with a base, a log and a superseded file. */
function tableOf(count: number): MockHudiStructureFixture {
  const built = Array.from({ length: count }, (_, index) => partitionAt(index));
  return {
    ...fixture,
    partitions: built.map((item) => item.partition),
    fileGroups: built.map((item) => item.group),
    fileSlices: built.flatMap((item) => item.slices),
    artifacts: built.flatMap((item) => item.artifacts),
  };
}

describe("the Hudi Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole Instant", () => {
    for (
      const page of [
        "overview", "bound-instant", "table-contract", "operations",
        "capabilities", "provider-inventory", "resource-account",
      ] as const
    ) {
      expect(hudiQuickLookSubject({ page }), `${page} drew the wrong subject`)
        .toEqual({ subject: { kind: "target" } });
    }
    for (
      const page of [
        "timeline", "instant-metadata", "partitions", "file-groups", "file-slices",
        "artifacts", "log-blocks", "active-base-files", "raw-values",
      ] as const
    ) {
      expect(
        hudiQuickLookSubject({ page, request: pageRequest }),
        `${page} drew the wrong subject`,
      ).toEqual({ subject: { kind: "target" } });
    }
  });

  test("draws no picture for one artifact or one raw value", () => {
    const pages: HudiTableRoute[] = [
      { page: "artifact", artifactRef: "a", request: pageRequest },
      { page: "raw-value", valueRef: "v", request: pageRequest },
    ];
    for (const page of pages) {
      expect(hudiQuickLookSubject(page), `${page.page} drew a picture`).toBeNull();
    }
  });

  test("delegates a base file to the Parquet adapter, carrying its reference", () => {
    expect(hudiQuickLookSubject({
      page: "active-base-file",
      fileRef: mockHudiFileRef,
      within: { page: "column-chunk", rowGroup: 1, column: 4 },
      request: pageRequest,
    })).toEqual({
      subject: { kind: "parquetColumnChunk", rowGroup: 1, column: 4 },
      fileReference: mockHudiFileRef,
    });
    expect(hudiQuickLookSubject({
      page: "active-base-file",
      fileRef: mockHudiFileRef,
      within: null,
      request: pageRequest,
    })).toBeNull();
  });

  test("rings no Outline node, because no Hudi node carries an identity", () => {
    expect(HUDI_QUICK_LOOK_OUTLINE_IDS.size).toBe(0);
    expect(target.rows.every((head) => head.identity === null)).toBe(true);
    expect(target.cells.every((cell) => cell.identity === null)).toBe(true);
  });
});

describe("the Browser Mock's Hudi account", () => {
  test("decodes through the strict decoder the native payload will use", () => {
    const decoded = normalizeQuickLookAccount(JSON.parse(JSON.stringify(target)));
    expect(decoded.provenance).toBe("accountDerived");
    expect(decoded.subject).toEqual({ kind: "target" });
    expect(decoded.cells.length).toBe(target.cells.length);
  });

  test("answers the Hudi Session through the same seam a native read would", async () => {
    // Closed again: `browserSessions` is one registry for the whole test
    // process, and `pickHudiTable` chooses which illustrative table it opens
    // from how many Hudi Sessions that registry already holds — so a Session
    // left open here would change the table a later test picks.
    const overview = freshMockOverview(mockHudiOverview(), null);
    const answered = await inspectorApi.getQuickLookAccount(
      overview.sessionId,
      targetRequest,
    ).finally(() => browserSessions.delete(overview.sessionId));
    expect(answered.rowKind).toBe("partition");
    expect(answered.columnKind).toBe("fileRole");
    expect(answered.leafKind).toBe("file");
  });

  test("crosses native partition paths with a classified file role", () => {
    expect(target.rowsNative).toBe(true);
    expect(target.columnsNative).toBe(false);
    // The path exactly as the table wrote it.
    expect(target.rows.map((head) => head.label)).toEqual(["region=west"]);
    // This Instant's one slice is the active one and carries no log file, so
    // the other two roles are omitted rather than drawn as empty columns.
    expect(target.columns.map((head) => head.label)).toEqual(["base"]);
  });

  test("states bytes and files, and says whose count is missing", () => {
    expect(target.cells[0].load).toEqual({
      bytes: 1024,
      // An artifact declares its stored size and never a row count.
      records: null,
      deleteRecords: null,
      leaves: 1,
    });
    expect(target.notes)
      .toContain("an artifact declares no row count, so this picture omits rows");
  });

  test("flags nothing and says so when the timeline retains no pending clean", () => {
    expect(target.cells.every((cell) => cell.flags.length === 0)).toBe(true);
    expect(target.notes).toContain(
      "the retained timeline declares no pending clean, so no file is flagged",
    );
  });

  test("flags a partition whose file group a pending clean names", () => {
    const source = fixture.timeline[0];
    if (!source) throw new Error("Mock Hudi fixture declares no timeline instant");
    const pending: HudiTimelineOccurrence = {
      ...source,
      nodeRef: "hudi-clean-requested",
      relativePath: ".hoodie/20260830010303.clean.requested.file-0",
      action: "clean",
      state: "requested",
    };
    const table = tableOf(2);
    const cleaned = browserHudiQuickLookAccount(
      { ...table, timeline: [...table.timeline, pending] },
      targetRequest,
    );

    // Only the group the clean names, and only the roles that group has files
    // in: a flag on every row would say the whole table is being cleaned.
    expect(cleaned.cells.filter((cell) => cell.flags.includes("pendingClean")))
      .toHaveLength(3);
    expect(cleaned.cells.filter(
      (cell) => cell.row === 0 && cell.flags.includes("pendingClean"),
    )).toHaveLength(3);
    expect(cleaned.notes).not.toContain(
      "the retained timeline declares no pending clean, so no file is flagged",
    );
  });

  test("reads base, log and previous as three roles of one file group", () => {
    const table = browserHudiQuickLookAccount(tableOf(1), targetRequest);
    expect(table.columns.map((head) => head.label)).toEqual(["base", "log", "previous"]);
    expect(table.cells.map((cell) => [cell.column, cell.load.bytes, cell.load.leaves]))
      .toEqual([[0, 1_024, 1], [1, 64, 1], [2, 512, 1]]);
    // The row's own load is what its cells sum to.
    expect(table.rows[0].load).toEqual(
      sumLoads(table.cells.map((cell) => cell.load)),
    );
    expect(table.coverage).toEqual({ kind: "complete", leaves: 3 });
  });

  test("reconciles every margin with the cells that cross it", () => {
    const table = browserHudiQuickLookAccount(tableOf(4), targetRequest);
    table.rows.forEach((head, row) => {
      expect(head.load).toEqual(
        sumLoads(table.cells.filter((cell) => cell.row === row).map((cell) => cell.load)),
      );
    });
    table.columns.forEach((head, column) => {
      expect(head.load).toEqual(
        sumLoads(
          table.cells.filter((cell) => cell.column === column).map((cell) => cell.load),
        ),
      );
    });
  });

  test("states the table's lineage: timeline, then properties", () => {
    expect(target.ribbon?.map((head) => head.kind)).toEqual(["timeline", "properties"]);
    expect(target.ribbon?.[0].members.map((member) => [member.label, member.lead]))
      .toEqual([["20260830010101.commit", "commit"]]);
    expect(target.ribbon?.[1].label).toBe("hoodie.properties");
    // This arena's provider inventory declares no metadata table, so the head
    // is omitted rather than drawn empty.
    expect(target.ribbon?.some((head) => head.kind === "metadataTable")).toBe(false);
  });

  test("states a metadata table when the provider inventory declares one", () => {
    const overview = mockHudiOverview();
    const withMetadata = browserHudiQuickLookAccount(
      {
        ...fixture,
        overview: {
          ...overview,
          providerInventory: {
            ...overview.providerInventory,
            entries: [
              ...overview.providerInventory.entries,
              {
                relativePath: ".hoodie/metadata/files/base.hfile",
                bytes: "2048",
                revision: "stamp:2048:1720000000000000000",
              },
            ],
          },
        },
      },
      targetRequest,
    );
    const head = withMetadata.ribbon?.find((item) => item.kind === "metadataTable");
    expect(head?.bytes).toBe(2048);
    expect(head?.lead).toBe("1 files");
  });

  test("rejects a subject a Hudi Session never declares", () => {
    for (
      const subject of [
        { kind: "orcColumn" as const, stripe: 0, column: 1 },
        { kind: "parquetRowGroup" as const, rowGroup: 0 },
      ]
    ) {
      expect(() => browserHudiQuickLookAccount(fixture, { subject, detail: "folded" }))
        .toThrow();
      expect(() => browserHudiQuickLookAccount(fixture, { subject, detail: "all" }))
        .toThrow();
    }
  });

  test("elides nothing on a table shorter than the fold, in either state", () => {
    const whole = browserHudiQuickLookAccount(fixture, allRequest);

    expect(target.rows.every((row) => row.folded === null)).toBe(true);
    expect({ ...target, detail: "all" }).toEqual(whole);
  });
});

describe("a wide Hudi table under the two states of detail", () => {
  const tall = tableOf(320);
  const folded = browserHudiQuickLookAccount(tall, targetRequest);
  const whole = browserHudiQuickLookAccount(tall, allRequest);

  test("folds the partition axis into 24 ranges and says how many it folded", () => {
    expect(folded.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    expect(folded.rows[0].folded).toBe(13);
    expect(folded.rows[0].label).toBe("region=p0 … region=p12");
    expect(folded.notes).toContain("320 partitions folded into 24 ranges");
    expect(folded.rows.every((head) => head.identity === null)).toBe(true);
  });

  test("draws every partition path when the reader asks for all", () => {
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
    const refused = browserHudiQuickLookAccount(
      tableOf(QUICK_LOOK_LIMITS.allRows + 1),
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
});

// ---------------------------------------------------------------------------
// The pages
// ---------------------------------------------------------------------------

function settled(data: QuickLookAccount, request: QuickLookRequest): QuickLookState {
  return { requestId: "quick-look-fixture", request, data, loading: false, error: null };
}

const data: HudiInspectorData = {
  targetKind: "hudiTable",
  overview: mockHudiOverview(),
  quickLook: { [quickLookKey(targetRequest)]: settled(target, targetRequest) },
  revisionRoot: null,
  revisionRootPending: false,
  revisionRootError: null,
  currentPage: null,
  currentPageRequest: null,
  currentPagePending: null,
  currentPageError: null,
  outlinePages: {},
  retainedRaw: null,
  retainedRawPending: false,
  retainedRawError: null,
  nested: null,
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as HudiInspectorActions;

function render(route: HudiTableRoute): string {
  function Page() {
    const asked = hudiQuickLookSubject(route);
    const picture = useQuickLookPicture({
      subject: asked && asked.fileReference === undefined ? asked.subject : null,
      quickLook: data.quickLook,
      actions,
      expanded: [],
      hoverKey: null,
    });
    return <HudiOverviewPage data={data} picture={picture} onNavigate={() => {}} />;
  }
  return renderToStaticMarkup(<I18nProvider locale="en"><Page /></I18nProvider>);
}

function cardTitles(markup: string): string[] {
  return [...markup.matchAll(/<article class="account-card [^"]*" aria-label="([^"]*)"/g)]
    .map(([, title]) => title);
}

describe("Hudi pages under the Quick Look picture", () => {
  test("opens the Overview with the picture, before every ledger", () => {
    const titles = cardTitles(render({ page: "overview" }));

    expect(titles[0]).toBe("Quick look");
    expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
    expect(titles).toContain("Bound Instant");
  });

  test("draws the account's own axes and says the roles are a reading", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("Partitions ↓");
    expect(markup).toContain("File roles →");
    // The sentence moved behind the card's ⓘ (ADR-0087, Phase 11); the
    // picture keeps its own mark on a classified axis.
    expect(markup).toContain("quick-look-head is-classified");
    expect(markup).toContain("Metadata lineage");
  });

  test("gives every page but the Overview no picture of its own", () => {
    expect(cardTitles(renderToStaticMarkup(
      <I18nProvider locale="en">
        <HudiOverviewPage data={data} onNavigate={() => {}} />
      </I18nProvider>,
    ))).not.toContain("Quick look");
  });
});

describe("the Outline's end of the Tab's hover", () => {
  function outlineSession(route: HudiTableRoute): InspectionSessionBinding {
    return {
      route: { root: "file" as const, file: hudiRoute(route) },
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
      page: "active-base-file",
      fileRef: mockHudiFileRef,
      within: { page: "row-groups" },
      request: pageRequest,
    })).outlineIdByNode.size).toBe(0);
  });
});
