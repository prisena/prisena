import type { RetainedRun } from "../types";
import {
  PluginPerformanceLog, pluginPerformanceLog, safePluginPerformanceId,
  recordPluginPerformanceDuration, type PluginPerformanceStage
} from "../api/pluginPerformance";
import { sessionIsLive, type InspectorWorkspaceState } from "./workspaceState";

export const RETENTION_SCAN_LIMIT = 4096;
const MAX_RECORDED_BYTES = 1024 * 1024 * 1024;
export interface PluginRetentionReading {
  readonly providerId?: string;
  readonly sessions: number;
  readonly liveSessions: number;
  readonly fileTabs: number;
  readonly runTabs: number;
  readonly latestReferences: number;
  readonly logicalRuns: number;
  readonly runObjects: number;
  readonly payloadObjects: number;
  readonly encodedBytes: number;
  readonly unknownEncodedRuns: number;
}
export interface PluginRetentionSnapshot {
  readonly providers: readonly PluginRetentionReading[];
  readonly truncated: boolean;
  readonly activeLeases: number;
}

/** Workbench references only. Does not traverse, serialize, retain or estimate
 * the private payload's heap. Owner projections may share objects across realms;
 * this reading never invents additional copies. */
export function inspectPluginRetention(state: InspectorWorkspaceState, activeLeases = 0): PluginRetentionSnapshot {
  const groups = new Map<string, {
    reading: { -readonly [K in keyof PluginRetentionReading]: PluginRetentionReading[K] };
    logical: Set<string>; runs: Set<object>; payloads: Set<object>;
  }>();
  const group = (provider: string | undefined) => {
    const key = safePluginPerformanceId(provider) ?? "";
    let current = groups.get(key);
    if (!current) {
      current = {
        reading: {
          ...(key ? { providerId: key } : {}), sessions: 0, liveSessions: 0,
          fileTabs: 0, runTabs: 0, latestReferences: 0, logicalRuns: 0, runObjects: 0,
          payloadObjects: 0, encodedBytes: 0, unknownEncodedRuns: 0
        }, logical: new Set(), runs: new Set(), payloads: new Set()
      };
      groups.set(key, current);
    }
    return current;
  };
  const addRun = (run: RetainedRun, role: "runTabs" | "latestReferences", owner?: string) => {
    const plugin = "kind" in run && run.kind === "plugin" ? run : null;
    const current = group(plugin?.providerId ?? owner);
    current.reading[role] += 1;
    current.runs.add(run);
    const payload = plugin?.privateResult;
    current.payloads.add(payload !== null && typeof payload === "object" ? payload : run);
    if (!current.logical.has(run.runId)) {
      current.logical.add(run.runId);
      const bytes = plugin?.encodedPayloadBytes;
      if (bytes !== undefined && Number.isSafeInteger(bytes) && bytes >= 0 && bytes <= 64 * 1024 * 1024) current.reading.encodedBytes += bytes;
      else current.reading.unknownEncodedRuns += 1;
    }
  };
  let visited = 0;
  let truncated = false;
  for (const id in state.sessions) {
    if (!Object.hasOwn(state.sessions, id)) continue;
    if (++visited > RETENTION_SCAN_LIMIT) { truncated = true; break; }
    const session = state.sessions[id]!;
    const provider = session.worker?.workerGroupId ?? session.overview.worker?.workerGroupId;
    const current = group(provider);
    current.reading.sessions += 1;
    current.reading.liveSessions += Number(sessionIsLive(session));
    if (session.latestRun) addRun(session.latestRun, "latestReferences", provider);
  }
  for (const id in state.tabs) {
    if (!Object.hasOwn(state.tabs, id)) continue;
    if (++visited > RETENTION_SCAN_LIMIT) { truncated = true; break; }
    const tab = state.tabs[id]!;
    if (tab.kind !== "file" && tab.kind !== "run") continue;
    const session = state.sessions[tab.sessionId];
    const provider = session?.worker?.workerGroupId ?? session?.overview.worker?.workerGroupId;
    if (tab.kind === "run") addRun(tab.run, "runTabs", provider);
    else group(provider).reading.fileTabs += 1;
  }
  return Object.freeze({
    truncated, activeLeases,
    providers: Object.freeze([...groups.values()].map(({ reading, logical, runs, payloads }) => Object.freeze({
      ...reading, logicalRuns: logical.size, runObjects: runs.size, payloadObjects: payloads.size,
    })))
  });
}

const retentionActions = new Set(["session/opened", "run/succeeded", "session/close-started",
  "session/close-succeeded", "session/close-failed", "tab/close", "tab/move", "tab/split",
  "editor-window/detach", "editor-window/return", "editor-window/move-tab", "workers/directory-applied"]);
const metricStages: readonly [keyof Omit<PluginRetentionReading, "providerId" | "encodedBytes">, PluginPerformanceStage][] = [
  ["sessions", "retainedSessions"], ["liveSessions", "retainedLiveSessions"], ["fileTabs", "retainedFileTabs"],
  ["runTabs", "retainedRunTabs"], ["latestReferences", "retainedLatestReferences"], ["logicalRuns", "retainedLogicalRuns"],
  ["runObjects", "retainedRunObjects"], ["payloadObjects", "retainedPayloadObjects"], ["unknownEncodedRuns", "retainedUnknownBytes"],
];

/** One bounded, clearable existing log. The recorder retains no Workspace or Run. */
export function createPluginRetentionRecorder(log: PluginPerformanceLog = pluginPerformanceLog) {
  let realmId: string | undefined;
  let sequence = 0;
  let providers = new Set<string>();
  return (action: string, state: InspectorWorkspaceState, leases: number) => {
    if (!log.enabled || !retentionActions.has(action)) return;
    try {
      realmId ??= `retention.${Date.now().toString(36)}.${Math.random().toString(36).slice(2, 12)}`;
      const snapshot = inspectPluginRetention(state, leases);
      const attemptId = `${realmId}.${++sequence}`;
      const seen = new Set(snapshot.providers.map(reading => reading.providerId ?? ""));
      const readings = [...snapshot.providers];
      // Emit retirement to zero for a provider that disappeared completely.
      if (!snapshot.truncated) for (const provider of providers) if (!seen.has(provider)) readings.push({
        ...(provider ? { providerId: provider } : {}), sessions: 0, liveSessions: 0, fileTabs: 0, runTabs: 0,
        latestReferences: 0, logicalRuns: 0, runObjects: 0, payloadObjects: 0, encodedBytes: 0, unknownEncodedRuns: 0,
      });
      providers = seen;
      for (const reading of readings) {
        const context = { log, operation: "job" as const, providerId: reading.providerId, attemptId };
        const safeCode = snapshot.truncated ? "partial" : "logicalOwnership";
        for (const [key, stage] of metricStages) recordPluginPerformanceDuration(context, stage, 0, { calls: reading[key], safeCode });
        recordPluginPerformanceDuration(context, "retainedEncodedBytes", 0, {
          bytes: Math.min(reading.encodedBytes, MAX_RECORDED_BYTES),
          safeCode: snapshot.truncated || reading.encodedBytes > MAX_RECORDED_BYTES ? "partial"
            : reading.unknownEncodedRuns > 0 ? "unknownPayloads" : "encodedEquivalent",
        });
      }
      recordPluginPerformanceDuration({ log, operation: "job", attemptId }, "retainedLiveLeases", 0, { calls: leases });
    } catch { /* Diagnostics cannot change admission or cleanup. */ }
  };
}
