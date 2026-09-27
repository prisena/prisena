import { discardBrowserOpenResult } from "./browserFixtures";
import { browserOpen } from "./browserOpenRequests";
import type { DocumentOverview, GenerationDirectory, GenerationRequest, GenerationSnapshot } from "../types";
import { createBrowserGenerator } from "./generatorBrowserFixtures";
import { decodeGenerationDirectory, decodeGenerationFailure, decodeGenerationSnapshot, requireGenerationSnapshot, validateGenerationRequest } from "./generatorDecode";
import { sameGenerationFormatOptions } from "../generator/formatOptions";

export interface GeneratorApi {
  getGenerationState(): Promise<GenerationSnapshot | null>;
  pickGenerationDirectory(): Promise<GenerationDirectory | null>;
  startGeneration(request: GenerationRequest): Promise<GenerationSnapshot>;
  cancelGeneration(jobId: string): Promise<GenerationSnapshot>;
  openGeneratedTarget(jobId: string, outputId: string, openRequestId: string): Promise<DocumentOverview>;
  revealGenerationDirectory(jobId: string): Promise<void>;
}

export function generationErrorMessage(error: unknown): string {
  try { return decodeGenerationFailure(error).message; } catch { /* Other transport failures keep their own message. */ }
  return error instanceof Error ? error.message : typeof error === "string" ? error : "The generation command failed.";
}

/**
 * One generator surface for both realms. The native half runs Generation Jobs
 * through the Worker protocol and keeps the published binding of this Window;
 * the Browser Mock keeps its fixture. Both answer the same decoded snapshot.
 */
export function createGeneratorApi(isNative: () => boolean, native: GeneratorApi): GeneratorApi {
  const browser = createBrowserGenerator();
  return {
    async getGenerationState() {
      return isNative() ? native.getGenerationState() : decodeGenerationSnapshot(browser.read());
    },
    async pickGenerationDirectory() {
      return isNative() ? native.pickGenerationDirectory() : decodeGenerationDirectory(browser.pickDirectory());
    },
    async startGeneration(input) {
      const request = validateGenerationRequest(input);
      const snapshot = isNative()
        ? await native.startGeneration(request)
        : requireGenerationSnapshot(browser.start(request));
      if (snapshot.scaleFactor !== request.scaleFactor || snapshot.directoryName !== request.directoryName
        || snapshot.tables.join() !== request.tables.join() || snapshot.formats.join() !== request.formats.join()
        || !sameGenerationFormatOptions(snapshot.formatOptions, request.formatOptions)) {
        throw new Error("Generation start returned a different request");
      }
      return snapshot;
    },
    async cancelGeneration(jobId) {
      const snapshot = isNative()
        ? await native.cancelGeneration(jobId)
        : requireGenerationSnapshot(browser.cancel(jobId));
      if (snapshot.jobId !== jobId) throw new Error("Generation cancellation returned a different job");
      return snapshot;
    },
    async openGeneratedTarget(jobId, outputId, openRequestId) {
      if (!isNative()) return browserOpen(openRequestId, () => browser.open(jobId, outputId), 340, discardBrowserOpenResult);
      return native.openGeneratedTarget(jobId, outputId, openRequestId);
    },
    async revealGenerationDirectory(jobId) {
      if (isNative()) await native.revealGenerationDirectory(jobId); else browser.reveal(jobId);
    },
  };
}
