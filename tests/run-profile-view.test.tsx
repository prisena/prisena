import { describe, expect, test } from "bun:test";
import { act, useState } from "react";
import { I18nProvider } from "../src/i18n";
import { heatHeadCadence, heatHeadText } from "../src/components/run/profile/ProfileOperators";
import { RunProfileView } from "../src/components/run/profile/RunProfileView";
import { FOLDED_PROFILE, INITIAL_PROFILE_PAGE, type ProfilePageState } from "../src/components/run/profile/profileState";
import { RUN_VIEW_SEARCH_ATTRIBUTE, runViewSearchField } from "../src/components/workbench/queryCommandInput";
import type { RunMetricsEvidence, RunProfileDisclosure, RunProfilePart } from "../src/types";
import { createInspectorWorkspaceState, inspectorWorkspaceReducer as reduce } from "../src/workbench/workspaceReducer";
import { projectPaneState } from "../src/workbench/workspaceSelectors";
import type { InspectorWorkspaceState } from "../src/workbench/workspaceState";
import { mockOverview } from "./documentFixtures";
import { metrics, onePartitionMetrics, sendTimeRun, wideSendTimeRun } from "./profileFixtures";
import { mockQueryRun } from "./tabularFixtures";
import { completeRun, runTabOf } from "./runFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { stylesheet } from "./stylesheet";

/**
 * The Profile view (#655; #656 scenarios 11–13): Operators with the hottest
 * operator chosen, its inspector's two states, strips and heat cells, and
 * Observations with its search, facets, toggles and orders — mounted in a
 * DOM with the page state and the Tab's two toggles held as the Run page
 * holds them.
 */

interface Recorded {
  readonly disclosures: RunProfileDisclosure[];
  readonly shownInPlan: number[];
}

function Harness({ part, recorded, drawn = () => true, metricsEvidence = metrics }: {
  part: RunProfilePart;
  recorded: Recorded;
  drawn?(instance: number): boolean;
  metricsEvidence?: RunMetricsEvidence;
}) {
  const [page, setPage] = useState<ProfilePageState>(INITIAL_PROFILE_PAGE);
  const [disclosure, setDisclosure] = useState<RunProfileDisclosure>(FOLDED_PROFILE);
  const [selected, setSelected] = useState<number | null>(null);
  return (
    <RunProfileView
      metrics={metricsEvidence}
      part={part}
      selectedInstance={selected}
      onSelectInstance={setSelected}
      onShowInPlan={(instance) => recorded.shownInPlan.push(instance)}
      drawnInstance={drawn}
      disclosure={disclosure}
      onDisclosure={(next) => { recorded.disclosures.push(next); setDisclosure(next); }}
      page={page}
      onPage={setPage}
    />
  );
}

async function mount(part: RunProfilePart, options: { drawn?(instance: number): boolean; metricsEvidence?: RunMetricsEvidence } = {}) {
  const recorded: Recorded = { disclosures: [], shownInPlan: [] };
  const dom = await mountReactDom(<I18nProvider>
    <Harness part={part} recorded={recorded} drawn={options.drawn} metricsEvidence={options.metricsEvidence} />
  </I18nProvider>);
  return { dom, recorded };
}

async function press(element: Element, key: string) {
  await act(async () => { element.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })); });
}

/** Lays one element out where a test says, as happy-dom lays nothing out. */
function place(element: Element, rect: { top: number; left: number; height: number; width: number }) {
  element.getBoundingClientRect = () => ({
    ...rect, x: rect.left, y: rect.top, bottom: rect.top + rect.height, right: rect.left + rect.width, toJSON: () => rect,
  }) as DOMRect;
}

const treeItems = (root: ParentNode) => [...root.querySelectorAll<HTMLElement>('[role="treeitem"]')];
/** An element's words as a reader meets them: each text node apart, whitespace collapsed. */
function text(element: Element | null | undefined): string {
  if (!element) return "";
  const words: string[] = [];
  const walk = (node: Node) => {
    if (node.nodeType === 3) {
      const value = node.textContent?.trim();
      if (value) words.push(value);
    }
    node.childNodes.forEach(walk);
  };
  walk(element);
  return words.join(" ").replace(/\s+/gu, " ");
}

describe("Operators (#655 Q1, Q7; #656 scenario 11)", () => {
  test("opens on the hottest operator, in plan order, an instance with two parents listed under each", async () => {
    const { dom } = await mount("operators");
    try {
      const items = treeItems(dom.container);
      expect(items.map((item) => item.getAttribute("aria-level"))).toEqual(["1", "2", "3", "2", "3"]);
      expect(items.filter((item) => item.getAttribute("aria-selected") === "true").map(text)).toEqual([
        expect.stringContaining("FilterExec #2"),
      ]);
      expect(text(items[4])).toContain("listed again");
      // Each operator reads its share of the summed elapsed_compute, its engine summary and its rows.
      expect(text(items[0])).toMatch(/HashJoinExec #0.*<0\.1%.*Σ.*1\.00 µs.*12 rows/u);
      // An operator without an elapsed_compute summary has no share, not 0%.
      expect(text(items[2])).toContain("—");
      expect(text(dom.container.querySelector(".profile-inspector__head"))).toContain("FilterExec #2");
      await dom.click(buttonNamed(dom.container, "By share of time"));
      expect(treeItems(dom.container).map((item) => text(item.querySelector(".profile-tree__name"))))
        .toEqual(["FilterExec", "HashJoinExec", "RepartitionExec", "DataSourceExec"]);
    } finally { await dom.dispose(); }
  });

  test("a row's reading and the foot give way by rule, never cut, and say all of it in their titles (#656 scenario 37)", async () => {
    const { dom } = await mount("operators");
    try {
      const reading = treeItems(dom.container)[0]!.querySelector<HTMLElement>(".profile-tree__reading")!;
      // The share first, then the summed time, then the rows: narrow, they give way from the last.
      expect([...reading.children].map((part) => text(part))).toEqual(["<0.1%", "Σ 1.00 µs", "· 12 rows"]);
      expect(reading.firstElementChild!.classList.contains("profile-tree__share")).toBe(true);
      expect(reading.title).toBe("<0.1% of the Run's summed elapsed_compute · Σ 1.00 µs · 12 rows");
      // An operator without an elapsed_compute or output_rows summary says only that.
      expect(treeItems(dom.container)[2]!.querySelector<HTMLElement>(".profile-tree__reading")!.title).toBe("no elapsed_compute");
      const foot = dom.container.querySelector<HTMLElement>(".profile-foot")!;
      expect([...foot.children].map((part) => text(part))).toEqual(["4 operators", "· share of the Run's summed elapsed_compute"]);
      expect(foot.title).toBe("4 operators · share of the Run's summed elapsed_compute");
      const rules = [...stylesheet.matchAll(/([^{}]*)\{([^{}]*)\}/gu)].map(([, selector = "", body = ""]) => [selector.trim(), body] as const);
      const rule = (selector: string) => rules.find(([candidate]) => candidate.endsWith(selector))?.[1] ?? "";
      for (const line of [".profile-tree__reading", ".profile-foot"]) {
        expect(rule(line)).toContain("flex-wrap: wrap");
        expect(rule(line)).toContain("overflow: hidden");
        expect(rule(line)).not.toContain("text-overflow");
      }
    } finally { await dom.dispose(); }
  });

  test("a search marks the operators with a match and dims the rest, keeping the tree", async () => {
    const { dom } = await mount("operators");
    try {
      const search = dom.container.querySelector<HTMLInputElement>(`[${RUN_VIEW_SEARCH_ATTRIBUTE}]`)!;
      expect(search.getAttribute("aria-label")).toBe("Find operators by their kind, label, metrics, labels or values");
      await dom.input(search, "send");
      const items = treeItems(dom.container);
      expect(items).toHaveLength(5);
      expect(items.filter((item) => item.classList.contains("is-match")).map((item) => text(item.querySelector(".profile-tree__name"))))
        .toEqual(["RepartitionExec"]);
      expect(items.filter((item) => item.classList.contains("is-dimmed"))).toHaveLength(4);
      expect(text(dom.container.querySelector(".profile-foot"))).toBe("1 of 4 operators match");
    } finally { await dom.dispose(); }
  });

  test("the inspector reads one line per metric: the engine summary, its rule, its recorded count and a strip", async () => {
    const { dom } = await mount("operators");
    try {
      await dom.click(treeItems(dom.container)[1]!);
      const lines = [...dom.container.querySelectorAll(".profile-metric-line")];
      expect(lines.map((line) => text(line.querySelector(".profile-metric-line__name")))).toEqual(["elapsed_compute", "send_time", "output_rows"]);
      expect(text(lines[0])).toContain("elapsed_compute Σ 101 ns recorded 1 of 2 2 obs highest p1 100 ns");
      const strips = dom.container.querySelectorAll('[role="listbox"]');
      expect(strips).toHaveLength(3);
      expect(strips[1]!.getAttribute("aria-label")).toBe("send_time by partition, each partition's highest");
      // The highest cell is marked and leads to that observation.
      // The highest names its one observation: its partition and its labels (#655 D2).
      const highest = strips[1]!.querySelector('[role="option"].is-highest')!;
      expect(highest.getAttribute("aria-label")).toBe("partition 1, outputPartition=0: 30ns · the highest");
      expect(strips[1]!.querySelector('[role="option"]')!.getAttribute("aria-label")).toBe("partition 0, outputPartition=1: 20ns");
      expect(text(lines[1]!.querySelector(".profile-strip__highest"))).toBe("highest p1 · outputPartition=0 30 ns");
      expect(buttonNamed(dom.container, "3 metrics").getAttribute("aria-pressed")).toBe("true");
    } finally { await dom.dispose(); }
  });

  test("a metric's name opens All with a removable chip; a labelled metric becomes heat cells", async () => {
    const { dom, recorded } = await mount("operators");
    try {
      await dom.click(treeItems(dom.container)[1]!);
      await dom.click(buttonNamed(dom.container, "Read every observation of send_time"));
      expect(recorded.disclosures.at(-1)).toEqual({ inspector: "observations", table: "metrics" });
      expect(buttonNamed(dom.container, "All 9 observations").getAttribute("aria-pressed")).toBe("true");
      const heat = dom.container.querySelector('[role="grid"][aria-label="send_time: partition × outputPartition"]')!;
      expect(heat.querySelectorAll('[role="gridcell"]')).toHaveLength(4);
      expect(heat.querySelector('[role="gridcell"].is-not-recorded')!.getAttribute("aria-label"))
        .toBe("partition 1, outputPartition=1: NOT RECORDED");
      // The highest is said, not only drawn, and named beside the cells.
      expect(heat.querySelector('[role="gridcell"].is-highest')!.getAttribute("aria-label"))
        .toBe("partition 1, outputPartition=0: 30ns · the highest");
      expect(text(dom.container.querySelector(".profile-heat__head .profile-strip__highest"))).toBe("highest p1 · outputPartition=0 30 ns");
      expect(text(dom.container.querySelector(".profile-grid--inspector .profile-grid__foot"))).toBe("Observations 1–4 of 4");
      // Opening covers none of what it lists; the summary reads back to every observation it merged when asked.
      expect(dom.container.querySelector(".profile-drawer")).toBeNull();
      await dom.click(buttonNamed(dom.container, "Read the engine summary of send_time"));
      expect(text(dom.container.querySelector(".profile-drawer"))).toContain("summed by the engine");
      await dom.click(buttonNamed(dom.container, "Show every metric, not only send_time"));
      expect(text(dom.container.querySelector(".profile-grid--inspector .profile-grid__foot"))).toBe("Observations 1–9 of 9");
      // The repeated output_rows of partition 0 read 1 of 2 and 2 of 2.
      expect([...dom.container.querySelectorAll(".profile-grid--inspector .profile-repeat")].map(text)).toEqual(["1 of 2", "2 of 2"]);
      await dom.click(buttonNamed(dom.container, "3 metrics"));
      expect(recorded.disclosures.at(-1)).toEqual({ inspector: "metrics", table: "metrics" });
      expect(dom.container.querySelector(".profile-metric-lines")).not.toBeNull();
    } finally { await dom.dispose(); }
  });

  test("the heat cell the keys reach is kept in view, in the cells' own scroller (#655 D3)", async () => {
    const { dom } = await mount("operators");
    try {
      await dom.click(treeItems(dom.container)[1]!);
      await dom.click(buttonNamed(dom.container, "Read every observation of send_time"));
      const heat = dom.container.querySelector<HTMLElement>('[role="grid"][aria-label="send_time: partition × outputPartition"]')!;
      const scroller = heat.parentElement!;
      expect(scroller.classList.contains("profile-heat__scroll")).toBe(true);
      // The highest is active first.
      expect(heat.getAttribute("aria-activedescendant")).toBe(heat.querySelector(".is-highest")!.id);
      // The cells' scroller shows 30 × 40 px, from 150 px down the window: under
      // the 14 px label heads and beside the 40 px partition heads, the cell
      // after the highest (row 1, column 1, laid out 30–44 px down and 56–70 px
      // across the grid) is out of its view.
      place(scroller, { top: 150, left: 0, height: 30, width: 40 });
      Object.defineProperty(scroller, "clientHeight", { configurable: true, value: 30 });
      Object.defineProperty(scroller, "clientWidth", { configurable: true, value: 40 });
      // The inspector's body shows 80–140 px down the window.
      const body = scroller.closest<HTMLElement>(".profile-inspector__body")!;
      place(body, { top: 80, left: 0, height: 60, width: 200 });
      Object.defineProperty(body, "clientHeight", { configurable: true, value: 60 });
      Object.defineProperty(body, "clientWidth", { configurable: true, value: 200 });
      await press(heat, "ArrowRight");
      const next = heat.querySelector<HTMLElement>('[data-heat-cell="3"]')!;
      expect(heat.getAttribute("aria-activedescendant")).toBe(next.id);
      expect(scroller.scrollTop).toBe(15);
      expect(scroller.scrollLeft).toBe(15);
      // Scrolled so, the cell stands 165–179 px down the window: the body brings it into its view too.
      expect(body.scrollTop).toBe(39);
      expect(body.scrollLeft).toBe(0);
    } finally { await dom.dispose(); }
  });

  test("the inspector's list is its operator's own: no scroll offset carries to the next", async () => {
    const { dom } = await mount("operators");
    try {
      await dom.click(treeItems(dom.container)[1]!);
      await dom.click(buttonNamed(dom.container, "All 9 observations"));
      const first = dom.container.querySelector<HTMLElement>(".profile-grid--inspector .profile-grid__scroll")!;
      await press(first, "ArrowDown");
      first.scrollTop = 60;
      await dom.click(treeItems(dom.container)[3]!);
      expect(text(dom.container.querySelector(".profile-inspector__head"))).toContain("FilterExec #2");
      const second = dom.container.querySelector<HTMLElement>(".profile-grid--inspector .profile-grid__scroll")!;
      expect(second).not.toBe(first);
      expect(second.scrollTop).toBe(0);
      expect(second.querySelector(".profile-grid__body .is-active")).toBeNull();
    } finally { await dom.dispose(); }
  });

  test("the arrow keys walk the tree row by row, an operator under two parents included", async () => {
    const { dom } = await mount("operators");
    try {
      const tree = dom.container.querySelector<HTMLElement>('[role="tree"]')!;
      const press = async (key: string) => {
        await act(async () => { tree.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })); });
      };
      const current = () => text(dom.container.querySelector(`#${tree.getAttribute("aria-activedescendant")} .profile-tree__name`));
      expect(current()).toBe("FilterExec");
      await press("ArrowDown");
      // The scan's second row, under the filter: it is read, and the cursor stays on it.
      expect(current()).toBe("DataSourceExec");
      expect(tree.getAttribute("aria-activedescendant")).toMatch(/-row-4$/u);
      await press("ArrowUp");
      expect(current()).toBe("FilterExec");
      await press("Home");
      expect(current()).toBe("HashJoinExec");
      expect(text(dom.container.querySelector(".profile-inspector__head"))).toContain("HashJoinExec #0");
    } finally { await dom.dispose(); }
  });

  test("Show in Plan asks for the same instance; an operator the Map does not draw is marked", async () => {
    const { dom, recorded } = await mount("operators", { drawn: (instance) => instance !== 3 });
    try {
      await dom.click(buttonNamed(dom.container, "Show in Plan"));
      expect(recorded.shownInPlan).toEqual([2]);
      expect(treeItems(dom.container).filter((item) => text(item).includes("not in Map")).map((item) => text(item.querySelector(".profile-tree__name"))))
        .toEqual(["DataSourceExec", "DataSourceExec"]);
    } finally { await dom.dispose(); }
  });
});

describe("a labelled metric on one partition, and a ratio's own rule (#655 D2, D3, Q2)", () => {
  test("reads as heat cells of one row, with no strip; repeats of one identity label nothing", async () => {
    const { dom } = await mount("operators", { metricsEvidence: onePartitionMetrics });
    try {
      expect(text(dom.container.querySelector(".profile-inspector__head"))).toContain("RepartitionExec #0");
      const lines = [...dom.container.querySelectorAll(".profile-metric-line")];
      expect(lines.map((line) => text(line.querySelector(".profile-metric-line__name")))).toEqual(["elapsed_compute", "send_time", "output_rows"]);
      expect(text(lines[1])).toContain("3 obs · 3 label values");
      expect(text(lines[2])).toContain("2 obs");
      expect(text(lines[2])).not.toContain("label values");
      // One partition is one cell: no strip to compare along.
      expect(dom.container.querySelectorAll('[role="listbox"]')).toHaveLength(0);
      await dom.click(buttonNamed(dom.container, "Read every observation of send_time"));
      const heat = dom.container.querySelector('[role="grid"][aria-label="send_time: partition × outputPartition"]')!;
      expect(heat.querySelectorAll('[role="row"]')).toHaveLength(2);
      expect([...heat.querySelectorAll('[role="gridcell"]')].map((cell) => cell.getAttribute("aria-label"))).toEqual([
        "partition 0, outputPartition=0: 40ns",
        "partition 0, outputPartition=1: 25ns",
        "partition 0, outputPartition=2: 70ns · the highest",
      ]);
      expect(text(dom.container.querySelector(".profile-heat__head .profile-strip__highest"))).toBe("highest p0 · outputPartition=2 70 ns");
      expect(dom.container.querySelector(".profile-drawer")).toBeNull();
    } finally { await dom.dispose(); }
  });

  test("a ratio states the strategy the engine merged it by: parts summed over the total it set", async () => {
    const { dom } = await mount("operators", { metricsEvidence: onePartitionMetrics });
    try {
      await dom.click(treeItems(dom.container)[1]!);
      const line = dom.container.querySelector<HTMLElement>(".profile-metric-line")!;
      expect(text(line)).toContain("scan_efficiency_ratio Σ/set 50% (5/10)");
      await dom.click([...line.querySelectorAll<HTMLButtonElement>("button")].find((button) => text(button).startsWith("Σ/set"))!);
      expect(text(dom.container.querySelector(".profile-drawer")))
        .toContain("parts summed by the engine over the total it set from the last observation merged, then divided");
    } finally { await dom.dispose(); }
  });
});

describe("heat cells of a wide, sparse metric (#655 D3)", () => {
  // 3,001 observations over 64 partitions, each its own label value: 64 × 3,001
  // cells laid out, about 192,000, of which 3,001 hold an observation.
  const wide = wideSendTimeRun(3001, 64, 1500);
  // The highest, position 1500, is partition 28's: row 28, column 1500.
  const HIGHEST = { row: 28, column: 1500 };
  /** Far fewer than one row of the grid, let alone all of it. */
  const BOUND = 2500;
  /** A window of the large grid draws over a thousand cells, slow to build in happy-dom under load. */
  const LARGE_GRID_TIMEOUT = 30_000;

  async function openGrid(metricsEvidence: RunMetricsEvidence, labels = "outputPartition") {
    const { dom } = await mount("operators", { metricsEvidence });
    await dom.click(buttonNamed(dom.container, "Read every observation of send_time"));
    const heat = dom.container.querySelector<HTMLElement>(`[role="grid"][aria-label="send_time: partition × ${labels}"]`)!;
    return { dom, heat, scroller: heat.parentElement! };
  }
  const openWide = () => openGrid(wide);
  const drawn = (heat: Element) => [...heat.querySelectorAll<HTMLElement>('[role="gridcell"]')];
  const activeCell = (heat: Element) => heat.ownerDocument.getElementById(heat.getAttribute("aria-activedescendant") ?? "");
  const indices = (cells: readonly Element[], attribute: string) => cells.map((cell) => Number(cell.getAttribute(attribute)));
  /** A cell's row, as its row states it. */
  const rowIndex = (cell: Element) => cell.closest('[role="row"]')!.getAttribute("aria-rowindex");
  /** The label value heads the head row draws, by their column, and those written. */
  const heads = (heat: Element) => [...heat.querySelectorAll<HTMLElement>('[role="row"][aria-rowindex="1"] [role="columnheader"]')].slice(1);
  const written = (heat: Element) => heads(heat).filter((head) => head.textContent !== "");
  /** Where a head is drawn, as its style places it (happy-dom lays nothing out). */
  const leftOf = (head: HTMLElement) => Number.parseFloat(head.style.left);
  /**
   * Values of up to four characters are written every third column, each head
   * spanning its three (44 px). Only the head the view starts inside may be
   * narrower: drawn from the partition heads' edge, written there only when
   * its value fits whole. The first words drawn are within one span of that
   * edge, and none are a stray end of a value: the head row always reads.
   */
  function expectHeadsRead(heat: Element, scroller: HTMLElement) {
    const shownFrom = scroller.scrollLeft + 41;
    const writtenColumns = indices(written(heat), "aria-colindex").map((index) => index - 2);
    expect(writtenColumns.length).toBeGreaterThan(5);
    expect(writtenColumns.every((column) => column % 3 === 0)).toBe(true);
    expect(written(heat).map((head) => head.textContent)).toEqual(writtenColumns.map(String));
    for (const head of heads(heat).filter((candidate) => candidate.classList.contains("is-written"))) {
      if (leftOf(head) === shownFrom) expect(Number.parseFloat(head.style.width)).toBeLessThanOrEqual(44);
      else expect(head.style.width).toBe("44px");
    }
    const firstWords = Math.min(...written(heat).map(leftOf).filter((left) => left >= shownFrom));
    expect(firstWords - shownFrom).toBeLessThan(45);
  }

  test("lay out every row and column, and draw only a window of cells around the reader", async () => {
    const { dom, heat } = await openWide();
    try {
      expect(heat.getAttribute("aria-rowcount")).toBe("65");
      expect(heat.getAttribute("aria-colcount")).toBe("3002");
      const cells = drawn(heat);
      expect(cells.length).toBeGreaterThan(64);
      expect(cells.length).toBeLessThan(BOUND);
      expect(heat.querySelectorAll('[role="columnheader"]').length).toBeLessThan(200);
      expect(heat.querySelectorAll('[role="rowheader"]').length).toBeLessThanOrEqual(64);
      // The highest is active on open, drawn, marked and said, and the window is around it.
      const active = activeCell(heat)!;
      expect(active).not.toBeNull();
      expect(active.classList.contains("is-highest")).toBe(true);
      expect(active.classList.contains("is-active")).toBe(true);
      expect(active.getAttribute("aria-label")).toBe("partition 28, outputPartition=1500: 90000000ns · the highest");
      expect([rowIndex(active), active.getAttribute("aria-colindex")])
        .toEqual([String(HIGHEST.row + 2), String(HIGHEST.column + 2)]);
      expect(Math.min(...indices(cells, "aria-colindex"))).toBeGreaterThan(1000);
      // Every drawn row is a real row of the grid with its partition beside it.
      const rows = [...heat.querySelectorAll<HTMLElement>('[role="row"]')].slice(1);
      expect(rows.every((row) => row.querySelector('[role="rowheader"]') !== null)).toBe(true);
      // Far from the grid's first columns, the window's head row still reads its label values.
      expectHeadsRead(heat, heat.parentElement!);
      expect(written(heat).map((head) => head.textContent)).toContain("1500");
      expect(heads(heat).every((head) => head.title === `outputPartition=${Number(head.getAttribute("aria-colindex")) - 2}`)).toBe(true);
    } finally { await dom.dispose(); }
  }, LARGE_GRID_TIMEOUT);

  test("a scroll draws the cells it brings into view; the active cell stays drawn wherever it is", async () => {
    const { dom, heat, scroller } = await openWide();
    try {
      await act(async () => {
        scroller.scrollLeft = 0;
        scroller.scrollTop = 0;
        scroller.dispatchEvent(new Event("scroll"));
      });
      const cells = drawn(heat);
      expect(Math.min(...indices(cells, "aria-colindex"))).toBe(2);
      expect(Math.min(...cells.map((cell) => Number(rowIndex(cell))))).toBe(2);
      expect(cells.length).toBeLessThan(BOUND);
      // The highest, far off to the right, is still the active cell, and still drawn.
      expect(activeCell(heat)?.classList.contains("is-highest")).toBe(true);
      // Its column head and its partition stay over and beside it.
      const head = heat.querySelector<HTMLElement>('[role="row"]')!;
      expect(head.getAttribute("aria-rowindex")).toBe("1");
      expect(indices([...head.querySelectorAll('[role="columnheader"]')].slice(1), "aria-colindex")[0]).toBe(2);
      expectHeadsRead(heat, scroller);
      expect(written(heat).slice(0, 4).map((label) => label.textContent)).toEqual(["0", "3", "6", "9"]);
      // Scrolled so column 999's head starts under the partition heads with 29 px of its
      // span showing, it is drawn from their edge and still reads "999", never its last "9".
      await act(async () => {
        scroller.scrollLeft = 15_000;
        scroller.dispatchEvent(new Event("scroll"));
      });
      expectHeadsRead(heat, scroller);
      // The first words past the partition heads; those before them are drawn under them, out of sight.
      const firstShown = () => written(heat).filter((head) => leftOf(head) >= scroller.scrollLeft + 41)
        .sort((one, two) => leftOf(one) - leftOf(two))[0]!;
      const first = firstShown();
      expect([first.textContent, first.style.left, first.style.width]).toEqual(["999", "15041px", "29px"]);
      // With only 19 px of it showing, "999" no longer fits: it is left blank, and "1002" reads next.
      await act(async () => {
        scroller.scrollLeft = 15_010;
        scroller.dispatchEvent(new Event("scroll"));
      });
      expectHeadsRead(heat, scroller);
      const blank = heads(heat).find((head) => head.getAttribute("aria-colindex") === String(999 + 2))!;
      expect([blank.textContent, blank.style.left, blank.title]).toEqual(["", "15051px", "outputPartition=999"]);
      expect(firstShown().textContent).toBe("1002");
    } finally { await dom.dispose(); }
  }, LARGE_GRID_TIMEOUT);

  test("the keys walk the whole grid, the active cell always drawn and kept in view", async () => {
    // A smaller grid of the same shape is enough for the keys: 240 label values
    // over 6 partitions; the highest, position 123, is partition 3's.
    const { dom, heat, scroller } = await openGrid(wideSendTimeRun(240, 6, 123));
    try {
      let active = activeCell(heat)!;
      expect([rowIndex(active), active.getAttribute("aria-colindex")]).toEqual(["5", "125"]);
      await press(heat, "End");
      active = activeCell(heat)!;
      expect(active.getAttribute("aria-colindex")).toBe("241");
      expect(rowIndex(active)).toBe("5");
      expect(active.classList.contains("is-active")).toBe(true);
      expect(scroller.scrollLeft).toBeGreaterThan(2_000);
      expect(Math.min(...indices(drawn(heat), "aria-colindex"))).toBeGreaterThan(150);
      await press(heat, "Home");
      active = activeCell(heat)!;
      expect(active.getAttribute("aria-colindex")).toBe("2");
      expect(scroller.scrollLeft).toBe(0);
      for (let step = 0; step < 4; step += 1) await press(heat, "ArrowDown");
      active = activeCell(heat)!;
      expect(rowIndex(active)).toBe("7");
      // At an edge an arrow moves nothing.
      await press(heat, "ArrowDown");
      expect(activeCell(heat)).toBe(active);
      // An empty cell is reached, and Enter on it reads nothing.
      expect(active.classList.contains("is-empty")).toBe(true);
      await press(heat, "Enter");
      expect(dom.container.querySelector(".profile-drawer")).toBeNull();
      // The last label value is partition 5's (239 = 39 × 6 + 5): there Enter reads it.
      await press(heat, "End");
      expect(activeCell(heat)!.classList.contains("is-empty")).toBe(false);
      await press(heat, "Enter");
      expect(text(dom.container.querySelector(".profile-drawer"))).toContain("Partition 5 Labels outputPartition = 239");
    } finally { await dom.dispose(); }
  });

  test("a head is written every column its values fit, at most every eight, a longer value cut in its middle", async () => {
    expect(heatHeadCadence([])).toBe(1);
    expect(heatHeadCadence(["0", "1", "7"])).toBe(1);
    expect(heatHeadCadence(["12"])).toBe(2);
    expect(heatHeadCadence(["0", "3000"])).toBe(3);
    expect(heatHeadCadence(["report-2026-10-18.parquet"])).toBe(8);
    expect(heatHeadCadence(["x".repeat(500)])).toBe(8);
    // A head's words: whole where they fit, else cut in their middle, more of their end kept; none in under three characters.
    expect(heatHeadText("999", 44)).toBe("999");
    expect(heatHeadText("999", 29)).toBe("999");
    expect(heatHeadText("999", 19)).toBe("");
    expect(heatHeadText("report-2026-10-18-part-0000.parquet", 119)).toBe("rep…0000.parquet");
    expect(heatHeadText("abcdefghij", 30)).toBe("…ij");
    // One-character values: every head is written, each in its own column.
    const small = await openGrid(sendTimeRun(Array.from({ length: 5 }, (_, position) => ({
      labels: [["outputPartition", String(position)]] as const,
    }))));
    try {
      expect(written(small.heat).map((head) => head.textContent)).toEqual(["0", "1", "2", "3", "4"]);
      expect(written(small.heat).every((head) => head.style.width === "14px")).toBe(true);
    } finally { await small.dom.dispose(); }
    // File names sharing a long start: a head every eight columns, each cut in its middle so the part
    // that differs reads, the last as long as the others, each whole in its hover.
    const files = await openGrid(sendTimeRun(Array.from({ length: 20 }, (_, position) => ({
      labels: [["filename", `report-2026-10-18-part-${String(position).padStart(4, "0")}.parquet`]] as const,
    }))), "filename");
    try {
      const heat = files.heat;
      expect(written(heat).map((head) => Number(head.getAttribute("aria-colindex")) - 2)).toEqual([0, 8, 16]);
      expect(written(heat).map((head) => head.textContent)).toEqual(["rep…0000.parquet", "rep…0008.parquet", "rep…0016.parquet"]);
      expect(written(heat).map((head) => head.style.width)).toEqual(["119px", "119px", "119px"]);
      // The grid runs on past its 20th column for the last head's span: 40 + 24 × 15 px.
      expect(heat.style.width).toBe(`${40 + 24 * 15}px`);
      expect(heads(heat).map((head) => head.title)).toContain("filename=report-2026-10-18-part-0019.parquet");
    } finally { await files.dom.dispose(); }
  });
});

describe("Observations (#655 Q4, Q5; #656 scenarios 12, 13)", () => {
  test("folds to one row per metric with the engine summary and how many observations are listed", async () => {
    const { dom } = await mount("observations");
    try {
      const table = dom.container.querySelector('[role="grid"][aria-label="Metrics"]')!;
      expect(table.getAttribute("aria-rowcount")).toBe("13");
      expect(text(dom.container.querySelector(".profile-grid__foot"))).toBe("Metrics 1–12 of 12");
      const search = dom.container.querySelector<HTMLInputElement>(`.profile-observations [${RUN_VIEW_SEARCH_ATTRIBUTE}]`)!;
      await dom.input(search, "outputpartition=1");
      const rows = [...table.querySelectorAll(".profile-grid__body .profile-grid__row")];
      expect(rows.map((row) => text(row))).toEqual(["RepartitionExec #1 send_time Σ 61 ns recorded 3 of 4 2 / 4"]);
      expect(text(dom.container.querySelector(".profile-toolbar__count"))).toBe("2 of 23 observations · 1 metric");
    } finally { await dom.dispose(); }
  });

  test("choosing a metric lists all of its observations under a removable chip", async () => {
    const { dom, recorded } = await mount("observations");
    try {
      const rows = [...dom.container.querySelectorAll<HTMLElement>(".profile-grid--metrics .profile-grid__body .profile-grid__row")];
      await dom.click(rows.find((row) => text(row).includes("send_time"))!);
      expect(recorded.disclosures.at(-1)).toEqual({ inspector: "metrics", table: "observations" });
      expect(text(dom.container.querySelector(".profile-filter-chip"))).toBe("send_time #1");
      expect(text(dom.container.querySelector(".profile-grid--observations .profile-grid__foot"))).toBe("Observations 1–4 of 4");
      expect(dom.container.querySelector(".profile-drawer")).toBeNull();
      await dom.click(buttonNamed(dom.container, "Read the engine summary of send_time"));
      expect(text(dom.container.querySelector(".profile-drawer"))).toContain("summed by the engine");
      await dom.click(buttonNamed(dom.container, "Show every metric, not only send_time"));
      expect(text(dom.container.querySelector(".profile-grid--observations .profile-grid__foot"))).toBe("Observations 1–23 of 23");
    } finally { await dom.dispose(); }
  });

  test("every observation reads its value, its exact digits, not recorded in italics, and leads to its details", async () => {
    const { dom } = await mount("observations");
    try {
      await dom.click(buttonNamed(dom.container, "All observations"));
      const table = dom.container.querySelector<HTMLElement>('[role="grid"][aria-label="Observations"]')!;
      expect(table.getAttribute("aria-rowcount")).toBe("24");
      const first = table.querySelector<HTMLElement>(".profile-grid__body .profile-grid__row")!;
      expect(text(first)).toBe("HashJoinExec #0 elapsed_compute 0 — 300 ns 300 ns elapsedCompute · summary");
      const notRecorded = table.querySelector("em.is-not-recorded")!;
      expect(notRecorded.textContent).toBe("not recorded");
      expect(text(notRecorded.closest(".profile-grid__row"))).toContain("0 ns");
      expect(text(table)).toContain("native display only");
      await dom.click([...table.querySelectorAll<HTMLElement>(".profile-grid__body .profile-grid__row")]
        .find((row) => text(row).includes("2 of 2"))!);
      const detail = text(dom.container.querySelector(".profile-drawer"));
      expect(detail).toContain("Position 8 of 9 in #1's metrics");
      expect(detail).toContain("Repeated 2 of 2 with the same name, partition and labels; each is kept");
      expect(detail).toContain("Kind outputRows · summary · no category");
      expect(detail).toContain("Part of Σ 14 output_rows over 3 observations");
      await dom.click(buttonNamed(dom.container, "Sort by Value"));
      expect(table.querySelector('[role="columnheader"][aria-sort="descending"]')).not.toBeNull();
      const top = table.querySelector<HTMLElement>(".profile-grid__body .profile-grid__row")!;
      expect(text(top)).toContain("18446744073709551615");
    } finally { await dom.dispose(); }
  });

  test("each list is its own grid: no scroll offset or active row carries from one list to the next", async () => {
    const { dom } = await mount("observations");
    try {
      const scroller = () => dom.container.querySelector<HTMLElement>(".profile-observations .profile-grid__scroll")!;
      const metricsGrid = scroller();
      await press(metricsGrid, "ArrowDown");
      expect(metricsGrid.querySelector(".profile-grid__body .is-active")).not.toBeNull();
      metricsGrid.scrollTop = 120;
      await dom.click(buttonNamed(dom.container, "All observations"));
      const observationsGrid = scroller();
      expect(observationsGrid).not.toBe(metricsGrid);
      expect(observationsGrid.scrollTop).toBe(0);
      expect(observationsGrid.querySelector(".profile-grid__body .is-active")).toBeNull();
      // Another list in the same grid — a search — starts at its top, with no active row.
      await press(observationsGrid, "ArrowDown");
      observationsGrid.scrollTop = 80;
      await dom.input(dom.container.querySelector<HTMLInputElement>(`.profile-observations [${RUN_VIEW_SEARCH_ATTRIBUTE}]`)!, "send");
      expect(scroller()).toBe(observationsGrid);
      expect(text(dom.container.querySelector(".profile-grid__foot"))).toBe("Observations 1–4 of 4");
      expect(observationsGrid.scrollTop).toBe(0);
      expect(observationsGrid.querySelector(".profile-grid__body .is-active")).toBeNull();
    } finally { await dom.dispose(); }
  });

  test("an order the metric table cannot apply reads as plan order there, and its header says so", async () => {
    const { dom } = await mount("observations");
    try {
      await dom.click(buttonNamed(dom.container, "All observations"));
      await dom.click(buttonNamed(dom.container, "Sort by Partition"));
      await dom.click(buttonNamed(dom.container, "One row per metric"));
      const table = dom.container.querySelector('[role="grid"][aria-label="Metrics"]')!;
      const ordered = () => [...table.querySelectorAll('[role="columnheader"][aria-sort]')]
        .filter((head) => head.getAttribute("aria-sort") !== "none").map((head) => [text(head), head.getAttribute("aria-sort")]);
      const top = () => text(table.querySelector(".profile-grid__body .profile-grid__row"));
      expect(ordered()).toEqual([["Operator", "ascending"]]);
      expect(top()).toStartWith("HashJoinExec #0 elapsed_compute");
      // One choice of its header turns the order it shows.
      await dom.click(buttonNamed(dom.container, "Sort by Operator"));
      expect(ordered()).toEqual([["Operator", "descending"]]);
      expect(top()).toStartWith("DataSourceExec #3 row_groups_pruned");
    } finally { await dom.dispose(); }
  });

  test("the three toggles and the facets narrow what is listed, with counts", async () => {
    const { dom } = await mount("observations");
    try {
      await dom.click(buttonNamed(dom.container, "All observations"));
      const notRecorded = [...dom.container.querySelectorAll<HTMLButtonElement>(".profile-toggle")].find((button) => text(button).startsWith("Not recorded"))!;
      expect(text(notRecorded)).toBe("Not recorded 3");
      await dom.click(notRecorded);
      expect(notRecorded.getAttribute("aria-pressed")).toBe("true");
      expect(text(dom.container.querySelector(".profile-grid__foot"))).toBe("Observations 1–3 of 3");
      expect(text(dom.container.querySelector(".profile-toolbar__count"))).toBe("3 of 23 observations");
      await dom.click(buttonNamed(dom.container, "Clear all"));
      expect(text(dom.container.querySelector(".profile-grid__foot"))).toBe("Observations 1–23 of 23");
      const facet = [...dom.container.querySelectorAll<HTMLButtonElement>(".profile-facet")].find((button) => text(button).startsWith("Metric"))!;
      expect(text(facet)).toBe("Metric All 8");
    } finally { await dom.dispose(); }
  });
});

describe("Profile's stylesheet", () => {
  test("an operator's tone class wins over Profile's neutral fallback, wherever either is declared", () => {
    const rules = [...stylesheet.matchAll(/([^{}]*)\{([^{}]*)\}/gu)].map(([, selector = "", body = ""]) => ({
      selector: selector.replace(/\/\*[\s\S]*?\*\//gu, "").trim(),
      body,
    }));
    const fallbacks = rules.filter((rule) => rule.selector.includes(".profile-") && /--plan-node-tone\s*:/u.test(rule.body));
    expect(fallbacks.map((rule) => rule.selector)).toEqual([":where(.profile-tree__row, .profile-strip, .profile-heat__grid)"]);
  });
});

describe("⌘F and / reach the shown Profile view's own search (#658 Q4)", () => {
  test("each view marks its search; the Run page's key finds the one shown", async () => {
    for (const part of ["operators", "observations"] as const) {
      const { dom } = await mount(part);
      try {
        const fields = dom.container.querySelectorAll(`[${RUN_VIEW_SEARCH_ATTRIBUTE}]`);
        expect(fields).toHaveLength(1);
        const panel = document.createElement("div");
        panel.id = "inspection-panel-run-tab";
        dom.container.parentElement!.append(panel);
        panel.append(dom.container);
        const found = runViewSearchField(document, {
          tab: { kind: "run", tabId: "run-tab" } as never,
          route: { root: "run", view: "profile", part },
        });
        expect(found).toBe(fields[0] as HTMLElement);
      } finally { await dom.dispose(); }
    }
  });
});

describe("the two toggles are the Run Tab's own state (#655 D1)", () => {
  function workspace(): InspectorWorkspaceState {
    const opened = reduce(createInspectorWorkspaceState(), { type: "session/opened", placement: "current",
      session: { overview: { ...mockOverview, sessionId: "A" }, openedAt: mockOverview.modifiedAt } });
    return completeRun(opened, "A", { ...mockQueryRun, runId: "run-1" }, { attemptId: "attempt-run-1" });
  }

  test("kept on the Tab, projected to its binding, and gone when the Tab closes", () => {
    let state = workspace();
    const tab = runTabOf(state, "run-1")!;
    expect(tab.profileDisclosure).toBeUndefined();
    const unchanged = reduce(state, { type: "run/profile-disclosure", tabId: tab.id, disclosure: FOLDED_PROFILE });
    expect(unchanged).toBe(state);
    state = reduce(state, { type: "run/profile-disclosure", tabId: tab.id, disclosure: { inspector: "observations", table: "metrics" } });
    expect(runTabOf(state, "run-1")!.profileDisclosure).toEqual({ inspector: "observations", table: "metrics" });
    const pane = projectPaneState(state, state.activePaneId)!;
    const binding = pane.tabs.find((candidate) => candidate.tabId === tab.id)!;
    expect(binding.kind === "run" && binding.profileDisclosure).toEqual({ inspector: "observations", table: "metrics" });
    // The same choice again changes nothing; a malformed one is refused.
    expect(reduce(state, { type: "run/profile-disclosure", tabId: tab.id, disclosure: { inspector: "observations", table: "metrics" } }))
      .toBe(state);
    expect(reduce(state, { type: "run/profile-disclosure", tabId: tab.id, disclosure: { inspector: "all", table: "metrics" } as never }))
      .toBe(state);
    state = reduce(state, { type: "tab/close", tabId: tab.id });
    expect(runTabOf(state, "run-1")).toBeNull();
  });
});
