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
import { BUILD_QUERY, SELECTED_PLUGIN_MANIFESTS, isBuiltFormatId } from "../buildSelection";
import { browserMockPublishedOverview } from "../formats/frontend/browserMock";
import { mockRemoteSourceAccess } from "../mockData";
import { targetKindOfFormat } from "../formats/frontend/catalog";
import { browserMockDocumentOverview, browserMockDocumentQueryRun, browserMockRecordedQuery } from "./browserMockDocuments";
import { fetchRecordedFixture, type RecordedQuery } from "./browserMockRecordings";
import { decodeOpenDocument } from "../formats/frontend/documentModel";
import type { BrowserEntry, BrowserOpenSelection, BrowserSourceCopy, BrowserViewRef, FormatJobEvent, HostCopyProtocol } from "../generated/wire/types";
import { QueryFailedWithEvidence } from "./queryOperation";
import type { Editable } from "../shared/editable";
import type { PickResult } from "./types";
import type {
  DocumentOverview,
  QueryRun,
  RunInput,
  SourceAccess,
  SourceOpenResult,
  WorkspaceRoot,
} from "../types";
import type {
  BucketCandidate,
  BucketDiscoveryRequest,
  ConnectionMutation,
  ConnectionMutationOutcome,
  ConnectionMutationTarget,
  ConnectionCheckRequest,
  HdfsConnectionCheckResponse,
  HdfsMountedRootCheckRequest,
  HdfsMountedRootCheckResponse,
  HdfsConnectionSettingsV1,
  ConnectionRegistrySnapshot,
  FtpsCertificateClearRequest,
  FtpsCertificateConfirmationOutcome,
  FtpsCertificateConfirmationRequest,
  FtpsMountedRootCheckRequest,
  FtpsMountedRootCheckResponse,
  SftpHostKeyClearRequest,
  SftpHostKeyConfirmationOutcome,
  SftpHostKeyConfirmationRequest,
  SftpMountedRootCheckRequest,
  SftpMountedRootCheckResponse,
} from "./types";

let browserSessionSequence = 0;
let browserRunSequence = 0;
let openRequestSequence = 0;
let browserBucketCursorSequence = 0;
let browserConnectionSequence = 0;
let browserMountSequence = 0;
export const browserBucketCursors = new Map<string, {
  request: Omit<BucketDiscoveryRequest, "requestId" | "cursor">;
  buckets: BucketCandidate[];
  offset: number;
}>();
export let browserConnectionRegistry: ConnectionRegistrySnapshot = {
  documentRevision: 1,
  connections: [
    {
      connectionId: "connection.mock",
      displayName: "Local S3-compatible",
      presentationOrder: 0,
      connectionRevision: "revision.mock.1",
      access: {
        protocol: "s3",
        config: {
          endpoint: {
            kind: "custom",
            baseUrl: "http://127.0.0.1:8333",
            signingRegion: "us-east-1",
            defaultBucketRegion: "us-east-1",
          },
          addressing: "pathStyle",
          transport: "httpCleartext",
        },
      },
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
      root: {
        protocol: "s3",
        config: { bucket: "warehouse", prefix: "tables/orders", regionBinding: { kind: "connectionDefault" } },
      },
    },
  ],
  connectionDeletionTombstoneCount: 0,
  credentialCleanupTombstoneCount: 0,
};

/**
 * The Storage Browser preview (`?storageBrowser=mock`) also shows one SFTP
 * Connection that has seen the server once and awaits fingerprint
 * confirmation, and one FTPS Connection whose server certificate awaits
 * confirmation (WP11b). Presentation only: no native sheet, vault, SSH or
 * TLS runs. The `openCopy` scenario preconfirms both example trust records.
 */
function storageBrowserPreview(): boolean {
  return typeof window !== "undefined"
    && new URLSearchParams(window.location?.search ?? "").get("storageBrowser") === "mock";
}

function seedStorageBrowserPreviewConnections(): void {
  if (!storageBrowserPreview()) return;
  if (browserConnectionRegistry.connections.some((item) => item.connectionId === "connection.mock.sftp")
    && browserConnectionRegistry.connections.some((item) => item.connectionId === "connection.mock.ftps")) return;
  browserConnectionRegistry = {
    ...browserConnectionRegistry,
    connections: [...browserConnectionRegistry.connections, {
      connectionId: "connection.mock.sftp",
      displayName: "Archive SFTP",
      presentationOrder: 1,
      connectionRevision: "revision.mock.sftp.1",
      access: { protocol: "sftp", config: {
        schemaVersion: 1, host: "sftp.example.test", port: 22, username: "browse", authentication: "openSshPrivateKey",
      } },
      credentialBindingId: "binding.mock.sftp.1",
      credentialSource: { kind: "vaultStatic" },
      availability: "unchecked",
      hostKeyObservation: {
        observationId: "sftp-host-key-observation-00000000000000000000000000000001",
        kind: "firstContact",
        host: "sftp.example.test",
        port: 22,
        algorithm: "ssh-ed25519",
        fingerprint: "SHA256:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU",
        trustEpoch: 0,
        observedAtUnixMs: Date.UTC(2026, 9, 31, 9, 30),
      },
    }],
    mountedRoots: [...browserConnectionRegistry.mountedRoots, {
      mountId: "mount.mock.sftp.exports",
      connectionId: "connection.mock.sftp",
      displayName: "Exports",
      root: { protocol: "sftp", config: { absolutePath: "/srv/exports" } },
    }],
  };
  browserConnectionRegistry = {
    ...browserConnectionRegistry,
    connections: [...browserConnectionRegistry.connections, {
      connectionId: "connection.mock.ftps",
      displayName: "Partner FTPS",
      presentationOrder: 2,
      connectionRevision: "revision.mock.ftps.1",
      access: { protocol: "ftps", config: {
        schemaVersion: 1, host: "ftp.example.test", port: 21, mode: "explicit", username: "partner",
      } },
      credentialBindingId: "binding.mock.ftps.1",
      credentialSource: { kind: "vaultStatic" },
      availability: "unchecked",
      certificateObservation: {
        observationId: "ftps-certificate-observation-00000000000000000000000000000001",
        kind: "firstContact",
        host: "ftp.example.test",
        port: 21,
        fingerprint: "3A:7F:0C:91:5E:22:B8:4D:6A:10:EF:93:C7:58:2B:04:91:DE:66:A3:0F:7C:15:B2:E8:49:D0:3C:A6:71:5F:28",
        facts: {
          subject: "CN=ftp.example.test, O=Example Partner",
          issuer: "CN=Example Issuing CA, O=Example Trust",
          subjectAlternativeNames: ["DNS:ftp.example.test", "DNS:files.example.test", "IP:192.0.2.21"],
          unshownAlternativeNames: 0,
          notBefore: "2026-03-01T00:00:00Z",
          notAfter: "2027-03-01T23:59:59Z",
        },
        trustEpoch: 0,
        observedAtUnixMs: Date.UTC(2026, 9, 31, 9, 45),
      },
    }],
    mountedRoots: [...browserConnectionRegistry.mountedRoots, {
      mountId: "mount.mock.ftps.outbox",
      connectionId: "connection.mock.ftps",
      displayName: "Outbox",
      root: { protocol: "ftps", config: { absolutePath: "/pub/outbox" } },
    }],
  };
}

seedStorageBrowserPreviewConnections();

export type HdfsCheckFixtureScenario = "success" | "authPaused" | "dnsNotImplemented" | "enctypePolicy";

/** Presentation only: fictitious identities and no credential or transport IO. */
export function hdfsConnectionCheckFixture(
  scenario: HdfsCheckFixtureScenario,
  request: ConnectionCheckRequest,
  config: HdfsConnectionSettingsV1,
  now = Date.now(),
): HdfsConnectionCheckResponse {
  const common = { ...request, observedAtUnixMs: now, elapsedMs: 240, nextCheckAtUnixMs: null };
  switch (scenario) {
    case "success": return { ...common, outcome: { kind: "succeeded", facts: {
      answeredKdcEndpointOrdinal: 1, realm: config.realm, clientPrincipal: config.clientPrincipal,
      namenodeServicePrincipal: config.nameNode.servicePrincipal, sessionKeyEnctype: 20, sessionKeyBytes: 32,
      acceptorSubkey: true, authConfSelected: true, apRepVerified: true, ticketExpiresAtUnixMs: now + 60_000,
    } } };
    case "authPaused": return { ...common, nextCheckAtUnixMs: now + 60_000, outcome: {
      kind: "authPaused", failure: { class: "authentication", reason: "preauthentication" },
    } };
    case "dnsNotImplemented": return { ...common, outcome: {
      kind: "failed", failure: { class: "environmentPolicy", reason: "dnsNotImplemented" },
    } };
    case "enctypePolicy": return { ...common, outcome: {
      kind: "failed", failure: { class: "environmentPolicy", reason: "enctypePolicy" },
    } };
  }
}

if (storageBrowserPreview()) {
  browserConnectionRegistry = { ...browserConnectionRegistry, connections: [...browserConnectionRegistry.connections, {
    connectionId: "connection.mock.hdfs", displayName: "HDFS authentication", presentationOrder: 3,
    connectionRevision: "revision.mock.hdfs.1", credentialBindingId: "binding.mock.hdfs.1",
    credentialSource: { kind: "vaultStatic" }, availability: "unchecked",
    access: { protocol: "hdfs", config: {
      schemaVersion: 1, realm: "EXAMPLE.TEST", clientPrincipal: "viewer@EXAMPLE.TEST",
      kdcEndpoints: [{ host: "192.0.2.88", port: 88 }],
      nameNode: { endpoint: { host: "192.0.2.20", port: 8020 }, servicePrincipal: "nn/explicit@EXAMPLE.TEST" },
      dataNodeMappings: [{ advertisedEndpoint: { host: "192.0.2.66", port: 9866 },
        connectEndpoint: { host: "192.0.2.66", port: 9868 }, servicePrincipal: "dn/explicit@EXAMPLE.TEST" }],
      protection: "aes256Sha2GssapiPrivacyV1",
    } },
  }], mountedRoots: [...browserConnectionRegistry.mountedRoots, {
    mountId: "mount.mock.hdfs.data", connectionId: "connection.mock.hdfs", displayName: "HDFS data",
    root: { protocol: "hdfs", config: { absolutePath: "/data" } },
  }] };
}

/** `?storageBrowser=mock&hdfsCheck=authPaused` selects the paused specimen. */
export function browserHdfsConnectionCheck(request: ConnectionCheckRequest): HdfsConnectionCheckResponse {
  if (!storageBrowserPreview()) throw new Error("unsupportedConnectionProtocol");
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === request.connectionId);
  if (!connection || connection.connectionRevision !== request.connectionRevision) throw new Error("staleConnectionRevision");
  if (connection.access.protocol !== "hdfs") throw new Error("unsupportedConnectionProtocol");
  const selection = new URLSearchParams(window.location.search).get("hdfsCheck");
  const scenario = selection === "authPaused" || selection === "dnsNotImplemented" || selection === "enctypePolicy"
    ? selection : "success";
  return hdfsConnectionCheckFixture(scenario, request, connection.access.config);
}

/** Presentation only: the caller supplies a generated outcome, never a secret. */
export function hdfsMountedRootCheckFixture(
  outcome: HdfsMountedRootCheckResponse["outcome"],
  request: HdfsMountedRootCheckRequest,
  absolutePath: string,
  now = Date.now(),
): HdfsMountedRootCheckResponse {
  return { ...request, absolutePath, observedAtUnixMs: now, elapsedMs: 180, nextCheckAtUnixMs: null, outcome };
}

function browserHdfsMount(mountId: string) {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === mountId);
  if (!mounted || mounted.root.protocol !== "hdfs") return null;
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mounted.connectionId);
  if (!storageBrowserPreview() || connection?.access.protocol !== "hdfs") throw new Error("unsupportedConnectionProtocol");
  return { mounted, connection };
}

/** A mock Root is explicitly browse-only, as the HD-6 native source is. */
export function browserHdfsMountedRoot(mountId: string): WorkspaceRoot | null {
  const scope = browserHdfsMount(mountId);
  if (!scope) return null;
  const { mounted, connection } = scope;
  if (mounted.root.protocol !== "hdfs" || connection.access.protocol !== "hdfs") return null;
  const { host, port } = connection.access.config.nameNode.endpoint;
  return {
    kind: "remoteDirectory", rootId: `mock-hdfs-root-${mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`,
    displayName: mounted.displayName,
    displayPath: `hdfs://${host.includes(":") ? `[${host}]` : host}:${port}${mounted.root.config.absolutePath}`,
    remote: { mountId, connectionId: connection.connectionId, connectionName: connection.displayName,
      connectionRevision: connection.connectionRevision, transport: "hdfsGssapiPrivacy", fileOpen: { kind: "none" } },
  };
}

export function browserHdfsMountedRootCheck(request: HdfsMountedRootCheckRequest): HdfsMountedRootCheckResponse {
  const scope = browserHdfsMount(request.mountId);
  if (!scope || scope.mounted.root.protocol !== "hdfs") throw new Error("HDFS Mounted Root is unknown");
  if (scope.connection.connectionRevision !== request.connectionRevision) throw new Error("staleConnectionRevision");
  const selected = new URLSearchParams(window.location.search).get("hdfsRootCheck");
  let outcome: HdfsMountedRootCheckResponse["outcome"];
  switch (selected) {
    case "notDirectory": case "notFound": case "symlinkRefused": case "permissionDenied": case "unsupported":
      outcome = { kind: selected }; break;
    case "authPaused": outcome = { kind: "refused", failure: { class: "authentication", reason: "authPaused" } }; break;
    default: outcome = { kind: "directory", basis: "serverReported", firstBatchEntries: 7, serverRemainingEntries: 14 };
  }
  return hdfsMountedRootCheckFixture(outcome, request, scope.mounted.root.config.absolutePath);
}

/** Only identifies the mock's configured HDFS Roots, not a source authority. */
export function browserHdfsRoot(rootId: string): boolean {
  return browserConnectionRegistry.mountedRoots.some((item) => item.root.protocol === "hdfs"
    && rootId === `mock-hdfs-root-${item.mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`);
}

/** Mock capability guard; stored HDFS records never enter an S3 stand-in. */
export function browserS3Access(connectionId: string, revision?: string) {
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === connectionId);
  if (!connection || (revision !== undefined && connection.connectionRevision !== revision)) {
    throw new Error("Connection Revision is stale");
  }
  if (connection.access.protocol !== "s3") throw new Error(notS3(connection.access.protocol));
  return connection.access.config;
}

/** An S3-only command's refusal of another protocol, worded as natively. */
function notS3(protocol: "hdfs" | "sftp" | "ftps"): string {
  return protocol === "hdfs" ? "HDFS operations are not implemented" : "unsupportedConnectionProtocol";
}

export function browserS3MountedScope(mountId: string, revision?: string) {
  const root = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === mountId);
  if (!root) throw new Error("Mounted Root is unknown");
  if (root.root.protocol !== "s3") throw new Error(notS3(root.root.protocol));
  browserS3Access(root.connectionId, revision);
  return root.root.config;
}

/** Native-shaped S3 Root facts from the exact saved Mount and Connection. */
export function browserS3MountedRoot(mountId: string): WorkspaceRoot {
  const scope = browserS3MountedScope(mountId);
  const mounted = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === mountId);
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mounted?.connectionId);
  if (!mounted || !connection || connection.access.protocol !== "s3") throw new Error("Mounted Root Connection is unknown");
  return {
    kind: "objectStore",
    rootId: `mock-object-store-root-${mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`,
    displayName: mounted.displayName,
    displayPath: `s3://${scope.bucket}/${scope.prefix}`,
    remote: {
      mountId,
      connectionId: connection.connectionId,
      connectionName: connection.displayName,
      connectionRevision: connection.connectionRevision,
      transport: connection.access.config.transport,
      fileOpen: { kind: "direct" },
    },
  };
}

/** Correlation only; it grants no path or Session authority. */
export function createOpenRequestId(): string {
  openRequestSequence += 1;
  return `open-${Date.now().toString(36)}-${openRequestSequence.toString(36)}`;
}

interface BrowserSessionRecord {
  entryId: string | null;
  overview: DocumentOverview;
  copyOrigin?: BrowserCopyOrigin;
}

export const browserSessions = new Map<string, BrowserSessionRecord>();

/**
 * A Run the Browser Mock seeds after its first: its Run Input and Job, and
 * what its Query settled with, as the mock's `runQuery` settles it — its
 * Results and evidence, or the failure and evidence of a recorded Run that
 * failed part way.
 */
export interface BrowserMockSeededRun {
  readonly input: RunInput;
  readonly runId: string;
  readonly settled: QueryRun | QueryFailedWithEvidence;
}

/** The Session the Browser Mock seeds at startup, and the Runs it seeds beside it. */
export interface BrowserMockSeed {
  readonly overview: DocumentOverview;
  readonly run: QueryRun | undefined;
  /** The Runs seeded after `run`, in order; none unless the page asks for them. */
  readonly furtherRuns: readonly BrowserMockSeededRun[];
}

/** The seeded Runs' duration, as the first seeded Run's: illustrative, not recorded. */
const SEEDED_RUN_MILLIS = 1_842;

/**
 * Whether the page asks to seed every recorded Run (`?seedRuns=recorded`), so
 * the Run page of each Capture Outcome the recording holds can be looked at
 * without typing its statement. A development page alone has the
 * recordings; production builds seed nothing.
 */
function seedsRecordedRuns(): boolean {
  return typeof window !== "undefined"
    && new URLSearchParams(window.location?.search ?? "").get("seedRuns") === "recorded";
}

/**
 * The recorded Runs after the first, replayed as the mock's `runQuery`
 * replays them: the recorded statement with metrics off, then each Run of a
 * statement of its own the recording holds — the one that failed part way
 * and the one whose metrics were not kept.
 */
export async function recordedFurtherRuns(overview: DocumentOverview, recorded: RecordedQuery): Promise<BrowserMockSeededRun[]> {
  const inputs: RunInput[] = [
    { sql: recorded.sql, captureProfile: { runtimeMetrics: "off" } },
    ...[recorded.partial, recorded.notKept].flatMap((run) => (
      run === undefined ? [] : [{ sql: run.sql, captureProfile: { runtimeMetrics: "collect" as const } }]
    )),
  ];
  const runs: BrowserMockSeededRun[] = [];
  for (const [index, input] of inputs.entries()) {
    const runId = `mock-run-seeded-${index + 2}`;
    try {
      const settled = await browserMockDocumentQueryRun(overview, {
        runId, sql: input.sql, durationMs: SEEDED_RUN_MILLIS, captureProfile: input.captureProfile,
      });
      runs.push({ input, runId, settled });
    } catch (error) {
      // A recording that does not decode seeds no Run.
      if (error instanceof QueryFailedWithEvidence) runs.push({ input, runId, settled: error });
    }
  }
  return runs;
}

let seed: Promise<BrowserMockSeed | null> | null = null;

/**
 * The one Session the Browser Mock seeds at startup: the recorded Open of the
 * first selected plugin that has a recording, published as its producer
 * publishes it, with the recorded Query as its Run when the build compiles
 * Query — and, when the page asks, every other recorded Run after it. A
 * build with no recording starts empty.
 */
export function loadBrowserMockSeed(): Promise<BrowserMockSeed | null> {
  seed ??= (async () => {
    for (const manifest of SELECTED_PLUGIN_MANIFESTS) {
      let template: DocumentOverview;
      try {
        template = await browserMockDocumentOverview(manifest.targetKind);
      } catch {
        continue;
      }
      const overview = freshMockOverview(template);
      const recorded = BUILD_QUERY ? await browserMockRecordedQuery(manifest.targetKind) : null;
      // The seeded Run is accepted as a newly opened file's are: metrics
      // collected (ADR-0180 decision 9).
      const run = recorded === null ? undefined : await browserMockDocumentQueryRun(overview, {
        runId: "mock-run-seeded",
        sql: recorded.sql,
        durationMs: SEEDED_RUN_MILLIS,
        captureProfile: { runtimeMetrics: "collect" },
      }).catch(() => undefined);
      const furtherRuns = recorded !== null && run !== undefined && seedsRecordedRuns()
        ? await recordedFurtherRuns(overview, recorded) : [];
      return { overview, run, furtherRuns };
    }
    return null;
  })();
  return seed;
}
export const browserWorkspaceRoots = new Set<string>();
export const browserMountedWorkspaceRoots = new Map<string, WorkspaceRoot>();
let browserBoundRoot: WorkspaceRoot | null = null;
let openCopyPreviewProtocol: HostCopyProtocol | null = null;

export function setBrowserWindowWorkspaceRoot(root: WorkspaceRoot | null): void { browserBoundRoot = root; }
export function forgetBrowserWindowWorkspaceRoot(rootId: string): void {
  if (browserBoundRoot?.rootId === rootId) browserBoundRoot = null;
  for (const [lease, view] of browserStorageViews) if (view.rootId === rootId) browserStorageViews.delete(lease);
}

/** Two configured Mounts, one active Root: the normal Workspace lifetime. */
export function browserOpenCopyPreviewRoot(): WorkspaceRoot | null {
  const params = new URLSearchParams(typeof window === "undefined" ? "" : window.location?.search ?? "");
  if (!storageBrowserPreview() || params.get("storageBrowserScenario") !== "openCopy") return null;
  const protocol = params.get("openCopyProtocol") === "ftps" ? "ftps" : "sftp";
  if (openCopyPreviewProtocol !== protocol) {
    seedStorageBrowserPreviewConnections();
    browserConnectionRegistry = { ...browserConnectionRegistry, connections: browserConnectionRegistry.connections.map((connection) => {
      if (connection.connectionId === "connection.mock.sftp" && connection.hostKeyObservation) {
        const observed = connection.hostKeyObservation;
        const { hostKeyObservation: _observation, ...rest } = connection;
        return { ...rest, hostKeyTrust: { host: observed.host, port: observed.port, algorithm: observed.algorithm,
          fingerprint: observed.fingerprint, trustEpoch: 1, confirmedAtUnixMs: observed.observedAtUnixMs } };
      }
      if (connection.connectionId === "connection.mock.ftps" && connection.certificateObservation) {
        const observed = connection.certificateObservation;
        const { certificateObservation: _observation, ...rest } = connection;
        return { ...rest, certificateTrust: { host: observed.host, port: observed.port, fingerprint: observed.fingerprint,
          facts: observed.facts, trustEpoch: 1, confirmedAtUnixMs: observed.observedAtUnixMs } };
      }
      return connection;
    }) };
    const sftp = browserSftpMountedRoot("mount.mock.sftp.exports");
    const ftps = browserFtpsMountedRoot("mount.mock.ftps.outbox");
    for (const root of [sftp, ftps]) if (root) {
      browserWorkspaceRoots.add(root.rootId);
      browserMountedWorkspaceRoots.set(root.rootId, root);
    }
    browserBoundRoot = protocol === "ftps" ? ftps : sftp;
    openCopyPreviewProtocol = protocol;
  }
  return browserBoundRoot;
}

/** D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正. Mock display only. */
export const BROWSER_MOCK_COPY_LIMIT_BYTES = 512 * 1024 * 1024;

/** The mock observation port's retained views; these references grant no native access. */
const browserStorageViews = new Map<string, { rootId: string; epoch: number; entries: readonly BrowserEntry[] }>();
export function rememberBrowserStorageView(rootId: string, view: BrowserViewRef, entries: readonly BrowserEntry[]): void {
  browserStorageViews.set(view.lease, { rootId, epoch: view.epoch, entries });
}
export function forgetBrowserStorageView(lease: string): void { browserStorageViews.delete(lease); }

/** Finite illustrative Job events, not measured reads or native integration evidence. */
export function browserMockCopyEvents(jobId: string, size: number, fail = false): FormatJobEvent[] {
  return [
    { kind: "submitted", jobId },
    ...[0, Math.floor(size / 4), Math.floor(size / 2), size].map((completed): FormatJobEvent => ({
      kind: "progress", jobId, state: "copyingSource", completed: String(completed), total: String(size),
    })),
    ...(fail ? [{ kind: "failed", jobId, code: "sourceChangedDuringCapture", subject: "capturedCopy" } as const]
      : [{ kind: "progress", jobId, state: "running" } as const]),
  ];
}

interface BrowserCopyOrigin {
  readonly root: WorkspaceRoot;
  readonly entry: BrowserEntry & { readonly size: number };
  readonly limitBytes: number;
  readonly protocol: HostCopyProtocol;
  readonly key: string;
}

async function replayBrowserCopy(origin: BrowserCopyOrigin, openRequestId: string): Promise<SourceOpenResult> {
  return browserOpen(openRequestId, async (control) => {
    for (const event of browserMockCopyEvents(openRequestId, origin.entry.size, origin.entry.name.display === "copy-fails.parquet")) {
      control.event(event);
      await control.wait(650);
    }
    const recording = await (await fetchRecordedFixture("parquet", "captured-copy-open.json")).json();
    const decoded = decodeOpenDocument(recording, { targetKind: "parquetFile" });
    if (decoded.fileSize === undefined) throw new Error("captureSizeUnavailable");
    const access: Extract<SourceAccess, { kind: "capturedCopy" }> = { kind: "capturedCopy", protocol: origin.protocol,
      sizeBytes: decoded.fileSize, contentRevision: decoded.sourceRevision, lengthBasis: "exact" };
    const overview = freshMockOverview({ ...decoded, sourceAccess: access }, origin.entry.displayId);
    browserSessions.set(overview.sessionId, { ...browserSession(overview.sessionId), copyOrigin: origin });
    return { kind: "opened", overview };
  }, 0, discardBrowserOpenResult);
}

/** Ordinary Browser rows replay their producer's recorded Open through the same view reference. */
export async function browserOpenStorageSelection(selection: BrowserOpenSelection, openRequestId: string, options: Pick<import("../types").StorageBrowserOpenOptions, "intent" | "formatId"> = {}): Promise<SourceOpenResult> {
  const view = browserStorageViews.get(selection.view.lease);
  const entry = view?.epoch === selection.view.epoch ? view.entries.find((item) => item.displayId === selection.displayId) : undefined;
  const root = browserBoundRoot;
  if (!root || root.rootId !== view?.rootId || !entry || entry.kind !== "file"
    || root.remote?.fileOpen.kind === "none" || root.remote?.fileOpen.kind === "copy"
    || (!options.formatId && (entry.recognition.kind !== "candidates" || entry.recognition.candidates.length !== 1))) throw new Error("storageBrowserOpenUnavailable");
  const format = options.formatId ?? (entry.recognition.kind === "candidates" ? entry.recognition.candidates[0]?.formatId : undefined);
  if (!format || !isBuiltFormatId(format)) throw new Error("storageBrowserOpenUnavailable");
  const target = targetKindOfFormat(format);
  if (!target) throw new Error("storageBrowserOpenUnavailable");
  const key = JSON.stringify([root.rootId, root.remote?.connectionRevision, selection.view.lease, entry.displayId, entry.observationGeneration]);
  const existing = [...browserSessions.values()].find((item) => item.entryId === key);
  if (options.intent !== "fresh" && existing?.overview.worker && existing.overview.sourceAccess) return { kind: "focusSession", attachment: {
    sessionHandle: existing.overview.sessionId, sourceReference: `mock-browser-source-${existing.overview.sessionId}`,
    worker: existing.overview.worker, sourceAccess: { kind: "direct" },
  } };
  return browserOpen(openRequestId, async () => {
    const recorded = await browserMockDocumentOverview(target);
    let sourceAccess: SourceAccess = { kind: "local" };
    if (root.remote) {
      if (mockRemoteSourceAccess.kind !== "remote") throw new Error("Mock remote source fixture is invalid");
      sourceAccess = {
        ...mockRemoteSourceAccess,
        connectionId: root.remote.connectionId,
        connectionName: root.remote.connectionName,
        connectionRevision: root.remote.connectionRevision,
        transport: root.remote.transport,
        httpWarning: root.remote.transport === "httpCleartext",
      };
    }
    return { kind: "opened", overview: freshMockOverview({ ...recorded, sourceAccess }, key) };
  }, 260, discardBrowserOpenResult);
}

/** The Open Copy preview replays the real recorded Document unchanged. */
export async function browserOpenStorageCopy(selection: BrowserOpenSelection, openRequestId: string, copy: BrowserSourceCopy): Promise<SourceOpenResult> {
  const view = browserStorageViews.get(selection.view.lease);
  const entry = view?.epoch === selection.view.epoch ? view.entries.find((item) => item.displayId === selection.displayId) : undefined;
  const root = view ? browserMountedWorkspaceRoots.get(view.rootId) : undefined;
  if (!storageBrowserPreview() || !root || !entry || selection.kind !== "currentNameBinding") throw new Error("unsupportedPath");
  if (root.remote?.fileOpen.kind !== "copy" || root.remote.fileOpen.limitBytes !== copy.limitBytes) throw new Error("unsupportedPath");
  if (entry.kind !== "file") throw new Error("captureNotRegularFile");
  if (entry.size === undefined) throw new Error("captureSizeUnavailable");
  if (entry.size > copy.limitBytes) throw new Error("captureTooLarge");
  const recognition = entry.recognition;
  const producer = SELECTED_PLUGIN_MANIFESTS.find((manifest) => manifest.sources.some((source) => source === "capturedCopy")
    && recognition.kind === "candidates" && recognition.candidates.some((candidate) => candidate.formatId === manifest.formatId));
  if (!producer || producer.id !== "parquet") throw new Error("unsupportedPath");
  const protocol = root.remote.transport === "sshPinnedHostKey" ? "sftp"
    : root.remote.transport === "ftpsPinnedCertificate" ? "ftps" : null;
  if (!protocol) throw new Error("unsupportedPath");
  const key = JSON.stringify([root.rootId, root.remote.connectionRevision, selection.view.lease,
    entry.displayId, entry.observationGeneration, entry.size, entry.modified]);
  const existing = [...browserSessions.values()].find((session) => session.copyOrigin?.key === key
    && session.overview.sourceAccess?.kind === "capturedCopy");
  if (existing?.overview.worker && existing.overview.sourceAccess?.kind === "capturedCopy") return {
    kind: "focusSession", attachment: { sessionHandle: existing.overview.sessionId,
      sourceReference: `mock-copy-source-${existing.overview.sessionId}`, worker: existing.overview.worker,
      sourceAccess: existing.overview.sourceAccess },
  };
  return replayBrowserCopy({ root, entry: { ...entry, size: entry.size }, protocol, limitBytes: copy.limitBytes, key }, openRequestId);
}

/** Copy Again always captures into a new Session; the old record is immutable. */
export async function browserCopyAgain(sessionId: string, openRequestId: string): Promise<SourceOpenResult> {
  const source = browserSession(sessionId);
  const origin = source.copyOrigin;
  if (!origin || source.overview.sourceAccess?.kind !== "capturedCopy") throw new Error("unsupportedPath");
  const root = browserBoundRoot;
  if (!root || root.rootId !== origin.root.rootId || root.remote?.fileOpen.kind !== "copy"
    || root.remote.connectionRevision !== origin.root.remote?.connectionRevision) throw new Error("connectionChanged");
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === root.remote?.connectionId);
  if (!connection) throw new Error("revoked");
  if (connection.connectionRevision !== root.remote.connectionRevision) throw new Error("connectionChanged");
  return replayBrowserCopy({ ...origin, root, limitBytes: root.remote.fileOpen.limitBytes }, openRequestId);
}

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
export async function mockPick(
  openRequestId: string,
  create: () => PickResult | Promise<PickResult>,
  milliseconds: number,
): Promise<PickResult> {
  return browserOpen(openRequestId, create, milliseconds, discardBrowserOpenResult);
}

/**
 * Publish one new Browser Mock Session from a fixture. A new Open follows the
 * Settings default; Open Latest passes `keepProducer` so the new Session keeps
 * the source Session's plugin.
 */
export function freshMockOverview(
  template: DocumentOverview,
  entryId: string | null = null,
  options: { readonly keepProducer?: boolean } = {},
): DocumentOverview {
  browserSessionSequence += 1;
  const overview = browserMockPublishedOverview({
    ...template,
    sessionId: `${template.sessionId}-open-${browserSessionSequence}`,
  }, options);
  browserSessions.set(overview.sessionId, { entryId, overview });
  return overview;
}

export function browserSession(sessionId: string): BrowserSessionRecord {
  const session = browserSessions.get(sessionId);
  if (!session) throw new Error("Mock Inspection Session is not open");
  return session;
}

export function cloneBrowserConnectionRegistry(): Editable<ConnectionRegistrySnapshot> {
  return JSON.parse(JSON.stringify(browserConnectionRegistry)) as Editable<ConnectionRegistrySnapshot>;
}

export function browserConnectionMutation(
  mutation: ConnectionMutation,
): ConnectionMutationOutcome {
  if (mutation.expectedDocumentRevision !== browserConnectionRegistry.documentRevision) {
    throw new Error("Settings Document Revision is stale");
  }
  if (mutation.kind === "createHdfsConnection" || mutation.kind === "createSftpConnection"
    || mutation.kind === "createFtpsConnection") {
    return { kind: "nativeStaticCredentialHandoffRequired" };
  }
  if (mutation.kind === "replaceFtpsConnectionAccess") {
    const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mutation.connectionId);
    if (!connection || connection.connectionRevision !== mutation.expectedConnectionRevision) throw new Error("Connection Revision is stale");
    if (connection.access.protocol !== "ftps") throw new Error("Connection protocol cannot change");
    return { kind: "nativeStaticCredentialHandoffRequired" };
  }
  if (mutation.kind === "replaceSftpConnectionAccess") {
    const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mutation.connectionId);
    if (!connection || connection.connectionRevision !== mutation.expectedConnectionRevision) throw new Error("Connection Revision is stale");
    if (connection.access.protocol !== "sftp") throw new Error("Connection protocol cannot change");
    return { kind: "nativeStaticCredentialHandoffRequired" };
  }
  if (mutation.kind === "replaceHdfsConnectionAccess") {
    const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mutation.connectionId);
    if (!connection || connection.connectionRevision !== mutation.expectedConnectionRevision) throw new Error("Connection Revision is stale");
    if (connection.access.protocol !== "hdfs") throw new Error("Connection protocol cannot change");
    return { kind: "nativeStaticCredentialHandoffRequired" };
  }
  // Guard before even returning a native AWS credential handoff request.
  if (mutation.kind === "replaceConnectionAccess" || mutation.kind === "createMountedRoot") {
    browserS3Access(mutation.connectionId);
  } else if (mutation.kind === "updateMountedRoot") {
    browserS3MountedScope(mutation.mountId);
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
        access: { protocol: "s3", config: {
          endpoint: mutation.endpoint, addressing: mutation.addressing, transport: mutation.transport,
        } },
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
      connection.access = { protocol: "s3", config: {
        endpoint: mutation.endpoint, addressing: mutation.addressing, transport: mutation.transport,
      } };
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
    case "createHdfsMountedRoot": {
      const connection = next.connections.find((item) => item.connectionId === mutation.connectionId);
      if (!connection || connection.access.protocol !== "hdfs") throw new Error("HDFS Connection is required");
      if (next.mountedRoots.length >= 1024 || next.mountedRoots.filter((item) => item.connectionId === mutation.connectionId).length >= 32) {
        throw new Error("Mounted Root limit reached");
      }
      browserMountSequence += 1;
      const mountId = `mount.browser.${browserMountSequence}`;
      next.mountedRoots.push({ mountId, connectionId: mutation.connectionId, displayName: mutation.displayName,
        root: { protocol: "hdfs", config: { ...mutation.root } } });
      target = { kind: "mountedRoot", mountId, connectionId: mutation.connectionId };
      break;
    }
    case "updateHdfsMountedRoot": {
      const mounted = next.mountedRoots.find((item) => item.mountId === mutation.mountId);
      const connection = next.connections.find((item) => item.connectionId === mounted?.connectionId);
      if (!mounted || mounted.root.protocol !== "hdfs" || connection?.access.protocol !== "hdfs") throw new Error("HDFS Mounted Root is required");
      mounted.displayName = mutation.displayName;
      mounted.root = { protocol: "hdfs", config: { ...mutation.root } };
      target = { kind: "mountedRoot", mountId: mounted.mountId, connectionId: mounted.connectionId };
      break;
    }
    case "createSftpMountedRoot": {
      const connection = next.connections.find((item) => item.connectionId === mutation.connectionId);
      if (!connection || connection.access.protocol !== "sftp") throw new Error("SFTP Connection is required");
      if (next.mountedRoots.length >= 1024 || next.mountedRoots.filter((item) => item.connectionId === mutation.connectionId).length >= 32) {
        throw new Error("Mounted Root limit reached");
      }
      browserMountSequence += 1;
      const mountId = `mount.browser.${browserMountSequence}`;
      next.mountedRoots.push({ mountId, connectionId: mutation.connectionId, displayName: mutation.displayName,
        root: { protocol: "sftp", config: { ...mutation.root } } });
      target = { kind: "mountedRoot", mountId, connectionId: mutation.connectionId };
      break;
    }
    case "updateSftpMountedRoot": {
      const mounted = next.mountedRoots.find((item) => item.mountId === mutation.mountId);
      const connection = next.connections.find((item) => item.connectionId === mounted?.connectionId);
      if (!mounted || mounted.root.protocol !== "sftp" || connection?.access.protocol !== "sftp") throw new Error("SFTP Mounted Root is required");
      mounted.displayName = mutation.displayName;
      mounted.root = { protocol: "sftp", config: { ...mutation.root } };
      target = { kind: "mountedRoot", mountId: mounted.mountId, connectionId: mounted.connectionId };
      break;
    }
    case "createFtpsMountedRoot": {
      const connection = next.connections.find((item) => item.connectionId === mutation.connectionId);
      if (!connection || connection.access.protocol !== "ftps") throw new Error("FTPS Connection is required");
      if (next.mountedRoots.length >= 1024 || next.mountedRoots.filter((item) => item.connectionId === mutation.connectionId).length >= 32) {
        throw new Error("Mounted Root limit reached");
      }
      browserMountSequence += 1;
      const mountId = `mount.browser.${browserMountSequence}`;
      next.mountedRoots.push({ mountId, connectionId: mutation.connectionId, displayName: mutation.displayName,
        root: { protocol: "ftps", config: { ...mutation.root } } });
      target = { kind: "mountedRoot", mountId, connectionId: mutation.connectionId };
      break;
    }
    case "updateFtpsMountedRoot": {
      const mounted = next.mountedRoots.find((item) => item.mountId === mutation.mountId);
      const connection = next.connections.find((item) => item.connectionId === mounted?.connectionId);
      if (!mounted || mounted.root.protocol !== "ftps" || connection?.access.protocol !== "ftps") throw new Error("FTPS Mounted Root is required");
      mounted.displayName = mutation.displayName;
      mounted.root = { protocol: "ftps", config: { ...mutation.root } };
      target = { kind: "mountedRoot", mountId: mounted.mountId, connectionId: mounted.connectionId };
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
        root: { protocol: "s3", config: {
          bucket: mutation.bucket, prefix: mutation.prefix, regionBinding: mutation.regionBinding,
        } },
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
      mountedRoot.root = { protocol: "s3", config: {
        bucket: mutation.bucket, prefix: mutation.prefix, regionBinding: mutation.regionBinding,
      } };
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


function browserSftpConnection(connectionId: string) {
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === connectionId);
  if (!connection || connection.access.protocol !== "sftp") throw new Error("SFTP Connection is unknown");
  return connection;
}

/**
 * The preview's stand-in for the native host-key sheet: it accepts the
 * observation it holds. Nothing here is a native confirmation.
 */
export function browserSftpHostKeyConfirmation(
  request: SftpHostKeyConfirmationRequest,
): SftpHostKeyConfirmationOutcome {
  if (request.expectedDocumentRevision !== browserConnectionRegistry.documentRevision) {
    throw new Error("Settings Document Revision is stale");
  }
  const connection = browserSftpConnection(request.connectionId);
  const observation = connection.hostKeyObservation;
  if (!observation || observation.observationId !== request.observationId) {
    throw new Error("sftpHostKeyObservationStale");
  }
  if (observation.kind === "certificateRefused") throw new Error("sftpHostKeyNotConfirmable");
  const next = cloneBrowserConnectionRegistry();
  const target = next.connections.find((item) => item.connectionId === request.connectionId);
  if (!target) throw new Error("SFTP Connection is unknown");
  target.hostKeyTrust = {
    host: observation.host,
    port: observation.port,
    algorithm: observation.algorithm,
    fingerprint: observation.fingerprint,
    trustEpoch: (connection.hostKeyTrust?.trustEpoch ?? 0) + 1,
    confirmedAtUnixMs: Date.now(),
  };
  delete target.hostKeyObservation;
  next.documentRevision += 1;
  browserConnectionRegistry = next;
  return {
    kind: "confirmed",
    documentRevision: next.documentRevision,
    changed: true,
    target: {
      kind: "connection",
      connectionId: target.connectionId,
      connectionRevision: target.connectionRevision,
      credentialBindingId: target.credentialBindingId,
    },
  };
}

export function browserSftpHostKeyClear(request: SftpHostKeyClearRequest): void {
  const connection = browserSftpConnection(request.connectionId);
  if (connection.hostKeyObservation?.observationId !== request.observationId) {
    throw new Error("sftpHostKeyObservationStale");
  }
  const next = cloneBrowserConnectionRegistry();
  const target = next.connections.find((item) => item.connectionId === request.connectionId);
  if (target) delete target.hostKeyObservation;
  browserConnectionRegistry = next;
}

/**
 * Whether a Connection Check is the preview's local-only SFTP check (WP10b):
 * as natively, it reads nothing remote and is refused without the opt-in
 * path. `false` for another protocol.
 */
export function browserSftpConnectionCheck(connectionId: string): boolean {
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === connectionId);
  if (!connection || connection.access.protocol !== "sftp") return false;
  if (!storageBrowserPreview()) throw new Error("unsupportedConnectionProtocol");
  return true;
}

/**
 * An SFTP Mount opened in the Browser Mock: in the Storage Browser preview,
 * a remote-directory Root with illustrative Open Copy consent; elsewhere
 * refused as natively without the opt-in path. No native copy is exercised.
 * `null` when the Mount is not SFTP.
 */
export function browserSftpMountedRoot(mountId: string): WorkspaceRoot | null {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === mountId);
  if (!mounted || mounted.root.protocol !== "sftp") return null;
  const connection = browserSftpConnection(mounted.connectionId);
  if (!storageBrowserPreview() || connection.access.protocol !== "sftp") {
    throw new Error("unsupportedConnectionProtocol");
  }
  const { host, port, username } = connection.access.config;
  return {
    kind: "remoteDirectory",
    // A Browser reference, as a native Root id is: the preview's Storage
    // Browser lists it, as the opt-in path does natively.
    rootId: `mock-sftp-root-${mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`,
    displayName: mounted.displayName,
    displayPath: `sftp://${username}@${host.includes(":") ? `[${host}]` : host}:${port}${mounted.root.config.absolutePath}`,
    remote: {
      mountId,
      connectionId: connection.connectionId,
      connectionName: connection.displayName,
      connectionRevision: connection.connectionRevision,
      transport: "sshPinnedHostKey",
      fileOpen: { kind: "copy", limitBytes: BROWSER_MOCK_COPY_LIMIT_BYTES },
    },
  };
}

/** The preview's Mounted Root Check: an unresolved key stops it, as natively. */
export function browserSftpMountedRootCheck(request: SftpMountedRootCheckRequest): SftpMountedRootCheckResponse {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === request.mountId);
  if (!mounted || mounted.root.protocol !== "sftp") throw new Error("SFTP Mounted Root is unknown");
  const connection = browserSftpConnection(mounted.connectionId);
  if (connection.connectionRevision !== request.connectionRevision) throw new Error("staleConnectionRevision");
  const trusted = connection.hostKeyTrust !== undefined && connection.hostKeyObservation === undefined;
  return {
    requestId: request.requestId,
    mountId: request.mountId,
    absolutePath: mounted.root.config.absolutePath,
    connectionRevision: request.connectionRevision,
    trustEpoch: connection.hostKeyTrust?.trustEpoch ?? 0,
    outcome: trusted
      ? { kind: "directory", proof: mounted.root.config.absolutePath === "/" ? "opendir" : "lstat" }
      : { kind: "refused", issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } },
  };
}

function browserFtpsConnection(connectionId: string) {
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === connectionId);
  if (!connection || connection.access.protocol !== "ftps") throw new Error("FTPS Connection is unknown");
  return connection;
}

/**
 * The preview's stand-in for the native certificate sheet (WP11b): it
 * accepts the observation it holds. Nothing here is a native confirmation.
 */
export function browserFtpsCertificateConfirmation(
  request: FtpsCertificateConfirmationRequest,
): FtpsCertificateConfirmationOutcome {
  if (request.expectedDocumentRevision !== browserConnectionRegistry.documentRevision) {
    throw new Error("Settings Document Revision is stale");
  }
  const connection = browserFtpsConnection(request.connectionId);
  const observation = connection.certificateObservation;
  if (!observation || observation.observationId !== request.observationId) {
    throw new Error("ftpsCertificateObservationStale");
  }
  const next = cloneBrowserConnectionRegistry();
  const target = next.connections.find((item) => item.connectionId === request.connectionId);
  if (!target) throw new Error("FTPS Connection is unknown");
  target.certificateTrust = {
    host: observation.host,
    port: observation.port,
    fingerprint: observation.fingerprint,
    facts: { ...observation.facts, subjectAlternativeNames: [...observation.facts.subjectAlternativeNames] },
    trustEpoch: (connection.certificateTrust?.trustEpoch ?? 0) + 1,
    confirmedAtUnixMs: Date.now(),
  };
  delete target.certificateObservation;
  next.documentRevision += 1;
  browserConnectionRegistry = next;
  return {
    kind: "confirmed",
    documentRevision: next.documentRevision,
    changed: true,
    target: {
      kind: "connection",
      connectionId: target.connectionId,
      connectionRevision: target.connectionRevision,
      credentialBindingId: target.credentialBindingId,
    },
  };
}

export function browserFtpsCertificateClear(request: FtpsCertificateClearRequest): void {
  const connection = browserFtpsConnection(request.connectionId);
  if (connection.certificateObservation?.observationId !== request.observationId) {
    throw new Error("ftpsCertificateObservationStale");
  }
  const next = cloneBrowserConnectionRegistry();
  const target = next.connections.find((item) => item.connectionId === request.connectionId);
  if (target) delete target.certificateObservation;
  browserConnectionRegistry = next;
}

/**
 * Whether a Connection Check is the preview's local-only FTPS check
 * (WP11b): as natively, it reads nothing remote and is refused without the
 * opt-in path. `false` for another protocol.
 */
export function browserFtpsConnectionCheck(connectionId: string): boolean {
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === connectionId);
  if (!connection || connection.access.protocol !== "ftps") return false;
  if (!storageBrowserPreview()) throw new Error("unsupportedConnectionProtocol");
  return true;
}

/**
 * An FTPS Mount opened in the Browser Mock: in the Storage Browser preview,
 * a remote-directory Root with the pinned-certificate transport and an
 * illustrative Open Copy profile; elsewhere refused as natively without the
 * opt-in path. `null` when the Mount is not FTPS.
 */
export function browserFtpsMountedRoot(mountId: string): WorkspaceRoot | null {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === mountId);
  if (!mounted || mounted.root.protocol !== "ftps") return null;
  const connection = browserFtpsConnection(mounted.connectionId);
  if (!storageBrowserPreview() || connection.access.protocol !== "ftps") {
    // As the SFTP stand-in: a readable refusal (the Open button is disabled then).
    throw new Error("unsupportedConnectionProtocol");
  }
  const { host, port, username } = connection.access.config;
  return {
    kind: "remoteDirectory",
    rootId: `mock-ftps-root-${mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`,
    displayName: mounted.displayName,
    displayPath: `ftps://${username}@${host.includes(":") ? `[${host}]` : host}:${port}${mounted.root.config.absolutePath}`,
    remote: {
      mountId,
      connectionId: connection.connectionId,
      connectionName: connection.displayName,
      connectionRevision: connection.connectionRevision,
      transport: "ftpsPinnedCertificate",
      fileOpen: { kind: "copy", limitBytes: BROWSER_MOCK_COPY_LIMIT_BYTES },
    },
  };
}

/**
 * The preview outcome a screenshot asks for with `&ftpsCheck=`, else none
 * (presentation only; native decides every outcome).
 */
function previewFtpsCheckOutcome(): FtpsMountedRootCheckResponse["outcome"] | null {
  if (typeof window === "undefined") return null;
  const requested = new URLSearchParams(window.location?.search ?? "").get("ftpsCheck");
  switch (requested) {
    case "truncated":
      return { kind: "directory", completeness: "knownTruncated", entries: 12, omittedNames: 1, serverTruncated: true };
    case "firstBatch":
      return { kind: "directory", completeness: "firstBatchOnly", entries: 501, omittedNames: 0, serverTruncated: false };
    case "interrupted":
      return { kind: "interrupted", entries: 0,
        issue: { code: "protocol", recovery: "explicitRetry", message: "Protocol" } };
    case "notDirectory":
      return { kind: "notDirectory", entryKind: "file" };
    case "dataCertificate":
      return { kind: "notQualified", finding: "dataCertificateMismatch",
        issue: { code: "unsupportedPath", recovery: "explicitRetry", message: "UnsupportedPath",
          qualificationReason: "tlsListingNotQualified" } };
    case "keyNotProven":
      return { kind: "refused", cause: "certificateKeyNotProven",
        issue: { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } };
    case "budget":
      return { kind: "refused", cause: "attemptBudget",
        issue: { code: "limit", recovery: "awaitCapacityOrScopeChange", message: "Limit" } };
    default:
      return null;
  }
}

/**
 * The preview's FTPS Mounted Root Check: an unresolved certificate stops
 * it at the control connection (or before it, while a review waits), and a
 * trusted one lists the path as at most what the server reported, as
 * natively.
 */
export function browserFtpsMountedRootCheck(request: FtpsMountedRootCheckRequest): FtpsMountedRootCheckResponse {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) => item.mountId === request.mountId);
  if (!mounted || mounted.root.protocol !== "ftps") throw new Error("FTPS Mounted Root is unknown");
  const connection = browserFtpsConnection(mounted.connectionId);
  if (connection.connectionRevision !== request.connectionRevision) throw new Error("staleConnectionRevision");
  const trusted = connection.certificateTrust !== undefined && connection.certificateObservation === undefined;
  const issue = { code: "trustChanged", recovery: "awaitTrustRepair", message: "TrustChanged" } as const;
  return {
    requestId: request.requestId,
    mountId: request.mountId,
    absolutePath: mounted.root.config.absolutePath,
    connectionRevision: request.connectionRevision,
    trustEpoch: connection.certificateTrust?.trustEpoch ?? 0,
    outcome: !trusted
      ? { kind: "refused", cause: connection.certificateObservation ? "certificateAwaitingReview" : "certificateObserved", issue }
      : previewFtpsCheckOutcome()
        ?? { kind: "directory", completeness: "serverReported", entries: 12, omittedNames: 0, serverTruncated: false },
  };
}

/**
 * The preview's trust state of an FTPS Root it lists (WP11b review):
 * whether that Root's Connection trusts its certificate with nothing to
 * review. `null` for a Root that is not one of the preview's FTPS Mounts.
 */
export function browserFtpsRootTrusted(rootId: string): boolean | null {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) =>
    item.root.protocol === "ftps" && rootId === `mock-ftps-root-${item.mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`);
  if (!mounted) return null;
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mounted.connectionId);
  return connection?.certificateTrust !== undefined && connection.certificateObservation === undefined;
}

/** SFTP's equivalent first-contact gate for the presentation-only listing. */
export function browserSftpRootTrusted(rootId: string): boolean | null {
  const mounted = browserConnectionRegistry.mountedRoots.find((item) =>
    item.root.protocol === "sftp" && rootId === `mock-sftp-root-${item.mountId.replace(/[^A-Za-z0-9_-]/g, "-")}`);
  if (!mounted) return null;
  const connection = browserConnectionRegistry.connections.find((item) => item.connectionId === mounted.connectionId);
  return connection?.hostKeyTrust !== undefined && connection.hostKeyObservation === undefined;
}

/** Bumps and returns `browserBucketCursorSequence`. */
export function nextBrowserBucketCursor(): number {
  browserBucketCursorSequence += 1;
  return browserBucketCursorSequence;
}

/** Bumps and returns `browserRunSequence`. */
export function nextBrowserRun(): number {
  browserRunSequence += 1;
  return browserRunSequence;
}

/** Replaces the whole snapshot; a settings reset is not an edit. */
export function replaceBrowserConnectionRegistry(
  next: ConnectionRegistrySnapshot,
): void {
  browserConnectionRegistry = next;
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
