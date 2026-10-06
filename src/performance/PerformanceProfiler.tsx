import { Profiler, useRef, type ProfilerOnRenderCallback, type ReactNode } from "react";
import { enabledPluginPerformanceContext, pluginPerformanceNow, pluginPerformanceLog, recordPluginPerformanceDuration, type PluginPerformanceContext } from "../api/pluginPerformance";
import type { PluginPerformanceCode } from "../generated/wire/types";
import { REACT_PROFILING } from "./build";

export type PerformanceRegion = "Workbench" | "Document" | "ResultGrid" | "Tools" | "EditorProjection";
const codes: Record<PerformanceRegion, Record<Parameters<ProfilerOnRenderCallback>[1], PluginPerformanceCode>> = {
  Workbench: { mount: "profilerWorkbenchMount", update: "profilerWorkbenchUpdate", "nested-update": "profilerWorkbenchNestedUpdate" },
  Document: { mount: "profilerDocumentMount", update: "profilerDocumentUpdate", "nested-update": "profilerDocumentNestedUpdate" },
  ResultGrid: { mount: "profilerResultGridMount", update: "profilerResultGridUpdate", "nested-update": "profilerResultGridNestedUpdate" },
  Tools: { mount: "profilerToolsMount", update: "profilerToolsUpdate", "nested-update": "profilerToolsNestedUpdate" },
  EditorProjection: { mount: "profilerEditorProjectionMount", update: "profilerEditorProjectionUpdate", "nested-update": "profilerEditorProjectionNestedUpdate" },
};
let budget: { signal?: AbortSignal; at: number; count: number } = { at: 0, count: 0 };

/** A real callback supplies both values; commitTime is an anchor, never a commit duration. */
export class ReactRenderObservation {
  #last: { signal?: AbortSignal; phase: string; at: number } | undefined;
  observe(context: PluginPerformanceContext | undefined, region: PerformanceRegion, phase: Parameters<ProfilerOnRenderCallback>[1], actual: number, base: number, start: number, commit: number): void {
    if (!context || context.samplerLive?.() === false || context.lifetimeSignal?.aborted) return;
    if (context.captureStartedAtMs !== undefined && start < context.captureStartedAtMs) return;
    if (![actual,base,start,commit].every(Number.isFinite) || actual < 0 || base < 0 || actual > 3_600_000 || base > 3_600_000 || start < 0 || commit < start) return;
    try {
      const now = pluginPerformanceNow(context);
      if (commit > now + 1 || now - commit > 10_000) return;
      if (this.#last?.signal === context.lifetimeSignal && this.#last?.phase === phase && this.#last?.at === commit) return;
      if (budget.signal !== context.lifetimeSignal || now < budget.at || now-budget.at >= 1000) budget = { signal: context.lifetimeSignal, at: now, count: 0 };
      if (++budget.count > 100) { pluginPerformanceLog.dropRecords(2); return; }
      this.#last = { signal: context.lifetimeSignal, phase, at: commit };
      const values = { outcome: "observed" as const, safeCode: codes[region][phase] };
      recordPluginPerformanceDuration(context, "reactRenderActual", actual, values, commit);
      recordPluginPerformanceDuration(context, "reactRenderBase", base, values, commit);
    } catch { /* render observations cannot change rendering */ }
  }
}
function ProfiledRegion({ region, children }: { region: PerformanceRegion; children: ReactNode }) {
  const observation = useRef<ReactRenderObservation | null>(null);
  if (!observation.current) observation.current = new ReactRenderObservation();
  const onRender: ProfilerOnRenderCallback = (_id,phase,actual,base,start,commit) => {
    // Descendants can render without this wrapper rendering. Resolve the live
    // epoch here and authenticate React's genuine start against that epoch.
    if (!pluginPerformanceLog.enabled || pluginPerformanceLog.enabledSinceMs === undefined) return;
    observation.current?.observe(enabledPluginPerformanceContext("job"),region,phase,actual,base,start,commit);
  };
  return <Profiler id={region} onRender={onRender}>{children}</Profiler>;
}
function OrdinaryRegion({ children }: { region: PerformanceRegion; children: ReactNode }) { return <>{children}</>; }
/** Vite removes ProfiledRegion from ordinary builds. */
export const PerformanceProfiler = REACT_PROFILING ? ProfiledRegion : OrdinaryRegion;
