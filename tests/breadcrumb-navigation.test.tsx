import { describe, expect, test } from "bun:test";
import { act } from "react";
import { Breadcrumbs } from "../src/components/workbench/PaneNavigation";
import { InspectionSessionOutline } from "../src/components/workbench/InspectionSessionOutline";
import { inspectionNavigationLabels } from "../src/components/workbench/inspectionNavigationLabels";
import {
  FormatFrontendProvider,
  createCompleteFormatFrontendsForTest,
  createFixedFormatCapabilityStore,
  createReducedFormatFrontendsForTest,
  type FormatCapabilities,
} from "../src/formats/frontend";
import { I18nProvider, useI18n } from "../src/i18n";
import type {
  DocumentLinkTarget,
  DocumentOutlineChildren,
  DocumentOutlineListing,
  DocumentSessionView,
  InspectionRoute,
  InspectionSessionBinding,
} from "../src/types";
import { PARQUET_PAGES, parquetDocument, recordedListing } from "./documentFixtures";
import { buttonNamed, mountReactDom } from "./reactDomFixture";
import { parquetPageRoute, sessionBinding } from "./sessionFixtures";

const rowGroups = recordedListing(parquetDocument, PARQUET_PAGES.rowGroupsOutline);
const chunks = recordedListing(parquetDocument, rowGroups.nodes[0]!.more!);
const pages = recordedListing(parquetDocument, chunks.nodes[0]!.more!);
const currentPage = pages.nodes[1]!.deferredPage!;
const parent = chunks.nodes[0]!.deferredPage!;
const complete = createCompleteFormatFrontendsForTest();

function loaded(listing: DocumentOutlineListing): DocumentOutlineChildren {
  return { status: "loaded", requestId: null, nodes: listing.nodes, more: listing.more, truncated: false, error: null };
}

const parentOutline = { "row-groups": loaded(rowGroups), "row-group:0": loaded(chunks) };

function Outline({ session }: { session: InspectionSessionBinding }) {
  const { t } = useI18n();
  return <InspectionSessionOutline session={session} labels={inspectionNavigationLabels(session, t)} onNavigate={() => {}} />;
}

async function mount(capabilities: FormatCapabilities = complete, showOutline = false) {
  const dom = await mountReactDom(<></>);
  const requested: string[] = [];
  const opened: [string, DocumentLinkTarget, string][] = [];
  const navigated: InspectionRoute[] = [];
  const store = createFixedFormatCapabilityStore(capabilities);
  const session = (outline: DocumentSessionView["outline"]): InspectionSessionBinding => sessionBinding({
    route: parquetPageRoute(currentPage.id),
    document: { descriptors: { [currentPage.id]: currentPage }, outline },
    actions: {
      loadOutlineChildren: async (nodeId) => { requested.push(nodeId); },
      openDocumentLink: (from, target, label) => { opened.push([from, target, label]); },
    },
  });
  const render = (current: InspectionSessionBinding) => dom.update(
    <I18nProvider locale="en"><FormatFrontendProvider store={store}>
      <Breadcrumbs session={current} onNavigate={(route) => { navigated.push(route); }} />
      {showOutline && <Outline session={current} />}
    </FormatFrontendProvider></I18nProvider>,
  );
  const button = (label: string) => [...dom.container.querySelectorAll<HTMLButtonElement>("button")]
    .find((element) => element.textContent === label);
  return { dom, requested, opened, navigated, session, render, button };
}

describe("structural breadcrumb navigation", () => {
  test("with no Outline mounted, discovers only missing ancestors and opens their real descriptors", async () => {
    const h = await mount();
    try {
      await h.render(h.session({}));
      expect(h.dom.container.querySelector(".inspection-session-outline")).toBeNull();
      expect(h.requested).toEqual(["row-groups"]);
      expect(h.button("vendor_id") !== undefined).toBe(false);
      await h.render(h.session({ "row-groups": loaded(rowGroups) }));
      expect(h.requested).toEqual(["row-groups", "row-group:0"]);
      expect(h.button("Row Group #0") !== undefined).toBe(true);
      await h.render(h.session(parentOutline));
      expect(h.requested).toEqual(["row-groups", "row-group:0"]);
      await h.dom.click(buttonNamed(h.dom.container, "vendor_id"));
      expect(h.opened).toEqual([[currentPage.id, { kind: "deferredPage", page: parent }, "vendor_id"]]);
      expect(h.navigated).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("a page's Bytes page is one crumb past its page, whose crumb leads back to the page (ADR-0178)", async () => {
    const h = await mount();
    try {
      const current = h.session(parentOutline);
      current.route = { root: "file", file: { ...parquetPageRoute(currentPage.id).file, view: "bytes" } };
      await h.render(current);
      const crumbs = [...h.dom.container.querySelectorAll(".structural-breadcrumbs li")];
      const pageLabel = currentPage.breadcrumbs.at(-1)!.label;
      expect(crumbs.map((crumb) => crumb.textContent)).toEqual(["prisena-demo.parquet", "Row Groups", "Row Group #0", "vendor_id", pageLabel, "Bytes"]);
      expect(crumbs.at(-1)?.querySelector("[aria-current='page']")).not.toBeNull();
      expect(crumbs.at(-2)?.querySelector("[aria-current]")).toBeNull();
      await h.dom.click(crumbs.at(-2)!.querySelector("button")!);
      expect(h.navigated).toEqual([parquetPageRoute(currentPage.id)]);
      expect(h.opened).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("uses a retained parent without opening its page or reading another listing first", async () => {
    const h = await mount();
    try {
      await h.render(h.session(parentOutline));
      expect(h.requested).toEqual([]);
      await h.dom.click(buttonNamed(h.dom.container, "Row Group #0"));
      expect(h.opened).toEqual([[currentPage.id, {
        kind: "deferredPage", page: rowGroups.nodes[0]!.deferredPage!,
      }, "Row Group #0"]]);
      await h.dom.click(buttonNamed(h.dom.container, "Row Groups"));
      expect(h.navigated).toEqual([parquetPageRoute("row-groups")]);
    } finally { await h.dom.dispose(); }
  });

  test("does not choose the first of two pages with the same full trail", async () => {
    const h = await mount();
    try {
      const current = h.session(parentOutline);
      current.document = { ...current.document, descriptors: {
        ...current.document.descriptors,
        [parent.id]: parent,
        ambiguous: { ...parent, id: "ambiguous" },
      } };
      await h.render(current);
      expect(h.button("vendor_id") !== undefined).toBe(false);
      expect(h.opened).toEqual([]);
      expect(h.requested).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("ambiguous ancestry also stops discovery of another missing intermediate page", async () => {
    const h = await mount();
    try {
      const current = h.session({ "row-groups": loaded(rowGroups) });
      const group = rowGroups.nodes[0]!.deferredPage!;
      current.document = { ...current.document, descriptors: {
        ...current.document.descriptors, ambiguous: { ...group, id: "ambiguous" },
      } };
      await h.render(current);
      expect(h.button("Row Group #0") !== undefined).toBe(false);
      expect(h.button("vendor_id") !== undefined).toBe(false);
      expect(h.requested).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("deduplicates a parent already opened and uses its route", async () => {
    const h = await mount();
    try {
      const current = h.session(parentOutline);
      current.document = { ...current.document, descriptors: { ...current.document.descriptors, [parent.id]: parent } };
      await h.render(current);
      await h.dom.click(buttonNamed(h.dom.container, "vendor_id"));
      expect(h.navigated).toEqual([parquetPageRoute(parent.id)]);
      expect(h.opened).toEqual([]);
      expect(h.requested).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("unavailable document operations offer no deferred parent or automatic listing", async () => {
    const reduced = createReducedFormatFrontendsForTest({ declared: ["parquet.recognize", "parquet.open"] });
    const h = await mount(reduced);
    try {
      await h.render(h.session({}));
      await h.render(h.session(parentOutline));
      expect(h.button("vendor_id") !== undefined).toBe(false);
      expect(h.button("Row Group #0") !== undefined).toBe(false);
      expect(h.requested).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("a lost Session offers no deferred parents and makes no ancestry reads", async () => {
    const h = await mount();
    try {
      const current = h.session({});
      current.tab = { ...current.tab, presentation: {
        state: "lost", entryReference: "entry", epochReference: "entry:1", directoryRevision: "2",
      } };
      await h.render(current);
      await h.render({ ...current, document: { ...current.document, outline: parentOutline } });
      expect(h.button("vendor_id") !== undefined).toBe(false);
      expect(h.button("Row Group #0") !== undefined).toBe(false);
      expect(h.requested).toEqual([]);
    } finally { await h.dom.dispose(); }
  });

  test("a matching final label in another full trail never becomes the ancestor target", async () => {
    const h = await mount();
    try {
      const current = h.session({ "row-groups": loaded(rowGroups) });
      current.document = { ...current.document, descriptors: {
        ...current.document.descriptors,
        unrelated: { ...parent, id: "unrelated", breadcrumbs: [
          parent.breadcrumbs[0]!, { label: "Row Group #1" }, parent.breadcrumbs[2]!,
        ] },
      } };
      await h.render(current);
      expect(h.button("vendor_id") !== undefined).toBe(false);
      expect(h.requested).toEqual(["row-group:0"]);
    } finally { await h.dom.dispose(); }
  });

  test("breadcrumb discovery does not reopen an Outline whose reader canceled reveal", async () => {
    const h = await mount(complete, true);
    try {
      await h.render(h.session({}));
      const outline = h.dom.container.querySelector<HTMLElement>(".inspection-session-outline")!;
      await act(async () => { outline.dispatchEvent(new Event("wheel", { bubbles: true })); });
      await h.render(h.session({ "row-groups": loaded(rowGroups) }));
      expect(h.requested.filter((nodeId) => nodeId === "row-group:0")).toEqual(["row-group:0"]);
      await h.render(h.session(parentOutline));
      const group = outline.querySelector<HTMLElement>('[id$="-doc:row-group:0"]')!;
      expect(group.getAttribute("aria-expanded")).toBe("false");
      expect(outline.querySelector('[id$="-doc:column-chunk:0:0"]')).toBeNull();
      await h.dom.click(buttonNamed(h.dom.container, "vendor_id"));
      expect(h.opened).toEqual([[currentPage.id, { kind: "deferredPage", page: parent }, "vendor_id"]]);
    } finally { await h.dom.dispose(); }
  });
});
