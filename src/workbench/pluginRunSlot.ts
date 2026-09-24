import type { PluginRunSnapshot, RetainedRun } from "../types";

export function isPluginRunSnapshot(run: RetainedRun): run is PluginRunSnapshot {
  return "kind" in run && run.kind === "plugin";
}
