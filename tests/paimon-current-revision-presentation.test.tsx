import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import {
  PaimonAccountPageView,
  PaimonCurrentRevisionView,
  PaimonDataFileIdentityPanel,
  PaimonRawValueWindowView,
  paimonCurrentRevisionSectionRoute,
  projectPaimonRawValuePresentation,
  rowsForPaimonAccountPage,
} from "../src/components/paimon/PaimonCurrentRevisionViews";
import {
  PaimonSchemaTable,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { I18nProvider } from "../src/i18n";
import { mockPaimonOverview } from "../src/mockData";
import type {
  InspectionRoute,
  PaimonInspectorActions,
  PaimonInspectorData,
} from "../src/types";
import { formatPaimonPartitionValues } from "../src/workbench/paimonCurrentRevisionState";

const actions = {
  targetKind: "paimonTable",
  async loadCurrentRevisionRoot() {},
  async loadCurrentRevisionPage() {},
} as unknown as PaimonInspectorActions;

function data(page: PaimonInspectorData["sessionProjection"]["currentRevisionPage"] = null): PaimonInspectorData {
  return {
    targetKind: "paimonTable",
    overview: mockPaimonOverview,
    sessionProjection: {
      currentRevision: browserPaimonCurrentRevisionRoot(mockPaimonOverview),
      currentRevisionRootPending: false,
      currentRevisionRootError: null,
      currentRevisionPage: page,
      currentRevisionPagePending: null,
      currentRevisionPageError: null,
      outlineAccountPages: {},
      retainedText: {
        snapshotJson: { committed: null, pending: false, error: null },
        schemaJson: { committed: null, pending: false, error: null },
      },
      currentRevisionRawValue: null,
      history: null,
      nonParquetPhysicalStructure: null,
    },
    manifests: null,
    manifestEntries: {},
    nested: null,
    preview: null,
    pageDetail: null,
    query: null,
  };
}

describe("Paimon Current Revision Evidence Spine", () => {
  test("routes Active files to Data files while keeping a Manifest occurrence separate from its identity", () => {
    expect(paimonCurrentRevisionSectionRoute("activeFiles")).toEqual({
      root: "file",
      file: { kind: "paimonTable", page: { page: "data-files" } },
    });
    const occurrences = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestOccurrences",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (occurrences.kind !== "manifestOccurrences") throw new Error("occurrence page");
    const occurrenceRoutes: unknown[] = [];
    rowsForPaimonAccountPage(occurrences)[0]?.onActivate?.(
      actions,
      (route) => occurrenceRoutes.push(route),
    );
    expect(occurrenceRoutes).toMatchObject([{
      file: {
        page: {
          page: "manifest",
          accountRequest: {
            kind: "manifestEntries",
            parent: {
              kind: "manifestArtifact",
              manifestArtifactReference: occurrences.items[0]!.manifestArtifactReference,
            },
          },
        },
      },
    }]);
    const artifacts = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestArtifacts",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (artifacts.kind !== "manifestArtifacts") throw new Error("artifact page");
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: artifacts.items[0]!.manifestArtifactReference,
      },
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "manifestEntries") throw new Error("entry page");
    const entry = page.items.find((item) => item.dataFileIdentityReference !== null);
    if (!entry?.dataFileIdentityReference) throw new Error("identity-linked entry");
    const revealed: string[] = [];
    const navigation: unknown[] = [];
    const revealActions = {
      ...actions,
      revealDataFileIdentity(reference: string) {
        revealed.push(reference);
        return Promise.resolve();
      },
    } as PaimonInspectorActions;
    const row = rowsForPaimonAccountPage(page).find((candidate) => (
      candidate.key === entry.manifestEntryReference
    ));
    row?.onActivate?.(revealActions, (route) => navigation.push(route));
    expect(navigation).toMatchObject([{
      file: {
        page: {
          page: "manifest-entry",
          manifestEntryReference: entry.manifestEntryReference,
        },
      },
    }]);
    expect(revealed).toEqual([]);

    row?.actions?.find((action) => action.key === "reveal-identity")
      ?.onInvoke(revealActions, (route) => navigation.push(route));
    expect(revealed).toEqual([entry.dataFileIdentityReference]);

    const occurrenceMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={revealActions}
          onNavigate={() => {}}
          route={{
            root: "file",
            file: {
              kind: "paimonTable",
              page: {
                page: "manifest-entry",
                manifestEntryReference: entry.manifestEntryReference,
                accountRequest: {
                  kind: page.kind,
                  parent: page.parent,
                  offset: page.offset,
                  limit: page.limit,
                },
              },
            },
          }}
        />
      </I18nProvider>,
    );
    expect(occurrenceMarkup).toContain("Manifest entry occurrence");
    expect(occurrenceMarkup).toContain("not itself a current data file");
    expect(occurrenceMarkup).toContain("Reveal current data identity");
    expect(occurrenceMarkup).toMatch(
      /<div class="is-wide"><dt>Membership<\/dt>/,
    );
  });

  test("carries the exact Partition display label into Bucket routes", () => {
    const partitions = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "partitions",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (partitions.kind !== "partitions") throw new Error("partition page");
    const partition = partitions.items[0]!;
    const partitionLabel = partition.typedValues.status === "available"
      ? formatPaimonPartitionValues(partition.typedValues.values)
      : partition.rawBinaryRowHex;
    const partitionRoutes: InspectionRoute[] = [];
    rowsForPaimonAccountPage(partitions)[0]?.onActivate?.(
      actions,
      (route) => partitionRoutes.push(route),
    );
    const partitionRoute = partitionRoutes[0]!;
    expect(partitionRoute).toMatchObject({
      file: { page: { page: "layout", partitionLabel } },
    });

    const request = {
      kind: "bucketCoordinates" as const,
      parent: {
        kind: "partition" as const,
        partitionReference: partition.partitionReference,
      },
      offset: 0,
      limit: 100,
    };
    const buckets = browserPaimonAccountPage(mockPaimonOverview, request);
    const bucketRoutes: InspectionRoute[] = [];
    rowsForPaimonAccountPage(buckets, partitionRoute)[0]?.onActivate?.(
      actions,
      (route) => bucketRoutes.push(route),
    );
    expect(bucketRoutes[0]).toMatchObject({
      file: { page: { page: "layout", partitionLabel } },
    });
  });

  test("projects the selected Changelog occurrence above its retained ledger", () => {
    const request = {
      kind: "changelogEntries" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "changelogEntries") throw new Error("changelog page");
    const item = page.items[0]!;
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          onNavigate={() => {}}
          route={{
            root: "file",
            file: {
              kind: "paimonTable",
              page: {
                page: "changelog",
                manifestEntryReference: item.manifestEntryReference,
                accountRequest: request,
              },
            },
          }}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Changelog occurrence");
    expect(markup).toContain(item.fileName);
    expect(markup).toContain("Physical records");
    expect(markup).toContain(item.manifestEntryReference);
    expect(markup).toContain(item.manifestArtifactReference);
  });

  test("routes an active ORC identity through the format-aware data-file seam", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    const identity = page.items.find((item) => (
      item.fileFormat === "orc" && item.structureAvailability.status === "available"
    ));
    if (!identity) throw new Error("active ORC identity");
    const routes: unknown[] = [];

    rowsForPaimonAccountPage(page).find((row) => (
      row.key === identity.dataFileIdentityReference
    ))?.onActivate?.(actions, (route) => routes.push(route));

    expect(routes).toMatchObject([{
      file: {
        page: {
          page: "data-file",
          dataFileIdentityReference: identity.dataFileIdentityReference,
          physical: { kind: "orcFile", page: { page: "stripes" } },
        },
      },
    }]);

    const avro = {
      ...identity,
      dataFileIdentityReference: "paimon-data-file-identity-avro-route-0" as never,
      fileName: "bucket-0/data-browser-avro-0.avro",
      fileFormat: "avro" as const,
      fileReference: "paimon-file-avro-route-0",
    };
    const avroPage = { ...page, items: [avro] };
    const avroRoutes: unknown[] = [];
    rowsForPaimonAccountPage(avroPage)[0]?.onActivate?.(
      actions,
      (route) => avroRoutes.push(route),
    );
    expect(avroRoutes).toMatchObject([{
      file: {
        page: {
          page: "data-file",
          physical: { kind: "avroFile", page: { page: "header" } },
        },
      },
    }]);
  });

  test("shows question, exact binding, provenance, coverage, and causal limits", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView data={data()} actions={actions} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("What does this bound Revision contain");
    expect(markup).toContain(mockPaimonOverview.sourceRevision);
    expect(markup).toContain("browserMock");
    expect(markup).toContain("Manifest ledger");
    expect(markup).toContain("accountDerived");
    expect(markup).toContain("Physical records are not logical table rows");
    expect(markup).not.toContain("Query Scan Account");

    // Navigable accounts use the complete card as one coherent entry target;
    // a detached arrow-only square in the top-right is too small and visually
    // unrelated to the evidence it opens.
    expect(markup.match(/paimon-account-section__entry/g)).toHaveLength(6);
    expect(markup).toContain("paimon-account-section__affordance");
    expect(markup).toContain("codicon-chevron-right");
    expect(markup).not.toContain(">→</button>");

    // Every capability value owns its grid track. Long support reasons and
    // dependency revisions are titled cells so CSS can truncate them without
    // painting over their neighbours.
    const capabilityCount = data().sessionProjection.currentRevision!.capabilities.length;
    expect(markup.match(/class="paimon-capability-ledger__cell/g))
      .toHaveLength(capabilityCount * 5);
    expect(markup.match(/role="cell"/g)).toHaveLength(capabilityCount * 5);
    expect(markup).toContain('class="paimon-capability-ledger__cell is-status"');
  });

  test("renders one bounded identity ledger with compact row-local raw actions", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView data={data(page)} actions={actions} onNavigate={() => {}} />
      </I18nProvider>,
    );
    expect(markup).toContain("Data File identities");
    expect(markup).toContain("Evidence");
    expect(markup).toContain("Value");
    expect(markup).toContain("Provenance");
    expect(markup).toContain("Coverage");
    expect(markup).toContain("Actions");
    expect(markup).toContain("physical records");
    expect(markup).toContain("browserMock");
    expect(markup).toContain("Open raw evidence");
    expect(markup).toContain("paimon-account-ledger__raw");
    expect(markup).not.toContain("paimon-raw-actions");
    expect(markup).toContain("native-detail-page paimon-account-page");
  });

  test("presents strict text bytes as UTF-8 and leaves binary evidence in Base64", () => {
    expect(projectPaimonRawValuePresentation("eyJyb2xlIjoiYmFzZSJ9")).toEqual({
      encoding: "utf8",
      value: '{"role":"base"}',
      byteLength: 15,
    });
    expect(projectPaimonRawValuePresentation("AAECAw==")).toEqual({
      encoding: "base64",
      value: "AAECAw==",
      byteLength: 4,
    });
  });

  test("does not project a raw value retained for another Editor page", () => {
    const stale = data();
    stale.sessionProjection.currentRevisionRawValue = {
      reference: "paimon-retained-value-stale-0",
      pending: false,
      error: null,
      data: {
        reference: "paimon-retained-value-stale-0",
        kind: "manifestEntryJson",
        offset: 0,
        limit: 64 * 1024,
        total: 4,
        bytesBase64: "dGVzdA==",
      },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonRawValueWindowView
          data={stale}
          expectedReference="paimon-retained-value-current-0"
        />
      </I18nProvider>,
    );
    expect(markup).toBe("");
  });

  test("renders retained Snapshot and Schema text without relying on Overview raw fields", () => {
    const overview = {
      ...mockPaimonOverview,
      snapshotJson: undefined,
      schemaJson: undefined,
    };
    const pending = renderToStaticMarkup(
      <I18nProvider>
        <PaimonSnapshotPanel
          overview={overview}
          retainedJson={{
            text: null,
            preview: "{\"id\":4",
            pending: true,
            error: null,
            totalBytes: 8 * 1024 * 1024,
            loadedBytes: 0,
          }}
        />
      </I18nProvider>,
    );
    expect(pending).toContain("zero source I/O");
    expect(pending).toContain("{&quot;id&quot;:4");

    const loaded = renderToStaticMarkup(
      <I18nProvider>
        <PaimonSchemaTable
          overview={overview}
          retainedJson={{
            text: "{\n  \"id\": 1\n}",
            preview: null,
            pending: false,
            error: null,
            totalBytes: 8 * 1024 * 1024,
            loadedBytes: 13,
          }}
        />
      </I18nProvider>,
    );
    expect(loaded).toContain("Authoritative source");
    expect(loaded).toContain("readonly-json-viewer");
    expect(loaded).toContain("&quot;id&quot;: 1");
  });

  test("keeps typed-statistics disposition separate from its raw retained value", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={page.items[0]!} />
      </I18nProvider>,
    );
    expect(markup).toContain("available · 1 typed fields");
    expect(markup).toContain("Raw statistics reference");
    expect(markup).toContain("paimon-retained-value-");
  });

  test("restores the independent new-tab action for an authorized data identity", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const authorized = page.items.find((item) => item.fileReference !== null);
    const unavailable = page.items.find((item) => item.fileReference === null);
    if (!authorized || !unavailable) throw new Error("fixture identities");

    const authorizedMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={authorized} actions={actions} />
      </I18nProvider>,
    );
    const unavailableMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={unavailable} actions={actions} />
      </I18nProvider>,
    );
    expect(authorizedMarkup).toContain("Open in new tab");
    expect(authorizedMarkup).toContain("paimon-open-standalone");
    expect(unavailableMarkup).not.toContain("Open in new tab");
  });

  test("makes membership, child capability, provider readability, and terminal reason explicit", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const active = page.items.find((item) => item.structureAvailability.status === "available");
    const inactive = page.items.find((item) => item.membership === "inactive");
    if (!active || !inactive) throw new Error("fixture identities");

    const activeMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={active} actions={actions} />
      </I18nProvider>,
    );
    const inactiveMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={inactive} actions={actions} />
      </I18nProvider>,
    );
    expect(activeMarkup).toContain("Structure ready");
    expect(activeMarkup).toContain("Provider readable");
    expect(inactiveMarkup).toContain("Metadata only");
    expect(inactiveMarkup).toContain("Inactive in this Revision");
    expect(inactiveMarkup).toContain("Inactive identities do not receive child read authority");
  });

  test("keeps a null typed partition distinct from an empty string", () => {
    const request = {
      kind: "partitions" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    const inspectorData = data(page);
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={inspectorData}
          actions={actions}
          onNavigate={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("optional_region=NULL");
  });
});
