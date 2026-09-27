import type { SourceAccess, WorkspaceEntry, WorkspaceRoot } from "./types";

/**
 * The Browser Mock's discovery fixture: a Workspace Root and its entries.
 * IDs are intentionally unrelated to paths. Nothing here is inspection
 * evidence: a candidate entry opens its format producer's recorded Open
 * (`src/api/browserMockRecordings.ts`), whatever the entry is called.
 */
export const mockWorkspaceRoot: WorkspaceRoot = {
  kind: "localDirectory",
  rootId: "mock-root-7dd4",
  displayName: "Data",
  displayPath: "/Users/you/Data",
};

/** The Explorer entry the seeded Browser Mock Session was opened from. */
export const mockSeedEntryId = "mock-entry-candidate-a19f";

export const mockWorkspaceRootEntries: WorkspaceEntry[] = [
  {
    entryId: mockSeedEntryId,
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: "prisena-demo.parquet",
    relativeDisplayPath: "prisena-demo.parquet",
  },
  {
    entryId: "mock-entry-directory-18b2",
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name: "reference",
    relativeDisplayPath: "reference",
  },
  {
    entryId: "mock-entry-directory-83ea",
    structuralKind: "directory",
    recognition: { status: "notTarget" },
    name: "archive",
    relativeDisplayPath: "archive",
  },
  // A fourth entry keeps the root listing longer than one mock page, so the
  // Explorer's continuation row stays demonstrable in the Browser Mock.
  {
    entryId: "mock-entry-candidate-d7c5",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: "fhv_tripdata_2025-12.parquet",
    relativeDisplayPath: "fhv_tripdata_2025-12.parquet",
  },
];

export const mockRemoteWorkspaceEntries: WorkspaceEntry[] = [
  {
    entryId: "mock-remote-entry-parquet-01",
    structuralKind: "file",
    recognition: { status: "candidate", targetKind: "parquet" },
    name: "remote_orders.parquet",
    relativeDisplayPath: "remote_orders.parquet",
  },
];

export const mockWorkspaceEntriesByParent: Record<string, WorkspaceEntry[]> = {
  "mock-entry-directory-18b2": [
    {
      entryId: "mock-entry-candidate-b460",
      parentEntryId: "mock-entry-directory-18b2",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: "taxi_zone_lookup.parquet",
      relativeDisplayPath: "reference/taxi_zone_lookup.parquet",
    },
  ],
  "mock-entry-directory-83ea": [
    {
      entryId: "mock-entry-directory-c048",
      parentEntryId: "mock-entry-directory-83ea",
      structuralKind: "directory",
      recognition: { status: "notTarget" },
      name: "2025",
      relativeDisplayPath: "archive/2025",
    },
  ],
  "mock-entry-directory-c048": [
    {
      entryId: "mock-entry-candidate-fb31",
      parentEntryId: "mock-entry-directory-c048",
      structuralKind: "file",
      recognition: { status: "candidate", targetKind: "parquet" },
      name: "green_tripdata_2025-12.parquet",
      relativeDisplayPath: "archive/2025/green_tripdata_2025-12.parquet",
    },
  ],
};

/**
 * The source access a mounted Root's Open states, derived by the Workbench
 * from the Root's own facts as native derives it; never Worker evidence.
 */
export const mockRemoteSourceAccess: SourceAccess = {
  kind: "remote",
  connectionId: "connection.mock",
  connectionName: "Mock S3",
  connectionRevision: "revision.mock.1",
  transport: "httpsSystemTrust",
  guardStrength: "versionQualified",
  revisionFingerprint: "mock-revision-fingerprint",
  httpWarning: false,
  targetRevisionId: "version-mock-01",
};

export function mockDelay<T>(value: T, milliseconds = 220): Promise<T> {
  return new Promise((resolve) => globalThis.setTimeout(
    () => resolve(value),
    milliseconds,
  ));
}
