import { describe, expect, test } from "bun:test";
import type { InspectionSessionBinding, QueryRun, WorkerPresentationBinding } from "../src/types";
import { projectActiveRunContext } from "../src/components/workbench/activeRunContext";
import { mockOverview } from "./documentFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";
import { completeFormatFrontends, projectActiveTabTools, runTabBinding } from "./workspaceFixtures";

function query(runId: string): QueryRun {
  return { ...mockQueryRun, runId };
}

/**
 * The Run Tab bound to `runId`, over a Session whose Latest Run may differ. The
 * Tab names a source of its own, so a context read from the document shows.
 */
function runSession(
  runId: string,
  runSnapshot: QueryRun | null,
  latestRun: QueryRun | null,
  producer: WorkerPresentationBinding | null = null,
): InspectionSessionBinding {
  const tab = runTabBinding(runId, { sessionId: "session-1", sourceName: "demo.parquet", producer });
  return sessionBinding({ tab, runSnapshot, latestRun });
}

describe("active Run context", () => {
  test("does not project a File Tab's Latest successful Run", () => {
    const latest = query("run-latest");
    const active = sessionBinding({
      tab: fileTabBinding(mockOverview, { tabId: "file-tab", producer: null, route: { root: "query" } }),
      latestRun: latest,
    });

    expect(projectActiveRunContext(active)).toBeNull();
  });

  test("admits only Run Result and keeps an old Run Tab on its immutable snapshot", () => {
    const oldRun = query("run-old");
    const newerRun = query("run-new");
    const active = runSession(oldRun.runId, oldRun, newerRun);

    expect(projectActiveRunContext(active)).toEqual({
      kind: "runSnapshot",
      sessionId: "session-1",
      tabId: "run-tab",
      sourceName: "demo.parquet",
      producer: null,
      run: oldRun,
    });
    // Run Result reads the Tab snapshot when Session data projects a newer Run.
    expect(projectActiveRunContext(active)?.run).toBe(oldRun);
    expect(projectActiveTabTools(active)).toMatchObject({
      activeTabKind: "run",
      availableViews: ["workspaceExplorer", "activeTabOutline", "runResult"],
      preview: null,
      physicalEntries: null,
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
    const active = runSession(oldRun.runId, oldRun, query("run-new"), runProducer);
    active.producer = nextSessionProducer;
    expect(projectActiveRunContext(active)?.producer).toBe(runProducer);
    expect(projectActiveRunContext(active)?.run).toBe(oldRun);
    // A snapshot whose producer disagrees with its Tab fails closed.
    expect(projectActiveRunContext({ ...active, runSnapshot: query("run-old") })).toBeNull();
    const selections: string[] = [];
    projectActiveTabTools(active, {
      forProvider(provider: { workerGroupId: string }) {
        selections.push(provider.workerGroupId);
        return completeFormatFrontends;
      },
    } as Parameters<typeof projectActiveTabTools>[1]);
    // A Run Tab's Tools read its immutable Run; no plugin, least of all the
    // Session's newer producer, is consulted.
    expect(selections).not.toContain(nextSessionProducer.workerGroupId);
  });

  test("fails closed when a Run Tab has no bound snapshot", () => {
    const active = runSession("run-missing", null, query("run-new"));

    expect(projectActiveRunContext(active)).toBeNull();
    expect(projectActiveRunContext(null)).toBeNull();
  });

  test("fails closed when the snapshot runId does not match its Run Tab", () => {
    const active = runSession("run-bound", query("run-other"), query("run-new"));

    expect(projectActiveRunContext(active)).toBeNull();
    expect(projectActiveTabTools(active)).toMatchObject({
      activeTabKind: "run",
      availableViews: ["workspaceExplorer", "activeTabOutline", "runResult"],
      preview: null,
      runResult: null,
    });
  });
});
