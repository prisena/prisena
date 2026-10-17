import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { QueryEditor } from "../src/components/query/QueryViews";
import type { RunRecord, SessionQueryState } from "../src/types";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { sessionQuery } from "./sessionFixtures";

function record(ordinal: number, state: RunRecord["state"] = "succeeded", tabId: string | null = `tab-${ordinal}`): RunRecord {
  return {
    runId: `run-${ordinal}`, displayOrdinal: ordinal, state, tabId, durationMs: 1,
    closedSequence: tabId === null ? ordinal : null,
    input: { sql: `SELECT ${ordinal}`, captureProfile: { runtimeMetrics: "collect" } },
  };
}

function editor(query: SessionQueryState, close: (ids: readonly string[]) => Promise<void>) {
  return <I18nProvider><QueryEditor sessionId="runs-menu" sql="SELECT 1" query={query}
    completion={{ fields: [], tables: [] }} onSqlChange={() => {}} onRun={async () => {}}
    onCloseRunTabs={close} /></I18nProvider>;
}

test("the Runs footer freezes counts and targets at opening, excludes protected and closed Runs, and refreshes on reopening", async () => {
  const runs = [record(1), record(2, "failed"), record(3, "running"), record(4, "canceled"), record(5, "failed", null)];
  const closed: Array<readonly string[]> = [];
  const close = async (ids: readonly string[]) => { closed.push(ids); };
  const query = sessionQuery({ runs, closableRunTabIds: ["tab-1", "tab-2"] });
  const dom = await mountReactDom(editor(query, close));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (5)"));
    expect(buttonNamed(document, "Close All Run Tabs (2)").title).toBe("Kept open: Run 3, Run 4");
    expect(buttonNamed(document, "Close Failed and Canceled Run Tabs (1)").disabled).toBe(false);
    // Finishing/unpinning Runs or accepting another Run does not change this menu's batch.
    const updated = sessionQuery({ runs: [...runs, record(6)], closableRunTabIds: ["tab-1", "tab-2", "tab-3", "tab-4", "tab-6"] });
    await dom.update(editor(updated, close));
    await dom.click(buttonNamed(document, "Close All Run Tabs (2)"));
    expect(closed).toEqual([["tab-1", "tab-2"]]);
    await dom.click(buttonNamed(dom.container, "Runs (6)"));
    expect(buttonNamed(document, "Close All Run Tabs (5)").disabled).toBe(false);
  } finally { await dom.dispose(); }
});

test("a Runs footer with no eligible Tabs keeps both zero-count actions visible and disabled", async () => {
  const dom = await mountReactDom(editor(sessionQuery({ runs: [record(1, "queued")] }), async () => {}));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (1)"));
    expect(buttonNamed(document, "Close All Run Tabs (0)").disabled).toBe(true);
    expect(buttonNamed(document, "Close Failed and Canceled Run Tabs (0)").disabled).toBe(true);
  } finally { await dom.dispose(); }
});
