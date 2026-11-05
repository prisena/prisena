import { afterEach, expect, mock, spyOn, test } from "bun:test";
import { inspectorApi } from "../src/api";
import { mockOverview } from "./documentFixtures";
import { executeSessionQuery, SELECT_ALL_SQL } from "../src/workbench/queryExecution";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { createReducedFormatFrontendsForTest } from "../src/formats/frontend";
import { mockQueryRun } from "./tabularFixtures";
import { completeFormatFrontends, driveWorkspaceSources as harness } from "./workspaceFixtures";
import { completeRun, submitRun } from "./runFixtures";

function opened(state: InspectorWorkspaceState, id: string) {
  return reduce(state, { type: "session/opened", placement: "current", session: {
    overview: { ...mockOverview, sessionId: id }, openedAt: mockOverview.modifiedAt,
    queryDraft: `SELECT count(*) FROM data -- ${id}`,
  } });
}
/** The source Session with one delivered Run. */
function withRun(state: InspectorWorkspaceState) {
  return completeRun(state, "source", mockQueryRun);
}
const runs = (state: InspectorWorkspaceState) => Object.values(state.tabs).filter(tab => tab.kind === "run");
afterEach(() => { mock.restore(); });

test("an unselected format Query never enters reducer or native execution", async () => {
  const h = harness(opened(createInspectorWorkspaceState(), "source"));
  const formatFunctions = createReducedFormatFrontendsForTest({
    declared: ["parquet.recognize", "parquet.open"],
  });
  const query = spyOn(inspectorApi, "runQuery");
  expect(await executeSessionQuery(
    h.workspaceRef,
    h.dispatch,
    "source",
    "source",
    SELECT_ALL_SQL,
    formatFunctions,
  )).toBe("unavailable");
  expect(query).not.toHaveBeenCalled();
  expect(runs(h.state())).toHaveLength(0);
  expect(h.state().runningSessionIds).toEqual([]);
  expect(h.state().sessions.source.error).toBeNull();
});
