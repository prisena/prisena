import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { inspectorApi } from "../src/api";
import { browserSessions, freshMockOverview } from "../src/api/browserFixtures";
import {
  mockIcebergOverview,
  mockIcebergParquetFileRef,
} from "../src/api/icebergBrowserFixtures";
import {
  browserIcebergQuickLookAccount,
  mockIcebergQuickLookFixture,
  type MockIcebergStructureFixture,
} from "../src/api/quickLookBrowserFixtures";
import {
  QUICK_LOOK_LIMITS,
  normalizeQuickLookAccount,
  quickLookKey,
} from "../src/api/quickLookDecode";
import { IcebergOverviewPage } from "../src/components/iceberg/IcebergStructureViews";
import {
  ICEBERG_QUICK_LOOK_OUTLINE_IDS,
  icebergQuickLookSubject,
} from "../src/components/iceberg/quickLookIceberg";
import { ParquetStructureView } from "../src/components/parquet/ParquetAccountPages";
import { useQuickLookPicture } from "../src/components/quicklook/useQuickLookPicture";
import { sumLoads } from "../src/components/quicklook/quickLookModel";
import { projectQuickLookOutlineRing } from "../src/components/workbench/InspectionSessionOutline";
import { I18nProvider } from "../src/i18n";
import { mockPaimonParquetRowGroups } from "../src/mockData";
import type {
  IcebergInspectorActions,
  IcebergInspectorData,
  IcebergManifestEntryItem,
  IcebergTableRoute,
  InspectionSessionBinding,
  InspectorUiState,
  ParquetInspectorData,
  QuickLookAccount,
  QuickLookRequest,
  QuickLookState,
} from "../src/types";
import { icebergRoute } from "../src/workbench/inspectionRoute";

/**
 * Iceberg's half of the Quick Look wiring (ADR-0087).
 *
 * Iceberg is the first format whose picture opens nothing at all: the contract
 * carries no Iceberg identity, because a partition here has a listing page and
 * not a page of its own, so every head and every cell arrives with a null
 * identity and the Outline rings nothing. What is left to check is the mapping
 * from Route to subject, the classification the account computed, and the two
 * readings a delete file must never be summed into.
 *
 * The accounts come from the Browser Mock rather than from hand-written
 * literals, so the keys the pages look up are exactly the keys a request mints.
 */

const fixture = mockIcebergQuickLookFixture(mockIcebergOverview());
const targetRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "folded" };
const allRequest: QuickLookRequest = { subject: { kind: "target" }, detail: "all" };
const target = browserIcebergQuickLookAccount(fixture, targetRequest);

/**
 * One Browser Mock Session, opened for the asks that go through the production
 * seam and closed again.
 *
 * `browserSessions` is one registry for the whole test process, and
 * `pickIcebergTable` chooses which illustrative table it opens from what that
 * registry already holds — so a Session left open here would change the table a
 * later test picks, and with it whether its Query is gated.
 */
async function withIcebergSession<T>(
  run: (sessionId: string) => Promise<T>,
): Promise<T> {
  const overview = freshMockOverview(mockIcebergOverview());
  try {
    return await run(overview.sessionId);
  } finally {
    browserSessions.delete(overview.sessionId);
  }
}

/** One manifest entry at a partition of its own, so a fixture can span the fold. */
function entry(
  ordinal: number,
  region: string,
  bytes: number,
  records: number,
  content: IcebergManifestEntryItem["content"] = "data",
): IcebergManifestEntryItem {
  const source = fixture.entries[0];
  if (!source) throw new Error("Mock Iceberg fixture declares no manifest entry");
  return {
    ...source,
    entryRef: `iceberg-entry-tall-${ordinal}`,
    ordinal: String(ordinal),
    content,
    recordCount: String(records),
    fileSizeInBytes: String(bytes),
    partition: [{
      fieldId: 1000,
      name: "region",
      value: { kind: "text", value: region },
    }],
  };
}

describe("the Iceberg Quick Look adapter", () => {
  test("draws the target's picture for every page that reads the whole Snapshot", () => {
    for (
      const page of [
        "overview", "bound-snapshot", "schema", "partition-specs", "sort-orders",
        "manifest-occurrences", "manifest-artifacts", "file-identities",
      ] as const
    ) {
      expect(icebergQuickLookSubject({ page }), `${page} drew the wrong subject`)
        .toEqual({ subject: { kind: "target" } });
    }
  });

  test("draws no picture for one manifest, one entry or one retained value", () => {
    const pages: IcebergTableRoute[] = [
      { page: "manifest", manifestRef: "m" },
      { page: "manifest-occurrence", occurrenceRef: "o", manifestRef: "m" },
      { page: "manifest-entry", entryRef: "e", manifestRef: "m" },
      { page: "retained-value", valueRef: "v" },
    ];
    for (const page of pages) {
      expect(icebergQuickLookSubject(page), `${page.page} drew a picture`).toBeNull();
    }
  });

  test("delegates a Parquet member to the Parquet adapter, carrying its reference", () => {
    expect(icebergQuickLookSubject({
      page: "file-identity",
      identityRef: "identity",
      fileRef: mockIcebergParquetFileRef,
      within: { page: "row-group", rowGroup: 3 },
      physical: null,
    })).toEqual({
      subject: { kind: "parquetRowGroup", rowGroup: 3 },
      fileReference: mockIcebergParquetFileRef,
    });

    // The identity's own page, an ORC or Avro member addressed through
    // `physical`, and a member the walk refused all draw none.
    expect(icebergQuickLookSubject({
      page: "file-identity",
      identityRef: "identity",
      fileRef: mockIcebergParquetFileRef,
      within: null,
      physical: null,
    })).toBeNull();
    expect(icebergQuickLookSubject({
      page: "file-identity",
      identityRef: "identity",
      fileRef: "iceberg-orc",
      within: null,
      physical: { kind: "orcFile", page: { page: "overview" } },
    })).toBeNull();
    expect(icebergQuickLookSubject({
      page: "file-identity",
      identityRef: "identity",
      fileRef: null,
      within: { page: "row-groups" },
      physical: null,
    })).toBeNull();
  });

  test("rings no Outline node, because no Iceberg node carries an identity", () => {
    expect(ICEBERG_QUICK_LOOK_OUTLINE_IDS.size).toBe(0);
    expect(target.rows.every((head) => head.identity === null)).toBe(true);
    expect(target.columns.every((head) => head.identity === null)).toBe(true);
    expect(target.cells.every((cell) => cell.identity === null)).toBe(true);
  });
});

describe("the Browser Mock's Iceberg account", () => {
  test("decodes through the strict decoder the native payload will use", () => {
    const decoded = normalizeQuickLookAccount(JSON.parse(JSON.stringify(target)));
    expect(decoded.provenance).toBe("accountDerived");
    expect(decoded.subject).toEqual({ kind: "target" });
    expect(decoded.cells.length).toBe(target.cells.length);
  });

  test("answers the Iceberg Session through the same seam a native read would", async () => {
    const answered = await withIcebergSession((sessionId) => (
      inspectorApi.getQuickLookAccount(sessionId, targetRequest)
    ));
    expect(answered.rowKind).toBe("partition");
    expect(answered.columnKind).toBe("fileClass");
    expect(answered.leafKind).toBe("file");
    expect(answered.recordWord).toBe("rows");
  });

  test("crosses native partition tuples with a classified file class", () => {
    // A partition tuple is what the manifest entry declares.
    expect(target.rowsNative).toBe(true);
    // A size band and a delete class are this account's reading of the files,
    // so the card states them as one.
    expect(target.columnsNative).toBe(false);
    expect(target.rows.map((head) => head.label)).toEqual(["region=west"]);
    expect(target.columns.map((head) => head.label))
      .toEqual(["1–2 KiB", "delete files"]);
  });

  test("keeps a delete file's count out of the Snapshot's rows", () => {
    const deletes = target.cells.find((cell) => cell.column === 1);
    expect(deletes?.flags).toEqual(["deleteFile"]);
    expect(deletes?.load).toEqual({
      bytes: 1024,
      // A delete file declares deletions, never rows, so the two readings stay
      // apart: summing them would make the Snapshot look larger than it is.
      records: null,
      deleteRecords: 3,
      leaves: 1,
    });
    expect(target.cells.find((cell) => cell.column === 0)?.load).toEqual({
      bytes: 2048,
      records: 6,
      // A data file declares no deletes at all: a known zero, as the native
      // publishes it, so the partition's delete margin totals.
      deleteRecords: 0,
      leaves: 2,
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
    expect(target.coverage).toEqual({ kind: "complete", leaves: 3 });
  });

  test("states the table's lineage: metadata then the Snapshot's manifests", () => {
    expect(target.ribbon?.map((head) => head.kind))
      .toEqual(["tableMetadata", "manifestGroup"]);
    expect(target.ribbon?.[0].label).toBe("00001.metadata.json");
    expect(target.ribbon?.[0].lead).toBe("snapshot 9007199254740993");
    expect(target.ribbon?.[1].members.map((member) => [member.label, member.lead]))
      .toEqual([["data-manifest.avro", "3 entries"]]);
  });

  test("prints an unpartitioned table's one tuple as `()`", () => {
    const flat = browserIcebergQuickLookAccount(
      { ...fixture, entries: [{ ...entry(0, "x", 2048, 4), partition: [] }] },
      targetRequest,
    );
    expect(flat.rows.map((head) => head.label)).toEqual(["()"]);
  });

  test("prints a null partition value as NULL, verbatim and untranslated", () => {
    const nulls = browserIcebergQuickLookAccount(
      {
        ...fixture,
        entries: [{
          ...entry(0, "x", 2048, 4),
          partition: [{ fieldId: 1000, name: "region", value: { kind: "null" } }],
        }],
      },
      targetRequest,
    );
    expect(nulls.rows.map((head) => head.label)).toEqual(["region=NULL"]);
  });

  test("omits the delete class when the Snapshot carries no delete file", () => {
    const clean = browserIcebergQuickLookAccount(
      { ...fixture, entries: [entry(0, "west", 2048, 4)] },
      targetRequest,
    );
    expect(clean.columns.map((head) => head.label)).toEqual(["2–4 KiB"]);
    expect(clean.cells.every((cell) => cell.flags.length === 0)).toBe(true);
  });

  test("counts a deleted manifest entry in the notes rather than in the picture", () => {
    const withDeleted = browserIcebergQuickLookAccount(
      {
        ...fixture,
        entries: [
          entry(0, "west", 2048, 4),
          { ...entry(1, "east", 4096, 8), status: "deleted" },
        ],
      },
      targetRequest,
    );
    expect(withDeleted.rows.map((head) => head.label)).toEqual(["region=west"]);
    expect(withDeleted.notes)
      .toContain("1 manifest entries are deleted in this snapshot");
  });

  test("rejects a subject an Iceberg Session never declares", () => {
    for (
      const subject of [
        { kind: "orcStripe" as const, stripe: 0 },
        { kind: "parquetRowGroup" as const, rowGroup: 0 },
        { kind: "parquetColumnChunk" as const, rowGroup: 0, column: 1 },
      ]
    ) {
      expect(() => browserIcebergQuickLookAccount(fixture, { subject, detail: "folded" }))
        .toThrow();
      expect(() => browserIcebergQuickLookAccount(fixture, { subject, detail: "all" }))
        .toThrow();
    }
  });

  test("elides nothing on a Snapshot shorter than the fold, in either state", () => {
    const whole = browserIcebergQuickLookAccount(fixture, allRequest);

    expect(target.rows.every((row) => row.folded === null)).toBe(true);
    expect({ ...target, detail: "all" }).toEqual(whole);
  });
});

describe("a wide Iceberg Snapshot under the detail and band rules", () => {
  const tall: MockIcebergStructureFixture = {
    ...fixture,
    entries: Array.from({ length: 320 }, (_, index) => (
      entry(index, `p${index}`, 1_024 + index, 4)
    )),
  };
  const folded = browserIcebergQuickLookAccount(tall, targetRequest);
  const whole = browserIcebergQuickLookAccount(tall, allRequest);

  test("folds the partition axis into 24 ranges and says how many it folded", () => {
    expect(folded.rows).toHaveLength(QUICK_LOOK_LIMITS.foldedRows);
    expect(folded.rows[0].folded).toBe(13);
    expect(folded.rows[0].label).toBe("region=p0 … region=p12");
    expect(folded.notes).toContain("320 partitions folded into 24 ranges");
    // A folded head is not a node, and neither is an unfolded one here:
    // Iceberg has a file listing and not a page per partition.
    expect(folded.rows.every((head) => head.identity === null)).toBe(true);
  });

  test("draws every partition tuple when the reader asks for all", () => {
    expect(whole.detail).toBe("all");
    expect(whole.rows).toHaveLength(320);
    expect(whole.rows.every((head) => head.folded === null)).toBe(true);
    expect(whole.rows[0].label).toBe("region=p0");
    // The lineage belongs to the target in both states.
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
    const refused = browserIcebergQuickLookAccount(
      {
        ...fixture,
        entries: Array.from({ length: QUICK_LOOK_LIMITS.allRows + 1 }, (_unused, index) => (
          entry(index, `p${index}`, 1_024 + index, 4)
        )),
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
    expect(refused.cells).toEqual([]);
    expect(refused.ribbon).not.toBeNull();
  });

  test("bands data files by the exact powers of two the native projection uses", () => {
    // Band 0 is everything under a kibibyte and band k is `[2^(9+k), 2^(10+k))`,
    // which is `prisena-avro`'s rule verbatim: a mock that banded differently
    // would draw a picture the native read then redraws.
    const spread: MockIcebergStructureFixture = {
      ...fixture,
      entries: [
        entry(0, "p0", 3, 1),
        entry(1, "p1", 900, 1),
        entry(2, "p2", 1_024, 1),
        entry(3, "p3", 2_047, 1),
        entry(4, "p4", 524_288, 1),
      ],
    };
    const wide = browserIcebergQuickLookAccount(spread, targetRequest);

    expect(wide.columns.map((head) => head.label))
      .toEqual(["< 1 KiB", "1–2 KiB", "512 KiB–1 MiB"]);
    // Two files under a kibibyte are one band, not two: the leaves worth
    // telling apart are the heavy ones.
    expect(wide.columns[0].load.leaves).toBe(2);
    expect(wide.columns[1].load.leaves).toBe(2);
  });

  test("merges the smallest bands once more than eight are occupied", () => {
    const spread: MockIcebergStructureFixture = {
      ...fixture,
      entries: Array.from({ length: 12 }, (_, index) => (
        entry(index, `p${index}`, index === 0 ? 100 : 2 ** (9 + index), 4)
      )),
    };
    const wide = browserIcebergQuickLookAccount(spread, targetRequest);

    // Twelve occupied bands, eight columns: the five smallest join into one and
    // the heavy end — where one more file changes the reading most — keeps its
    // own column.
    expect(wide.columns).toHaveLength(8);
    expect(wide.columns[0].label).toBe("< 16 KiB");
    expect(wide.columns.at(-2)?.label).toBe("512 KiB–1 MiB");
    expect(wide.columns.at(-1)?.label).toBe("1–2 MiB");
    expect(wide.columns[0].load.leaves).toBe(5);
    expect(wide.notes).toContain(
      "This Snapshot's live data files fall in 12 power-of-two size bands;"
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

const data: IcebergInspectorData = {
  targetKind: "icebergTable",
  overview: mockIcebergOverview(),
  quickLook: { [quickLookKey(targetRequest)]: settled(target, targetRequest) },
  revisionRoot: null,
  revisionRootPending: false,
  revisionRootError: null,
  currentPage: null,
  currentPagePending: null,
  currentPageError: null,
  outlinePages: {},
  retainedValue: null,
  retainedValuePending: false,
  retainedValueError: null,
  nested: null,
  nestedOrc: null,
  nestedAvro: null,
  preview: null,
  pageDetail: null,
  query: null,
};

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as IcebergInspectorActions;

function render(route: IcebergTableRoute): string {
  function Page() {
    const asked = icebergQuickLookSubject(route);
    const picture = useQuickLookPicture({
      subject: asked && asked.fileReference === undefined ? asked.subject : null,
      quickLook: data.quickLook,
      actions,
      expanded: [],
      hoverKey: null,
    });
    return <IcebergOverviewPage data={data} picture={picture} onNavigate={() => {}} />;
  }
  return renderToStaticMarkup(<I18nProvider locale="en"><Page /></I18nProvider>);
}

/** Every account card's title, in the order the page states them. */
function cardTitles(markup: string): string[] {
  return [...markup.matchAll(/<article class="account-card [^"]*" aria-label="([^"]*)"/g)]
    .map(([, title]) => title);
}

describe("Iceberg pages under the Quick Look picture", () => {
  test("opens the Overview with the picture, before every ledger", () => {
    const titles = cardTitles(render({ page: "overview" }));

    expect(titles[0]).toBe("Quick look");
    expect(titles.filter((title) => title === "Quick look")).toHaveLength(1);
    expect(titles).toContain("Bound Snapshot");
  });

  test("draws the account's own axes and says the classes are a reading", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("Partitions ↓");
    expect(markup).toContain("File classes →");
    // The sentence moved behind the card's ⓘ (ADR-0087, Phase 11); the
    // picture keeps its own mark on a classified axis.
    expect(markup).toContain("quick-look-head is-classified");
    expect(markup).toContain("Metadata lineage");
    expect(markup).toContain("delete files");
  });

  test("gives every page but the Overview no picture of its own", () => {
    // The Route still warms the account for them, so a reader who walks back to
    // the Overview finds the picture already there.
    expect(cardTitles(renderToStaticMarkup(
      <I18nProvider locale="en">
        <IcebergOverviewPage data={data} onNavigate={() => {}} />
      </I18nProvider>,
    ))).not.toContain("Quick look");
  });
});

describe("a Parquet member's page beneath the Iceberg table", () => {
  /**
   * A member draws Parquet's picture, not a second Iceberg one, and it draws it
   * under the member's own File Reference.
   *
   * Checked by rendering the composition the Route host actually mounts rather
   * than by asserting on the subject alone: the reference is half of the key, so
   * a member page that minted it with the other half would look up an entry
   * nobody requested and stay pending forever. Iceberg stands for the three
   * table formats here — Delta's and Hudi's member pages compose the same
   * `ParquetStructureView` with the same two halves.
   */
  test("draws Parquet's own picture, keyed by the member's File Reference", async () => {
    const memberRequest: QuickLookRequest = {
      subject: { kind: "parquetRowGroup", rowGroup: 0 },
      detail: "folded",
    };
    const asked = icebergQuickLookSubject({
      page: "file-identity",
      identityRef: "identity",
      fileRef: mockIcebergParquetFileRef,
      within: { page: "row-group", rowGroup: 0 },
      physical: null,
    });
    const member = await withIcebergSession((sessionId) => (
      inspectorApi.getQuickLookAccount(
        sessionId,
        memberRequest,
        mockIcebergParquetFileRef,
      )
    ));
    const nested: ParquetInspectorData = {
      targetKind: "parquetFile",
      overview: null,
      quickLook: {
        [quickLookKey(memberRequest, mockIcebergParquetFileRef)]:
          settled(member, memberRequest),
      },
      rowGroups: mockPaimonParquetRowGroups,
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockPaimonParquetRowGroups.length,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      pageDetail: null,
      preview: null,
      query: null,
    };

    expect(asked).toEqual({
      subject: memberRequest.subject,
      fileReference: mockIcebergParquetFileRef,
    });
    expect(member.rowKind).toBe("column");
    expect(cardTitles(renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetStructureView
          data={nested}
          route={{ page: "row-group", rowGroup: 0 }}
          actions={actions as unknown as Parameters<typeof ParquetStructureView>[0]["actions"]}
          ownerKey="iceberg-member-tab"
          subjectKey={mockIcebergParquetFileRef}
          fileReference={mockIcebergParquetFileRef}
        />
      </I18nProvider>,
    ))).toContain("Quick look");
  });
});

describe("the Outline's end of the Tab's hover", () => {
  function outlineSession(route: IcebergTableRoute): InspectionSessionBinding {
    return {
      route: { root: "file" as const, file: icebergRoute(route) },
      data,
      ui: {
        quickLookExpanded: [],
        quickLookHover: null,
        quickLookRowFilter: {},
      } as unknown as InspectorUiState,
      actions,
    } as unknown as InspectionSessionBinding;
  }

  test("rings nothing on the table's own page", () => {
    expect(projectQuickLookOutlineRing(outlineSession({ page: "overview" }))
      .nodeByOutlineId.size).toBe(0);
  });

  test("rings nothing on a member page either, rather than Parquet's own ids", () => {
    // A member's Outline qualifies its ids with the identity that owns them, so
    // falling through to the Parquet branch would name ids this Outline never
    // mints.
    const member = outlineSession({
      page: "file-identity",
      identityRef: "identity",
      fileRef: mockIcebergParquetFileRef,
      within: { page: "row-groups" },
      physical: null,
    });
    expect(projectQuickLookOutlineRing(member).outlineIdByNode.size).toBe(0);
  });
});
