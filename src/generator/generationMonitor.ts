import type { GenerationSnapshot } from "../types";
import { generationIsActive } from "./generationModel";

export const GENERATION_POLL_INTERVAL_MS = 250;

/** Sequential bounded polling; cancellation/publication can invalidate an outstanding read. */
export async function monitorGeneration(jobId: string, io: {
  isCurrent(): boolean;
  wait(milliseconds: number): Promise<void>;
  read(): Promise<GenerationSnapshot | null>;
  publish(snapshot: GenerationSnapshot): void;
  failure(error: unknown): void;
}): Promise<void> {
  while (io.isCurrent()) {
    await io.wait(GENERATION_POLL_INTERVAL_MS);
    if (!io.isCurrent()) return;
    try {
      const snapshot = await io.read();
      if (!io.isCurrent()) return;
      if (!snapshot || snapshot.jobId !== jobId) {
        io.failure(new Error("The generation is no longer available in this Window."));
        return;
      }
      io.publish(snapshot);
      if (!generationIsActive(snapshot.phase)) return;
    } catch (error) {
      if (!io.isCurrent()) return;
      io.failure(error);
      // A transport interruption must not relabel an active native job as failed.
      await io.wait(750);
    }
  }
}
