import { describe, expect, test } from "bun:test";
import {
  normalizePaimonAccountPage,
  normalizePaimonCurrentRevisionRoot,
  PAIMON_ARTIFACT_FAMILIES,
  PAIMON_ARTIFACT_SURFACES,
  PAIMON_DEPENDENCY_REVISION,
  phaseOneCapabilityDisposition,
} from "../src/api/paimonDecode";
import type { PaimonAccountPageRequest } from "../src/types";
import {
  browserPaimonAccountPageWire,
  browserPaimonCurrentRevisionWire,
} from "../src/api/paimonBrowserFixtures";
import { mockPaimonOverview } from "../src/mockData";

const provenance = {
  kind: "decoderNative",
  producer: "paimon",
  version: "0.4.0+403a2b2",
};

const complete = {
  status: "complete",
  examined: 1,
  retained: 1,
  omitted: 0,
};

const availableSection = {
  status: "available",
  total: 1,
  coverage: complete,
  provenance,
};

function rootLiteral() {
  return {
    accountSchemaVersion: 2,
    policyVersion: "paimon-open-v2",
    origin: { kind: "native" },
    targetRevision: {
      branch: "main",
      snapshotId: "3",
      schemaId: "0",
      label: "main@snapshot-3·schema-0",
      snapshotValue: {
        retainedValueReference: "paimon-retained-value-arena7-0",
        kind: "snapshotJson",
        totalBytes: 2,
        previewUtf8: "{}",
        previewTruncated: false,
      },
      schemaValue: {
        retainedValueReference: "paimon-retained-value-arena7-1",
        kind: "schemaJson",
        totalBytes: 2,
        previewUtf8: "{}",
        previewTruncated: false,
      },
    },
    sections: {
      revisionRoots: availableSection,
      manifestLedger: availableSection,
      activeFiles: availableSection,
      layout: availableSection,
      changelog: availableSection,
      indexes: availableSection,
      deletionVectors: availableSection,
      providerInventory: availableSection,
    },
    layoutPopulations: {
      partitionIdentities: 1,
      bucketCoordinates: 1,
    },
    providerInventory: {
      status: "agrees",
      manifestIdentities: 1,
      providerIdentities: 1,
      coverage: complete,
    },
    capabilities: PAIMON_ARTIFACT_FAMILIES.flatMap((family) => (
      PAIMON_ARTIFACT_SURFACES.map((surface) => ({
        family,
        surface,
        ...phaseOneCapabilityDisposition(family, surface),
        dependencyRevision: PAIMON_DEPENDENCY_REVISION,
      }))
    )),
    causalLimits: [
      "physicalRecordsAreNotLogicalRows",
      "currentMeansBoundRevision",
    ],
  };
}

const manifestRequest: PaimonAccountPageRequest = {
  kind: "manifestOccurrences",
  parent: null,
  offset: 0,
  limit: 100,
};

function manifestPageLiteral() {
  return {
    kind: "manifestOccurrences",
    parent: null,
    offset: 0,
    limit: 100,
    total: 1,
    status: "available",
    reason: null,
    coverage: complete,
    items: [{
      itemKind: "manifestOccurrence",
      manifestOccurrenceReference: "paimon-manifest-occurrence-arena7-0",
      manifestArtifactReference: "paimon-manifest-artifact-arena7-0",
      role: "base",
      declaringManifestList: "manifest-list-a-0",
      sourceListOrdinal: 0,
      fileName: "manifest-a-0",
      declaredFileSize: "1024",
      observedFileSize: 1024,
      entryCount: 2,
      retainedValueReference: "paimon-retained-value-arena7-2",
      provenance,
    }],
  };
}

describe("Paimon Current Revision root normalization", () => {
  test("normalizes one exact native root and assigns origin at the adapter", () => {
    expect(normalizePaimonCurrentRevisionRoot(rootLiteral(), "native")).toMatchObject({
      accountSchemaVersion: 2,
      layoutPopulations: {
        partitionIdentities: 1,
        bucketCoordinates: 1,
      },
      origin: "native",
      causalLimits: [
        "physicalRecordsAreNotLogicalRows",
        "currentMeansBoundRevision",
      ],
    });
  });

  test("keeps provider disagreement bounded to counts and rejects impossible coverage", () => {
    const disagreement = rootLiteral();
    disagreement.providerInventory = {
      status: "disagrees",
      manifestIdentities: 3,
      providerIdentities: 3,
      manifestOnlyIdentities: 1,
      providerOnlyIdentities: 1,
      coverage: {
        status: "conflict",
        examined: 6,
        retained: 0,
        omitted: 2,
      },
    } as never;
    const normalized = normalizePaimonCurrentRevisionRoot(disagreement, "native");
    expect(normalized.providerInventory).toMatchObject({
      status: "disagrees",
      manifestOnlyIdentities: 1,
      providerOnlyIdentities: 1,
    });
    expect(JSON.stringify(normalized.providerInventory)).not.toContain("Reference");

    const impossible = structuredClone(disagreement);
    (impossible.providerInventory as { coverage: { omitted: number } }).coverage.omitted = 1;
    expect(() => normalizePaimonCurrentRevisionRoot(impossible, "native"))
      .toThrow("disagreement counts");
  });

  test("rejects unknown schema, capability, and support/reason combinations", () => {
    expect(() => normalizePaimonCurrentRevisionRoot(
      { ...rootLiteral(), accountSchemaVersion: 1 },
      "native",
    )).toThrow("account schema version");

    const unknownFamily = rootLiteral();
    // Deliberately outside the union: the point of the assertion is that the
    // normalizer rejects a family the frontend has no vocabulary for, which
    // only a native payload could ever carry.
    (unknownFamily.capabilities[0] as { family: string }).family = "iceberg";
    expect(() => normalizePaimonCurrentRevisionRoot(unknownFamily, "native"))
      .toThrow("capability family");

    const impossible = rootLiteral();
    impossible.capabilities[0]!.support = "implemented";
    impossible.capabilities[0]!.reason = "productCut";
    expect(() => normalizePaimonCurrentRevisionRoot(impossible, "native"))
      .toThrow("implemented capability");

    const incomplete = rootLiteral();
    incomplete.capabilities.pop();
    expect(() => normalizePaimonCurrentRevisionRoot(incomplete, "native"))
      .toThrow("not exhaustive");
  });

  test("requires separate Layout populations and matches the Bucket Coordinate total", () => {
    const missing = rootLiteral() as Record<string, unknown>;
    delete missing.layoutPopulations;
    expect(() => normalizePaimonCurrentRevisionRoot(missing, "native"))
      .toThrow("layoutPopulations");

    const mismatched = rootLiteral();
    mismatched.layoutPopulations.bucketCoordinates = 2;
    expect(() => normalizePaimonCurrentRevisionRoot(mismatched, "native"))
      .toThrow("Layout populations are inconsistent");

    const terminal = rootLiteral();
    terminal.sections.layout = {
      status: "unavailable",
      total: 0,
      coverage: { status: "unavailable", code: null, reason: "layout unavailable" },
      provenance,
    } as never;
    expect(() => normalizePaimonCurrentRevisionRoot(terminal, "native"))
      .toThrow("terminal Layout");
    terminal.layoutPopulations = {
      partitionIdentities: null,
      bucketCoordinates: null,
    } as never;
    expect(normalizePaimonCurrentRevisionRoot(terminal, "native").layoutPopulations)
      .toEqual({ partitionIdentities: null, bucketCoordinates: null });
  });

  test("rejects a generically legal disposition in the wrong Phase 1 cell", () => {
    const wrong = browserPaimonCurrentRevisionWire(mockPaimonOverview) as {
      capabilities: Array<Record<string, unknown>>;
    };
    const semanticParquet = wrong.capabilities.find((cell) => (
      cell.family === "activeParquetData" && cell.surface === "semantic"
    ));
    if (!semanticParquet) throw new Error("active Parquet semantic cell missing");
    semanticParquet.support = "notImplemented";
    semanticParquet.basis = "pinnedDependency";
    semanticParquet.reason = "productCut";

    expect(() => normalizePaimonCurrentRevisionRoot(wrong, "browserMock"))
      .toThrow("Phase 1 capability cell");
  });

  test("rejects lossy 64-bit numbers and impossible complete coverage", () => {
    const lossy = rootLiteral();
    (lossy.targetRevision as { snapshotId: unknown }).snapshotId = 9_223_372_036_854_775_807;
    expect(() => normalizePaimonCurrentRevisionRoot(lossy, "native"))
      .toThrow("snapshotId");

    const impossible = rootLiteral();
    impossible.sections.activeFiles = {
      ...availableSection,
      coverage: { ...complete, omitted: 1 },
    };
    expect(() => normalizePaimonCurrentRevisionRoot(impossible, "native"))
      .toThrow("complete coverage");
  });

  test("normalizes one typed whole-section capacity terminal", () => {
    const limited = rootLiteral();
    limited.sections.indexes = {
      status: "notRetained",
      total: 0,
      coverage: {
        status: "notRetained",
        examined: 8_193,
        retained: 0,
        omitted: 8_193,
      },
      capacity: {
        policyVersion: "open-budget-v2",
        phase: "currentRevision",
        axis: "indexEntryOccurrences",
        attempted: 8_193,
        limit: 8_192,
        unit: "items",
      },
      provenance,
    } as never;
    const normalized = normalizePaimonCurrentRevisionRoot(limited, "native");
    expect(normalized.sections.indexes).toMatchObject({
      status: "notRetained",
      coverage: {
        policyVersion: "open-budget-v2",
        axis: "indexEntryOccurrences",
        attempted: 8_193,
        limit: 8_192,
      },
    });
  });
});

describe("Paimon Current Revision page normalization", () => {
  test("normalizes a matching bounded native page", () => {
    const page = normalizePaimonAccountPage(
      manifestPageLiteral(),
      manifestRequest,
      "native",
    );
    expect(page.kind).toBe("manifestOccurrences");
    expect(page.origin).toBe("native");
    expect(page.items).toHaveLength(1);
    const withLocator = manifestPageLiteral();
    (withLocator.items[0] as Record<string, unknown>).objectKey = "secret/table/object";
    expect(JSON.stringify(normalizePaimonAccountPage(
      withLocator,
      manifestRequest,
      "native",
    ))).not.toContain("secret/table/object");

    const hexOrdinal = manifestPageLiteral();
    hexOrdinal.items[0]!.manifestOccurrenceReference =
      "paimon-manifest-occurrence-arena7-a";
    expect(normalizePaimonAccountPage(hexOrdinal, manifestRequest, "native").items)
      .toHaveLength(1);
  });

  test("rejects mismatched subjects, reference namespaces, and page bounds", () => {
    expect(() => normalizePaimonAccountPage(
      { ...manifestPageLiteral(), kind: "manifestArtifacts" },
      manifestRequest,
      "native",
    )).toThrow("requested kind");

    const wrongNamespace = manifestPageLiteral();
    wrongNamespace.items[0]!.manifestOccurrenceReference =
      "paimon-manifest-entry-arena7-0";
    expect(() => normalizePaimonAccountPage(
      wrongNamespace,
      manifestRequest,
      "native",
    )).toThrow("manifest-occurrence reference");

    const wrongItem = manifestPageLiteral();
    wrongItem.items[0]!.itemKind = "manifestArtifact";
    expect(() => normalizePaimonAccountPage(wrongItem, manifestRequest, "native"))
      .toThrow("itemKind");

    expect(() => normalizePaimonAccountPage(
      { ...manifestPageLiteral(), limit: 501 },
      manifestRequest,
      "native",
    )).toThrow("page limit");

    expect(() => normalizePaimonAccountPage(
      manifestPageLiteral(),
      {
        ...manifestRequest,
        parent: {
          kind: "partition",
          partitionReference: "paimon-partition-arena7-0" as never,
        },
      },
      "native",
    )).toThrow("parent is invalid");
  });

  test("requires terminal coverage to match terminal status and publish no prefix", () => {
    expect(() => normalizePaimonAccountPage({
      ...manifestPageLiteral(),
      status: "notRetained",
    }, manifestRequest, "native")).toThrow("page status and coverage");

    expect(() => normalizePaimonAccountPage({
      ...manifestPageLiteral(),
      status: "notRetained",
      coverage: {
        status: "notRetained",
        examined: 16_777_217,
        retained: 0,
        omitted: 16_777_217,
      },
    }, manifestRequest, "native")).toThrow("terminal page items");

    const unavailable = {
      ...manifestPageLiteral(),
      total: 0,
      status: "unavailable",
      reason: "The bound Manifest List could not be decoded.",
      coverage: {
        status: "unavailable",
        examined: 0,
        retained: 0,
        omitted: 0,
      },
      items: [],
    };
    expect(normalizePaimonAccountPage(unavailable, manifestRequest, "native"))
      .toMatchObject({
        status: "unavailable",
        reason: "The bound Manifest List could not be decoded.",
        coverage: { reason: "The bound Manifest List could not be decoded." },
      });
    expect(() => normalizePaimonAccountPage(
      { ...unavailable, reason: null },
      manifestRequest,
      "native",
    )).toThrow("terminal reason");
  });

  test("rejects child File Reference authority on a non-active identity", () => {
    const identityRequest: PaimonAccountPageRequest = {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    };
    const wire = browserPaimonAccountPageWire(
      mockPaimonOverview,
      identityRequest,
    ) as { items: Array<Record<string, unknown>> };
    const inactive = wire.items[1]!;
    inactive.fileReference = "paimon-file-arena7-f";
    inactive.structureAvailability = {
      status: "available",
      fileReference: "paimon-file-arena7-f",
    };
    expect(() => normalizePaimonAccountPage(wire, identityRequest, "native"))
      .toThrow("non-active identity");

    const wrongNamespace = browserPaimonAccountPageWire(
      mockPaimonOverview,
      identityRequest,
    ) as { items: Array<Record<string, unknown>> };
    wrongNamespace.items[0]!.fileReference = "../../bucket/data.parquet";
    (wrongNamespace.items[0]!.structureAvailability as Record<string, unknown>)
      .fileReference = "../../bucket/data.parquet";
    expect(() => normalizePaimonAccountPage(wrongNamespace, identityRequest, "native"))
      .toThrow("File Reference");
  });

  test("retains inactive identity metadata as not applicable rather than not implemented", () => {
    const identityRequest: PaimonAccountPageRequest = {
      kind: "dataFileIdentities",
      parent: null,
      offset: 0,
      limit: 100,
    };
    const wire = browserPaimonAccountPageWire(
      mockPaimonOverview,
      identityRequest,
    ) as { items: Array<Record<string, unknown>> };
    const inactive = wire.items.find((item) => item.membership === "inactive");
    if (!inactive) throw new Error("inactive fixture identity");
    inactive.structureAvailability = {
      status: "notApplicable",
      reason: "Inactive identities do not receive child read authority.",
    };

    const page = normalizePaimonAccountPage(wire, identityRequest, "native");
    if (page.kind !== "dataFileIdentities") throw new Error("identity page");
    expect(page.items.find((item) => item.membership === "inactive")
      ?.structureAvailability).toEqual({
        status: "notApplicable",
        reason: "Inactive identities do not receive child read authority.",
      });
  });
});
