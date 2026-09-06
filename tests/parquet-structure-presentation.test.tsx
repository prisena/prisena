import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { ParquetStructureView } from "../src/components/parquet/ParquetAccountPages";
import { I18nProvider } from "../src/i18n";
import { summarizeParquetSchema } from "../src/workbench/schemaTrace";
import { ParquetRepetitionBadge } from "../src/components/parquet/ParquetRepetitionBadge";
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
import type { ParquetArenaReads } from "../src/components/parquet/ParquetAccountPages";

const chunks = makeMockColumnChunks(0);
const pages = makeMockParquetPages(0, 6);

const actions = new Proxy({}, {
  get: () => () => undefined,
}) as Parameters<typeof ParquetStructureView>[0]["actions"];

const base: ParquetInspectorData = {
  quickLook: {},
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

function render(
  route: ParquetFileRoute,
  data: ParquetInspectorData = base,
  reads?: Partial<ParquetArenaReads>,
) {
  return renderToStaticMarkup(
    <I18nProvider locale="en">
      <ParquetStructureView
        data={data}
        route={route}
        actions={actions}
        ownerKey="file-tab-a"
        subjectKey="session"
        reads={reads && {
          rowGroups: { kind: "settled" },
          columnChunks: { kind: "settled" },
          pages: { kind: "settled" },
          ...reads,
        }}
        onOpenSchema={() => undefined}
        onOpenRowGroups={() => undefined}
        onOpenSchemaField={() => undefined}
        onOpenStoredPayload={() => undefined}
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
    // Silence is the ready state: a published page already says its snapshot
    // was admitted, so no positive readiness tag restates it (2026-09-06).
    expect(markup).not.toContain("Metadata ready");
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
    // Four ledgers and the picture the page opens with (ADR-0087). The picture
    // declares coverage and provenance like every other account: with no
    // request in flight it reads `pending`, which is a coverage and not a hole.
    expect(cards).toBe(5);
    expect(coverageChips).toBe(cards);
    // Provenance is asserted where evidence is. The picture has none until its
    // account lands, and a card that shows nothing may not claim where the
    // nothing came from, so the four ledgers carry the four chips.
    expect(provenanceChips).toBe(4);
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
          coalescingOverreadBytes: 0,
          discardedLateBodyBytes: 0,
          listPages: 0,
          listItems: 0,
          uniqueObjects: 1,
          cacheHitRequests: 0,
          cacheHitBytes: 0,
          cacheMissRequests: 7,
          cacheJoins: 0,
          cacheInsertions: 7,
          cacheEvictions: 0,
          cacheBypasses: 0,
          byteLimited: false,
          warnings: [],
          omittedWarningCount: 0,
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
    expect(markup).toContain('class="account-card is-schema is-body-collection is-wide"');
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
    expect(markup).toContain("Top-level fields");
    expect(markup).toContain("Leaf fields");
    expect(markup).toContain("Nested groups");
    expect(markup).toContain("Maximum depth");
    expect(markup).not.toContain("declared logical rows");
    expect(markup).not.toContain("Compression ratio");
    expect(markup).not.toContain("panel__header");
  });

  test("schema metrics count nested and empty groups independently of disclosure", () => {
    const field = mockOverview.schema[0];
    const schema: SchemaField[] = [{
      ...field, id: "group", physicalType: "GROUP", physicalTypeFamily: "nested",
      children: [{ ...field, id: "nested", physicalType: "GROUP", physicalTypeFamily: "nested", children: [{ ...field, id: "leaf", children: [] }] }],
    }, { ...field, id: "empty", physicalType: "GROUP", physicalTypeFamily: "nested", children: [] }];
    expect(summarizeParquetSchema(schema)).toEqual({ nodes: 4, topLevelFields: 2, leafFields: 1, groups: 3, maxDepth: 3 });
    expect(summarizeParquetSchema([])).toEqual({ nodes: 0, topLevelFields: 0, leafFields: 0, groups: 0, maxDepth: 0 });
  });

  test("repetition companions retain exact declarations without status colours", () => {
    const markup = renderToStaticMarkup(<I18nProvider locale="en"><div>
      {["REQUIRED", "OPTIONAL", "REPEATED", "FUTURE_DECLARATION"].map(value => <ParquetRepetitionBadge key={value} value={value} />)}
    </div></I18nProvider>);
    expect(markup).toContain("codicon-circle-filled");
    expect(markup).toContain("codicon-circle-outline");
    expect(markup).toContain("codicon-layers");
    expect(markup).toContain("FUTURE_DECLARATION");
    expect(markup).not.toContain("tag--positive");
    expect(markup).not.toContain("tag--warning");
  });

  test("counts the nodes a collapsed group keeps back rather than dropping them", () => {
    // A nested group starts collapsed, so the tree renders fewer rows than the
    // schema declares — and the card header states the difference instead of
    // presenting the visible rows as the whole schema.
    const nested: SchemaField[] = [{
      id: "payment",
      name: "payment",
      logicalType: "Struct",
      logicalTypeFamily: "nested",
      physicalType: "GROUP",
      physicalTypeFamily: "nested",
      repetition: "OPTIONAL",
      children: [{
        id: "payment.card",
        name: "card",
        logicalType: "Struct",
        logicalTypeFamily: "nested",
        physicalType: "GROUP",
        physicalTypeFamily: "nested",
        repetition: "OPTIONAL",
        children: [{
          id: "payment.card.brand",
          name: "brand",
          logicalType: "Utf8",
          logicalTypeFamily: "text",
          physicalType: "BYTE_ARRAY",
          physicalTypeFamily: "binary",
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
    // The bound Revision simply has no such field: nothing was omitted,
    // refused, or lost, so it reads neutral. `unavailable` stays reserved for a
    // footer read that actually failed.
    expect(markup).toContain("not applicable");
    expect(markup).toContain("the captured Revision&#x27;s footer does not declare it");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("is-warning");
    // No body and no reading, so the card credits no decoder with an origin.
    expect(markup).not.toContain("account-chip--provenance");
  });

  test("presents the Row Group directory as one wide bounded collection", () => {
    const markup = render({ page: "row-groups" });

    expect(markup).toContain("account-page parquet-row-groups-page");
    expect(markup).toContain('class="account-card is-row-group is-body-collection is-wide"');
    // A window is a window: the header states the range and the Pager moves it.
    expect(markup).toContain("window 0–3 of 320");
    expect(markup).toContain('role="table" aria-label="Parquet row groups"');
    expect(markup).toContain('aria-label="Open Row Group #0"');
    expect(markup).toContain('aria-label="Next window of Parquet row groups"');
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

  test("does not call an unread Row Group directory a bound that was hit", () => {
    const unread: ParquetInspectorData = { ...base, rowGroups: [], rowGroupTotal: 0 };

    const reading = render({ page: "row-groups" }, unread, {
      rowGroups: { kind: "reading" },
    });
    expect(reading).toContain("account-chip--coverage is-pending");
    expect(reading).not.toContain("the bounded Row Group window retained none");

    const failed = render({ page: "row-groups" }, unread, {
      rowGroups: {
        kind: "failed",
        error: "The footer read was refused",
        retry: () => undefined,
      },
    });
    expect(failed).toContain("unavailable · The footer read was refused");
    expect(failed).toContain("account-chip--coverage is-warning");
    expect(failed).toContain("Retry this read");
    expect(failed).not.toContain("reading…");
    expect(failed).not.toContain("the bounded Row Group window retained none");
  });

  test("counts the rows a short window declares but does not hold", () => {
    // The window states four rows between offset 0 and total 320; the Session
    // retained two. Without the count the header would be lying about its own
    // body, which is the one thing an account card may never do.
    const markup = render({ page: "row-groups" }, {
      ...base,
      rowGroups: mockRowGroups.slice(0, 2),
    });

    expect(markup).toContain("window 0–3 of 320");
    expect(markup).toContain("account-card__cut");
    // The missing rows were never retained, so no affordance on this page can
    // reveal them. The line counts the difference without promising a way to it.
    expect(markup).toContain("4 on this card · 2 more are not");
    expect(markup).not.toContain("open to view");
  });

  test("says nothing about a cut when the window holds everything it declares", () => {
    const markup = render({ page: "row-groups" });

    expect(markup).toContain("window 0–3 of 320");
    expect(markup).not.toContain("account-card__cut");
  });

  // Moved off the pre-migration `RowGroupTable`, which no route renders any
  // more. The assertions are the same; only the page they land on changed.
  test("drills into a Row Group only through its ordinal button", () => {
    const markup = render({ page: "row-groups" });

    expect(markup).toContain('role="table" aria-label="Parquet row groups"');
    expect(markup).not.toContain('role="grid" aria-label="Parquet row groups"');
    expect(markup).not.toContain("aria-activedescendant");
    expect(markup).not.toContain("aria-selected");
    expect(markup.match(/aria-label="Open Row Group #[0-9]+"/g)).toHaveLength(4);
    expect(markup).toContain('class="table-drill-link"');
    expect(markup).toContain('aria-label="Sort current window by RG"');
    expect(markup).toContain('aria-label="Resize RG column"');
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

  // Moved off the pre-migration `ColumnChunkTable`'s card grid, whose column
  // cards this page replaced with the shared table.
  test("marks full storage type pairs for overflow-aware scrolling", () => {
    const markup = render({ page: "row-group", rowGroup: 0 });

    expect(markup).toContain("storage-type-pair is-scrollable");
    // A scrollable pair is a presentation overflow, not a landmark, and it
    // never becomes its own tab stop. The check is scoped to the pair itself
    // now that the surrounding table contributes keyboard-operable resize
    // separators the old card grid had no equivalent of.
    expect(markup).not.toContain('role="region"');
    const pairs = markup.match(/<[a-z]+ class="storage-type-pair[^>]*>/g) ?? [];
    expect(pairs.length).toBeGreaterThan(0);
    for (const pair of pairs) expect(pair).not.toContain("tabindex");
    expect(markup).toContain('aria-label="BYTE_ARRAY → Dictionary(Int8, Utf8)"');
    expect(markup).toContain(">Dictionary(Int8, Utf8)</span>");
  });

  // Moved off `ColumnChunkTable` and `ParquetPageTable`, whose in-place spinner
  // this grammar replaced with a coverage declaration: the card that would hold
  // the window says the read is moving, rather than a stale window standing
  // there looking current. The route-level ARIA live region that accompanies it
  // is `WorkbenchLoadingState`, covered by tests/inspector-workbench-shell.
  test("declares an in-flight window read on the card that would hold it", () => {
    const columns = render({ page: "row-group", rowGroup: 0 }, {
      ...base,
      columnChunks: {},
    }, { columnChunks: { kind: "reading" } });

    expect(columns).toContain("Column chunks");
    expect(columns).toContain("account-chip--coverage is-pending");
    expect(columns).not.toContain("the bounded Column Chunk window retained none");
    expect(columns).not.toContain('role="table" aria-label="Column chunks for row group 0"');

    const pages = render({ page: "column-chunk", rowGroup: 0, column: 6 }, {
      ...base,
      pages: {},
    }, { pages: { kind: "reading" } });

    expect(pages).toContain("Physical Pages");
    expect(pages).toContain("account-chip--coverage is-pending");
    expect(pages).not.toContain("the bounded physical Page window retained none");
  });

  test("names the retained window when a settled Row Group read does not reach the ordinal", () => {
    const markup = render({ page: "row-group", rowGroup: 311 });

    // Nothing is in flight, so nothing reads "reading…": the Session retained a
    // different window, which is the system working and reads neutral.
    expect(markup).toContain("Row Group unavailable");
    expect(markup).toContain("not retained");
    expect(markup).toContain("the retained Row Group window does not contain it");
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("reading…");
    expect(markup).not.toContain("is-warning");
    // A card with no body and no reading names no origin.
    expect(markup).not.toContain("account-chip--provenance");
    expect(markup).not.toContain("Column chunks");
  });

  test("carries a failed Row Group read as the reason it gave, with the way to ask again", () => {
    const markup = render({ page: "row-group", rowGroup: 311 }, base, {
      rowGroups: {
        kind: "failed",
        error: "The bounded Row Group read was refused",
        retry: () => undefined,
      },
    });

    expect(markup).toContain("account-chip--coverage is-warning");
    expect(markup).toContain("unavailable · The bounded Row Group read was refused");
    expect(markup).toContain("Retry this read");
    expect(markup).not.toContain("reading…");
    expect(markup).not.toContain("not retained");
  });

  test("reserves pending for a Row Group read that is genuinely in flight", () => {
    const markup = render({ page: "row-group", rowGroup: 311 }, base, {
      rowGroups: { kind: "reading" },
    });

    expect(markup).toContain("reading…");
    expect(markup).toContain("account-chip--coverage is-pending");
    expect(markup).toContain("Reading the requested Row Group metadata…");
    expect(markup).not.toContain("is-warning");
    expect(markup).not.toContain("Retry this read");
  });

  test("gives a Column Chunk and a physical Page the same three absences", () => {
    const settledChunk = render({ page: "column-chunk", rowGroup: 0, column: 99 });
    expect(settledChunk).toContain("Column Chunk unavailable");
    expect(settledChunk).toContain("the retained Column Chunk window does not contain it");
    expect(settledChunk).toContain("account-chip--coverage is-declared");
    expect(settledChunk).not.toContain("reading…");

    const failedChunk = render(
      { page: "column-chunk", rowGroup: 0, column: 99 },
      base,
      {
        columnChunks: {
          kind: "failed",
          error: "Column Chunk metadata could not be read",
          retry: () => undefined,
        },
      },
    );
    expect(failedChunk).toContain("unavailable · Column Chunk metadata could not be read");
    expect(failedChunk).toContain("Retry this read");

    const settledPage = render({
      page: "page",
      rowGroup: 0,
      column: 6,
      parquetPage: 404,
    });
    expect(settledPage).toContain("Physical Page unavailable");
    expect(settledPage).toContain("the retained physical Page window does not contain it");
    expect(settledPage).not.toContain("reading…");
    expect(settledPage).not.toContain("account-chip--provenance");

    const readingPage = render(
      { page: "page", rowGroup: 0, column: 6, parquetPage: 404 },
      base,
      { pages: { kind: "reading" } },
    );
    expect(readingPage).toContain("account-chip--coverage is-pending");
  });

  test("states a Page the window never held instead of offering an Introspect for it", () => {
    const markup = render({
      page: "page-stored-payload",
      rowGroup: 0,
      column: 6,
      parquetPage: 404,
    });

    // A Page outside the retained window cannot be introspected, so the card
    // states the bound rather than an admission nobody can invoke.
    expect(markup).toContain("Physical Page unavailable");
    expect(markup).toContain("the retained physical Page window does not contain it");
    expect(markup).not.toContain("admitted by Page Introspect");
    expect(markup).not.toContain("Back to Page");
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

  // `PageRowRange` reaches production only through this collection now, so the
  // empty-range check is pinned here as well as on its own component.
  test("shows an explicit empty row range without inventing first–first", () => {
    const markup = render({ page: "column-chunk", rowGroup: 0, column: 6 }, {
      ...base,
      pages: {
        "0:6": {
          status: "available",
          rowGroup: 0,
          column: 6,
          offset: 0,
          limit: 100,
          total: 1,
          items: [{ ...pages[1], firstRowIndex: 100, rowCount: 0 }],
          warnings: [],
        },
      },
    });

    expect(markup).toContain("0 rows");
    expect(markup).not.toContain("100–100");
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
    // every gated account. Each waiting chip names that operation and makes the
    // name the way to run it (ADR-0081); none of them grows a button of its own,
    // and the page's one primary control lives in the identity bar the route
    // shell owns — so this page composes no `data-action-button` at all.
    expect(markup.match(/admitted by Page <button/g)).toHaveLength(4);
    expect(markup.match(/class="account-chip__admit">Introspect<\/button>/g))
      .toHaveLength(4);
    expect(markup).not.toContain('data-data-action="introspect"');
    expect(markup).not.toContain("data-action-button");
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

  test("shows the sample its header declares even with no byte-viewer route", () => {
    // The coverage chip states a retained byte sample; withholding the hex
    // because the child route is absent would make the header a promise the
    // card never keeps. Only the way into the full viewer is conditional.
    const markup = renderToStaticMarkup(
      <I18nProvider locale="en">
        <ParquetStructureView
          data={{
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
          }}
          route={{ page: "page", rowGroup: 0, column: 6, parquetPage: 1 }}
          actions={actions}
          ownerKey="file-tab-a"
          subjectKey="session"
        />
      </I18nProvider>,
    );

    expect(markup).toContain("On-disk Page payload");
    expect(markup).toContain("parquet-page-detail__hex-evidence");
    expect(markup).toContain("sampled of");
    expect(markup).not.toContain("Inspect bytes");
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
    expect(markup).toContain('class="account-card is-data is-body-bytes is-wide"');
    expect(markup).toContain("source artifact");
    expect(markup).toContain("sampled of");
    expect(markup).toContain('aria-label="Byte sample viewer: On-disk Page payload"');
    expect(markup).not.toContain("Back to Page");
    // A page with one account takes the pane's height itself.
    expect(markup).toContain("is-wide");
  });

  test("says the byte sample was never admitted rather than reporting a failure", () => {
    const markup = render({
      page: "page-stored-payload",
      rowGroup: 0,
      column: 6,
      parquetPage: 1,
    });

    expect(markup).toContain("Stored payload sample is unavailable");
    // The one account here waiting on the parent Page's Introspect, with that
    // operation's name as the way to run it.
    expect(markup).toContain("admitted by Page <button");
    expect(markup).toContain('class="account-chip__admit">Introspect</button>');
    expect(markup).toContain("account-chip--coverage is-declared");
    expect(markup).not.toContain("Back to Page");
    expect(markup).not.toContain("byte-sample-view__grid");
  });
});
