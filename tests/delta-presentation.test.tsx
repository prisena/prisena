import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { deltaSections, mockDeltaCdfFileReference, mockDeltaFileReference, mockDeltaOverview, mockDeltaPage } from "../src/api/deltaBrowserFixtures";
import { DeltaAccountRoutePage, DeltaActiveFilePage, DeltaOverviewPage } from "../src/components/delta/DeltaStructureViews";
import { QueryEditor } from "../src/components/query/QueryViews";
import { I18nProvider } from "../src/i18n";
import type { DeltaInspectorActions, DeltaInspectorData, DeltaPageRequest } from "../src/types";

function data(): DeltaInspectorData { return { quickLook: {}, targetKind: "deltaTable", overview: mockDeltaOverview(), revisionRoot: null, revisionRootPending: false, revisionRootError: null, currentPage: null, currentPageRequest: null, currentPagePending: null, currentPageError: null, outlinePages: {}, nested: null, preview: null, pageDetail: null, query: null }; }

/** Every action is a read this presentation test must never perform. */
function deltaActions(): DeltaInspectorActions {
  return new Proxy({ targetKind: "deltaTable" } as DeltaInspectorActions, {
    get(_target, property) {
      if (property === "targetKind") return "deltaTable";
      return () => { throw new Error(`presentation invoked ${String(property)}`); };
    },
  });
}

describe("Delta Account Grid presentation", () => {
  test("states Bound Version, provider capabilities and checkpoint terminal honestly", () => {
    const markup = renderToStaticMarkup(<I18nProvider locale="en"><DeltaOverviewPage data={data()} onNavigate={() => {}} /></I18nProvider>);
    // The target's own identity band, as every other format's Overview opens.
    expect(markup).toContain("source-heading is-deltaTable");
    expect(markup).toContain("orders_delta");
    expect(markup).toContain("Bound Version");
    expect(markup).toContain("9007199254740993");
    expect(markup).toContain("Checkpoint occurrence terminal");
    // Table provider eligibility is a property of reconciliation, so it closes the
    // page as its boundary rather than sitting in the identity band.
    expect(markup).toContain("Table Query provider");
    expect(markup).toContain("Available");
    expect(markup).not.toContain("Public Query omitted from this build");
  });

  test("gives the Overview a drillable claims band and two landing cards", () => {
    const markup = renderToStaticMarkup(<I18nProvider locale="en"><DeltaOverviewPage data={data()} onNavigate={() => {}} /></I18nProvider>);
    expect(markup).toContain("Metadata lineage");
    expect(markup).toContain("Current state");
    for (const section of ["Active Files", "Action Occurrences", "Log &amp; Checkpoint Ledger"]) {
      expect(markup).toContain(`aria-label="Open ${section}"`);
    }
    // Table configuration is the page's deepest account, and a listing rather
    // than a fifth conclusion.
    expect(markup).toContain("Table configuration");
  });

  test("counts the actions a Change Data Feed window drops instead of shrinking its denominator", () => {
    const request: DeltaPageRequest = { parentRef: deltaSections.actionOccurrences, cursor: null, offset: 0, limit: 50 };
    const page = mockDeltaPage(request, "actionOccurrences");
    const state = { ...data(), currentPage: page, currentPageRequest: request };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DeltaAccountRoutePage data={state} actions={deltaActions()} route={{ page: "cdf", request }} onNavigate={() => {}} />
      </I18nProvider>,
    );
    // The fixture holds two Action occurrences, one of which added a CDC file.
    // The card declares the window it read and states the row it did not draw
    // (ADR-0075), rather than reporting "complete · 1" against a filtered whole.
    expect(page.items).toHaveLength(2);
    expect(markup).toContain("complete · 2");
    expect(markup).toContain("1 more are not");
  });

  test("renders a retained section as derived columns with a Pager", () => {
    const request: DeltaPageRequest = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 1 };
    const state = { ...data(), currentPage: mockDeltaPage(request, "activeFiles"), currentPageRequest: request };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DeltaAccountRoutePage data={state} actions={deltaActions()} route={{ page: "active-files", request }} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Records");
    expect(markup).toContain("Declared bytes");
    // Numbered facts rows were what this page used to be.
    expect(markup).not.toContain("1. activeFile");
  });

  test("renders the declared schema fields the Metadata action already carries", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DeltaAccountRoutePage data={data()} actions={deltaActions()} route={{ page: "metadata" }} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Schema fields");
    expect(markup).toContain("region");
    expect(markup).toContain("decimal(12,2)");
    // The partition column is marked as such rather than read as ordinary data.
    expect(markup).toContain("Partition key");
  });

  test("states a member file's own declared totals rather than the table's counts", () => {
    const request: DeltaPageRequest = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 100 };
    const state = { ...data(), currentPage: mockDeltaPage(request, "activeFiles") };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <DeltaActiveFilePage data={state} route={{ page: "active-file", fileReference: mockDeltaFileReference, fileName: "part-000.parquet", within: null, request }} onNavigate={() => {}} />
      </I18nProvider>,
    );
    // A row group inside this file is measured by the file, not by the Version.
    expect(markup).toContain("declared by the bound Version&#x27;s add action");
    expect(markup).not.toContain("active files in the bound Version");
  });

  test("keeps DV association Delta-native while the active member is physical Parquet", () => {
    const request: DeltaPageRequest = { parentRef: deltaSections.activeFiles, cursor: null, offset: 0, limit: 100 }; const state = { ...data(), currentPage: mockDeltaPage(request, "activeFiles") };
    const markup = renderToStaticMarkup(<I18nProvider locale="en"><DeltaActiveFilePage data={state} route={{ page: "active-file", fileReference: mockDeltaFileReference, fileName: "part-000.parquet", within: null, request }} onOpenMember={() => {}} onNavigate={() => {}} /></I18nProvider>);
    expect(markup).toContain("Delta active Parquet file"); expect(markup).toContain("Deletion Vector associated"); expect(markup).toContain("Open as independent target"); expect(markup).toContain('data-account-action="reveal"'); expect(markup).not.toContain("logical table Preview");
  });

  test("keeps a CDF occurrence reachable as its own physical Parquet member", () => {
    const request: DeltaPageRequest = { parentRef: deltaSections.actionOccurrences, cursor: null, offset: 0, limit: 100 }; const state = { ...data(), currentPage: mockDeltaPage(request, "actionOccurrences") };
    const markup = renderToStaticMarkup(<I18nProvider locale="en"><DeltaActiveFilePage data={state} route={{ page: "cdf-file", actionRef: "delta-action-0123456789abcdef0123-1-1", fileReference: mockDeltaCdfFileReference, fileName: "cdc-000.parquet", within: null, request }} onOpenMember={() => {}} /></I18nProvider>);
    expect(markup).toContain("Delta CDF Parquet file");
    expect(markup).toContain("addCdcFile");
    expect(markup).toContain("Open as independent target");
    expect(markup).not.toContain("Partition values");
  });

  test("enables available Query and disables every typed unavailable status", () => {
    const render = (reason: string | null) => renderToStaticMarkup(<I18nProvider locale="en"><QueryEditor sessionId="delta" query={null} sql="SELECT * FROM data" running={false} completionFields={[]} unavailableReason={reason} onSqlChange={() => {}} onRun={async () => {}} /></I18nProvider>);
    expect(render(null)).not.toMatch(/<button[^>]*disabled/); for (const status of ["notPresent", "unsupported"]) expect(render(`Delta Query is ${status}.`)).toMatch(/<button[^>]*disabled/);
  });
});
