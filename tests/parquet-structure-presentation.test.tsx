import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ParquetStructureView } from "../src/components/parquet/ParquetAccountPages";
import { I18nProvider } from "../src/i18n";
import {
  makeMockColumnChunks,
  makeMockParquetPageDetail,
  makeMockParquetPages,
  mockOverview,
  mockRowGroups,
} from "../src/mockData";
import type {
  ParquetFileRoute,
  ParquetInspectorData,
  SchemaField,
} from "../src/types";

const chunks = makeMockColumnChunks(0);
const pages = makeMockParquetPages(0, 6);

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as Parameters<typeof ParquetStructureView>[0]["actions"];

const base: ParquetInspectorData = {
  targetKind: "parquetFile",
  overview: mockOverview,
  rowGroups: mockRowGroups.slice(0, 4),
  rowGroupOffset: 0,
  rowGroupLimit: 4,
  rowGroupTotal: mockRowGroups.length,
  columnPaths: {},
  columnChunks: {
    0: { status: "available", offset: 0, limit: 100, total: chunks.length, items: chunks },
  },
  pages: {
    "0:6": {
      status: "available",
      rowGroup: 0,
      column: 6,
      offset: 0,
      limit: 100,
      total: pages.length,
      items: pages,
      warnings: ["Page headers beyond the retained window were not read"],
    },
  },
  pageDetail: null,
  preview: null,
  query: null,
};

function render(route: ParquetFileRoute, data: ParquetInspectorData = base) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <ParquetStructureView
        data={data}
        route={route}
        actions={actions}
        ownerKey="file-tab-a"
        subjectKey="session"
        onOpenSchema={() => undefined}
        onOpenRowGroups={() => undefined}
        onOpenSchemaField={() => undefined}
        onOpenStoredPayload={() => undefined}
        onBackToPage={() => undefined}
      />
    </I18nProvider>,
  );
}

describe("Parquet structure presentation", () => {
  test("composes the Overview as one Account Grid page", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("account-page parquet-overview-page");
    // Identity stays TargetHeader, so readiness and revision survive the shell.
    expect(markup).toContain("source-heading is-parquetFile");
    expect(markup).toContain("Metadata ready");
    expect(markup).toContain("rev · 8f2a:35c1");

    expect(markup).toContain("account-page__claims");
    expect(markup.match(/role="listitem"/g)?.length).toBe(4);
    expect(markup).toContain("Rows");
    expect(markup).toContain("Row groups");
    expect(markup).toContain("Leaf columns");
    // The one Parquet headline that is genuinely a share names its whole.
    expect(markup).toContain("Compressed");
    expect(markup).toContain("of 29.3 GiB uncompressed · 3.21×");
    expect(markup).toContain('aria-label="Browse 320 native Row Groups"');
    expect(markup).toContain('aria-label="Browse 12 physical leaf columns"');

    expect(markup).toContain("Format");
    expect(markup).toContain("Encoding &amp; indexes");
    expect(markup).toContain("Storage");
    expect(markup).toContain("Source access");
    expect(markup).toContain("parquet-rs 57.0.0");
    expect(markup).not.toContain("structure-ledger__group");
    expect(markup).not.toContain("overview-panel");
  });

  test("every account card declares coverage, and every evidence card declares provenance", () => {
    const markup = render({ page: "overview" });

    const cards = markup.match(/class="account-card /g)?.length ?? 0;
    const coverageChips = markup.match(/account-chip--coverage/g)?.length ?? 0;
    const provenanceChips = markup.match(/account-chip--provenance/g)?.length ?? 0;
    expect(cards).toBe(4);
    expect(coverageChips).toBe(cards);
    expect(provenanceChips).toBe(cards);
    expect(markup).toContain("decoder native");
  });

  test("closes the Overview with the Open Attempt's own boundary account", () => {
    const markup = render({ page: "overview" });

    expect(markup).toContain("Boundary account");
    expect(markup).toContain("this Session&#x27;s Open Attempt");
    expect(markup).toContain("Bloom filters are not present in 12/12 leaf columns");
    // A notice belongs to the read that produced it, so the page states it once
    // rather than in a headline and a list one line below it.
    expect(markup.match(/Bloom filters are not present/g)).toHaveLength(1);
    expect(markup).not.toContain("notice-row");
  });

  test("carries a cleartext-HTTP read as a caveat on the reading, not as a loose banner", () => {
    const markup = render({ page: "overview" }, {
      ...base,
      overview: {
        ...mockOverview,
        sourceAccess: {
          kind: "remote",
          connectionId: "connection.silo",
          connectionName: "Silo integration",
          connectionRevision: "revision.silo.7",
          transport: "httpCleartext",
          guardStrength: "etagConditioned",
          revisionFingerprint: "etag·0a1b2c3d4e5f",
          httpWarning: true,
          targetRevisionId: "object-revision-opaque",
        },
        remoteReadSummary: {
          policyVersion: 1,
          operation: "parquetOpen",
          outcome: "succeeded",
          logicalRequests: 7,
          httpAttempts: 8,
          retries: 1,
          throttlingRetries: 0,
          admittedSourceBytes: 4_096,
          wireBodyBytes: 2_048,
        },
      },
    });

    // The identity band still carries the transport tag it always did.
    expect(markup).toContain("HTTP cleartext");
    expect(markup).toContain("Silo integration");
    expect(markup).toContain("ETag-conditioned");
    expect(markup).toContain("Logical requests");
    // A guarded remote read observed request and byte counts no decoder
    // declared, so that account names its own origin.
    expect(markup).toContain("observed read");
    expect(markup).toContain("2 caveat(s) on this reading");
  });

  test("gives the schema tree the page and states what its disclosure keeps back", () => {
    const markup = render({ page: "schema" });

    expect(markup).toContain("account-page parquet-schema-page");
    expect(markup).toContain("account-subject is-schema");
    expect(markup).toContain('class="account-card is-schema is-wide"');
    // Every node this fixture declares is on screen, so the account says so
    // rather than naming a population it is not a part of.
    expect(markup).toContain("complete · 15");
    expect(markup).toContain("15 visible nodes");
    // The disclosure tree and its keyboard contract survive the move.
    expect(markup).toContain('aria-label="Collapse pickup_location"');
    expect(markup).toContain('aria-expanded="true"');
    expect(markup).toContain('aria-label="Open schema field pickup_location.borough"');
    expect(markup).toContain('aria-label="Sort sibling fields by Field / path"');
    expect(markup).toContain("REQUIRED");
    expect(markup).toContain("OPTIONAL");
    expect(markup).not.toContain("panel__header");
  });

  test("counts the nodes a collapsed group keeps back rather than dropping them", () => {
    // A nested group starts collapsed, so the tree renders fewer rows than the
    // schema declares — and the card header states the difference instead of
    // presenting the visible rows as the whole schema.
    const nested: SchemaField[] = [{
      id: "payment",
      name: "payment",
      logicalType: "Struct",
      physicalType: "GROUP",
      repetition: "OPTIONAL",
      children: [{
        id: "payment.card",
        name: "card",
        logicalType: "Struct",
        physicalType: "GROUP",
        repetition: "OPTIONAL",
        children: [{
          id: "payment.card.brand",
          name: "brand",
          logicalType: "Utf8",
          physicalType: "BYTE_ARRAY",
          repetition: "OPTIONAL",
        }],
      }],
    }];
    const markup = render({ page: "schema" }, {
      ...base,
      overview: { ...mockOverview, schema: nested },
    });

    expect(markup).toContain("2 of 3 retained");
    expect(markup).toContain('aria-label="Expand payment.card"');
    expect(markup).toContain('aria-expanded="false"');
  });

  test("names a schema field as its own subject and routes to its children", () => {
    const markup = render({ page: "schema-field", fieldId: "pickup_location" });

    expect(markup).toContain("account-subject is-schema");
    expect(markup).toContain("Schema field");
    expect(markup).toContain(">pickup_location</h1>");
    expect(markup).toContain("Native Parquet schema field evidence");
    expect(markup).toContain("Child fields");
    expect(markup).toContain("2 direct children");
    expect(markup).toContain('aria-label="Open schema field pickup_location.zone_id"');
    expect(markup).toContain('aria-label="Open schema field pickup_location.borough"');
    // A child page never restates the file: ancestry is the Breadcrumb's.
    expect(markup).not.toContain("source-heading");
  });

  test("says a leaf declares no children instead of showing an empty list", () => {
    const markup = render({ page: "schema-field", fieldId: "vendor_id" });

    expect(markup).toContain("Child fields");
    expect(markup).toContain("not applicable");
    expect(markup).toContain("this field declares no children");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("is-warning");
    const children = markup.slice(markup.indexOf('aria-label="Child fields"'));
    expect(children).not.toContain("child-field-list");
  });

  test("states a field the Revision never declared rather than rendering nothing", () => {
    const markup = render({ page: "schema-field", fieldId: "not_a_field" });

    expect(markup).toContain("account-page parquet-schema-field-page");
    expect(markup).toContain("Field not in this Revision");
    expect(markup).toContain("unavailable");
    expect(markup).toContain("the captured Revision&#x27;s footer does not declare it");
    expect(markup).toContain("account-chip--coverage is-warning");
  });

  test("presents the Row Group directory as one wide bounded collection", () => {
    const markup = render({ page: "row-groups" });

    expect(markup).toContain("account-page parquet-row-groups-page");
    expect(markup).toContain('class="account-card is-row-group is-wide"');
    // A window is a window: the header states the range and the Pager moves it.
    expect(markup).toContain("window 0–3 of 320");
    expect(markup).toContain('role="table" aria-label="Parquet row groups"');
    expect(markup).toContain('aria-label="Open Row Group #0"');
    expect(markup).toContain('aria-label="Next row group page"');
    expect(markup).not.toContain('role="grid" aria-label="Parquet row groups"');
    expect(markup).not.toContain("panel__header");
  });

  test("states an empty Row Group directory as a declaration, never as zero", () => {
    const markup = render({ page: "row-groups" }, {
      ...base,
      overview: { ...mockOverview, rowGroupCount: 0 },
      rowGroups: [],
      rowGroupTotal: 0,
    });

    expect(markup).toContain("not applicable");
    expect(markup).toContain("this file declares no Row Groups");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain('role="table" aria-label="Parquet row groups"');
  });

  test("composes a Row Group as its own subject with a Column Chunk table", () => {
    const markup = render({ page: "row-group", rowGroup: 0 });

    expect(markup).toContain("account-page parquet-row-group-page");
    expect(markup).toContain("account-subject is-row-group");
    expect(markup).toContain(">Row Group #0</h1>");
    expect(markup).toContain("Structure");
    expect(markup).toContain("Physical layout");
    expect(markup).toContain("Auxiliary structures");
    expect(markup).toContain("Index coverage");
    expect(markup).toContain("pickup_at ASC NULLS LAST");
    expect(markup).toContain("Column chunks");
    // Column Chunks read as a table beside every other level, not as a second
    // card grid inside a card.
    expect(markup).toContain('role="table" aria-label="Column chunks for row group 0"');
    expect(markup).toContain('aria-label="Open column chunk vendor_id"');
    expect(markup).toContain("storage-type-pair");
    expect(markup).toContain("compression-ratio-indicator");
    expect(markup).not.toContain("column-chunk-grid");
    expect(markup).not.toContain("column-chunk-card");
  });

  test("announces a Row Group still arriving as route hydration, not as absence", () => {
    const markup = render({ page: "row-group", rowGroup: 311 });

    expect(markup).toContain("reading…");
    expect(markup).toContain("account-chip--coverage is-pending");
    expect(markup).not.toContain("is-warning");
    expect(markup).not.toContain("Column chunks");
  });

  test("reads a Column Chunk's index availability as evidence, never as a warning", () => {
    const markup = render({ page: "column-chunk", rowGroup: 0, column: 6 });

    expect(markup).toContain("account-subject is-column");
    expect(markup).toContain("Column chunk");
    expect(markup).toContain("Statistics &amp; indexes");
    expect(markup).toContain("Minimum");
    expect(markup).toContain("Maximum");
    expect(markup).toContain("Nulls");
    expect(markup).toContain("Column index");
    expect(markup).toContain("Offset index");
    expect(markup).toContain("Bloom filter");
    // A structure the writer never wrote is an absent reading; one this Session
    // has not read is a bound it has not crossed. Neither is an alarm.
    expect(markup).toContain('<span class="structure-ledger__missing">Not present</span>');
    expect(markup).toContain("Not loaded");
    expect(markup).not.toContain("tag--warning");
    expect(markup).not.toContain("availability--notpresent");
  });

  test("closes a Column Chunk with the Page metadata read that produced its window", () => {
    const markup = render({ page: "column-chunk", rowGroup: 0, column: 6 });

    expect(markup).toContain("Physical Pages");
    expect(markup).toContain('role="grid" aria-label="Physical Pages for Row Group 0, Column Chunk 6"');
    expect(markup).toContain('aria-label="Open physical Page 0"');
    expect(markup).toContain("Boundary account");
    expect(markup).toContain("this Column Chunk&#x27;s Page metadata read");
    expect(markup).toContain("Page headers beyond the retained window were not read");
  });

  test("gates every Page Detail account behind Introspect without repeating the control", () => {
    const markup = render({
      page: "page",
      rowGroup: 0,
      column: 6,
      parquetPage: 1,
    });

    expect(markup).toContain("account-page parquet-page-page");
    expect(markup).toContain("account-subject is-page");
    expect(markup).toContain("Data Page V1");
    expect(markup).toContain(">Page #1</h1>");
    expect(markup).toContain("Page identity");
    expect(markup).toContain("Row evidence");
    expect(markup).toContain("Parquet Offset Index");

    // Introspect-admitted evidence must not render eagerly, and one call fills
    // every gated account, so no card repeats the control.
    expect(markup.match(/admitted by Page Introspect/g)).toHaveLength(4);
    expect(markup).not.toContain('data-data-action="introspect"');
    expect(markup).not.toContain("Codec-decoded Page payload sections");
    expect(markup).not.toContain("Inspect bytes");
    // Preview is the sole home of logical rows, so the Page states availability
    // and shows none.
    expect(markup).toContain("Inline data preview");
    expect(markup).toContain("read by Preview, never by this page");
    expect(markup).not.toContain("data-inline-preview");
    // Decoded physical entries stay in their Tool View.
    expect(markup).not.toContain("Decoded physical entries");
  });

  test("renders admitted Page Detail as card bodies bounded by their sample", () => {
    const markup = render(
      { page: "page", rowGroup: 0, column: 6, parquetPage: 1 },
      {
        ...base,
        pageDetail: {
          requestId: "page-detail-1",
          subjectKey: "session",
          rowGroup: 0,
          column: 6,
          page: 1,
          data: makeMockParquetPageDetail(0, 6, 1),
          loading: false,
          error: null,
        },
      },
    );

    expect(markup).toContain("Page header");
    expect(markup).toContain("Value encoding");
    expect(markup).toContain("Stored payload");
    expect(markup).toContain("On-disk Page payload");
    expect(markup).toContain("Codec-decoded Page payload layout");
    expect(markup).toContain('role="table" aria-label="Codec-decoded Page payload sections"');
    expect(markup).toContain("sampled of");
    // The byte drill keeps the id its child route returns focus to.
    expect(markup).toContain('id="page-stored-bytes-file-tab-a-session-0-6-1"');
    expect(markup).toContain("Inspect bytes");
    expect(markup).not.toContain("admitted by Page Introspect");
    expect(markup).not.toContain("Decoded physical entries");
  });

  test("announces a failed Page Introspect as a live alert and a warning coverage", () => {
    const markup = render(
      { page: "page", rowGroup: 0, column: 6, parquetPage: 1 },
      {
        ...base,
        pageDetail: {
          requestId: "page-detail-1",
          subjectKey: "session",
          rowGroup: 0,
          column: 6,
          page: 1,
          data: null,
          loading: false,
          error: "The bounded Page read was refused",
        },
      },
    );

    expect(markup).toContain('role="alert"');
    expect(markup).toContain("Could not read Page Detail evidence");
    expect(markup).toContain("account-chip--coverage is-warning");
    expect(markup).toContain("The bounded Page read was refused");
    expect(markup).toContain("this Page&#x27;s Introspect");
  });

  test("keeps Stored payload one wide bytes account with its way back", () => {
    const markup = render(
      { page: "page-stored-payload", rowGroup: 0, column: 6, parquetPage: 1 },
      {
        ...base,
        pageDetail: {
          requestId: "page-detail-1",
          subjectKey: "session",
          rowGroup: 0,
          column: 6,
          page: 1,
          data: makeMockParquetPageDetail(0, 6, 1),
          loading: false,
          error: null,
        },
      },
    );

    expect(markup).toContain("account-page parquet-stored-payload-page");
    expect(markup).toContain('class="account-card is-data is-wide"');
    expect(markup).toContain("source artifact");
    expect(markup).toContain("sampled of");
    expect(markup).toContain('aria-label="Byte sample viewer: On-disk Page payload"');
    expect(markup).toContain("Back to Page");
    // A page with one account has nothing to trade the viewport with.
    expect(markup).not.toContain("account-card__focus-mark");
  });

  test("says the byte sample was never admitted rather than reporting a failure", () => {
    const markup = render({
      page: "page-stored-payload",
      rowGroup: 0,
      column: 6,
      parquetPage: 1,
    });

    expect(markup).toContain("Stored payload sample is unavailable");
    expect(markup).toContain("admitted by Page Introspect");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).toContain("Back to Page");
    expect(markup).not.toContain("byte-sample-view__grid");
  });
});
