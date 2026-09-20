import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  mockIcebergManifestRef,
  mockIcebergOverview,
  mockIcebergPage,
  mockIcebergRetainedValue,
  mockQueryableIcebergOverview,
} from "../src/api/icebergBrowserFixtures";
import {
  IcebergAccountRoutePage,
  IcebergFileIdentityPage,
  IcebergOverviewPage,
} from "../src/components/iceberg/IcebergStructureViews";
import { QueryEditor } from "../src/components/query/QueryViews";
import { I18nProvider } from "../src/i18n";
import type {
  IcebergInspectorActions,
  IcebergInspectorData,
  IcebergTableRoute,
  InspectionRoute,
} from "../src/types";

const overview = mockIcebergOverview();
const NAMESPACE_PREFIX = mockIcebergManifestRef.split(":manifest:")[0]!;

/** Every action is a read this presentation test must never perform. */
function icebergActions(): IcebergInspectorActions {
  return new Proxy({ targetKind: "icebergTable" } as IcebergInspectorActions, {
    get(target, property) {
      if (property === "targetKind") return "icebergTable";
      return () => { throw new Error(`presentation invoked ${String(property)}`); };
    },
  });
}

function icebergData(): IcebergInspectorData {
  return {
    quickLook: {},
    targetKind: "icebergTable",
    overview,
    revisionRoot: null,
    revisionRootPending: false,
    revisionRootError: null,
    currentPage: null,
    currentPagePending: null,
    currentPageError: null,
    outlinePages: {},
    retainedValue: null,
    retainedValuePending: false,
    retainedValueError: null,
    nested: null,
    nestedOrc: null,
    nestedAvro: null,
    preview: null,
    pageDetail: null,
    query: null,
  };
}

describe("Iceberg Account Grid presentation", () => {
  test("states exact metadata authority and the dependency-gated Query boundary", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <IcebergOverviewPage data={icebergData()} onNavigate={() => {}} />
      </I18nProvider>,
    );
    // The target's own identity band, as every other format's Overview opens.
    expect(markup).toContain("source-heading is-icebergTable");
    expect(markup).toContain(overview.sourceName);
    expect(markup).toContain("Bound Snapshot");
    expect(markup).toContain("Metadata JSON");
    expect(markup).toContain(overview.metadataLocation);
    // Table provider eligibility is not a metadata-readiness claim, so it closes the
    // page as its boundary rather than crowding the identity band — where its
    // reason never fit inside a tag's bound anyway.
    expect(markup).toContain("Iceberg table provider eligibility");
    expect(markup).toContain("Table Query provider");
    expect(markup).not.toContain("Public Query omitted from this build");
    expect(markup).toContain("active ORC and Avro members");
    expect(markup).not.toContain("Query unavailable for non-Parquet members");
    expect(markup).not.toContain("latest metadata");
  });

  test("makes the claims band and the landing cards route into the Snapshot", () => {
    const opened: InspectionRoute[] = [];
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <IcebergOverviewPage data={icebergData()} onNavigate={(route) => opened.push(route)} />
      </I18nProvider>,
    );
    // ADR-0073: the two directory cards route rather than report, so they carry
    // no provenance chip and every reading behind them is reachable.
    expect(markup).toContain("Metadata lineage");
    expect(markup).toContain("Current state");
    for (const section of ["Bound Snapshot", "Manifest Occurrences", "File Identities"]) {
      expect(markup).toContain(`aria-label="Open ${section}"`);
    }
    expect(opened).toEqual([]);
  });

  test("states the bound Snapshot's own totals as the wholes a listing's rows are parts of", () => {
    const page = mockIcebergPage({
      kind: "manifestEntries",
      parentRef: mockIcebergManifestRef,
      offset: 0,
      limit: 50,
    });
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <IcebergAccountRoutePage
          data={{ ...icebergData(), currentPage: page }}
          actions={icebergActions()}
          route={{ page: "manifest", manifestRef: mockIcebergManifestRef }}
          onNavigate={() => {}}
        />
      </I18nProvider>,
    );
    // Derived columns rather than one generic Kind/Identity/Reading table.
    expect(markup).toContain("Manifest Entries");
    expect(markup).toContain("Status");
    expect(markup).toContain("Records");
    expect(markup).toContain("File bytes");
    expect(markup).not.toContain(">Kind<");
    // The claims band gives every row's numbers a denominator.
    expect(markup).toContain("Active data files");
  });

  test("renders retained bytes as decoded evidence rather than Base64", () => {
    const request = { valueRef: `${NAMESPACE_PREFIX}:retained-value:0`, offset: 0, length: 65_536 };
    const retained = mockIcebergRetainedValue(request);
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <IcebergAccountRoutePage
          data={{ ...icebergData(), retainedValue: retained }}
          actions={icebergActions()}
          route={{ page: "retained-value", valueRef: request.valueRef }}
          onNavigate={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Retained value bytes");
    expect(markup).toContain("orders_iceberg");
    expect(markup).not.toContain(retained.bytesBase64);
  });

  test("labels equality-delete members as physical rows and keeps independent open explicit", () => {
    const page = mockIcebergPage({
      kind: "fileIdentities",
      parentRef: null,
      offset: 0,
      limit: 100,
    });
    const identity = page.items.find((item) => (
      item.kind === "fileIdentity" && item.content === "equalityDeletes"
    ));
    if (!identity || identity.kind !== "fileIdentity") throw new Error("delete fixture");
    const data = { ...icebergData(), currentPage: page };
    const route: Extract<IcebergTableRoute, { page: "file-identity" }> = {
      page: "file-identity",
      identityRef: identity.fileIdentityRef,
      fileRef: identity.fileRef,
      fileName: identity.location.split("/").at(-1),
      fileFormat: identity.fileFormat,
      content: identity.content,
      within: null,
      physical: null,
    };
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <IcebergFileIdentityPage
          data={data}
          route={route}
          onInspectMember={() => {}}
          onOpenMember={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Iceberg delete file");
    expect(markup).toContain("Physical delete rows");
    expect(markup).toContain("Inspect member structure");
    expect(markup).toContain("Open as independent target");
  });

  test("keeps SQL editable while Run is unavailable before any provider allocation", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <QueryEditor
          sessionId="iceberg-session"
          query={null}
          sql="SELECT * FROM data"
          running={false}
          sourceName={overview.sourceName}
          completionFields={[]}
          unavailableReason={overview.query.status === "disabled" ? overview.query.reason : null}
          onSqlChange={() => {}}
          onRun={async () => { throw new Error("must not run"); }}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("SELECT * FROM data");
    expect(markup).toContain("active ORC and Avro members");
    expect(markup).toMatch(/<button[^>]*disabled/);
  });

  test("enables Run for an exact all-Parquet Snapshot", () => {
    const available = mockQueryableIcebergOverview();
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <QueryEditor
          sessionId="iceberg-queryable-session"
          query={null}
          sql="SELECT * FROM data"
          running={false}
          sourceName={available.sourceName}
          completionFields={[]}
          unavailableReason={available.query.status === "disabled" ? available.query.reason : null}
          onSqlChange={() => {}}
          onRun={async () => {}}
        />
      </I18nProvider>,
    );
    expect(markup).not.toMatch(/<button[^>]*disabled/);
    expect(markup).not.toContain("query-error");
  });
});
