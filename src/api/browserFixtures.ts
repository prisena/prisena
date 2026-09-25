/**
 * The in-memory stand-in for the native layer, used when the app runs in a
 * plain browser rather than inside Tauri.
 *
 * It is mutable state — open sessions, paging cursors, a connection registry —
 * because the thing it stands in for is stateful. The counters are private and
 * handed out through `next*` functions: a module-level `let` cannot be
 * assigned across a module boundary, and routing every bump through one place
 * is what keeps the browser preview's ids from colliding.
 */
import { browserOpen, cancelBrowserRequest } from "./browserOpenRequests";
import { BUILD_FORMAT_DELTA, BUILD_FORMAT_HUDI, BUILD_FORMAT_ICEBERG, BUILD_FORMAT_PAIMON } from "../buildSelection";
import { browserMockWorkerPresentationBinding } from "../formats/frontend/browserMock";
import {
  makeMockParquetPages,
  mockDelay,
  mockOverview,
  mockPaimonFileReferences,
  mockPaimonParquetStructureFixture,
  mockParquetStructureFixture,
  mockWorkspaceRootEntries,
} from "../mockData";
import type { MockParquetStructureFixture } from "../mockData";
import { browserPaimonOwnsParquetFileReference } from "./paimonBrowserFixtures";
import { browserIcebergOwnsFileReference } from "./icebergBrowserFixtures";
import { browserDeltaOwnsFileReference } from "./deltaBrowserFixtures";
import { browserHudiOwnsFileReference } from "./hudiBrowserFixtures";
import type { PickResult } from "./types";
import type {
  FileOverview,
  IcebergTableOverview,
  PaimonTableOverview,
  ParquetFileOverview,
  ParquetPreviewScope,
  SchemaField,
  WorkspaceEntry,
  WorkspaceRoot,
} from "../types";
import type {
  BucketCandidate,
  BucketDiscoveryRequest,
  ConnectionMutation,
  ConnectionMutationOutcome,
  ConnectionMutationTarget,
  ConnectionRegistrySnapshot,
} from "./types";

let browserSessionSequence = 0;
let browserRunSequence = 0;
let browserWorkspaceGeneration = 0;
let browserWorkspaceCursorSequence = 0;
let openRequestSequence = 0;
let browserBucketCursorSequence = 0;
let browserConnectionSequence = 0;
let browserMountSequence = 0;
export const browserBucketCursors = new Map<string, {
  request: Omit<BucketDiscoveryRequest, "requestId" | "cursor">;
  buckets: BucketCandidate[];
  offset: number;
}>();
export const browserWorkspaceCursors = new Map<string, {
  rootId: string;
  parentEntryId?: string;
  generation: number;
  items: WorkspaceEntry[];
}>();
export const browserWorkspacePublishedEntries = new Map<string, Set<string>>();

export let browserConnectionRegistry: ConnectionRegistrySnapshot = {
  documentRevision: 1,
  connections: [
    {
      connectionId: "connection.mock",
      displayName: "Local S3-compatible",
      presentationOrder: 0,
      connectionRevision: "revision.mock.1",
      endpoint: {
        kind: "custom",
        baseUrl: "http://127.0.0.1:8333",
        signingRegion: "us-east-1",
        defaultBucketRegion: "us-east-1",
      },
      addressing: "pathStyle",
      transport: "httpCleartext",
      credentialBindingId: "binding.mock.1",
      credentialSource: { kind: "anonymous" },
      availability: "unchecked",
    },
  ],
  mountedRoots: [
    {
      mountId: "mount.mock.warehouse",
      connectionId: "connection.mock",
      displayName: "Warehouse",
      bucket: "warehouse",
      prefix: "tables/orders",
      regionBinding: { kind: "connectionDefault" },
    },
  ],
  connectionDeletionTombstoneCount: 0,
  credentialCleanupTombstoneCount: 0,
};

/** Correlation only; it grants no path, Session, or File Reference authority. */
export function createOpenRequestId(): string {
  openRequestSequence += 1;
  return `open-${Date.now().toString(36)}-${openRequestSequence.toString(36)}`;
}

interface BrowserSessionRecord {
  entryId: string | null;
  overview: FileOverview;
}

const primaryMockEntryId = mockWorkspaceRootEntries.find(
  (entry) => entry.recognition.status === "candidate"
    && entry.recognition.targetKind === "parquet"
)?.entryId ?? null;
/** Every Browser Mock Session carries the same producer binding the Workbench sees. */
function withBrowserMockProducer<T extends FileOverview>(overview: T): T {
  const worker = browserMockWorkerPresentationBinding();
  return worker === null ? overview : { ...overview, worker };
}

export const browserSessions = new Map<string, BrowserSessionRecord>([
  [mockOverview.sessionId, { entryId: primaryMockEntryId, overview: withBrowserMockProducer(mockOverview) }],
]);
export const browserWorkspaceRoots = new Set<string>();
export const browserMountedWorkspaceRoots = new Map<string, WorkspaceRoot>();

/**
 * Open requests the Browser Mock has been asked to cancel.
 *
 * The whole model: native owns cancellation, so the mock had none — which left
 * both cancel affordances ADR-0116 puts on an Opening Tab impossible to
 * exercise in the one build AGENTS.md requires a visual check in. A request in
 * this set answers its cancellation `true`, and the pick or activation it
 * belongs to resolves as canceled instead of publishing a Session.
 */
/** Release only the new Session produced by an abandoned mock Open. */
export function discardBrowserOpenResult(value: unknown): void {
  if (!value || typeof value !== "object") return;
  if ("sessionId" in value && typeof value.sessionId === "string") browserSessions.delete(value.sessionId);
  else if ("file" in value) discardBrowserOpenResult(value.file);
  else if ("kind" in value && value.kind === "opened" && "overview" in value) discardBrowserOpenResult(value.overview);
}

export function cancelBrowserOpen(openRequestId: string): void { cancelBrowserRequest(openRequestId); }
export async function mockPick(openRequestId: string, create: () => PickResult, milliseconds: number): Promise<PickResult> {
  return browserOpen(openRequestId, create, milliseconds, discardBrowserOpenResult);
}

export function asCheckingWorkspaceEntry(entry: WorkspaceEntry): WorkspaceEntry {
  return { ...entry, recognition: { status: "checking" } };
}

export function freshMockOverview<T extends FileOverview>(
  template: T,
  entryId: string | null = primaryMockEntryId,
): T {
  browserSessionSequence += 1;
  const overview = withBrowserMockProducer({
    ...template,
    sessionId: `${template.sessionId}-open-${browserSessionSequence}`,
  });
  browserSessions.set(overview.sessionId, { entryId, overview });
  return overview;
}

/** Resolve the exact browser-only Parquet subject behind the native seam. */
export function browserParquetFixture(
  sessionId: string,
  fileReference?: string,
): MockParquetStructureFixture {
  const { overview } = browserSession(sessionId);
  if (overview.targetKind === "parquetFile") {
    if (overview.openEvidence === "minimum") {
      throw new Error("Browser Mock Parquet fixture has no structural Open evidence");
    }
    if (fileReference !== undefined) {
      throw new Error("Standalone Browser Mock Parquet subjects accept no File Reference");
    }
    return { ...mockParquetStructureFixture, overview };
  }
  if (
    fileReference === undefined
    || (
      BUILD_FORMAT_PAIMON && overview.targetKind === "paimonTable"
        ? !mockPaimonFileReferences.has(fileReference)
          && !browserPaimonOwnsParquetFileReference(overview, fileReference)
        : BUILD_FORMAT_ICEBERG && overview.targetKind === "icebergTable"
          ? !browserIcebergOwnsFileReference(fileReference)
          : BUILD_FORMAT_DELTA && overview.targetKind === "deltaTable"
            ? !browserDeltaOwnsFileReference(fileReference)
          : BUILD_FORMAT_HUDI && overview.targetKind === "hudiTable"
            ? !browserHudiOwnsFileReference(fileReference)
          : true
    )
  ) {
    throw new Error("Browser Mock Parquet subject is not owned by this Session");
  }
  return mockPaimonParquetStructureFixture;
}

export function browserIcebergSession(sessionId: string): IcebergTableOverview {
  const { overview } = browserSession(sessionId);
  if (overview.targetKind !== "icebergTable") {
    throw new Error("Mock Inspection Session is not an Iceberg table");
  }
  return overview;
}

export function browserParquetOverview(
  sessionId: string,
  fileReference?: string,
): ParquetFileOverview {
  return browserParquetFixture(sessionId, fileReference).overview;
}

export function browserPaimonSession(sessionId: string): PaimonTableOverview {
  const { overview } = browserSession(sessionId);
  if (overview.targetKind !== "paimonTable") {
    throw new Error("Mock Inspection Session is not a Paimon table");
  }
  return overview;
}

export function browserSession(sessionId: string): BrowserSessionRecord {
  const session = browserSessions.get(sessionId);
  if (!session) throw new Error("Mock Inspection Session is not open");
  return session;
}

function mockSchemaContainsPath(fields: SchemaField[], path: string): boolean {
  return fields.some((field) => (
    field.id === path || mockSchemaContainsPath(field.children ?? [], path)
  ));
}
export function cloneBrowserConnectionRegistry(): ConnectionRegistrySnapshot {
  return JSON.parse(JSON.stringify(browserConnectionRegistry)) as ConnectionRegistrySnapshot;
}

export function browserConnectionMutation(
  mutation: ConnectionMutation,
): ConnectionMutationOutcome {
  if (mutation.expectedDocumentRevision !== browserConnectionRegistry.documentRevision) {
    throw new Error("Settings Document Revision is stale");
  }
  const staticHandoff = mutation.kind === "createConnection"
    ? mutation.credentialSource.kind === "vaultStatic"
    : mutation.kind === "replaceConnectionAccess"
      && mutation.credential.kind === "replace"
      && mutation.credential.source.kind === "vaultStatic";
  if (staticHandoff) return { kind: "nativeStaticCredentialHandoffRequired" };

  const next = cloneBrowserConnectionRegistry();
  let target: ConnectionMutationTarget;
  switch (mutation.kind) {
    case "createConnection": {
      browserConnectionSequence += 1;
      const connectionId = `connection.browser.${browserConnectionSequence}`;
      const connectionRevision = `revision.browser.${browserConnectionSequence}.1`;
      const credentialBindingId = `binding.browser.${browserConnectionSequence}.1`;
      next.connections.push({
        connectionId,
        displayName: mutation.displayName,
        presentationOrder: mutation.presentationOrder,
        connectionRevision,
        endpoint: mutation.endpoint,
        addressing: mutation.addressing,
        transport: mutation.transport,
        credentialBindingId,
        credentialSource: mutation.credentialSource,
        availability: "unchecked",
      });
      target = {
        kind: "connection",
        connectionId,
        connectionRevision,
        credentialBindingId,
      };
      break;
    }
    case "updateConnectionPresentation": {
      const connection = next.connections.find(
        (candidate) => candidate.connectionId === mutation.connectionId,
      );
      if (!connection) throw new Error("Connection is unknown");
      connection.displayName = mutation.displayName;
      connection.presentationOrder = mutation.presentationOrder;
      target = {
        kind: "connection",
        connectionId: connection.connectionId,
        connectionRevision: connection.connectionRevision,
        credentialBindingId: connection.credentialBindingId,
      };
      break;
    }
    case "replaceConnectionAccess": {
      const connection = next.connections.find(
        (candidate) => candidate.connectionId === mutation.connectionId,
      );
      if (!connection) throw new Error("Connection is unknown");
      if (connection.connectionRevision !== mutation.expectedConnectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      browserConnectionSequence += 1;
      connection.connectionRevision = `revision.browser.access.${browserConnectionSequence}`;
      connection.endpoint = mutation.endpoint;
      connection.addressing = mutation.addressing;
      connection.transport = mutation.transport;
      connection.availability = "unchecked";
      if (mutation.credential.kind === "replace") {
        connection.credentialSource = mutation.credential.source;
        connection.credentialBindingId = `binding.browser.access.${browserConnectionSequence}`;
      }
      target = {
        kind: "connection",
        connectionId: connection.connectionId,
        connectionRevision: connection.connectionRevision,
        credentialBindingId: connection.credentialBindingId,
      };
      break;
    }
    case "deleteConnection": {
      const connection = next.connections.find(
        (candidate) => candidate.connectionId === mutation.connectionId,
      );
      if (!connection) throw new Error("Connection is unknown");
      if (connection.connectionRevision !== mutation.expectedConnectionRevision) {
        throw new Error("Connection Revision is stale");
      }
      next.connections = next.connections.filter(
        (candidate) => candidate.connectionId !== mutation.connectionId,
      );
      next.mountedRoots = next.mountedRoots.filter(
        (candidate) => candidate.connectionId !== mutation.connectionId,
      );
      next.connectionDeletionTombstoneCount += 1;
      target = { kind: "deletedConnection", connectionId: mutation.connectionId };
      break;
    }
    case "createMountedRoot": {
      if (!next.connections.some(
        (candidate) => candidate.connectionId === mutation.connectionId,
      )) {
        throw new Error("Mounted Root Connection is unknown");
      }
      browserMountSequence += 1;
      const mountId = `mount.browser.${browserMountSequence}`;
      next.mountedRoots.push({
        mountId,
        connectionId: mutation.connectionId,
        displayName: mutation.displayName,
        bucket: mutation.bucket,
        prefix: mutation.prefix,
        regionBinding: mutation.regionBinding,
      });
      target = { kind: "mountedRoot", mountId, connectionId: mutation.connectionId };
      break;
    }
    case "updateMountedRoot": {
      const mountedRoot = next.mountedRoots.find(
        (candidate) => candidate.mountId === mutation.mountId,
      );
      if (!mountedRoot) throw new Error("Mounted Root is unknown");
      mountedRoot.displayName = mutation.displayName;
      mountedRoot.bucket = mutation.bucket;
      mountedRoot.prefix = mutation.prefix;
      mountedRoot.regionBinding = mutation.regionBinding;
      target = {
        kind: "mountedRoot",
        mountId: mountedRoot.mountId,
        connectionId: mountedRoot.connectionId,
      };
      break;
    }
    case "forgetMountedRoot": {
      if (!next.mountedRoots.some(
        (candidate) => candidate.mountId === mutation.mountId,
      )) {
        throw new Error("Mounted Root is unknown");
      }
      next.mountedRoots = next.mountedRoots.filter(
        (candidate) => candidate.mountId !== mutation.mountId,
      );
      target = { kind: "forgottenMountedRoot", mountId: mutation.mountId };
      break;
    }
  }
  next.documentRevision += 1;
  browserConnectionRegistry = next;
  return {
    kind: "applied",
    documentRevision: next.documentRevision,
    changed: true,
    target,
  };
}


/** Bumps and returns `browserBucketCursorSequence`. */
export function nextBrowserBucketCursor(): number {
  browserBucketCursorSequence += 1;
  return browserBucketCursorSequence;
}

/** Bumps and returns `browserWorkspaceCursorSequence`. */
export function nextBrowserWorkspaceCursor(): number {
  browserWorkspaceCursorSequence += 1;
  return browserWorkspaceCursorSequence;
}

/** Bumps and returns `browserWorkspaceGeneration`. */
export function nextBrowserWorkspaceGeneration(): number {
  browserWorkspaceGeneration += 1;
  return browserWorkspaceGeneration;
}

/** Bumps and returns `browserRunSequence`. */
export function nextBrowserRun(): number {
  browserRunSequence += 1;
  return browserRunSequence;
}

/** The current browser-preview generation, without bumping it. */
export function currentBrowserWorkspaceGeneration(): number {
  return browserWorkspaceGeneration;
}

/** Replaces the whole snapshot; a settings reset is not an edit. */
export function replaceBrowserConnectionRegistry(
  next: ConnectionRegistrySnapshot,
): void {
  browserConnectionRegistry = next;
}

export function validateMockPreviewScope(
  overview: ParquetFileOverview,
  scope: ParquetPreviewScope,
): void {
  if (scope.kind === "schemaField") {
    if (!mockSchemaContainsPath(overview.schema, scope.fieldPath.trim())) {
      throw new Error(`Mock schema field path \`${scope.fieldPath}\` does not exist`);
    }
    return;
  }
  if (scope.kind === "file") return;
  if (scope.rowGroup >= overview.rowGroupCount) {
    throw new Error(`Mock row group ${scope.rowGroup} does not exist`);
  }
  if (scope.kind === "rowGroup") return;
  if (scope.column >= overview.leafColumnCount) {
    throw new Error(`Mock Column Chunk ${scope.column} does not exist`);
  }
  if (scope.kind === "page") {
    const pageExists = makeMockParquetPages(scope.rowGroup, scope.column)
      .some((page) => page.ordinal === scope.page);
    if (!pageExists) {
      throw new Error(`Mock physical Page ${scope.page} does not exist`);
    }
  }
}

// Browser Mock presentation only: no credentials, passwords, or disk persistence.
let browserCredentialVault: import("./types").CredentialVaultProjection = {
  state: "uninitialized", mode: null, cleanupRequired: false,
};

export function getBrowserCredentialVault(): import("./types").CredentialVaultProjection {
  return { ...browserCredentialVault };
}

export function manageBrowserCredentialVault(
  action: import("./types").CredentialVaultAction,
): import("./types").CredentialVaultOutcome {
  switch (action) {
    case "initialize":
      if (browserCredentialVault.state !== "uninitialized") throw new Error("Vault is already initialized");
      browserCredentialVault = { state: "unlocked", mode: "masterPassword", cleanupRequired: false };
      break;
    case "unlock":
      if (browserCredentialVault.state !== "locked") throw new Error("Vault is not locked");
      browserCredentialVault = { state: "unlocked", mode: "masterPassword", cleanupRequired: false };
      break;
    case "lock":
      if (browserCredentialVault.state !== "unlocked" || browserCredentialVault.mode !== "masterPassword") {
        throw new Error("Only a master-password vault can be locked");
      }
      browserCredentialVault = { state: "locked", mode: "masterPassword", cleanupRequired: false };
      break;
    case "changePassword":
    case "useDefaultKey":
      if (browserCredentialVault.state !== "unlocked" || browserCredentialVault.mode !== "masterPassword") {
        throw new Error("Unlock the master-password vault first");
      }
      if (action === "useDefaultKey") browserCredentialVault = { state: "unlocked", mode: "defaultKey", cleanupRequired: false };
      break;
    case "enableMasterPassword":
      if (browserCredentialVault.state !== "unlocked" || browserCredentialVault.mode !== "defaultKey") {
        throw new Error("Vault is not using the default key");
      }
      browserCredentialVault = { state: "unlocked", mode: "masterPassword", cleanupRequired: false };
      break;
    case "retryCleanup":
      if (browserCredentialVault.state !== "unlocked") throw new Error("Unlock the vault before cleanup");
      browserCredentialVault = { ...browserCredentialVault, cleanupRequired: false };
      break;
    case "reset":
      // Native reset immediately offers setup for the fresh vault; the mock
      // takes its default master-password choice without collecting a secret.
      browserCredentialVault = { state: "unlocked", mode: "masterPassword", cleanupRequired: false };
      break;
  }
  return { canceled: false, vault: getBrowserCredentialVault() };
}
