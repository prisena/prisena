import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  browserPaimonAccountPage,
  browserPaimonCurrentRevisionRoot,
} from "../src/api/paimonBrowserFixtures";
import {
  PaimonAccountPageView,
  PaimonCapabilitiesView,
  PaimonCurrentRevisionView,
  PaimonDataFileIdentityPanel,
  PaimonRawValueWindowView,
  projectPaimonRawValuePresentation,
  rowsForPaimonAccountPage,
} from "../src/components/paimon/PaimonCurrentRevisionViews";
import {
  PaimonSchemaTable,
  PaimonSnapshotPanel,
} from "../src/components/paimon/PaimonStructureViews";
import { I18nProvider, useI18n } from "../src/i18n";
import { mockPaimonOverview } from "../src/mockData";
import type {
  PaimonAccountDrills,
  PaimonAccountPage,
  PaimonInspectorActions,
  PaimonInspectorData,
} from "../src/types";
import {
  paimonPartitionLabelForRoute,
  routeForPaimonBucketCoordinate,
  routeForPaimonCurrentRevisionSection,
  routeForPaimonDataFileIdentity,
  routeForPaimonManifestOccurrence,
  routeForPaimonPartition,
} from "../src/workbench/inspectionRoute";
import { formatPaimonPartitionValues } from "../src/workbench/paimonCurrentRevisionState";

const actions = {
  targetKind: "paimonTable",
  async loadCurrentRevisionRoot() {},
  async loadCurrentRevisionPage() {},
} as unknown as PaimonInspectorActions;

/**
 * The real catalog and formatters, taken from the provider rather than rebuilt,
 * so a test can never disagree with the interpolation the app performs.
 */
function i18n() {
  let captured: ReturnType<typeof useI18n> | null = null;
  function Probe() {
    captured = useI18n();
    return null;
  }
  renderToStaticMarkup(<I18nProvider><Probe /></I18nProvider>);
  if (!captured) throw new Error("i18n probe");
  return captured;
}

type DrillCall = [keyof PaimonAccountDrills, unknown];

function recordingDrills(): { calls: DrillCall[]; drills: PaimonAccountDrills } {
  const calls: DrillCall[] = [];
  const record = (name: keyof PaimonAccountDrills) => (item: unknown) => {
    calls.push([name, item]);
  };
  return {
    calls,
    drills: {
      openManifestOccurrence: record("openManifestOccurrence"),
      openManifestArtifact: record("openManifestArtifact"),
      openManifestEntry: record("openManifestEntry"),
      openDataFileIdentity: record("openDataFileIdentity"),
      openPartition: record("openPartition"),
      openBucketCoordinate: record("openBucketCoordinate"),
      openChangelogEntry: record("openChangelogEntry"),
      openIndexEntry: record("openIndexEntry"),
      openDeletionVector: record("openDeletionVector"),
      revealDataFileIdentity: record("revealDataFileIdentity"),
    } as unknown as PaimonAccountDrills,
  };
}

function rowsFor(
  page: PaimonAccountPage,
  drills: PaimonAccountDrills,
) {
  const { formats, t } = i18n();
  return rowsForPaimonAccountPage(page, { t, formats, drills });
}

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
      outlineStructure: { files: [], pending: [], errors: {} },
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
  test("renders build capabilities on their own non-Revision page", () => {
    const projection = data();
    const capabilityCount = projection.sessionProjection.currentRevision!.capabilities.length;
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCapabilitiesView data={projection} actions={actions} />
      </I18nProvider>,
    );

    expect(markup).toContain("Paimon reader support");
    expect(markup).toContain("Build support is not Revision metadata");
    expect(markup).toContain(
      `aria-label="Physical artifact capabilities" aria-colcount="5" aria-rowcount="${capabilityCount + 1}"`,
    );
  });

  test("uses Bound Revision as two bounded views rather than a build-capability dump", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView
          data={data()}
          actions={actions}
          onOpenSnapshot={() => {}}
          onOpenSchema={() => {}}
          onOpenManifests={() => {}}
          onOpenDataFiles={() => {}}
          onOpenLayout={() => {}}
          onOpenChangelog={() => {}}
          onOpenIndexes={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain("Bound Revision");
    expect(markup).toContain("Bound at open");
    expect(markup).toContain('aria-label="Open Snapshot 4"');
    expect(markup).toContain('aria-label="Open Schema 1"');
    expect(markup).toContain("Current state");
    expect(markup).toContain("Metadata lineage");
    expect(markup).not.toContain('aria-label="Physical artifact capabilities"');
    expect(markup).not.toContain("Section provenance");
  });

  test("routes Active files to Data files while keeping a Manifest occurrence separate from its identity", () => {
    expect(routeForPaimonCurrentRevisionSection("activeFiles")).toEqual({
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
    const occurrenceDrills = recordingDrills();
    rowsFor(occurrences, occurrenceDrills.drills)[0]?.onActivate?.();
    expect(occurrenceDrills.calls).toEqual([
      ["openManifestOccurrence", occurrences.items[0]!],
    ]);
    // The occurrence page opens onto that artifact's entries, not onto the
    // identities they claim: the two are separate evidence.
    expect(routeForPaimonManifestOccurrence(occurrences.items[0]!)).toMatchObject({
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
    });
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
    const entryDrills = recordingDrills();
    const row = rowsFor(page, entryDrills.drills).find((candidate) => (
      candidate.key === entry.manifestEntryReference
    ));
    row?.onActivate?.();
    expect(entryDrills.calls).toEqual([["openManifestEntry", entry]]);

    row?.actions?.find((action) => action.key === "reveal-identity")?.onInvoke();
    expect(entryDrills.calls[1]).toEqual([
      "revealDataFileIdentity",
      entry.dataFileIdentityReference,
    ]);

    const occurrenceMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={entryDrills.drills}
          selectedManifestEntryReference={entry.manifestEntryReference}
        />
      </I18nProvider>,
    );
    expect(occurrenceMarkup).toContain("Manifest entry occurrence");
    expect(occurrenceMarkup).toContain("not itself a current data file");
    // The reveal is attached to the very reference it resolves, so the reader
    // sees which identity the claim points at before following it.
    expect(occurrenceMarkup).toMatch(
      /aria-label="Reveal current data identity" type="button" class="table-drill-link"/,
    );
    expect(occurrenceMarkup).toContain(
      '<th scope="row" class="structure-ledger__term">Membership</th>',
    );
    const { t } = i18n();
    const selectedEvidence = t("paimon.changeKindEvidence", {
      change: t(`paimon.changeKind.${entry.changeKind}` as const),
      file: entry.fileName,
    });
    expect(occurrenceMarkup).not.toContain(t("paimon.openLedgerEvidence", {
      evidence: selectedEvidence,
    }));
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
    const partitionDrills = recordingDrills();
    rowsFor(partitions, partitionDrills.drills)[0]?.onActivate?.();
    expect(partitionDrills.calls).toEqual([["openPartition", partition]]);

    const partitionRoute = routeForPaimonPartition(partition);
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
    if (buckets.kind !== "bucketCoordinates") throw new Error("bucket page");
    const bucketDrills = recordingDrills();
    rowsFor(buckets, bucketDrills.drills)[0]?.onActivate?.();
    expect(bucketDrills.calls).toEqual([["openBucketCoordinate", buckets.items[0]!]]);

    // A bucket collection carries no typed partition values, so the label a
    // Bucket Route shows can only come from the Route that opened the partition.
    const carried = paimonPartitionLabelForRoute(
      partitionRoute,
      partition.partitionReference,
    );
    expect(carried).toBe(partitionLabel);
    expect(routeForPaimonBucketCoordinate(buckets.items[0]!, carried))
      .toMatchObject({
        file: {
          page: {
            page: "layout",
            partitionLabel,
            bucketReference: buckets.items[0]!.bucketCoordinateReference,
            accountRequest: {
              kind: "dataFileIdentities",
              parent: {
                kind: "bucketCoordinate",
                bucketCoordinateReference: buckets.items[0]!.bucketCoordinateReference,
              },
            },
          },
        },
      });

    const identities = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: {
        kind: "bucketCoordinate",
        bucketCoordinateReference: buckets.items[0]!.bucketCoordinateReference,
      },
      offset: 0,
      limit: 100,
    });
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(identities)}
          actions={actions}
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Data-file references in this bucket");
    expect(markup).toContain("full identity details remain in Data file membership");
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
    const collectionMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={recordingDrills().drills}
          selectedChangelogEntryReference={item.manifestEntryReference}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Changelog occurrence");
    expect(markup).toContain(item.fileName);
    expect(markup).toContain("Physical records");
    expect(markup).toContain(item.manifestEntryReference);
    expect(markup).toContain(item.manifestArtifactReference);
    expect(collectionMarkup).toContain('class="table-drill-link"');
    expect(markup).not.toContain('class="table-drill-link"');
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
    const drills = recordingDrills();

    rowsFor(page, drills.drills).find((row) => (
      row.key === identity.dataFileIdentityReference
    ))?.onActivate?.();

    expect(drills.calls).toEqual([["openDataFileIdentity", identity]]);
    expect(routeForPaimonDataFileIdentity(identity)).toMatchObject({
      file: {
        page: {
          page: "data-file",
          dataFileIdentityReference: identity.dataFileIdentityReference,
          physical: { kind: "orcFile", page: { page: "stripes" } },
        },
      },
    });

    const avro = {
      ...identity,
      dataFileIdentityReference: "paimon-data-file-identity-avro-route-0" as never,
      fileName: "bucket-0/data-browser-avro-0.avro",
      fileFormat: "avro" as const,
      fileReference: "paimon-file-avro-route-0",
    };
    expect(routeForPaimonDataFileIdentity(avro)).toMatchObject({
      file: {
        page: {
          page: "data-file",
          physical: { kind: "avroFile", page: { page: "header" } },
        },
      },
    });
  });

  test("shows exact binding, admission, Account coverage, and causal limits", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView
          data={data()}
          actions={actions}
          onOpenManifests={() => {}}
          onOpenDataFiles={() => {}}
          onOpenLayout={() => {}}
          onOpenChangelog={() => {}}
          onOpenIndexes={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("What does this bound Revision contain");
    expect(markup).toContain(mockPaimonOverview.sourceRevision);
    // The evidence origin is a reading, not a source token, so it is stated in
    // the reader's language rather than echoed as an enum name.
    expect(markup).toContain("Browser mock");
    expect(markup).not.toContain(">browserMock<");
    expect(markup).toContain("Manifest occurrences");
    expect(markup).toContain("Current state");
    expect(markup).toContain("Metadata lineage");
    expect(markup).toContain("Revision qualifications");
    expect(markup).toContain("Deletion-vector declarations");
    expect(markup).toContain("Provider inventory cross-check");
    expect(markup).toContain("Bound at open");
    expect(markup).toContain("Provider agrees");
    expect(markup).toContain("Query enabled");
    expect(markup).toContain("Physical records are not logical table rows");
    expect(markup).not.toContain("Query Scan Account");

    // Only the five canonical Account children drill. Supporting declarations
    // and provider cross-checks remain visible qualifications, not siblings.
    expect(markup.match(/class="table-drill-link"/g)).toHaveLength(5);
    expect(markup).toContain('aria-label="Open Manifest occurrences"');
    expect(markup).toContain('aria-label="Open Data file membership"');
    expect(markup).not.toContain('aria-label="Open Deletion-vector declarations"');
    expect(markup).not.toContain('aria-label="Open Provider inventory cross-check"');
    expect(markup).not.toContain('aria-label="Open Revision roots"');

    expect(markup).not.toContain('aria-label="Physical artifact capabilities"');
  });

  test("a section the walk never retained offers no entry into an account it cannot show", () => {
    const projection = data();
    const root = projection.sessionProjection.currentRevision!;
    projection.sessionProjection.currentRevision = {
      ...root,
      sections: {
        ...root.sections,
        changelog: {
          status: "notRetained",
          coverage: {
            status: "notRetained",
            policyVersion: root.policyVersion,
            phase: "open",
            axis: "changelogEntries",
            attempted: 4096,
            limit: 1024,
            unit: "entries",
          },
          provenance: root.sections.changelog.provenance,
        },
      },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView
          data={projection}
          actions={actions}
          onOpenManifests={() => {}}
          onOpenDataFiles={() => {}}
          onOpenLayout={() => {}}
          onOpenChangelog={() => {}}
          onOpenIndexes={() => {}}
        />
      </I18nProvider>,
    );
    expect(markup.match(/class="table-drill-link"/g)).toHaveLength(4);
    expect(markup).not.toContain('aria-label="Open Changelog artifacts"');
    // A bound that was hit reads as absent evidence, never as a count of zero,
    // and states which axis stopped the walk.
    expect(markup).toContain(
      '<span class="structure-ledger__missing">changelogEntries: 4,096 of 1,024 retained</span>',
    );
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
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("Data file membership");
    expect(markup).toContain("2 active · 1 inactive · 0 conflicting identities");
    expect(markup).toContain("native-detail-page paimon-account-page");
    // Each reading owns a column, so a physical record count can no longer be
    // read as part of the identifier beside it — and a count lands in a
    // measured cell rather than in the same prose as an opaque reference.
    for (const column of [
      "Evidence",
      "Membership",
      "Format",
      "Internal structure",
      "Provider readability",
      "Physical records",
      "Provenance",
      "Actions",
    ]) {
      expect(markup).toContain(
        `<span class="virtual-table__header-label">${column}</span>`,
      );
    }
    expect(markup).toMatch(/<div class="virtual-table__cell is-number" role="cell">1,420<\/div>/);

    // Coverage and origin qualify the whole page equally, so they are stated
    // once in the subtitle instead of repeated down a column of one value.
    expect(markup).toContain("1–3 of 3 retained items · Complete · Browser mock");
    expect(markup).not.toContain(
      '<span class="virtual-table__header-label">Coverage</span>',
    );

    // A single retained page is not a window, so it is offered no pager.
    expect(markup).not.toContain('class="pager"');

    expect(markup).toContain("Open raw evidence");
    expect(markup).not.toContain("paimon-account-ledger");
  });

  test("offers a pager only over a window, and says a page is being replaced", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    // The fixture retains fewer identities than one page holds, so the window
    // has to be declared rather than discovered: a total beyond the limit is
    // exactly the condition that makes the page a slice of something larger.
    const windowed = { ...page, limit: 2, total: 9 };
    const projection = data(windowed);
    projection.sessionProjection.currentRevisionPagePending = {
      requestId: "paimon-account-request-0",
      request: { ...request, offset: 2, limit: 2 },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={projection}
          actions={actions}
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );
    expect(markup).toContain('class="pager"');
    expect(markup).toContain("1–3 of 9 retained items");
    // A page arriving is a status, never an absent reading, and it never
    // removes the page already on screen.
    expect(markup).toContain('class="loading-label" role="status"');
    expect(markup).toContain("the previous page remains visible");
    expect(markup).toContain("spinner");
    expect(markup).toContain("bucket-0/data-browser-orc-0.orc");
  });

  test("keeps a Current Revision account that is still opening out of the alert family", () => {
    const opening = data();
    opening.sessionProjection.currentRevision = null;
    opening.sessionProjection.currentRevisionRootPending = true;
    const openingMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView data={opening} actions={actions} />
      </I18nProvider>,
    );
    expect(openingMarkup).toContain('role="status" aria-busy="true"');
    expect(openingMarkup).toContain("spinner");
    expect(openingMarkup).not.toContain('role="alert"');

    const failed = data();
    failed.sessionProjection.currentRevision = null;
    failed.sessionProjection.currentRevisionRootError = "retained projection refused";
    const failedMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView data={failed} actions={actions} />
      </I18nProvider>,
    );
    expect(failedMarkup).toContain('class="page-detail-state is-error" role="alert"');
    expect(failedMarkup).toContain("retained projection refused");
    expect(failedMarkup).toContain("Retry retained projection");
    expect(failedMarkup).not.toContain("spinner");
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

  test("frames one retained window as a panel and leaves unprovable bytes verbatim", () => {
    const reference = "paimon-retained-value-current-0";
    const opening = data();
    opening.sessionProjection.currentRevisionRawValue = {
      reference,
      pending: true,
      error: null,
      data: null,
    };
    const openingMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonRawValueWindowView data={opening} expectedReference={reference} />
      </I18nProvider>,
    );
    // A window that has not opened yet is not a window the source failed to
    // report, so no absent reading stands in for it.
    expect(openingMarkup).toContain("Retained value reference");
    expect(openingMarkup).not.toContain("Retained window");
    expect(openingMarkup).toContain('class="loading-label" role="status"');

    const loaded = data();
    loaded.sessionProjection.currentRevisionRawValue = {
      reference,
      pending: false,
      error: null,
      data: {
        reference,
        kind: "manifestEntryBinary",
        offset: 0,
        limit: 64 * 1024,
        total: 4,
        bytesBase64: "AAECAw==",
      },
    };
    const loadedMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonRawValueWindowView
          data={loaded}
          expectedReference={reference}
          evidenceLabel="Add · data-browser-east-0.parquet"
        />
      </I18nProvider>,
    );
    // The window is a bounded tool surface, so it takes the shared panel frame
    // and the shared ledger; only the payload itself keeps its own presentation,
    // because a viewer would have to guess a format the bytes never declared.
    expect(loadedMarkup).toContain('class="panel panel--metadata"');
    expect(loadedMarkup).toContain("Bounded raw evidence");
    expect(loadedMarkup).toContain("Add · data-browser-east-0.parquet");
    expect(loadedMarkup).toContain("structure-ledger__term");
    expect(loadedMarkup).toContain("manifestEntryBinary · bytes 0–4 of 4 · Base64");
    expect(loadedMarkup).toContain('class="retained-payload"');
    expect(loadedMarkup).toContain("AAECAw==");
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
    expect(markup).toContain("Available · 1 typed fields");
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
    expect(authorizedMarkup).toContain(
      'class="ghost-button" title="Open this walk-authorized file as an independent format-native Inspection Target."',
    );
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
    // Membership is a judgement about the evidence, so it keeps its tone — and
    // it is now stated exactly once, because the status band that used to
    // restate the ledger row above it is gone.
    expect(inactiveMarkup.match(/Inactive in this Revision/g)).toHaveLength(1);
    expect(inactiveMarkup).toContain(
      '<span class="tag tag--neutral">Inactive in this Revision</span>',
    );
    expect(inactiveMarkup).not.toContain(">inactive<");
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
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );
    expect(markup).toContain("optional_region=NULL");
  });
});

describe("Paimon account readings keep their own reading", () => {
  function identityPageWithRecordCounts(declared: readonly (string | null)[]) {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    return {
      ...page,
      items: page.items.map((item, index) => ({
        ...item,
        physicalRecords: declared[index] ?? null,
      })),
    };
  }

  test("an int64 record count beyond a safe integer keeps its digits instead of borrowing another row's silence", () => {
    // One row for each reading a `Physical records` column can hold: a count
    // that crosses into a JavaScript number, a Manifest disagreement, and an
    // exact int64 that does not.
    const page = identityPageWithRecordCounts([
      "1000",
      null,
      "99999999999999999999",
    ]);
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );

    expect(markup).toContain(">1,000<");
    // The exact digits survive: this is the whole point of keeping an
    // unrepresentable magnitude as its source text.
    expect(markup).toContain("99999999999999999999");
    // The conflict is a claim about exactly one identity — the one that
    // reported no count. A second row wearing it would be the page asserting
    // something false about evidence it was handed.
    expect(markup.match(/Conflicting identity metadata/g)).toHaveLength(1);
  });

  test("a term whose readings all share one kind still earns its measured column", () => {
    const page = identityPageWithRecordCounts(["1000", "2000", "3000"]);
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={recordingDrills().drills}
        />
      </I18nProvider>,
    );

    // Widening is the price of disagreement, not the new default: uniform
    // counts keep the end alignment a reader compares magnitudes by.
    expect(markup).toContain(
      '<div class="virtual-table__cell is-number" role="cell">1,000</div>',
    );
    expect(markup).toContain(
      '<div class="virtual-table__cell is-number" role="cell">3,000</div>',
    );
    expect(markup).not.toContain("Conflicting identity metadata");
  });

  test("reports a deletion vector's range as two exact ends rather than one rounded size", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "deletionVectors",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "deletionVectors") throw new Error("deletion vector page");
    const ranged = {
      ...page,
      items: page.items.map((item) => ({
        ...item,
        offset: "4096",
        length: "1048576",
      })),
    };
    const recorded = recordingDrills();
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(ranged)}
          actions={actions}
          drills={recorded.drills}
        />
      </I18nProvider>,
    );

    // Offset and length are one byte range in one artifact. A rounded length
    // cannot be added to an exact offset, so the reader could no longer say
    // where the vector ends.
    expect(markup).toContain("Range offset (bytes)");
    expect(markup).toContain("Range length (bytes)");
    expect(markup).toContain(">4,096<");
    expect(markup).toContain(">1,048,576<");
    expect(markup).not.toContain("MiB");

    const row = rowsFor(ranged, recorded.drills)[0];
    row?.onActivate?.();
    row?.actions?.find((action) => action.key === "reveal-identity")?.onInvoke();
    expect(recorded.calls).toEqual([
      ["openDeletionVector", ranged.items[0]!],
      ["revealDataFileIdentity", ranged.items[0]!.dataFileIdentityReference],
    ]);

    const selectedMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(ranged)}
          actions={actions}
          drills={recordingDrills().drills}
          selectedDeletionVectorReference={ranged.items[0]!.declarationReference}
        />
      </I18nProvider>,
    );
    expect(selectedMarkup).toContain("Deletion-vector declaration");
    expect(selectedMarkup).toContain("Reveal current data identity");
    expect(selectedMarkup).not.toContain(i18n().t("paimon.openLedgerEvidence", {
      evidence: ranged.items[0]!.declaredFileName,
    }));

    const weakNameOnly = {
      ...ranged,
      items: ranged.items.map((item) => ({
        ...item,
        association: "weakNameOnly" as const,
        dataFileIdentityReference: null,
      })),
    };
    expect(rowsFor(weakNameOnly, recordingDrills().drills)[0]?.onActivate)
      .toBeDefined();
    expect(rowsFor(weakNameOnly, recordingDrills().drills)[0]?.actions)
      .toBeUndefined();
    const weakMarkup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(weakNameOnly)}
          actions={actions}
          drills={recordingDrills().drills}
          selectedDeletionVectorReference={weakNameOnly.items[0]!.declarationReference}
        />
      </I18nProvider>,
    );
    expect(weakMarkup).toContain("Deletion-vector declaration");
    expect(weakMarkup).not.toContain("Reveal current data identity");
  });
});

describe("Paimon Current Revision qualifications stay legible", () => {
  test("keeps an unavailable section distinguishable from a conflicting one", () => {
    const projection = data();
    const root = projection.sessionProjection.currentRevision!;
    // The same reason on both statuses is the ordinary case, and it is exactly
    // the case a reason-only line collapsed: only one of these two is a
    // data-integrity signal.
    const reason = "The Manifest list and the snapshot disagree";
    projection.sessionProjection.currentRevision = {
      ...root,
      layoutPopulations: {
        partitionIdentities: null,
        bucketCoordinates: null,
      },
      sections: {
        ...root.sections,
        layout: {
          status: "unavailable",
          coverage: { status: "unavailable", code: null, reason },
          provenance: root.sections.layout.provenance,
        },
        indexes: {
          status: "conflict",
          coverage: { status: "conflict", code: null, reason },
          provenance: root.sections.indexes.provenance,
        },
      },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView
          data={projection}
          actions={actions}
          onOpenLayout={() => {}}
          onOpenIndexes={() => {}}
        />
      </I18nProvider>,
    );

    expect(markup).toContain(
      '<span class="structure-ledger__missing">Coverage unavailable: The Manifest list and the snapshot disagree</span>',
    );
    expect(markup).toContain(
      '<span class="structure-ledger__missing">Coverage conflict: The Manifest list and the snapshot disagree</span>',
    );
  });

  test("shows the causal limits without asking for a click", () => {
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonCurrentRevisionView data={data()} actions={actions} />
      </I18nProvider>,
    );

    // Each limit bounds every reading above it, so a reader who never opened
    // the disclosure would take those readings as unqualified.
    expect(markup).toContain(
      '<details class="evidence-warnings is-standalone" open="">',
    );
    expect(markup).toContain(
      "Current means this Session&#x27;s bound Revision, not wall-clock latest.",
    );
  });
});
