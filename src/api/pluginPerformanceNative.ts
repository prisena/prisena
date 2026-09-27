import { invoke } from "@tauri-apps/api/core";
import { pluginPerformanceLog } from "./pluginPerformance";

type NativeDiagnosticTransport = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/** The native process, not a persisted setting or a browser preference, opts in. */
export async function startNativePluginPerformance(
  transport: NativeDiagnosticTransport = invoke,
): Promise<void> {
  try {
    pluginPerformanceLog.setEnabled(await transport<boolean>("plugin_performance_mode") === true);
  } catch {
    pluginPerformanceLog.setEnabled(false);
  }
}

/** Best-effort and outside Job publication; the native side validates again. */
export async function flushNativePluginPerformance(
  transport: NativeDiagnosticTransport = invoke,
): Promise<void> {
  if (!pluginPerformanceLog.enabled) return;
  // The generated Rust `PluginPerformanceSnapshot`, which the native side parses.
  const snapshot = pluginPerformanceLog.snapshot();
  if (snapshot.records.length === 0 && snapshot.dropped === 0) return;
  pluginPerformanceLog.clear();
  try {
    await transport("submit_plugin_performance_snapshot", {
      snapshotJson: JSON.stringify(snapshot),
    });
  } catch {
    // Diagnostics never convert a successful or failed Job into another outcome.
  }
}
