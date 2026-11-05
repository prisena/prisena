import type { SourceAccess, WorkspaceRoot } from "./types";

/**
 * The Browser Mock's Root summary; its rows come from storageBrowserMock.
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
