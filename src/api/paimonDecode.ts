import type {
  CapabilityBasis,
  CapabilityReason,
  PaimonAccountCoverage,
  PaimonAccountItemEvidence,
  PaimonAccountItemLocationRequest,
  PaimonAccountPage,
  PaimonAccountPageItemsByKind,
  PaimonAccountPageKind,
  PaimonAccountPageParent,
  PaimonAccountPageRequest,
  PaimonBucketCoordinateItem,
  PaimonChangelogEntryItem,
  PaimonCompleteCoverage,
  PaimonCurrentRevisionRoot,
  PaimonCurrentRevisionSectionKey,
  PaimonCurrentRevisionSectionStatus,
  PaimonDataFileFormat,
  PaimonDataFileIdentityItem,
  PaimonDeletionVectorItem,
  PaimonEvidenceOrigin,
  PaimonEvidenceProvenance,
  PaimonIndexEntryItem,
  PaimonManifestArtifactItem,
  PaimonManifestEntryItem,
  PaimonManifestOccurrenceItem,
  PaimonMembership,
  PaimonOpaqueReference,
  PaimonPartitionItem,
  PaimonProviderInventoryOutcome,
  PaimonRetainedTextValue,
  PaimonStatisticsDisposition,
  PhysicalArtifactCapability,
  PhysicalArtifactFamily,
  PhysicalArtifactSurface,
} from "../types";

const PAGE_KINDS = [
  "manifestOccurrences",
  "manifestArtifacts",
  "manifestEntries",
  "dataFileIdentities",
  "partitions",
  "bucketCoordinates",
  "changelogEntries",
  "indexEntries",
  "deletionVectors",
] as const satisfies readonly PaimonAccountPageKind[];

const SECTION_KEYS = [
  "revisionRoots",
  "manifestLedger",
  "activeFiles",
  "layout",
  "changelog",
  "indexes",
  "deletionVectors",
  "providerInventory",
] as const satisfies readonly PaimonCurrentRevisionSectionKey[];

const CAPABILITY_BASES = [
  "pinnedDependency",
  "prisenaOwnedPinnedFormat",
  "dependencyFeatureDisabled",
  "newerUpstreamVocabulary",
] as const satisfies readonly CapabilityBasis[];

const CAPABILITY_REASONS = [
  "surfaceNotApplicable",
  "wholeTableQueryOnly",
  "productCut",
  "decoderAndFixtureMissing",
  "familyAdmissionGateNotPassed",
  "dependencyFeatureDisabled",
  "newerUpstreamVocabulary",
  "unclassifiedExtraFile",
] as const satisfies readonly CapabilityReason[];

export const PAIMON_ARTIFACT_FAMILIES = [
  "activeParquetData",
  "orcData",
  "avroData",
  "parquetChangelog",
  "orcChangelog",
  "avroChangelog",
  "indexManifestOccurrence",
  "deletionVector",
  "dynamicHash",
  "fileIndexContainer",
  "fileIndexFamilyPayload",
  "dedicatedBlob",
  "dedicatedVectorVortex",
  "unclassifiedExtraFile",
  "primaryKeyVector",
  "primaryKeyFullText",
  "sortedGlobalBtree",
  "sortedGlobalBitmap",
  "globalVectorLumina",
  "globalVectorIvf",
  "globalFullText",
  "globalMultivalue",
] as const satisfies readonly PhysicalArtifactFamily[];

export const PAIMON_ARTIFACT_SURFACES = [
  "semantic",
  "retainedStructure",
  "liveDetail",
  "physicalPreview",
  "artifactQuery",
] as const satisfies readonly PhysicalArtifactSurface[];

export const PAIMON_DEPENDENCY_REVISION =
  "403a2b2e9bfc4ea66cd7e633619f1460efd18bc8";

type PhaseOneCapabilityDisposition = Pick<
  PhysicalArtifactCapability,
  "support" | "basis" | "reason"
>;

/** The complete accepted Phase 1 build-capability contract. */
export function phaseOneCapabilityDisposition(
  family: PhysicalArtifactFamily,
  surface: PhysicalArtifactSurface,
): PhaseOneCapabilityDisposition {
  const implemented = (): PhaseOneCapabilityDisposition => ({
    support: "implemented",
    basis: "pinnedDependency",
    reason: null,
  });
  const terminal = (
    basis: CapabilityBasis,
    reason: CapabilityReason,
  ): PhaseOneCapabilityDisposition => ({ support: "notImplemented", basis, reason });

  if (family === "globalMultivalue") {
    return terminal("newerUpstreamVocabulary", "newerUpstreamVocabulary");
  }
  if (
    ["dedicatedVectorVortex", "primaryKeyFullText", "globalFullText"].includes(family)
    && surface !== "semantic"
  ) return terminal("dependencyFeatureDisabled", "dependencyFeatureDisabled");
  if (surface === "artifactQuery") {
    return [
      "primaryKeyVector",
      "sortedGlobalBtree",
      "sortedGlobalBitmap",
      "globalVectorLumina",
      "globalVectorIvf",
    ].includes(family)
      ? terminal("pinnedDependency", "productCut")
      : terminal("pinnedDependency", "wholeTableQueryOnly");
  }
  if (surface === "semantic" || family === "activeParquetData") return implemented();
  if (["orcData", "avroData", "orcChangelog", "avroChangelog"].includes(family)) {
    return terminal("prisenaOwnedPinnedFormat", "decoderAndFixtureMissing");
  }
  if (family === "parquetChangelog") {
    return terminal("pinnedDependency", "productCut");
  }
  if (family === "indexManifestOccurrence") {
    return surface === "retainedStructure"
      ? implemented()
      : terminal("pinnedDependency", "surfaceNotApplicable");
  }
  if (family === "deletionVector" || family === "dynamicHash") {
    return surface === "liveDetail"
      ? terminal("prisenaOwnedPinnedFormat", "decoderAndFixtureMissing")
      : terminal("pinnedDependency", "surfaceNotApplicable");
  }
  if (family === "fileIndexContainer") {
    return surface === "physicalPreview"
      ? terminal("pinnedDependency", "surfaceNotApplicable")
      : terminal("prisenaOwnedPinnedFormat", "decoderAndFixtureMissing");
  }
  if (family === "fileIndexFamilyPayload") {
    if (surface === "retainedStructure") return terminal("pinnedDependency", "productCut");
    if (surface === "liveDetail") {
      return terminal("pinnedDependency", "decoderAndFixtureMissing");
    }
    return terminal("pinnedDependency", "surfaceNotApplicable");
  }
  if (family === "dedicatedBlob") {
    return terminal("prisenaOwnedPinnedFormat", "decoderAndFixtureMissing");
  }
  if (family === "unclassifiedExtraFile") {
    return surface === "physicalPreview"
      ? terminal("pinnedDependency", "surfaceNotApplicable")
      : terminal("pinnedDependency", "unclassifiedExtraFile");
  }
  if (family === "primaryKeyVector") {
    if (surface === "retainedStructure") {
      return terminal("pinnedDependency", "decoderAndFixtureMissing");
    }
    return surface === "liveDetail"
      ? terminal("pinnedDependency", "productCut")
      : terminal("pinnedDependency", "surfaceNotApplicable");
  }
  if (family === "sortedGlobalBtree" || family === "sortedGlobalBitmap") {
    return surface === "physicalPreview"
      ? terminal("pinnedDependency", "surfaceNotApplicable")
      : terminal("pinnedDependency", "decoderAndFixtureMissing");
  }
  if (family === "globalVectorLumina" || family === "globalVectorIvf") {
    if (surface === "retainedStructure") {
      return terminal("pinnedDependency", "decoderAndFixtureMissing");
    }
    return surface === "liveDetail"
      ? terminal("pinnedDependency", "productCut")
      : terminal("pinnedDependency", "surfaceNotApplicable");
  }
  throw new Error(`Paimon Phase 1 capability cell is not defined for ${family}/${surface}`);
}

type ReferenceNamespace =
  | "manifest-occurrence"
  | "manifest-artifact"
  | "manifest-entry"
  | "data-file-identity"
  | "partition"
  | "bucket-coordinate"
  | "index-entry"
  | "index-manifest-artifact"
  | "deletion-vector"
  | "artifact"
  | "retained-value";

function object(value: unknown, label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`Paimon ${label} must be an object`);
  }
  return value as Record<string, unknown>;
}

function list(value: unknown, label: string): unknown[] {
  if (!Array.isArray(value)) throw new Error(`Paimon ${label} must be an array`);
  return value;
}

function string(value: unknown, label: string): string {
  if (typeof value !== "string" || value.length === 0) {
    throw new Error(`Paimon ${label} must be a non-empty string`);
  }
  return value;
}

function optionalString(value: unknown, label: string): string | undefined {
  return value === null || value === undefined ? undefined : string(value, label);
}

function boolean(value: unknown, label: string): boolean {
  if (typeof value !== "boolean") throw new Error(`Paimon ${label} must be boolean`);
  return value;
}

function unsignedInteger(value: unknown, label: string): number {
  if (!Number.isSafeInteger(value) || (value as number) < 0) {
    throw new Error(`Paimon ${label} must be a non-negative safe integer`);
  }
  return value as number;
}

function signedInteger(value: unknown, label: string): number {
  if (!Number.isSafeInteger(value)) {
    throw new Error(`Paimon ${label} must be a safe integer`);
  }
  return value as number;
}

function decimal(value: unknown, label: string, nullable = false): string | null {
  if (nullable && (value === null || value === undefined)) return null;
  const result = string(value, label);
  if (!/^(0|[1-9][0-9]*)$/.test(result)) {
    throw new Error(`Paimon ${label} must be a canonical decimal string`);
  }
  return result;
}

function enumValue<T extends string>(
  value: unknown,
  values: readonly T[],
  label: string,
): T {
  if (typeof value !== "string" || !values.includes(value as T)) {
    throw new Error(`Paimon ${label} is unsupported`);
  }
  return value as T;
}

export function normalizePaimonReference<Namespace extends ReferenceNamespace>(
  value: unknown,
  namespace: Namespace,
): PaimonOpaqueReference<Namespace> {
  const reference = string(value, `${namespace} reference`);
  const escaped = namespace.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const grammar = new RegExp(
    `^paimon-${escaped}-[A-Za-z0-9][A-Za-z0-9._-]*-[0-9a-f]+$`,
  );
  if (!grammar.test(reference)) {
    throw new Error(`Paimon ${namespace} reference has the wrong namespace or grammar`);
  }
  return reference as PaimonOpaqueReference<Namespace>;
}

function normalizeProvenance(value: unknown): PaimonEvidenceProvenance {
  const raw = object(value, "provenance");
  return {
    class: enumValue(raw.kind, [
      "sourceArtifact",
      "decoderNative",
      "accountDerived",
      "providerDerived",
      "observedRead",
    ] as const, "provenance class"),
    producer: string(raw.producer, "provenance producer"),
    producerVersion: string(raw.version, "provenance version"),
    supportingReferences: [],
  };
}

function normalizeCoverage(
  value: unknown,
  terminalReason?: string | null,
): PaimonAccountCoverage {
  const raw = object(value, "coverage");
  if (raw.status === "complete") {
    const examined = unsignedInteger(raw.examined, "coverage examined");
    const retained = unsignedInteger(raw.retained, "coverage retained");
    const omitted = unsignedInteger(raw.omitted, "coverage omitted");
    const limit = raw.limit === undefined || raw.limit === null
      ? null
      : unsignedInteger(raw.limit, "coverage limit");
    if (omitted !== 0 || retained !== examined || (limit !== null && retained > limit)) {
      throw new Error("Paimon complete coverage has impossible counts");
    }
    return { status: "complete", examined, retained, omitted: 0, limit };
  }
  if (raw.status === "notRetained") {
    const examined = unsignedInteger(
      raw.examined ?? raw.attempted,
      "coverage examined",
    );
    const retained = unsignedInteger(raw.retained ?? 0, "coverage retained");
    const omitted = unsignedInteger(raw.omitted ?? examined, "coverage omitted");
    if (retained !== 0 || omitted !== examined) {
      throw new Error("Paimon notRetained coverage has impossible counts");
    }
    return {
      status: "notRetained",
      policyVersion: raw.policyVersion === undefined || raw.policyVersion === null
        ? null
        : string(raw.policyVersion, "coverage policyVersion"),
      phase: raw.phase === undefined || raw.phase === null
        ? null
        : string(raw.phase, "coverage phase"),
      axis: raw.axis === undefined || raw.axis === null
        ? null
        : string(raw.axis, "coverage axis"),
      attempted: examined,
      limit: raw.limit === undefined || raw.limit === null
        ? null
        : unsignedInteger(raw.limit, "coverage limit"),
      unit: raw.unit === undefined || raw.unit === null
        ? null
        : string(raw.unit, "coverage unit"),
    };
  }
  if (raw.status === "unavailable" || raw.status === "conflict") {
    return {
      status: raw.status,
      code: raw.code === undefined || raw.code === null
        ? null
        : string(raw.code, "coverage code"),
      reason: raw.reason === undefined || raw.reason === null
        ? terminalReason ?? null
        : string(raw.reason, "coverage reason"),
    };
  }
  throw new Error("Paimon coverage status is unsupported");
}

function normalizeSection(value: unknown): PaimonCurrentRevisionSectionStatus {
  const raw = object(value, "Current Revision section");
  const provenance = normalizeProvenance(raw.provenance);
  const reason = raw.reason === undefined || raw.reason === null
    ? null
    : string(raw.reason, "section reason");
  const coverageValue = raw.status === "notRetained"
    ? (() => {
        const capacity = object(raw.capacity, "section capacity");
        const phase = enumValue(
          capacity.phase,
          ["currentRevision"] as const,
          "section capacity phase",
        );
        const axis = enumValue(capacity.axis, [
          "currentRevisionRetainedBytes",
          "dataFileIdentityReferences",
          "partitionIdentities",
          "bucketCoordinates",
          "indexEntryOccurrences",
          "deletionVectorDeclarations",
          "artifactReferences",
        ] as const, "section capacity axis");
        const unit = enumValue(
          capacity.unit,
          ["bytes", "items"] as const,
          "section capacity unit",
        );
        const attempted = unsignedInteger(
          capacity.attempted,
          "section capacity attempted",
        );
        const limit = unsignedInteger(capacity.limit, "section capacity limit");
        if (attempted <= limit) {
          throw new Error("Paimon section capacity attempted must exceed its limit");
        }
        return {
          ...object(raw.coverage, "section coverage"),
          policyVersion: string(
            capacity.policyVersion,
            "section capacity policyVersion",
          ),
          phase,
          axis,
          attempted,
          limit,
          unit,
        };
      })()
    : raw.coverage;
  const coverage = normalizeCoverage(coverageValue, reason);
  const total = unsignedInteger(raw.total, "section total");
  if (raw.status === "available") {
    if (coverage.status !== "complete") {
      throw new Error("Paimon available section requires complete coverage");
    }
    if (total !== coverage.retained) {
      throw new Error("Paimon available section total disagrees with coverage");
    }
    return { status: "available", total, coverage, provenance };
  }
  if (
    (raw.status === "notRetained"
      || raw.status === "unavailable"
      || raw.status === "conflict")
    && raw.status === coverage.status
  ) {
    if (raw.status === "notRetained" && total !== 0) {
      throw new Error("Paimon notRetained section total must be zero");
    }
    return { status: raw.status, coverage, provenance } as PaimonCurrentRevisionSectionStatus;
  }
  throw new Error("Paimon section status and coverage disagree");
}

function normalizeCapability(value: unknown): PhysicalArtifactCapability {
  const raw = object(value, "capability");
  const family = enumValue(raw.family, PAIMON_ARTIFACT_FAMILIES, "capability family");
  const surface = enumValue(raw.surface, PAIMON_ARTIFACT_SURFACES, "capability surface");
  const support = enumValue(
    raw.support,
    ["implemented", "notImplemented"] as const,
    "capability support",
  );
  const reason = raw.reason === null
    ? null
    : enumValue(raw.reason, CAPABILITY_REASONS, "capability reason");
  if (support === "implemented" && reason !== null) {
    throw new Error("Paimon implemented capability cannot carry a reason");
  }
  if (support === "notImplemented" && reason === null) {
    throw new Error("Paimon notImplemented capability requires a reason");
  }
  const basis = enumValue(raw.basis, CAPABILITY_BASES, "capability basis");
  if (
    (basis === "dependencyFeatureDisabled" && reason !== "dependencyFeatureDisabled")
    || (basis === "newerUpstreamVocabulary" && reason !== "newerUpstreamVocabulary")
    || (support === "implemented"
      && (basis === "dependencyFeatureDisabled" || basis === "newerUpstreamVocabulary"))
  ) {
    throw new Error("Paimon capability basis and reason disagree");
  }
  const dependencyRevision = string(
    raw.dependencyRevision,
    "capability dependencyRevision",
  );
  const expected = phaseOneCapabilityDisposition(family, surface);
  if (
    support !== expected.support
    || basis !== expected.basis
    || reason !== expected.reason
    || dependencyRevision !== PAIMON_DEPENDENCY_REVISION
  ) {
    throw new Error("Paimon Phase 1 capability cell has the wrong disposition or dependency pin");
  }
  return {
    family,
    surface,
    support,
    basis,
    reason,
    dependencyRevision,
  };
}

function normalizeProviderInventory(value: unknown): PaimonProviderInventoryOutcome {
  const raw = object(value, "provider inventory");
  if (raw.status === "agrees") {
    const coverage = normalizeCoverage(raw.coverage);
    if (coverage.status !== "complete") {
      throw new Error("Paimon agreeing provider inventory requires complete coverage");
    }
    const manifestIdentities = unsignedInteger(
      raw.manifestIdentities,
      "provider manifestIdentities",
    );
    const providerIdentities = unsignedInteger(
      raw.providerIdentities,
      "provider providerIdentities",
    );
    if (manifestIdentities !== providerIdentities) {
      throw new Error("Paimon agreeing provider inventory has unequal identities");
    }
    return { status: "agrees", manifestIdentities, providerIdentities, coverage };
  }
  if (raw.status === "disagrees") {
    const coverage = normalizeCoverage(raw.coverage);
    if (coverage.status !== "conflict") {
      throw new Error("Paimon disagreeing provider inventory requires conflict coverage");
    }
    const manifestIdentities = unsignedInteger(
      raw.manifestIdentities,
      "provider manifestIdentities",
    );
    const providerIdentities = unsignedInteger(
      raw.providerIdentities,
      "provider providerIdentities",
    );
    const manifestOnlyIdentities = unsignedInteger(
      raw.manifestOnlyIdentities,
      "provider manifest-only identities",
    );
    const providerOnlyIdentities = unsignedInteger(
      raw.providerOnlyIdentities,
      "provider-only identities",
    );
    const coverageRaw = object(raw.coverage, "provider disagreement coverage");
    if (
      manifestOnlyIdentities > manifestIdentities
      || providerOnlyIdentities > providerIdentities
      || unsignedInteger(coverageRaw.retained, "provider disagreement retained") !== 0
      || unsignedInteger(coverageRaw.omitted, "provider disagreement omitted")
        !== manifestOnlyIdentities + providerOnlyIdentities
    ) {
      throw new Error("Paimon provider disagreement counts are inconsistent");
    }
    return {
      status: "disagrees",
      manifestIdentities,
      providerIdentities,
      manifestOnlyIdentities,
      providerOnlyIdentities,
      coverage,
    };
  }
  if (raw.status === "unavailable") {
    const reason = string(raw.reason, "provider inventory reason");
    const coverage = normalizeCoverage(raw.coverage, reason);
    if (coverage.status !== "unavailable") {
      throw new Error("Paimon unavailable provider inventory requires unavailable coverage");
    }
    return { status: "unavailable", reason, coverage };
  }
  throw new Error("Paimon provider inventory status is unsupported");
}

function normalizeRetainedTextValue(
  value: unknown,
  expectedKind: PaimonRetainedTextValue["kind"],
): PaimonRetainedTextValue {
  const raw = object(value, `${expectedKind} retained value`);
  if (raw.kind !== expectedKind) {
    throw new Error(`Paimon retained value kind does not match ${expectedKind}`);
  }
  const retainedValueReference = normalizePaimonReference(
    raw.retainedValueReference,
    "retained-value",
  );
  const totalBytes = unsignedInteger(raw.totalBytes, `${expectedKind} totalBytes`);
  if (typeof raw.previewUtf8 !== "string") {
    throw new Error(`Paimon ${expectedKind} previewUtf8 must be a string`);
  }
  const previewTruncated = boolean(
    raw.previewTruncated,
    `${expectedKind} previewTruncated`,
  );
  const previewBytes = new TextEncoder().encode(raw.previewUtf8).byteLength;
  if (
    previewBytes > totalBytes
    || (previewTruncated && previewBytes >= totalBytes)
    || (!previewTruncated && previewBytes !== totalBytes)
  ) {
    throw new Error(`Paimon ${expectedKind} preview length is inconsistent`);
  }
  return {
    retainedValueReference,
    kind: expectedKind,
    totalBytes,
    previewUtf8: raw.previewUtf8,
    previewTruncated,
  };
}

export function normalizePaimonCurrentRevisionRoot(
  value: unknown,
  origin: PaimonEvidenceOrigin,
): PaimonCurrentRevisionRoot {
  const raw = object(value, "Current Revision root");
  if (raw.accountSchemaVersion !== 2) {
    throw new Error("Paimon Current Revision account schema version is unsupported");
  }
  if (origin === "native") {
    const nativeOrigin = object(raw.origin, "Current Revision origin");
    if (nativeOrigin.kind !== "native") {
      throw new Error("Paimon Current Revision native origin is unsupported");
    }
  }
  const target = object(raw.targetRevision, "targetRevision");
  const rawSections = object(raw.sections, "Current Revision sections");
  const sections = {} as Record<
    PaimonCurrentRevisionSectionKey,
    PaimonCurrentRevisionSectionStatus
  >;
  for (const key of SECTION_KEYS) sections[key] = normalizeSection(rawSections[key]);
  const rawLayoutPopulations = object(
    raw.layoutPopulations,
    "Current Revision layoutPopulations",
  );
  const partitionIdentities = rawLayoutPopulations.partitionIdentities === null
    ? null
    : unsignedInteger(
        rawLayoutPopulations.partitionIdentities,
        "Current Revision partitionIdentities",
      );
  const bucketCoordinates = rawLayoutPopulations.bucketCoordinates === null
    ? null
    : unsignedInteger(
        rawLayoutPopulations.bucketCoordinates,
        "Current Revision bucketCoordinates",
      );
  if (sections.layout.status === "available") {
    if (
      partitionIdentities === null
      || bucketCoordinates === null
      || sections.layout.total !== bucketCoordinates
    ) {
      throw new Error("Paimon available Layout populations are inconsistent");
    }
  } else if (partitionIdentities !== null || bucketCoordinates !== null) {
    throw new Error("Paimon terminal Layout cannot report complete populations");
  }
  const capabilities = list(raw.capabilities, "capabilities").map(normalizeCapability);
  const expectedCapabilityCount = PAIMON_ARTIFACT_FAMILIES.length
    * PAIMON_ARTIFACT_SURFACES.length;
  const capabilityKeys = new Set(
    capabilities.map((item) => `${item.family}:${item.surface}`),
  );
  if (
    capabilities.length !== expectedCapabilityCount
    || capabilityKeys.size !== expectedCapabilityCount
    || PAIMON_ARTIFACT_FAMILIES.some((family) => (
      PAIMON_ARTIFACT_SURFACES.some((surface) => !capabilityKeys.has(`${family}:${surface}`))
    ))
  ) {
    throw new Error("Paimon capability matrix is not exhaustive and unique");
  }
  return {
    accountSchemaVersion: 2,
    policyVersion: string(raw.policyVersion, "Current Revision policyVersion"),
    origin,
    targetRevision: {
      branch: string(target.branch, "targetRevision branch"),
      snapshotId: decimal(target.snapshotId, "targetRevision snapshotId", true),
      schemaId: decimal(target.schemaId, "targetRevision schemaId") as string,
      sourceRevision: string(
        target.sourceRevision ?? target.label,
        "targetRevision sourceRevision",
      ),
      snapshotValue: target.snapshotValue === undefined || target.snapshotValue === null
        ? null
        : normalizeRetainedTextValue(target.snapshotValue, "snapshotJson"),
      schemaValue: normalizeRetainedTextValue(target.schemaValue, "schemaJson"),
    },
    sections,
    layoutPopulations: { partitionIdentities, bucketCoordinates },
    providerInventory: normalizeProviderInventory(raw.providerInventory),
    capabilities,
    causalLimits: list(raw.causalLimits, "causalLimits").map(normalizeCausalLimit),
  };
}

function normalizeCausalLimit(value: unknown) {
  return enumValue(value, [
    "currentMeansBoundRevision",
    "physicalRecordsAreNotLogicalRows",
    "indexPresenceIsNotIndexUse",
    "noExactCompactionLineage",
    "providerInventoryIsNotQueryExecution",
  ] as const, "causal limit");
}

/**
 * The collection a parent may be asked for, and the window length any windowed
 * request may read in.
 *
 * Shared by the page request and the location request because the two ask the
 * same collection the same way; only what they address inside it differs.
 */
function validatePaimonAccountWindow(
  kind: PaimonAccountPageKind,
  rawParent: PaimonAccountPageParent,
  limit: unknown,
): void {
  enumValue(kind, PAGE_KINDS, "page request kind");
  const parent = normalizePageParent(rawParent);
  const allowedParent = kind === "manifestArtifacts"
    ? parent === null
    : kind === "manifestEntries"
      ? parent === null || parent.kind === "manifestArtifact"
      : kind === "bucketCoordinates"
        ? parent === null || parent.kind === "partition"
        : kind === "dataFileIdentities"
          ? parent === null || parent.kind === "bucketCoordinate"
        : kind === "deletionVectors"
          ? parent === null || parent.kind === "indexEntry"
          : parent === null;
  if (!allowedParent) {
    throw new Error("Paimon page request parent is invalid for its collection kind");
  }
  const requested = unsignedInteger(limit, "requested page limit");
  if (requested < 1 || requested > 500) {
    throw new Error("Paimon requested page limit must be between 1 and 500");
  }
}

export function validatePaimonAccountPageRequest(
  request: PaimonAccountPageRequest,
): PaimonAccountPageRequest {
  validatePaimonAccountWindow(request.kind, request.parent, request.limit);
  unsignedInteger(request.offset, "requested page offset");
  return request;
}

/**
 * The reference namespace each collection's own items are addressed by.
 *
 * A location request carries the item's own primary reference, so a request
 * naming a parent's or a retained value's namespace is refused here rather
 * than crossing to the native command to be refused there. A changelog entry
 * is addressed by the Manifest entry it was read from, which is its own
 * primary reference and not a parent relation.
 */
const PAGE_ITEM_NAMESPACES = {
  manifestOccurrences: "manifest-occurrence",
  manifestArtifacts: "manifest-artifact",
  manifestEntries: "manifest-entry",
  dataFileIdentities: "data-file-identity",
  partitions: "partition",
  bucketCoordinates: "bucket-coordinate",
  changelogEntries: "manifest-entry",
  indexEntries: "index-entry",
  deletionVectors: "deletion-vector",
} as const satisfies Record<PaimonAccountPageKind, ReferenceNamespace>;

export function validatePaimonAccountItemLocationRequest(
  request: PaimonAccountItemLocationRequest,
): PaimonAccountItemLocationRequest {
  validatePaimonAccountWindow(request.kind, request.parent, request.limit);
  normalizePaimonReference(request.reference, PAGE_ITEM_NAMESPACES[request.kind]);
  return request;
}

/**
 * One located window, decoded exactly as a paged one.
 *
 * The offset is the only thing the caller did not choose, so it is the only
 * check the paged decoder's echo rule is traded for: a located window starts
 * on a multiple of its own length, lies inside the collection, and holds at
 * least one item — the target. Everything else, including the status/coverage
 * agreement and the item shapes, is the page decoder's own.
 */
export function normalizePaimonLocatedAccountPage(
  value: unknown,
  expectedRequest: PaimonAccountItemLocationRequest,
  origin: PaimonEvidenceOrigin,
): PaimonAccountPage {
  validatePaimonAccountItemLocationRequest(expectedRequest);
  const raw = object(value, "located Account page");
  const offset = unsignedInteger(raw.offset, "located page offset");
  const page = normalizePaimonAccountPage(
    raw,
    {
      kind: expectedRequest.kind,
      parent: expectedRequest.parent,
      offset,
      limit: expectedRequest.limit,
    },
    origin,
  );
  if (page.status !== "available") return page;
  if (page.offset % page.limit !== 0 || page.offset >= page.total || page.items.length === 0) {
    throw new Error("Paimon located page is not an aligned window of its collection");
  }
  return page;
}

function normalizePageParent(value: unknown): PaimonAccountPageParent {
  if (value === null || value === undefined) return null;
  const raw = object(value, "page parent");
  if (raw.kind === "manifestArtifact") {
    return {
      kind: "manifestArtifact",
      manifestArtifactReference: normalizePaimonReference(
        raw.manifestArtifactReference,
        "manifest-artifact",
      ),
    };
  }
  if (raw.kind === "partition") {
    return {
      kind: "partition",
      partitionReference: normalizePaimonReference(
        raw.partitionReference,
        "partition",
      ),
    };
  }
  if (raw.kind === "bucketCoordinate") {
    return {
      kind: "bucketCoordinate",
      bucketCoordinateReference: normalizePaimonReference(
        raw.bucketCoordinateReference,
        "bucket-coordinate",
      ),
    };
  }
  if (raw.kind === "indexEntry") {
    return {
      kind: "indexEntry",
      indexEntryReference: normalizePaimonReference(
        raw.indexEntryReference,
        "index-entry",
      ),
    };
  }
  throw new Error("Paimon page parent kind is unsupported");
}

function sameParent(left: PaimonAccountPageParent, right: PaimonAccountPageParent) {
  return JSON.stringify(left) === JSON.stringify(right);
}

function normalizeItemEvidence(raw: Record<string, unknown>): PaimonAccountItemEvidence {
  const retainedValueReference = raw.retainedValueReference === ""
    || raw.retainedValueReference === undefined
    || raw.retainedValueReference === null
    ? undefined
    : normalizePaimonReference(raw.retainedValueReference, "retained-value");
  const retainedValuePreview = optionalString(
    raw.retainedValuePreview,
    "retainedValuePreview",
  );
  const retainedValueBytes = raw.retainedValueBytes === null
    || raw.retainedValueBytes === undefined
    ? undefined
    : unsignedInteger(raw.retainedValueBytes, "retainedValueBytes");
  const retainedValueTruncated = raw.retainedValueTruncated === null
    || raw.retainedValueTruncated === undefined
    ? undefined
    : boolean(raw.retainedValueTruncated, "retainedValueTruncated");
  return {
    provenance: normalizeProvenance(raw.provenance),
    ...(retainedValueReference === undefined ? {} : { retainedValueReference }),
    ...(retainedValuePreview === undefined ? {} : { retainedValuePreview }),
    ...(retainedValueBytes === undefined ? {} : { retainedValueBytes }),
    ...(retainedValueTruncated === undefined ? {} : { retainedValueTruncated }),
  };
}

function nullableReference<Namespace extends ReferenceNamespace>(
  value: unknown,
  namespace: Namespace,
): PaimonOpaqueReference<Namespace> | null {
  return value === null || value === undefined
    ? null
    : normalizePaimonReference(value, namespace);
}

function normalizeFileReference(value: unknown): string {
  const reference = string(value, "File Reference");
  if (!/^paimon-file-[A-Za-z0-9][A-Za-z0-9._-]*-[0-9a-f]+$/.test(reference)) {
    throw new Error("Paimon File Reference has the wrong namespace or grammar");
  }
  return reference;
}

function nullableUnsignedInteger(value: unknown, label: string): number | null {
  return value === null ? null : unsignedInteger(value, label);
}

function fileFormat(value: unknown): PaimonDataFileFormat {
  return enumValue(value, ["parquet", "orc", "avro", "unknown"] as const, "file format");
}

function requireItemKind(raw: Record<string, unknown>, expected: string): void {
  if (raw.itemKind !== expected) {
    throw new Error(`Paimon Account itemKind does not match ${expected}`);
  }
}

function membership(value: unknown): PaimonMembership {
  return enumValue(value, ["active", "inactive", "conflict"] as const, "membership");
}

function normalizeManifestOccurrence(value: unknown): PaimonManifestOccurrenceItem {
  const raw = object(value, "Manifest occurrence item");
  requireItemKind(raw, "manifestOccurrence");
  return {
    ...normalizeItemEvidence(raw),
    manifestOccurrenceReference: normalizePaimonReference(
      raw.manifestOccurrenceReference,
      "manifest-occurrence",
    ),
    manifestArtifactReference: normalizePaimonReference(
      raw.manifestArtifactReference,
      "manifest-artifact",
    ),
    role: enumValue(raw.role, ["base", "delta", "changelog"] as const, "Manifest role"),
    declaringManifestList: string(
      raw.declaringManifestList,
      "declaring Manifest List",
    ),
    sourceOrdinal: unsignedInteger(raw.sourceListOrdinal, "Manifest sourceListOrdinal"),
    manifestFileName: string(raw.fileName, "Manifest fileName"),
    declaredFileSize: raw.declaredFileSize === undefined || raw.declaredFileSize === null
      ? null
      : decimal(raw.declaredFileSize, "Manifest declaredFileSize") as string,
    observedFileSize: String(unsignedInteger(
      raw.observedFileSize,
      "Manifest observedFileSize",
    )),
    entryCount: unsignedInteger(raw.entryCount, "Manifest entryCount"),
    addedFiles: nullableUnsignedInteger(raw.addedFiles ?? null, "Manifest addedFiles"),
    deletedFiles: nullableUnsignedInteger(raw.deletedFiles ?? null, "Manifest deletedFiles"),
  };
}

function normalizeManifestArtifact(value: unknown): PaimonManifestArtifactItem {
  const raw = object(value, "Manifest artifact item");
  requireItemKind(raw, "manifestArtifact");
  return {
    ...normalizeItemEvidence(raw),
    manifestArtifactReference: normalizePaimonReference(
      raw.manifestArtifactReference,
      "manifest-artifact",
    ),
    manifestFileName: string(raw.fileName, "Manifest artifact fileName"),
    occurrenceCount: unsignedInteger(raw.occurrenceCount, "Manifest occurrenceCount"),
    entryCount: unsignedInteger(raw.entryCount, "Manifest entryCount"),
    observedBytes: String(unsignedInteger(
      raw.observedFileSize,
      "Manifest artifact observedFileSize",
    )),
  };
}

function normalizeManifestEntry(value: unknown): PaimonManifestEntryItem {
  const raw = object(value, "Manifest entry item");
  requireItemKind(raw, "manifestEntry");
  return {
    ...normalizeItemEvidence(raw),
    manifestEntryReference: normalizePaimonReference(
      raw.manifestEntryReference,
      "manifest-entry",
    ),
    manifestArtifactReference: normalizePaimonReference(
      raw.manifestArtifactReference,
      "manifest-artifact",
    ),
    sourceOrdinal: unsignedInteger(raw.sourceOrdinal, "Manifest entry sourceOrdinal"),
    role: enumValue(raw.role, ["base", "delta", "changelog"] as const, "Manifest role"),
    changeKind: enumValue(
      raw.kind,
      ["add", "delete", "unknown"] as const,
      "Manifest entry changeKind",
    ),
    dataFileIdentityReference: nullableReference(
      raw.dataFileIdentityReference,
      "data-file-identity",
    ),
    membership: raw.membership === null || raw.membership === undefined
      ? null
      : membership(raw.membership),
    fileName: string(raw.fileName, "Manifest entry fileName"),
    fileFormat: fileFormat(raw.fileFormat),
  };
}

function normalizeStructureAvailability(
  value: unknown,
): PaimonDataFileIdentityItem["structureAvailability"] {
  const raw = object(value, "structure availability");
  if (raw.status === "available") return { status: "available" };
  if (raw.status === "unavailable" || raw.status === "rejected") {
    return { status: raw.status, reason: string(raw.reason, "structure reason") };
  }
  if (raw.status === "notImplemented") {
    return {
      status: "notImplemented",
      basis: "prisenaOwnedPinnedFormat",
      reason: string(raw.reason, "structure reason"),
    };
  }
  if (raw.status === "notApplicable") {
    return {
      status: "notApplicable",
      reason: string(raw.reason, "structure reason"),
    };
  }
  throw new Error("Paimon structure availability is unsupported");
}

function normalizeStatistics(
  value: unknown,
  expectedWriteSchemaId: string | null,
): PaimonStatisticsDisposition {
  const raw = object(value, "statistics disposition");
  const provenance = normalizeProvenance(raw.provenance);
  if (raw.status === "conflict") {
    if (expectedWriteSchemaId !== null) {
      throw new Error("Paimon conflicting statistics cannot select one write Schema");
    }
    return {
      status: "conflict",
      reason: enumValue(
        raw.reason,
        ["conflictingIdentityMetadata"] as const,
        "statistics reason",
      ),
      provenance,
    };
  }
  const writeSchemaId = decimal(raw.writeSchemaId, "statistics writeSchemaId") as string;
  if (expectedWriteSchemaId === null || writeSchemaId !== expectedWriteSchemaId) {
    throw new Error("Paimon statistics write Schema disagrees with its Data File Identity");
  }
  const rawRetainedValueReference = normalizePaimonReference(
    raw.rawRetainedValueReference,
    "retained-value",
  );
  const typedFields = (raw.status === "available" || raw.status === "unknown")
    ? list(raw.typedFields, "typed statistic fields").map((value) => {
        const field = object(value, "typed statistic field");
        const display = (candidate: unknown, label: string): string | null => {
          if (candidate === null || candidate === undefined) return null;
          if (typeof candidate !== "string") {
            throw new Error(`Paimon ${label} must be text or null`);
          }
          return candidate;
        };
        return {
          fieldId: signedInteger(field.fieldId, "statistics fieldId"),
          fieldName: string(field.fieldName, "statistics fieldName"),
          fieldType: string(field.fieldType, "statistics fieldType"),
          minValue: display(field.minValue, "statistics minValue"),
          maxValue: display(field.maxValue, "statistics maxValue"),
          nullCount: decimal(field.nullCount, "statistics nullCount", true),
        };
      })
    : [];
  if (raw.status === "available") {
    const typedFieldCount = unsignedInteger(
      raw.typedFieldCount,
      "statistics typedFieldCount",
    );
    if (typedFieldCount !== typedFields.length) {
      throw new Error("Paimon typed statistic count disagrees with its fields");
    }
    return {
      status: "available",
      writeSchemaId,
      rawRetainedValueReference,
      typedFieldCount,
      typedFields,
      provenance,
    };
  }
  if (raw.status === "absent") {
    return { status: "absent", writeSchemaId, rawRetainedValueReference, provenance };
  }
  if (raw.status === "unknown") {
    const decodedFieldCount = unsignedInteger(
      raw.decodedFieldCount,
      "statistics decodedFieldCount",
    );
    if (decodedFieldCount !== typedFields.length) {
      throw new Error("Paimon decoded statistic count disagrees with its fields");
    }
    return {
      status: "unknown",
      writeSchemaId,
      rawRetainedValueReference,
      decodedFieldCount,
      typedFields,
      reason: enumValue(
        raw.reason,
        ["typedBoundsIncomplete"] as const,
        "statistics reason",
      ),
      provenance,
    };
  }
  if (raw.status === "unavailable") {
    return {
      status: "unavailable",
      writeSchemaId,
      rawRetainedValueReference,
      reason: enumValue(
        raw.reason,
        ["writeSchemaNotRetained"] as const,
        "statistics reason",
      ),
      provenance,
    };
  }
  throw new Error("Paimon statistics status is unsupported");
}

function normalizeDataFileIdentity(value: unknown): PaimonDataFileIdentityItem {
  const raw = object(value, "Data File Identity item");
  requireItemKind(raw, "dataFileIdentity");
  const membershipOutcome = membership(raw.membership);
  const fileReference = raw.fileReference === null || raw.fileReference === undefined
    ? null
    : normalizeFileReference(raw.fileReference);
  const structureRaw = object(raw.structureAvailability, "structure availability");
  const structureAvailability = normalizeStructureAvailability(structureRaw);
  const metadataStatus = enumValue(
    raw.metadataStatus,
    ["available", "conflict"] as const,
    "Data File Identity metadata status",
  );
  const writeSchemaId = decimal(
    raw.writeSchemaId,
    "Data File Identity writeSchemaId",
    true,
  );
  if (membershipOutcome !== "active" && fileReference !== null) {
    throw new Error("Paimon non-active identity cannot carry a File Reference");
  }
  if (
    (structureAvailability.status === "notApplicable"
      && membershipOutcome !== "inactive")
    || (membershipOutcome === "inactive"
      && structureAvailability.status !== "notApplicable")
  ) {
    throw new Error("Paimon inactive identity requires not-applicable structure");
  }
  if (structureRaw.status === "available" || structureRaw.status === "unavailable") {
    const structureReference = normalizeFileReference(
      structureRaw.fileReference,
    );
    if (fileReference === null || structureReference !== fileReference) {
      throw new Error("Paimon structure and identity File References disagree");
    }
  } else if (fileReference !== null) {
    throw new Error("Paimon terminal structure cannot carry a File Reference");
  }
  const manifestEntryReferences = list(
    raw.manifestEntryReferences,
    "Manifest entry references",
  ).map((item) => normalizePaimonReference(item, "manifest-entry"));
  if (
    manifestEntryReferences.length === 0
    || new Set(manifestEntryReferences).size !== manifestEntryReferences.length
  ) {
    throw new Error("Paimon identity requires unique Source Reveal references");
  }
  const manifestEntryKinds = list(raw.manifestEntryKinds, "Manifest entry kinds").map((value) =>
    enumValue(value, ["add", "delete", "unknown"] as const, "Manifest entry kind"));
  if (manifestEntryKinds.length === 0 || manifestEntryKinds.length > 3
    || new Set(manifestEntryKinds).size !== manifestEntryKinds.length
    || manifestEntryKinds.length > manifestEntryReferences.length) {
    throw new Error("Paimon identity requires distinct retained Manifest entry kinds");
  }
  const fileBytes = decimal(raw.fileSize, "Data File Identity fileSize", true);
  const physicalRecords = decimal(
    raw.physicalRecords,
    "Data File Identity physicalRecords",
    true,
  );
  const minSequenceNumber = decimal(
    raw.minSequenceNumber,
    "Data File Identity minSequenceNumber",
    true,
  );
  const maxSequenceNumber = decimal(
    raw.maxSequenceNumber,
    "Data File Identity maxSequenceNumber",
    true,
  );
  if (
    (metadataStatus === "conflict"
      && (membershipOutcome !== "conflict"
        || fileBytes !== null
        || physicalRecords !== null
        || writeSchemaId !== null
        || minSequenceNumber !== null
        || maxSequenceNumber !== null))
    || (metadataStatus === "available"
      && (fileBytes === null
        || physicalRecords === null
        || writeSchemaId === null
        || minSequenceNumber === null
        || maxSequenceNumber === null))
  ) {
    throw new Error("Paimon identity metadata status disagrees with its values");
  }
  const item: PaimonDataFileIdentityItem = {
    ...normalizeItemEvidence(raw),
    dataFileIdentityReference: normalizePaimonReference(
      raw.dataFileIdentityReference,
      "data-file-identity",
    ),
    manifestEntryReferences,
    manifestEntryKinds,
    membership: membershipOutcome,
    metadataStatus,
    fileName: string(raw.fileName, "Data File Identity fileName"),
    fileFormat: fileFormat(raw.fileFormat),
    fileReference,
    partitionReference: nullableReference(raw.partitionReference, "partition"),
    bucketCoordinateReference: nullableReference(
      raw.bucketCoordinateReference,
      "bucket-coordinate",
    ),
    level: signedInteger(raw.level, "Data File Identity level"),
    fileBytes,
    physicalRecords,
    declaredDeleteRecords: decimal(
      raw.deleteRecords,
      "Data File Identity declaredDeleteRecords",
      true,
    ),
    minSequenceNumber,
    maxSequenceNumber,
    writeSchemaId,
    statistics: normalizeStatistics(raw.statistics, writeSchemaId),
    providerReadability: enumValue(
      raw.providerReadability,
      ["readable", "notApplicable", "unavailable"] as const,
      "provider readability",
    ),
    membershipProvenance: normalizeProvenance(raw.membershipProvenance),
    fileMetadataProvenance: normalizeProvenance(raw.fileMetadataProvenance),
    providerReadabilityProvenance: normalizeProvenance(
      raw.providerReadabilityProvenance,
    ),
    structureProvenance: normalizeProvenance(raw.structureProvenance),
    structureAvailability,
  };
  return item;
}

function normalizePartition(value: unknown): PaimonPartitionItem {
  const raw = object(value, "Partition item");
  requireItemKind(raw, "partition");
  const rawBinaryRow = object(raw.rawBinaryRow, "raw BinaryRow");
  const typed = object(raw.typedValues, "typed partition values");
  const typedValues: PaimonPartitionItem["typedValues"] = typed.status === "available"
    ? {
        status: "available",
        values: list(typed.values, "typed partition values").map((item) => {
          const field = object(item, "typed partition value");
          if (typeof field.value !== "string") {
            throw new Error("Paimon typed partition value must be a string");
          }
          const isNull = boolean(field.isNull, "typed partition isNull");
          if (isNull && field.value !== "") {
            throw new Error("Paimon null partition value must use an empty display value");
          }
          return {
            fieldId: signedInteger(field.fieldId, "partition fieldId"),
            fieldName: string(field.fieldName, "partition fieldName"),
            fieldType: string(field.fieldType, "partition fieldType"),
            value: field.value,
            isNull,
          };
        }),
      }
    : typed.status === "unavailable"
      ? { status: "unavailable", reason: string(typed.reason, "typed partition reason") }
      : (() => {
          throw new Error("Paimon typed partition availability is unsupported");
        })();
  return {
    ...normalizeItemEvidence(raw),
    partitionReference: normalizePaimonReference(raw.partitionReference, "partition"),
    rawBinaryRowHex: typeof rawBinaryRow.previewHex === "string"
      ? rawBinaryRow.previewHex
      : (() => {
          throw new Error("Paimon rawBinaryRowHex must be a string");
        })(),
    typedValues,
    activeFiles: unsignedInteger(raw.activeFiles, "partition activeFiles"),
    fileBytes: decimal(raw.physicalBytes, "partition physicalBytes") as string,
    physicalRecords: decimal(raw.physicalRecords, "partition physicalRecords") as string,
    retainedValueReference: normalizePaimonReference(
      rawBinaryRow.retainedValueReference,
      "retained-value",
    ),
    retainedValuePreview: rawBinaryRow.previewHex as string,
    retainedValueBytes: unsignedInteger(rawBinaryRow.bytes, "partition BinaryRow bytes"),
    retainedValueTruncated: boolean(
      rawBinaryRow.previewTruncated,
      "partition BinaryRow previewTruncated",
    ),
    rawProvenance: normalizeProvenance(raw.rawProvenance),
    typedProvenance: normalizeProvenance(raw.typedProvenance),
    aggregateProvenance: normalizeProvenance(raw.aggregateProvenance),
  };
}

function normalizeBucket(value: unknown): PaimonBucketCoordinateItem {
  const raw = object(value, "Bucket Coordinate item");
  requireItemKind(raw, "bucketCoordinate");
  return {
    ...normalizeItemEvidence(raw),
    bucketCoordinateReference: normalizePaimonReference(
      raw.bucketCoordinateReference,
      "bucket-coordinate",
    ),
    partitionReference: normalizePaimonReference(raw.partitionReference, "partition"),
    mode: enumValue(
      raw.mode,
      ["fixed", "dynamic", "unaware", "postpone"] as const,
      "bucket mode",
    ),
    bucketId: signedInteger(raw.bucketId, "bucketId"),
    fileWrittenTotalBuckets: signedInteger(
      raw.fileWrittenTotalBuckets,
      "fileWrittenTotalBuckets",
    ),
    activeFiles: unsignedInteger(raw.activeFiles, "bucket activeFiles"),
    fileBytes: decimal(raw.physicalBytes, "bucket physicalBytes") as string,
    physicalRecords: decimal(raw.physicalRecords, "bucket physicalRecords") as string,
    deleteRecords: decimal(raw.deleteRecords, "bucket deleteRecords") as string,
  };
}

function normalizeChangelog(value: unknown): PaimonChangelogEntryItem {
  const raw = object(value, "Changelog entry item");
  requireItemKind(raw, "changelogEntry");
  return {
    ...normalizeItemEvidence(raw),
    manifestEntryReference: normalizePaimonReference(
      raw.manifestEntryReference,
      "manifest-entry",
    ),
    manifestArtifactReference: normalizePaimonReference(
      raw.manifestArtifactReference,
      "manifest-artifact",
    ),
    artifactReference: nullableReference(raw.artifactReference, "artifact"),
    changeKind: enumValue(
      raw.kind,
      ["add", "delete", "unknown"] as const,
      "Changelog changeKind",
    ),
    sourceOrdinal: unsignedInteger(raw.sourceOrdinal, "Changelog sourceOrdinal"),
    fileName: string(raw.fileName, "Changelog fileName"),
    fileFormat: fileFormat(raw.fileFormat),
    physicalRecords: decimal(raw.physicalRecords, "Changelog physicalRecords") as string,
  };
}

function normalizeIndex(value: unknown): PaimonIndexEntryItem {
  const raw = object(value, "Index entry item");
  requireItemKind(raw, "indexEntry");
  const global = raw.globalIndexMetadata === null || raw.globalIndexMetadata === undefined
    ? null
    : object(raw.globalIndexMetadata, "global index metadata");
  const globalIndexMetadata = global === null ? null : {
    rowRangeStart: decimal(global.rowRangeStart, "global index rowRangeStart") as string,
    rowRangeEnd: decimal(global.rowRangeEnd, "global index rowRangeEnd") as string,
    indexFieldId: signedInteger(global.indexFieldId, "global index fieldId"),
    extraFieldIds: list(global.extraFieldIds, "global index extraFieldIds")
      .map((value) => signedInteger(value, "global index extraFieldId")),
    indexMetaBytes: global.indexMetaBytes === null || global.indexMetaBytes === undefined
      ? null
      : unsignedInteger(global.indexMetaBytes, "global index meta bytes"),
    sourceMetaBytes: global.sourceMetaBytes === null || global.sourceMetaBytes === undefined
      ? null
      : unsignedInteger(global.sourceMetaBytes, "global index source meta bytes"),
  };
  if (
    globalIndexMetadata !== null
    && BigInt(globalIndexMetadata.rowRangeStart) > BigInt(globalIndexMetadata.rowRangeEnd)
  ) {
    throw new Error("Paimon global index row range is inverted");
  }
  return {
    ...normalizeItemEvidence(raw),
    indexEntryReference: normalizePaimonReference(raw.indexEntryReference, "index-entry"),
    artifactReference: nullableReference(raw.artifactReference, "artifact"),
    sourceOrdinal: unsignedInteger(raw.sourceOrdinal, "Index sourceOrdinal"),
    changeKind: enumValue(
      raw.kind,
      ["add", "delete", "unknown"] as const,
      "Index changeKind",
    ),
    indexType: string(raw.indexType, "Index type"),
    providerVisible: boolean(raw.providerVisible, "Index providerVisible"),
    partitionReference: nullableReference(raw.partitionReference, "partition"),
    bucketId: signedInteger(raw.bucket, "Index bucket"),
    declarationCount: unsignedInteger(raw.declarationCount, "Index declarationCount"),
    globalIndexMetadata,
    indexManifestArtifactReference: normalizePaimonReference(
      raw.indexManifestArtifactReference,
      "index-manifest-artifact",
    ),
    indexManifestFileName: string(
      raw.indexManifestFileName,
      "Index Manifest fileName",
    ),
    indexManifestObservedBytes: String(unsignedInteger(
      raw.indexManifestObservedBytes,
      "Index Manifest observed bytes",
    )),
    fileName: string(raw.fileName, "Index fileName"),
    fileBytes: decimal(raw.fileSize, "Index fileSize") as string,
    physicalRecords: decimal(raw.rowCount, "Index rowCount") as string,
    version: signedInteger(raw.version, "Index version"),
  };
}

function normalizeDeletionVector(value: unknown): PaimonDeletionVectorItem {
  const raw = object(value, "Deletion Vector item");
  requireItemKind(raw, "deletionVector");
  return {
    ...normalizeItemEvidence(raw),
    declarationReference: normalizePaimonReference(
      raw.deletionVectorDeclarationReference,
      "deletion-vector",
    ),
    indexEntryReference: normalizePaimonReference(raw.indexEntryReference, "index-entry"),
    artifactReference: nullableReference(raw.artifactReference, "artifact"),
    dataFileIdentityReference: nullableReference(
      raw.dataFileIdentityReference,
      "data-file-identity",
    ),
    association: enumValue(
      raw.association,
      ["exact", "weakNameOnly", "conflict"] as const,
      "Deletion Vector association",
    ),
    rangeOrdinal: unsignedInteger(raw.rangeOrdinal, "Deletion Vector rangeOrdinal"),
    declaredFileName: string(
      raw.declaredDataFileName,
      "Deletion Vector declaredDataFileName",
    ),
    offset: decimal(raw.offset, "Deletion Vector offset") as string,
    length: decimal(raw.length, "Deletion Vector length") as string,
    cardinality: decimal(raw.cardinality, "Deletion Vector cardinality", true),
  };
}

function normalizeItems<Kind extends PaimonAccountPageKind>(
  kind: Kind,
  value: unknown,
): PaimonAccountPageItemsByKind[Kind][] {
  const normalizer = {
    manifestOccurrences: normalizeManifestOccurrence,
    manifestArtifacts: normalizeManifestArtifact,
    manifestEntries: normalizeManifestEntry,
    dataFileIdentities: normalizeDataFileIdentity,
    partitions: normalizePartition,
    bucketCoordinates: normalizeBucket,
    changelogEntries: normalizeChangelog,
    indexEntries: normalizeIndex,
    deletionVectors: normalizeDeletionVector,
  }[kind] as (item: unknown) => PaimonAccountPageItemsByKind[Kind];
  return list(value, `${kind} items`).map(normalizer);
}

export function normalizePaimonAccountPage(
  value: unknown,
  expectedRequest: PaimonAccountPageRequest,
  origin: PaimonEvidenceOrigin,
): PaimonAccountPage {
  validatePaimonAccountPageRequest(expectedRequest);
  const raw = object(value, "Account page");
  const kind = enumValue(raw.kind, PAGE_KINDS, "page kind");
  if (kind !== expectedRequest.kind) {
    throw new Error("Paimon Account page does not match the requested kind");
  }
  const parent = normalizePageParent(raw.parent);
  const expectedParent = normalizePageParent(expectedRequest.parent);
  if (!sameParent(parent, expectedParent)) {
    throw new Error("Paimon Account page does not match the requested parent");
  }
  const offset = unsignedInteger(raw.offset, "page offset");
  const limit = unsignedInteger(raw.limit, "page limit");
  const total = unsignedInteger(raw.total, "page total");
  if (limit < 1 || limit > 500) {
    throw new Error("Paimon page limit must be between 1 and 500");
  }
  if (offset !== Math.min(expectedRequest.offset, total) || limit !== expectedRequest.limit) {
    throw new Error("Paimon Account page does not echo the requested window");
  }
  const status = enumValue(
    raw.status,
    ["available", "notRetained", "unavailable", "conflict"] as const,
    "page status",
  );
  const reason = raw.reason === null || raw.reason === undefined
    ? null
    : string(raw.reason, "page terminal reason");
  if (
    ((status === "available" || status === "notRetained") && reason !== null)
    || ((status === "unavailable" || status === "conflict") && reason === null)
  ) {
    throw new Error("Paimon page status and terminal reason disagree");
  }
  const coverage = normalizeCoverage(raw.coverage, reason);
  if (
    (status === "available" && coverage.status !== "complete")
    || (status !== "available" && coverage.status !== status)
  ) {
    throw new Error("Paimon page status and coverage disagree");
  }
  const items = normalizeItems(kind, raw.items);
  if (status !== "available" && items.length > 0) {
    throw new Error("Paimon terminal page items must be empty");
  }
  if (items.length > limit || offset > total || offset + items.length > total) {
    throw new Error("Paimon Account page has impossible window bounds");
  }
  if (
    coverage.status === "complete"
    && (coverage.examined !== total || coverage.retained !== total)
  ) {
    throw new Error("Paimon Account page total disagrees with complete coverage");
  }
  return {
    kind,
    parent,
    offset,
    limit,
    total,
    status,
    coverage,
    items,
    origin,
    reason,
  } as PaimonAccountPage;
}
