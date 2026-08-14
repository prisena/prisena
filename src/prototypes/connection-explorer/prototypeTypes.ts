import type { ReactNode } from "react";

export type ConnectionId = "connection-prod" | "connection-silo" | "connection-public" | string;
export type RootId = "root-warehouse" | "root-events" | "root-silo" | string;

export type CredentialSource =
  | "keychainStatic"
  | "environmentOnly"
  | "sharedStaticProfile"
  | "anonymous";

export type CredentialAvailability =
  | "unchecked"
  | "ready"
  | "locked"
  | "unavailable"
  | "expired"
  | "misconfigured"
  | "revoked";

export interface PrototypeConnection {
  id: ConnectionId;
  revision: string;
  name: string;
  endpoint: string;
  region: string;
  transport: "https" | "http";
  source: CredentialSource;
  profileName?: string;
  availability: CredentialAvailability;
  endpointState: "unchecked" | "reachable" | "unavailable";
  checkState: "idle" | "checking";
  previousRevisionCount: number;
}

export interface PrototypeTarget {
  id: string;
  name: string;
  kind: "folder" | "parquet" | "paimon";
  open: boolean;
}

export interface PrototypeRoot {
  id: RootId;
  connectionId: ConnectionId;
  bucket: string;
  prefix: string;
  region: string;
  status: "unchecked" | "ready" | "loading" | "error" | "credentialUnavailable";
  error?: string;
  targets: PrototypeTarget[];
}

export type DiscoveryOutcome =
  | "idle"
  | "loading"
  | "available"
  | "permissionDenied"
  | "unsupported"
  | "failed"
  | "staleDiscarded";

export interface PrototypeState {
  connections: PrototypeConnection[];
  roots: PrototypeRoot[];
  selectedConnectionId: ConnectionId;
  selectedRootId: RootId;
  activeTargetId: string | null;
  openTargetIds: string[];
  discovery: {
    requestId: string | null;
    connectionId: ConnectionId | null;
    revision: string | null;
    outcome: DiscoveryOutcome;
    page: number;
    hasNextPage: boolean;
  };
  overlay: "none" | "connectionEditor" | "nativeCredential" | "mountRoot" | "deleteConnection";
  announcement: string;
  lastEvent: string;
}

export interface PrototypeMountDraft {
  connectionId: ConnectionId;
  bucket: string;
  prefix: string;
  region: string;
}

export interface PrototypeActions {
  selectConnection(id: ConnectionId): void;
  selectRoot(id: RootId): void;
  createConnection(triggerId: string): void;
  editConnection(id: ConnectionId, triggerId: string): void;
  requestDeleteConnection(id: ConnectionId, triggerId: string): void;
  checkConnection(id: ConnectionId): void;
  retryConnection(id: ConnectionId): void;
  revokePreviousRevisions(id: ConnectionId): void;
  mountRoot(id: ConnectionId, triggerId: string): void;
  startDiscovery(id: ConnectionId, page?: number): void;
  setDiscoveryOutcome(id: ConnectionId, outcome: DiscoveryOutcome, page?: number): void;
  commitMount(draft: PrototypeMountDraft): void;
  refreshRoot(id: RootId): void;
  removeRoot(id: RootId, triggerId: string): void;
  activateTarget(rootId: RootId, targetId: string): void;
  openConnectionCenter(triggerId: string): void;
  openQuickMount(triggerId: string): void;
}

export interface VariantProps {
  state: PrototypeState;
  actions: PrototypeActions;
  statusBadge(value: CredentialAvailability | PrototypeRoot["status"]): ReactNode;
  sourceLabel(value: CredentialSource): string;
}
