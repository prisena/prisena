import { operationFailureFromError } from "../src/api/operationFailure";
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
import type {
  DocumentOutlineChildren,
  DocumentOutlineListing,
  DocumentPageDescriptor,
  DocumentSessionView,
  InspectionRoute,
  InspectionSessionBinding,
} from "../src/types";
import { PARQUET_PAGES, operation, parquetDocument, recordedListing } from "./documentFixtures";
import { mountReactDom } from "./reactDomFixture";
import { fileTabBinding, sessionBinding } from "./sessionFixtures";

const labels: InspectionNavigationLabels = {
  ariaLabel: "Outline",
  revision: "Revision",
  query: "Query",
  run: "Run",
  runResults: "Results",
  runRows: "Rows",
  runBatches: "Batches",
  runPlan: "Plan",
  runProfile: "Profile",
  runOperators: "Operators",
  runObservations: "Observations",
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
const columnChunks = recordedListing(parquetDocument, rowGroups.nodes[0]!.more!);
const physicalPages = recordedListing(parquetDocument, columnChunks.nodes[0]!.more!);

function loaded(value: DocumentOutlineListing): DocumentOutlineChildren {
  return { status: "loaded", requestId: null, nodes: value.nodes, more: value.more, truncated: false, error: null };
}

/** A direct document link supplies its descriptor before the tree has listed it. */
function directTab(
  page: DocumentPageDescriptor,
  outline: DocumentSessionView["outline"],
  requested: string[],
): InspectionSessionBinding {
  const current = route(page.id);
  return sessionBinding({
    tab: fileTabBinding(undefined, { tabId: "tab-a", route: current }),
    route: current,
    document: { descriptors: { [page.id]: page }, outline },
    actions: { loadOutlineChildren: async (nodeId) => { requested.push(nodeId); } },
  });
}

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

  test("a directly opened Row Group loads its missing ancestors before revealing its row", async () => {
    const { dom, render, nav, row } = await mount();
    const requested: string[] = [];
    const current = tab("tab-a", "row-group:0");
    const actions = { ...current.actions, loadOutlineChildren: async (nodeId: string) => { requested.push(nodeId); } };
    try {
      await render({ ...current, actions, document: { ...current.document, outline: {} } });
      expect(requested).toEqual(["row-groups"]);
      expect(row("Row Groups (12)")!.getAttribute("aria-expanded")).toBe("true");
      expect(row("Row Group #0 (15)")).toBeNull();

      await render({ ...current, actions, document: { ...current.document, outline: {
        "row-groups": { ...listing, status: "loading", requestId: "listing-1", nodes: [] },
      } } });
      expect(requested).toEqual(["row-groups"]);
      await render({ ...current, actions });
      expect(row("Row Group #0 (15)")!.getAttribute("aria-current")).toBe("location");
      expect(row("Row Group #0 (15)")!.tabIndex).toBe(0);
      expect(nav().scrollTop).toBe(44);
      expect(requested).toEqual(["row-groups"]);
    } finally { await dom.dispose(); }
  });

  test("a Physical Page reveals its recorded path one missing listing at a time", async () => {
    const { dom, render, nav, row } = await mount();
    const requested: string[] = [];
    const page = physicalPages.nodes[1]!.deferredPage!;
    try {
      await render(directTab(page, {}, requested));
      expect(requested).toEqual(["row-groups"]);
      await render(directTab(page, { "row-groups": listing }, requested));
      expect(requested).toEqual(["row-groups", "row-group:0"]);
      expect(row("Row Group #0 (15)")!.getAttribute("aria-expanded")).toBe("true");
      await render(directTab(page, {
        "row-groups": listing, "row-group:0": loaded(columnChunks),
      }, requested));
      expect(requested).toEqual(["row-groups", "row-group:0", "column-chunk:0:0"]);
      expect(row("#0 vendor_id")!.getAttribute("aria-expanded")).toBe("true");
      await render(directTab(page, {
        "row-groups": listing,
        "row-group:0": loaded(columnChunks),
        "column-chunk:0:0": loaded(physicalPages),
      }, requested));
      expect(row("Page #1 · Data Page V2")!.getAttribute("aria-current")).toBe("location");
      expect(row("Page #1 · Data Page V2")!.tabIndex).toBe(0);
      expect(nav().scrollTop).toBe(110);
      expect(requested).toEqual(["row-groups", "row-group:0", "column-chunk:0:0"]);
    } finally { await dom.dispose(); }
  });

  test("follows bounded continuation pages until the requested Row Group is listed", async () => {
    const { dom, render, row } = await mount();
    const requested: string[] = [];
    const page = rowGroups.nodes[11]!.deferredPage!;
    const first = loaded({ ...rowGroups, nodes: rowGroups.nodes.slice(0, 3),
      more: operation("parquet.row-groups", { offset: 3, limit: 3, outline: true }) });
    const second = loaded({ ...rowGroups, nodes: rowGroups.nodes.slice(0, 6),
      more: operation("parquet.row-groups", { offset: 6, limit: 3, outline: true }) });
    try {
      await render(directTab(page, { "row-groups": first }, requested));
      expect(requested).toEqual(["row-groups"]);
      await render(directTab(page, { "row-groups": { ...first, status: "loading", requestId: "next-1" } }, requested));
      expect(requested).toEqual(["row-groups"]);
      await render(directTab(page, { "row-groups": second }, requested));
      expect(requested).toEqual(["row-groups", "row-groups"]);
      await render(directTab(page, { "row-groups": { ...second, status: "loading", requestId: "next-2" } }, requested));
      await render(directTab(page, { "row-groups": listing }, requested));
      expect(row("Row Group #11 (15)")!.getAttribute("aria-current")).toBe("location");
      expect(row("Row Group #11 (15)")!.tabIndex).toBe(0);
      expect(requested).toEqual(["row-groups", "row-groups"]);
    } finally { await dom.dispose(); }
  });

  test.each(["Tab", "Route"] as const)("reader interaction freezes disclosure until the active %s changes", async (change) => {
    const { dom, render, nav, row } = await mount();
    const requested: string[] = [];
    const page = physicalPages.nodes[1]!.deferredPage!;
    try {
      await render(directTab(page, {}, requested));
      expect(requested).toEqual(["row-groups"]);
      await act(async () => { nav().dispatchEvent(new Event("wheel", { bubbles: true })); });
      await render(directTab(page, { "row-groups": listing }, requested));
      expect(requested).toEqual(["row-groups"]);
      expect(row("Row Group #0 (15)")!.getAttribute("aria-expanded")).toBe("false");
      const complete = directTab(page, {
        "row-groups": listing,
        "row-group:0": loaded(columnChunks),
        "column-chunk:0:0": loaded(physicalPages),
      }, requested);
      await render(complete);
      expect(nav().scrollTop).toBe(0);
      expect(requested).toEqual(["row-groups"]);
      expect(row("Row Group #0 (15)")!.getAttribute("aria-expanded")).toBe("false");
      expect(row("Page #1 · Data Page V2")).toBeNull();
      // Another active Tab or Route starts a new follow intent on return.
      await render(tab(change === "Tab" ? "tab-b" : "tab-a", "overview"));
      await render(complete);
      expect(row("Page #1 · Data Page V2")!.getAttribute("aria-current")).toBe("location");
      expect(row("Page #1 · Data Page V2")!.tabIndex).toBe(0);
      expect(nav().scrollTop).toBe(110);
    } finally { await dom.dispose(); }
  });

  test("a late listing from the previous Route cannot continue that Route's reveal", async () => {
    const { dom, render, nav, row } = await mount();
    const requested: string[] = [];
    try {
      await render(directTab(physicalPages.nodes[1]!.deferredPage!, {}, requested));
      expect(requested).toEqual(["row-groups"]);
      const overview = tab("tab-a", "overview");
      const actions = { ...overview.actions, loadOutlineChildren: async (nodeId: string) => { requested.push(nodeId); } };
      await render({ ...overview, actions, document: { ...overview.document, outline: {} } });
      await render({ ...overview, actions });
      expect(row("File")!.getAttribute("aria-current")).toBe("location");
      expect(row("File")!.tabIndex).toBe(0);
      expect(nav().scrollTop).toBe(0);
      expect(requested).toEqual(["row-groups"]);
    } finally { await dom.dispose(); }
  });

  test("a continuation that adds no nodes cannot trigger another automatic request", async () => {
    const { dom, render } = await mount();
    const requested: string[] = [];
    const page = rowGroups.nodes[11]!.deferredPage!;
    const partial = loaded({ ...rowGroups, nodes: rowGroups.nodes.slice(0, 3),
      more: operation("parquet.row-groups", { offset: 3, limit: 3, outline: true }) });
    try {
      await render(directTab(page, { "row-groups": partial }, requested));
      expect(requested).toEqual(["row-groups"]);
      await render(directTab(page, { "row-groups": { ...partial, status: "loading", requestId: "next-1" } }, requested));
      // A changed continuation is still no progress when the retained nodes did not grow.
      const stalled = { ...partial, more: operation("parquet.row-groups", { offset: 6, limit: 3, outline: true }) };
      await render(directTab(page, { "row-groups": stalled }, requested));
      await render(directTab(page, { "row-groups": { ...stalled } }, requested));
      expect(requested).toEqual(["row-groups"]);
    } finally { await dom.dispose(); }
  });

  test("a repeated continuation cannot loop even if its response added nodes", async () => {
    const { dom, render } = await mount();
    const requested: string[] = [];
    const page = rowGroups.nodes[11]!.deferredPage!;
    const partial = loaded({ ...rowGroups, nodes: rowGroups.nodes.slice(0, 3),
      more: operation("parquet.row-groups", { offset: 3, limit: 3, outline: true }) });
    try {
      await render(directTab(page, { "row-groups": partial }, requested));
      expect(requested).toEqual(["row-groups"]);
      await render(directTab(page, { "row-groups": { ...partial, status: "loading", requestId: "next-1" } }, requested));
      await render(directTab(page, { "row-groups": { ...partial, nodes: rowGroups.nodes.slice(0, 6) } }, requested));
      expect(requested).toEqual(["row-groups"]);
    } finally { await dom.dispose(); }
  });

  test.each(["failed", "truncated"] as const)("an automatic listing stops after a %s reply", async (outcome) => {
    const { dom, render } = await mount();
    const requested: string[] = [];
    const page = rowGroups.nodes[11]!.deferredPage!;
    try {
      await render(directTab(page, {}, requested));
      expect(requested).toEqual(["row-groups"]);
      const stopped: DocumentOutlineChildren = {
        ...listing,
        status: outcome === "failed" ? "failed" : "loaded",
        nodes: rowGroups.nodes.slice(0, 3),
        more: operation("parquet.row-groups", { offset: 3, limit: 3, outline: true }),
        truncated: outcome === "truncated",
        error: outcome === "failed" ? operationFailureFromError("Listing failed") : null,
      };
      await render(directTab(page, { "row-groups": stopped }, requested));
      await render(directTab(page, { "row-groups": { ...stopped } }, requested));
      expect(requested).toEqual(["row-groups"]);
    } finally { await dom.dispose(); }
  });

  test("revealing a new branch preserves another branch the reader expanded", async () => {
    const { dom, render, row } = await mount();
    const requested: string[] = [];
    const schema = loaded(recordedListing(parquetDocument, PARQUET_PAGES.schemaOutline));
    const initial = tab("tab-a", "overview");
    try {
      await render({ ...initial, document: { ...initial.document, outline: { schema } } });
      await dom.click(row("File")!.querySelector("button")!);
      await dom.click(row("Schema (13)")!.querySelector("button")!);
      expect(row("vendor_id")).not.toBeNull();

      const page = rowGroups.nodes[0]!.deferredPage!;
      await render(directTab(page, { schema }, requested));
      expect(requested).toEqual(["row-groups"]);
      await render(directTab(page, { schema, "row-groups": listing }, requested));
      expect(row("Schema (13)")!.getAttribute("aria-expanded")).toBe("true");
      expect(row("vendor_id")).not.toBeNull();
      expect(row("Row Group #0 (15)")!.getAttribute("aria-current")).toBe("location");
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
