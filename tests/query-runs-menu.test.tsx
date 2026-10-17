import { expect, test } from "bun:test";
import { I18nProvider } from "../src/i18n";
import { QueryEditor } from "../src/components/query/QueryViews";
import type { RunRecord, SessionQueryState } from "../src/types";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { openRunTab, sessionQuery } from "./sessionFixtures";
import { stylesheet } from "./stylesheet";

const SESSION = "runs-menu";

function record(ordinal: number, state: RunRecord["state"] = "succeeded", tabId: string | null = `tab-${ordinal}`): RunRecord {
  return {
    runId: `run-${ordinal}`, displayOrdinal: ordinal, state, tabId, durationMs: 1,
    closedSequence: tabId === null ? ordinal : null,
    input: { sql: `SELECT ${ordinal}`, captureProfile: { runtimeMetrics: "collect" } },
  };
}

function editor(query: SessionQueryState, close: (ids: readonly string[]) => Promise<void>) {
  return <I18nProvider><QueryEditor sessionId={SESSION} sql="SELECT 1" query={query}
    completion={{ fields: [], tables: [] }} onSqlChange={() => {}} onRun={async () => {}}
    onGoToRun={() => {}} onUseRunSql={() => {}} onCloseRunTabs={close} /></I18nProvider>;
}

/** The text a control's `aria-describedby` points at, as a screen reader is given it. */
function description(control: Element): string | null {
  const ids = control.getAttribute("aria-describedby");
  if (!ids) return null;
  return ids.split(/\s+/u).map((id) => control.ownerDocument.getElementById(id)?.textContent ?? "").join(" ");
}

test("the Runs footer freezes counts and targets at opening, excludes protected and closed Runs, and refreshes on reopening", async () => {
  const runs = [record(1), record(2, "failed"), record(3, "running"), record(4, "canceled"), record(5, "failed", null)];
  const closed: Array<readonly string[]> = [];
  const close = async (ids: readonly string[]) => { closed.push(ids); };
  const openRunTabs = [
    openRunTab(runs[0], SESSION), openRunTab(runs[1], SESSION), openRunTab(runs[2], SESSION),
    openRunTab(runs[3], SESSION, { pinned: true }),
  ];
  const dom = await mountReactDom(editor(sessionQuery({ runs, openRunTabs }), close));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (5)"));
    expect(buttonNamed(document, "Close All Run Tabs (2)").title).toBe("Kept open: Run 3, Run 4");
    expect(buttonNamed(document, "Close Failed and Canceled Run Tabs (1)").disabled).toBe(false);
    expect(buttonNamed(document, "Close Failed and Canceled Run Tabs (1)").title).toBe("Kept open: Run 4");
    // Finishing/unpinning Runs or accepting another Run does not change this menu's batch.
    const updatedRuns = [record(1), record(2, "failed"), record(3), record(4, "canceled"), record(5, "failed", null), record(6)];
    const updated = sessionQuery({
      runs: updatedRuns,
      openRunTabs: updatedRuns.filter((run) => run.tabId !== null).map((run) => openRunTab(run, SESSION)),
    });
    await dom.update(editor(updated, close));
    await dom.click(buttonNamed(document, "Close All Run Tabs (2)"));
    expect(closed).toEqual([["tab-1", "tab-2"]]);
    await dom.click(buttonNamed(dom.container, "Runs (6)"));
    expect(buttonNamed(document, "Close All Run Tabs (5)").disabled).toBe(false);
    expect(buttonNamed(document, "Close All Run Tabs (5)").title).toBe("");
    expect(buttonNamed(document, "Close All Run Tabs (5)").hasAttribute("aria-describedby")).toBe(false);
  } finally { await dom.dispose(); }
});

test("a Runs footer with no eligible Tabs keeps both zero-count actions visible and disabled", async () => {
  const runs = [record(1, "queued")];
  const dom = await mountReactDom(editor(sessionQuery({ runs, openRunTabs: [openRunTab(runs[0], SESSION)] }), async () => {}));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (1)"));
    expect(buttonNamed(document, "Close All Run Tabs (0)").disabled).toBe(true);
    expect(buttonNamed(document, "Close Failed and Canceled Run Tabs (0)").disabled).toBe(true);
  } finally { await dom.dispose(); }
});

test("a footer action's Kept open names reach a screen reader, also on a disabled zero-count action", async () => {
  const runs = [record(1, "running"), record(2, "failed"), record(3)];
  const openRunTabs = [
    openRunTab(runs[0], SESSION), openRunTab(runs[1], SESSION, { pinned: true }), openRunTab(runs[2], SESSION, { pinned: true }),
  ];
  const dom = await mountReactDom(editor(sessionQuery({ runs, openRunTabs }), async () => {}));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (3)"));
    const all = buttonNamed(document, "Close All Run Tabs (0)");
    const failed = buttonNamed(document, "Close Failed and Canceled Run Tabs (0)");
    expect(all.disabled).toBe(true);
    expect(failed.disabled).toBe(true);
    // The hover text is unchanged; the same words are the button's description.
    expect(all.title).toBe("Kept open: Run 1, Run 2, Run 3");
    expect(description(all)).toBe("Kept open: Run 1, Run 2, Run 3");
    expect(description(failed)).toBe("Kept open: Run 2");
    // The description is not drawn: it adds nothing to the visible menu.
    const describedBy = document.getElementById(all.getAttribute("aria-describedby")!)!;
    expect(describedBy.hidden).toBe(true);
    expect(describedBy.closest(".query-runs-menu")).not.toBeNull();
  } finally { await dom.dispose(); }
});

/** The value the last rule naming exactly `selector` gives `property`: the cascade between equal selectors. */
function cascaded(selector: string, property: string): string | undefined {
  const rules = [...stylesheet.replace(/\/\*[\s\S]*?\*\//g, "").matchAll(/([^{}]*)\{([^{}]*)\}/g)]
    .filter((rule) => rule[1].trim().split(/\s*,\s*/u).includes(selector));
  return rules.map((rule) => new RegExp(`(?:^|;)\\s*${property}\\s*:\\s*([^;]+)`, "u").exec(rule[2])?.[1]?.trim())
    .filter((value) => value !== undefined).at(-1);
}

test("only the Runs list scrolls, so the caption and the batch closes stay in view", () => {
  // #656 scenario 35 opens many Run Tabs: the batch closes must not sit after
  // every row of a 420px scroll box.
  expect(cascaded(".query-runs-menu", "display")).toBe("flex");
  expect(cascaded(".query-runs-menu", "flex-direction")).toBe("column");
  expect(cascaded(".query-runs-menu", "overflow")).toBe("hidden");
  expect(cascaded(".query-runs-menu", "max-height"))
    .toBe("min(420px, calc(100vh - 80px), var(--radix-popover-content-available-height, 420px))");
  expect(cascaded(".query-runs-menu__list", "overflow-y")).toBe("auto");
  expect(cascaded(".query-runs-menu__list", "min-height")).toBe("0");
  expect(cascaded(".query-runs-menu__list", "flex")).toBe("1 1 auto");
  expect(cascaded(".query-runs-menu > .query-runs-menu__footer", "flex")).toBe("none");
  expect(cascaded(".query-runs-menu > .query-runs-menu__caption", "flex")).toBe("none");
});

test("the batch closes follow the whole list in reading and focus order, outside its scrolling area", async () => {
  const runs = Array.from({ length: 40 }, (_, index) => record(index + 1));
  const dom = await mountReactDom(editor(sessionQuery({
    runs, openRunTabs: runs.map((run) => openRunTab(run, SESSION)),
  }), async () => {}));
  try {
    await dom.click(buttonNamed(dom.container, "Runs (40)"));
    const menu = document.querySelector(".query-runs-menu")!;
    expect([...menu.children].map((child) => child.className)).toEqual([
      "query-runs-menu__caption", "query-runs-menu__list", "query-runs-menu__footer",
    ]);
    const footer = menu.querySelector(".query-runs-menu__footer")!;
    expect(footer.closest(".query-runs-menu__list")).toBeNull();
    // Tab order: every row's actions, newest Run first, then the two batch closes.
    const buttons = [...menu.querySelectorAll<HTMLButtonElement>("button")].map((button) => button.textContent?.trim());
    expect(buttons.slice(-2)).toEqual(["Close Failed and Canceled Run Tabs (0)", "Close All Run Tabs (40)"]);
    expect(buttons.slice(0, 2)).toEqual(["Go to", "Use this SQL"]);
    expect(buttons).toHaveLength(40 * 2 + 2);
  } finally { await dom.dispose(); }
});
