import { afterEach, describe, expect, test } from "bun:test";
import { act } from "react";
import { InspectionSessionOutline } from "../src/components/workbench/InspectionSessionOutline";
import type { InspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationModel";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
} from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import type { DocumentOutlineChildren, InspectionRoute, InspectionSessionBinding } from "../src/types";
import { PARQUET_PAGES, parquetDocument, recordedListing } from "./documentFixtures";
import { mountReactDom } from "./reactDomFixture";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runSummary: "Summary",
  plans: "Plans",
  arrow: "Arrow",
  loading: "Listing…",
  loadMore: "Load more",
  loadMoreAria: (label) => `Load more children of ${label}`,
  listFailed: (label, error) => `Could not list ${label}: ${error}`,
  truncated: "Truncated",
  counted: (label, count) => `${label} (${count})`,
};

const ROW = 22;
const capabilities = createFixedFormatCapabilityStore(createCompleteFormatFrontendsForTest());
const rowGroups = recordedListing(parquetDocument, PARQUET_PAGES.rowGroupsOutline);
const listing: DocumentOutlineChildren = {
  status: "loaded", requestId: null, nodes: rowGroups.nodes, more: null, truncated: false, error: null,
};

function route(pageId: string): Extract<InspectionRoute, { root: "file" }> {
  return pageId === "overview"
    ? { root: "file", file: { kind: "parquetFile", page: { page: "overview" } } }
    : { root: "file", file: { kind: "parquetFile", page: { page: "document", pageId } } };
}

/** A File Tab on `pageId`, with the Row Groups listing already delivered. */
function tab(tabId: string, pageId: string): InspectionSessionBinding {
  const current = route(pageId);
  const deferred = rowGroups.nodes.find((node) => node.deferredPage?.id === pageId)?.deferredPage;
  return sessionBinding({
    tab: fileTabBinding(undefined, { tabId, route: current }),
    route: current,
    document: {
      outline: { "row-groups": listing },
      descriptors: deferred ? { [pageId]: deferred } : {},
    },
  });
}

describe("the Outline follows the active editor", () => {
  const restores: (() => void)[] = [];
  afterEach(() => { while (restores.length > 0) restores.pop()!(); });

  /** happy-dom lays nothing out: a `height`-px tree of 22px rows. */
  function layOut(height: () => number) {
    const prototype = HTMLElement.prototype;
    const saved = ["clientHeight", "getBoundingClientRect"].map((key) => [key, Object.getOwnPropertyDescriptor(prototype, key)] as const);
    Object.defineProperty(prototype, "clientHeight", {
      configurable: true,
      get(this: HTMLElement) { return this.classList.contains("inspection-session-outline") ? height() : 0; },
    });
    Object.defineProperty(prototype, "getBoundingClientRect", {
      configurable: true,
      value(this: HTMLElement) {
        const nav = this.closest<HTMLElement>(".inspection-session-outline");
        const top = nav && this !== nav
          ? [...nav.querySelectorAll(".inspection-session-outline__row")].indexOf(this) * ROW - nav.scrollTop
          : 0;
        const size = nav && this !== nav ? ROW : height();
        return { x: 0, y: top, top, left: 0, width: 200, height: size, right: 200, bottom: top + size, toJSON() {} };
      },
    });
    restores.push(() => {
      for (const [key, descriptor] of saved) {
        if (descriptor) Object.defineProperty(prototype, key, descriptor);
        else Reflect.deleteProperty(prototype, key);
      }
    });
  }

  async function mount(height = () => 66) {
    const dom = await mountReactDom(<></>);
    layOut(height);
    const render = (session: InspectionSessionBinding) => dom.update(
      <I18nProvider locale="en"><FormatFrontendProvider store={capabilities}>
        <InspectionSessionOutline session={session} labels={labels} onNavigate={() => undefined} />
      </FormatFrontendProvider></I18nProvider>,
    );
    const nav = () => dom.container.querySelector<HTMLElement>(".inspection-session-outline")!;
    const row = (label: string) => [...dom.container.querySelectorAll<HTMLElement>(".inspection-session-outline__row")]
      .find((element) => element.textContent === label) ?? null;
    return { dom, render, nav, row };
  }

  test("opens the path to the current row and centres it when it is out of view", async () => {
    const { dom, render, nav, row } = await mount();
    try {
      await render(tab("tab-a", "row-group:0"));
      // File, Schema, Row Groups, then Row Group #0 at 66px in a 66px tree.
      expect(row("Row Groups (12)")!.getAttribute("aria-expanded")).toBe("true");
      expect(row("Row Group #0 (15)")!.getAttribute("aria-current")).toBe("location");
      expect(nav().scrollTop).toBe(44);
      expect(row("Row Group #0 (15)")!.tabIndex).toBe(0);
    } finally { await dom.dispose(); }
  });

  test("a Tab made active again reopens the path the reader shut there", async () => {
    const { dom, render, nav, row } = await mount();
    try {
      await render(tab("tab-a", "row-group:0"));
      await dom.click(row("Row Groups (12)")!.querySelector("button")!);
      expect(row("Row Group #0 (15)")).toBeNull();
      await act(async () => { nav().scrollTop = 0; });

      // The same Tab re-rendered keeps the reader's choice.
      await render(tab("tab-a", "row-group:0"));
      expect(row("Row Group #0 (15)")).toBeNull();

      // Another Pane's Tab, then back: the reader moved to it again.
      await render(tab("tab-b", "overview"));
      expect(row("File")!.getAttribute("aria-current")).toBe("location");
      expect(nav().scrollTop).toBe(0);
      await render(tab("tab-a", "row-group:0"));
      expect(row("Row Groups (12)")!.getAttribute("aria-expanded")).toBe("true");
      expect(row("Row Group #0 (15)")!.getAttribute("aria-current")).toBe("location");
      expect(nav().scrollTop).toBe(44);
    } finally { await dom.dispose(); }
  });

  test("a new Route in the Tab scrolls to its row, and nothing else moves the tree", async () => {
    const { dom, render, nav, row } = await mount();
    try {
      await render(tab("tab-a", "row-group:0"));
      await render(tab("tab-a", "row-group:11"));
      // Row Group #11 is the fifteenth row: 14 × 22 = 308, centred in 66.
      expect(row("Row Group #11 (15)")!.getAttribute("aria-current")).toBe("location");
      expect(nav().scrollTop).toBe(286);

      await act(async () => {
        nav().dispatchEvent(new Event("wheel", { bubbles: true }));
        nav().scrollTop = 0;
      });
      // The same Route again, as a progress update re-renders it.
      await render(tab("tab-a", "row-group:11"));
      expect(nav().scrollTop).toBe(0);
    } finally { await dom.dispose(); }
  });

  test("a hidden Outline scrolls once it is shown", async () => {
    let height = 0;
    const { dom, render, nav } = await mount(() => height);
    try {
      await render(tab("tab-a", "row-group:0"));
      expect(nav().scrollTop).toBe(0);
      height = 66;
      await render(tab("tab-a", "row-group:0"));
      expect(nav().scrollTop).toBe(44);
    } finally { await dom.dispose(); }
  });
});
