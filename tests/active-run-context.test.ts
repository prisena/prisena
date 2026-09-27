import { describe, expect, test } from "bun:test";
import { createCompleteFormatFrontendsForTest } from "../src/formats/frontend";

const completeFormatFrontends = createCompleteFormatFrontendsForTest();
/** Test-local default: production call sites read the live realm directory. */
const projectActiveTabTools = (
  a0: Parameters<typeof projectActiveTabToolsWith>[0],
  capabilities: Parameters<typeof projectActiveTabToolsWith>[1] = completeFormatFrontends,
) => projectActiveTabToolsWith(a0, capabilities);

import { mockOverview } from "../src/mockData";
import type { InspectionSessionBinding, InspectionTabBinding, QueryRun } from "../src/types";
import { projectActiveRunContext } from "../src/components/workbench/activeRunContext";
import { projectActiveTabTools as projectActiveTabToolsWith } from "../src/components/workbench/activeTabTools";
import { mockQueryRun } from "./tabularFixtures";

function query(runId: string): QueryRun {
  return { ...mockQueryRun, runId };
}

function session(
  tab: InspectionTabBinding,
  dataQuery: QueryRun | null,
  latestRun: QueryRun | null,
): InspectionSessionBinding {
  return {
    tab,
    route: tab.route,
    runSnapshot: tab.kind === "run" ? dataQuery : null,
    data: {
      quickLook: {},
      targetKind: "parquetFile",
      overview: mockOverview,
      rowGroups: [],
      rowGroupOffset: 0,
      rowGroupLimit: 100,
      rowGroupTotal: mockOverview.rowGroupCount,
      columnPaths: {},
      columnChunks: {},
      pages: {},
      preview: null,
      pageDetail: null,
      query: dataQuery,
    },
    latestRun,
    ui: {
      quickLookExpanded: [],
      quickLookHover: null,
      quickLookRowFilter: {},
      activeSection: "overview",
      selectedRowGroup: null,
      selectedColumn: null,
      busy: null,
      error: null,
      errorCategory: null,
      queryDraft: "select * from data",
    },
    actions: {} as InspectionSessionBinding["actions"],
  };
}

const reference = {
  sessionId: "session-1",
  targetKind: "parquetFile" as const,
  sourceName: "demo.parquet",
  sourcePath: "/demo.parquet",
  sourceRevision: "revision-1",
  fileSize: 1,
  modifiedAt: "2026-08-08T00:00:00Z",
  openedAt: "2026-08-08T00:00:00Z",
  duplicateOrdinal: 1,
  presentation: { state: "live" as const },
  resourceReport: "notReported" as const,
  hasError: false,
  closing: false,
};

describe("active Run context", () => {
  test("does not project a File Tab's Latest successful Run", () => {
    const latest = query("run-latest");
    const active = session({
      ...reference,
      kind: "file",
      tabId: "file-tab",
      producer: null,
      route: { root: "query" },
    }, null, latest);

    expect(projectActiveRunContext(active)).toBeNull();
  });

  test("admits only Run Result and keeps an old Run Tab on its immutable snapshot", () => {
    const oldRun = query("run-old");
    const newerRun = query("run-new");
    const active = session({
      ...reference,
      kind: "run",
      tabId: "run-tab",
      runId: oldRun.runId,
      producer: null,
      route: { root: "run", page: "results" },
    }, oldRun, newerRun);

    expect(projectActiveRunContext(active)).toEqual({
      kind: "runSnapshot",
      sessionId: "session-1",
      tabId: "run-tab",
      sourceName: "demo.parquet",
      producer: null,
      run: oldRun,
    });
    expect(projectActiveTabTools(active)).toMatchObject({
      activeTabKind: "run",
      availableViews: ["workspaceExplorer", "activeTabOutline", "runResult"],
      preview: null,
      runResult: { run: oldRun },
    });
  });

  test("Run Result uses its Tab producer after the Session binding changes", () => {
    const runProducer = {
      workerGroupId: "prisena.plugin.parquet.v1",
      entryReference: "entry-a",
      epochReference: "entry-a:1",
    };
    const nextSessionProducer = {
      workerGroupId: "prisena.plugin.parquet-second.v1",
      entryReference: "entry-b",
      epochReference: "entry-b:2",
    };
    // Admission tags every published Run with its Tab's producer.
    const oldRun: QueryRun = { ...query("run-old"), providerId: runProducer.workerGroupId };
    const active = session({
      ...reference,
      kind: "run",
      tabId: "run-tab",
      runId: oldRun.runId,
      producer: runProducer,
      route: { root: "run", page: "results" },
    }, oldRun, query("run-new"));
    active.producer = nextSessionProducer;
    expect(projectActiveRunContext(active)?.producer).toBe(runProducer);
    // A snapshot whose producer disagrees with its Tab fails closed.
    expect(projectActiveRunContext({ ...active, runSnapshot: query("run-old") })).toBeNull();
    const selections: string[] = [];
    projectActiveTabTools(active, {
      forProvider(provider: { workerGroupId: string }) {
        selections.push(provider.workerGroupId);
        return completeFormatFrontends;
      },
    } as Parameters<typeof projectActiveTabToolsWith>[1]);
    expect(selections).toEqual([runProducer.workerGroupId]);
  });

  test("Run Result reads the Tab snapshot when Session data projects a newer Run", () => {
    const oldRun = query("run-old");
    const newerRun = query("run-new");
    const active = session({
      ...reference,
      kind: "run",
      tabId: "run-tab",
      runId: oldRun.runId,
      producer: null,
      route: { root: "run", page: "results" },
    }, newerRun, newerRun);
    active.runSnapshot = oldRun;
    expect(projectActiveRunContext(active)?.run).toBe(oldRun);
  });

  test("passes a plugin's Run only to the Run Tab of its producing plugin", () => {
    const providerId = "prisena.plugin.private-result-test.v1";
    const producer = { workerGroupId: providerId,
      entryReference: "entry-private", epochReference: "entry-private:1" };
    const run: QueryRun = { ...mockQueryRun, providerId, runId: "run-private" };
    const active = session({ ...reference, kind: "run", tabId: "run-private-tab",
      runId: run.runId, producer, route: { root: "run", page: "summary" } },
    null, null);
    active.runSnapshot = run;
    expect(projectActiveRunContext(active)?.run).toBe(run);
    if (active.tab.kind !== "run") throw new Error("Expected Run Tab");
    active.tab = { ...active.tab, producer: { ...producer, workerGroupId: "other" } };
    expect(projectActiveRunContext(active)).toBeNull();
  });

  test("fails closed when a Run Tab has no bound snapshot", () => {
    const active = session({
      ...reference,
      kind: "run",
      tabId: "run-tab",
      runId: "run-missing",
      producer: null,
      route: { root: "run", page: "results" },
    }, null, query("run-new"));

    expect(projectActiveRunContext(active)).toBeNull();
    expect(projectActiveRunContext(null)).toBeNull();
  });

  test("fails closed when the snapshot runId does not match its Run Tab", () => {
    const active = session({
      ...reference,
      kind: "run",
      tabId: "run-tab",
      runId: "run-bound",
      producer: null,
      route: { root: "run", page: "results" },
    }, query("run-other"), query("run-new"));

    expect(projectActiveRunContext(active)).toBeNull();
    expect(projectActiveTabTools(active)).toMatchObject({
      activeTabKind: "run",
      availableViews: ["workspaceExplorer", "activeTabOutline", "runResult"],
      preview: null,
      runResult: null,
    });
  });
});
