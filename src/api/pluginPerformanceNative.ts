import { performanceCaptureClient } from "./performanceCapture";

/** Listen before reading Host state; all normal builds use the same default-off gate. */
export async function startNativePluginPerformance(): Promise<void> {
  await performanceCaptureClient.start();
}
/** Diagnostic delivery is separate from Job result/claim/ack transport. */
export async function flushNativePluginPerformance(): Promise<void> {
  try { await performanceCaptureClient.flush(); } catch { /* diagnostics only */ }
}
