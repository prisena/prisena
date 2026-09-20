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
  paimonDataFileClaims,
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
  // Collected rather than assigned: a `let` written only inside the probe still
  // reads as its initializer to control-flow analysis, which narrowed every
  // later use of the catalog to `never`.
  const captured: ReturnType<typeof useI18n>[] = [];
  function Probe() {
    captured.push(useI18n());
    return null;
  }
  renderToStaticMarkup(<I18nProvider><Probe /></I18nProvider>);
  const catalog = captured[0];
  if (!catalog) throw new Error("i18n probe");
  return catalog;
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
    quickLook: {},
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
    nestedOrc: null,
    nestedAvro: null,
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

    // The page's subject is the reader build, not the bound Revision, so the
    // identity band names the build and the card claims no provenance at all:
    // a build fact has no reading origin, and stamping one would make the
    // compiled decoder look like something the table said about itself.
    expect(markup).toContain('class="eyebrow">Reader build</span><h1 title="Paimon reader support">Paimon reader support</h1>');
    expect(markup).toContain('title="paimon-open-v2">paimon-open-v2<');
    expect(markup).toContain("Build support is separate from this Revision");
    expect(markup).not.toContain("account-chip--provenance");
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
    // One projection serves this page and the Overview's landing card, so a
    // destination cannot be named two ways depending on which page opened it.
    expect(markup).toContain('aria-label="Open Snapshot metadata"');
    expect(markup).toContain('aria-label="Open Bound schema"');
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
    // The addressed occurrence is the page's own subject, not a detail block
    // wedged above the collection it came out of.
    expect(occurrenceMarkup).toContain(
      `class="eyebrow">Manifest entry occurrence</span><h1 title="${entry.fileName}">${entry.fileName}</h1>`,
    );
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
    // The collection below stays an ordinary peer with every drill intact: the
    // subject of the page is simply not a member of that collection's coverage,
    // so nothing has to be stripped to avoid a self-link.
    expect(occurrenceMarkup).toContain(t("paimon.openLedgerEvidence", {
      evidence: selectedEvidence,
    }));
  });

  test("renders retained account rows without no-op drills when none are offered", () => {
    const occurrences = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestOccurrences", parent: null, offset: 0, limit: 100,
    });
    const artifacts = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestArtifacts", parent: null, offset: 0, limit: 100,
    });
    if (artifacts.kind !== "manifestArtifacts") throw new Error("artifact page");
    const entries = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "manifestEntries",
      parent: {
        kind: "manifestArtifact",
        manifestArtifactReference: artifacts.items[0]!.manifestArtifactReference,
      },
      offset: 0,
      limit: 100,
    });
    const pages = [
      occurrences,
      artifacts,
      entries,
      browserPaimonAccountPage(mockPaimonOverview, {
        kind: "dataFileIdentities", parent: null, offset: 0, limit: 100,
      }),
      browserPaimonAccountPage(mockPaimonOverview, {
        kind: "partitions", parent: null, offset: 0, limit: 100,
      }),
      browserPaimonAccountPage(mockPaimonOverview, {
        kind: "bucketCoordinates", parent: null, offset: 0, limit: 100,
      }),
      browserPaimonAccountPage(mockPaimonOverview, {
        kind: "changelogEntries", parent: null, offset: 0, limit: 100,
      }),
      browserPaimonAccountPage(mockPaimonOverview, {
        kind: "indexEntries", parent: null, offset: 0, limit: 100,
      }),
      browserPaimonAccountPage(mockPaimonOverview, {
        kind: "deletionVectors", parent: null, offset: 0, limit: 100,
      }),
    ];
    for (const page of pages) {
      for (const row of rowsFor(page, {})) {
        expect(row.onActivate, page.kind).toBeUndefined();
        expect(row.actions, page.kind).toBeUndefined();
      }
    }

    if (entries.kind !== "manifestEntries") throw new Error("entry page");
    const selected = entries.items.find((item) => item.dataFileIdentityReference !== null);
    if (!selected) throw new Error("identity-linked entry");
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(entries)}
          actions={actions}
          drills={{}}
          selectedManifestEntryReference={selected.manifestEntryReference}
        />
      </I18nProvider>,
    );
    expect(markup).toContain(selected.dataFileIdentityReference!);
    expect(markup).not.toContain('aria-label="Reveal current data identity"');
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

  test("makes the selected Changelog occurrence the page's subject", () => {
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
    expect(markup).toContain(
      `class="eyebrow">Changelog occurrence</span><h1 title="${item.fileName}">${item.fileName}</h1>`,
    );
    expect(markup).toContain("Physical records");
    expect(markup).toContain(item.manifestEntryReference);
    expect(markup).toContain(item.manifestArtifactReference);
    // The collection is a peer card on both pages and keeps its drills on
    // both: the subject bar, not a removed chevron, is what says which
    // occurrence the Route addressed.
    expect(collectionMarkup).toContain('class="table-drill-link"');
    expect(markup).toContain('class="table-drill-link"');
    expect(collectionMarkup).not.toContain('class="eyebrow">Changelog occurrence<');
  });

  test("opens a data file onto the data file, whatever format it turns out to be", () => {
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
    // The file's own page, not a listing inside it. This used to send an ORC
    // child straight to its Stripe listing and an Avro child to its Header,
    // which left the file itself — what the Revision declares about it, and
    // what its decoder read out of it — a page nothing routed to.
    expect(routeForPaimonDataFileIdentity(identity)).toMatchObject({
      file: {
        page: {
          page: "data-file",
          dataFileIdentityReference: identity.dataFileIdentityReference,
          physical: null,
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
      file: { page: { page: "data-file", physical: null } },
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
    expect(markup).toContain("Table Query eligible");
    expect(markup).not.toContain("Public Query omitted from this build");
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
    expect(markup).toContain('class="account-page paimon-account-page"');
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

    // Coverage is the card header's job and origin is the boundary's, so
    // neither is repeated down a column of one value.
    expect(markup).toContain('class="account-chip account-chip--coverage is-settled">complete · 3<');
    expect(markup).toContain('class="account-boundary__scope">this Revision&#x27;s retained account read<');
    expect(markup).toContain("<dt>Evidence origin</dt><dd>Browser mock</dd>");
    expect(markup).toContain("<dt>Coverage</dt><dd>Complete</dd>");
    expect(markup).not.toContain(
      '<span class="virtual-table__header-label">Coverage</span>',
    );

    // One page holds all three identities — `complete · 3` above says so — and
    // a stepper whose only destination is the current one is not a window
    // control, it is a disabled button at rest (ADR-0079). The test below
    // covers the other half: a genuine `window 0–2 of 9` keeps its Pager.
    expect(markup).not.toContain('class="pager"');

    expect(markup).toContain("Open raw evidence");
    expect(markup).not.toContain("paimon-account-ledger");
  });

  test("declares the window it is a slice of, and says a page is being replaced", () => {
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
    const windowed = { ...page, limit: 3, total: 9 };
    const projection = data(windowed);
    projection.sessionProjection.currentRevisionPagePending = {
      requestId: "paimon-account-request-0",
      request: { ...request, offset: 3, limit: 3 },
    };
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={projection}
          actions={actions}
          drills={recordingDrills().drills}
          routePageRequest={request}
        />
      </I18nProvider>,
    );
    expect(markup).toContain('class="pager"');
    // Rendered rows are a subset of declared coverage, and the card header is
    // where the difference is counted.
    expect(markup).toContain('class="account-chip account-chip--coverage is-bounded">window 0–2 of 9<');
    // A page arriving is a status, never an absent reading, and it never
    // removes the page already on screen.
    expect(markup).toContain('class="loading-label" role="status"');
    expect(markup).toContain("the previous page remains visible");
    expect(markup).toContain("spinner");
    expect(markup).toContain("bucket-0/data-browser-orc-0.orc");
  });

  test("projects pending and failed windows only onto their retained collection", () => {
    const request = {
      kind: "dataFileIdentities" as const,
      parent: null,
      offset: 0,
      limit: 100,
    };
    const page = browserPaimonAccountPage(mockPaimonOverview, request);
    const projection = data(page);
    const render = () => renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={projection}
          actions={actions}
          drills={recordingDrills().drills}
          routePageRequest={request}
        />
      </I18nProvider>,
    );

    projection.sessionProjection.currentRevisionPagePending = {
      requestId: "other-account-page",
      request: { kind: "partitions", parent: null, offset: 0, limit: 100 },
    };
    projection.sessionProjection.currentRevisionPageError = {
      request: { kind: "partitions", parent: null, offset: 0, limit: 100 },
      message: "another route failed",
    };
    const unrelated = render();
    expect(unrelated).not.toContain("the previous page remains visible");
    expect(unrelated).not.toContain("another route failed");

    projection.sessionProjection.currentRevisionPagePending = {
      requestId: "next-data-file-window",
      request: { ...request, offset: 100 },
    };
    projection.sessionProjection.currentRevisionPageError = null;
    expect(render()).toContain("the previous page remains visible");

    projection.sessionProjection.currentRevisionPagePending = null;
    projection.sessionProjection.currentRevisionPageError = {
      request: { ...request, offset: 100 },
      message: "this collection failed",
    };
    expect(render()).toContain("this collection failed");
  });

  test("withholds a retained page that answers a different Route", () => {
    // Paging inside one account keeps its rows on screen — the test above.
    // Navigating to a different account is the opposite case: the page in hand
    // is evidence about somewhere else, and rendering it under this Route's
    // heading would answer a question nobody asked. What it is not is grounds
    // to leave, which is what the loading page this replaces used to do.
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonAccountPageView
          data={data(page)}
          actions={actions}
          drills={recordingDrills().drills}
          routePageStale
        />
      </I18nProvider>,
    );

    expect(markup).toContain('class="account-page__identity"');
    expect(markup).toContain('class="account-chip account-chip--coverage is-pending">reading…');
    expect(markup).not.toContain("bucket-0/data-browser-orc-0.orc");
    expect(markup).not.toContain('class="pager"');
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
    // The identity band never vanishes during hydration; the card carries the
    // state, and route hydration is the one place `pending` is honest.
    expect(openingMarkup).toContain("account-subject");
    expect(openingMarkup).toContain('class="account-chip account-chip--coverage is-pending">reading…<');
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
    // The reason is the coverage; the live region only keeps the failure
    // announced for a reader who is not looking at the header when it changes.
    expect(failedMarkup).toContain(
      'class="account-chip account-chip--coverage is-warning">unavailable · retained projection refused<',
    );
    expect(failedMarkup).toContain(
      '<span class="visually-hidden" role="alert">retained projection refused</span>',
    );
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

  test("frames one retained window as a raw account and leaves unprovable bytes verbatim", () => {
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
    // report: the card names the reference it is waiting on and renders no
    // payload at all rather than an absent reading standing in for one.
    expect(openingMarkup).toContain(reference);
    expect(openingMarkup).toContain('class="account-chip account-chip--coverage is-pending">reading…<');
    expect(openingMarkup).not.toContain("retained-payload");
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
    // The window is one raw account: the bytes it holds are the body, and how
    // much of the stored extent they are is the coverage. Only the payload
    // keeps its own presentation, because a viewer would have to guess a format
    // the bytes never declared.
    expect(loadedMarkup).toContain('class="account-card is-file is-body-raw is-wide"');
    expect(loadedMarkup).toContain("Bounded raw evidence");
    expect(loadedMarkup).toContain(
      "Add · data-browser-east-0.parquet · manifestEntryBinary · bytes 0–4 of 4 · Base64",
    );
    expect(loadedMarkup).toContain(
      'class="account-chip account-chip--coverage is-settled">4.00 B sampled of 4.00 B<',
    );
    expect(loadedMarkup).toContain('class="account-chip account-chip--provenance">source artifact<');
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
    // A preview is evidence the account already holds, so the card reports the
    // sample it has and states the read still running as a status beside it —
    // never as an empty body waiting for the full text.
    expect(pending).toContain("zero source I/O");
    expect(pending).toContain("{&quot;id&quot;:4");
    expect(pending).toContain("7.00 B sampled of 8.00 MiB · truncated");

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
    // The file's own text is the authoritative evidence behind the typed rows,
    // which under ADR-0075 is the card's provenance rather than a tag the panel
    // drew for itself; the bounded window is its coverage.
    expect(loaded).toContain('class="account-chip account-chip--provenance">source artifact<');
    expect(loaded).toContain("13.0 B sampled of 8.00 MiB · truncated");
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

  test("states one file on one page: what the Revision claims, then what the decoder read", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const authorized = page.items.find((item) => item.fileReference !== null);
    if (!authorized) throw new Error("fixture identities");

    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel
          identity={authorized}
          actions={actions}
          decodedAccounts={<article className="account-card" aria-label="ORC container" />}
          decodedClaims={[{
            id: "stripes",
            icon: "rowGroup",
            tone: "row-group",
            label: "Stripes",
            value: "1",
            of: "native Stripe directory",
          }]}
          onOpenStandalone={() => {}}
        />
      </I18nProvider>,
    );

    // One page, named by the file, holding both provenances. A second page
    // under this one would have read "ORC file" beneath a node already named
    // after that ORC file — the same subject twice, one level apart.
    expect(markup).toContain("account-page paimon-data-file-page");
    expect(markup).toContain(authorized.fileName);
    expect(markup).toContain("Identity");
    expect(markup).toContain("ORC container");
    // The Revision's record comes first, then the check against it.
    expect(markup.indexOf('aria-label="Identity"'))
      .toBeLessThan(markup.indexOf('aria-label="ORC container"'));
    // The decoder's headline totals lead the page.
    expect(markup).toContain("account-page__claims");
    expect(markup).toContain("native Stripe directory");
    // Promoting the file to a Target of its own acts on the file this page is.
    expect(markup).toContain('data-account-action="openTab"');
  });

  test("leaves promoting the file to the level whose subject the file is", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const authorized = page.items.find((item) => item.fileReference !== null);
    if (!authorized) throw new Error("fixture identities");

    const markup = renderToStaticMarkup(
      <I18nProvider>
        <PaimonDataFileIdentityPanel identity={authorized} actions={actions} />
      </I18nProvider>,
    );

    // Without `onOpenStandalone` there is no control: the page states the file
    // either way, and promoting it is the holder's decision to offer.
    expect(markup).not.toContain("Open in new tab");
    expect(markup).not.toContain('data-account-action="openTab"');
    // What this page still is: what the Revision knows about the file.
    expect(markup).toContain("account-page paimon-data-file-page");
    expect(markup).toContain("Identity");
  });

  test("hands a nested file's listings the totals the Revision declares for it", () => {
    const page = browserPaimonAccountPage(mockPaimonOverview, {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    });
    if (page.kind !== "dataFileIdentities") throw new Error("wrong page");
    const identity = page.items.find((item) => item.physicalRecords !== null);
    if (!identity) throw new Error("fixture identities");

    const { formats, t } = i18n();
    const claims = paimonDataFileClaims({ identity, formats, t });

    // Records and bytes, because those are the two the Stripe and Row Group
    // rows below are parts of. Nothing else on the identity is a denominator:
    // a sequence range is a bound and a level is a position.
    expect(claims.map((claim) => claim.id)).toEqual([
      "paimon-file-records",
      "paimon-file-bytes",
    ]);
    for (const claim of claims) {
      expect(claim.of).toContain("declared by this Revision");
    }

    // A total the Manifest did not record is an absence, and a claim band is
    // the wrong place to report one — the claim is dropped, not rendered empty.
    expect(
      paimonDataFileClaims({
        identity: { ...identity, physicalRecords: null, fileBytes: null },
        formats,
        t,
      }),
    ).toEqual([]);

    // Past the safe integer range the digits are the reading, so the raw string
    // survives rather than being rounded into a prettier lie.
    const huge = paimonDataFileClaims({
      identity: { ...identity, physicalRecords: "9007199254740993" },
      formats,
      t,
    });
    expect(huge[0]?.value).toBe("9007199254740993");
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
      '<span class="tag tag--neutral"><span class="tag__label">Inactive in this Revision</span>',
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
    expect(selectedMarkup).toContain(
      `class="eyebrow">Deletion-vector declaration</span><h1 title="${ranged.items[0]!.declaredFileName}">${ranged.items[0]!.declaredFileName}</h1>`,
    );
    expect(selectedMarkup).toContain("Reveal current data identity");
    // The declaration is the page's subject and the collection stays a peer
    // with its drill: a subject is not a member of its own collection.
    expect(selectedMarkup).toContain(i18n().t("paimon.openLedgerEvidence", {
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

    // Each limit bounds every reading on the page, so it is a reading of the
    // account's own scope rather than a warning about it: the boundary states
    // limits as reads, which no disclosure can hide.
    expect(markup).toContain('class="account-boundary__scope">this Session&#x27;s bound Revision account<');
    expect(markup).toContain(
      "<dt>Currency</dt><dd>Current means this Session&#x27;s bound Revision, not wall-clock latest.</dd>",
    );
    expect(markup).toContain("<dt>Record counts</dt>");
    expect(markup).toContain("<dt>Provider inventory</dt>");
    expect(markup).not.toContain("evidence-warnings");
  });
});
