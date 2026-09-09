import { discardBrowserOpenResult } from "./browserFixtures";
import { browserOpen } from "./browserOpenRequests";
import { invoke } from "@tauri-apps/api/core";
import type { FileOverview, GenerationDirectory, GenerationRequest, GenerationSnapshot } from "../types";
import { normalizeOverview } from "./decode";
import { createBrowserGenerator } from "./generatorBrowserFixtures";
import { decodeGenerationDirectory, decodeGenerationFailure, decodeGenerationSnapshot, requireGenerationSnapshot, validateGenerationRequest } from "./generatorDecode";
import { sameGenerationFormatOptions } from "../generator/formatOptions";

export interface GeneratorApi {
  getGenerationState(): Promise<GenerationSnapshot | null>;
  pickGenerationDirectory(): Promise<GenerationDirectory | null>;
  startGeneration(request: GenerationRequest): Promise<GenerationSnapshot>;
  cancelGeneration(jobId: string): Promise<GenerationSnapshot>;
  openGeneratedTarget(jobId: string, outputId: string, openRequestId: string): Promise<FileOverview>;
  revealGenerationDirectory(jobId: string): Promise<void>;
}

export function generationErrorMessage(error: unknown): string {
  try { return decodeGenerationFailure(error).message; } catch { /* Other transport failures keep their own message. */ }
  return error instanceof Error ? error.message : typeof error === "string" ? error : "The generation command failed.";
}

export function createGeneratorApi(isNative: () => boolean): GeneratorApi {
  const browser = createBrowserGenerator();
  const command = async (name: string, args?: Record<string, unknown>) => {
    try { return await invoke<unknown>(name, args); }
    catch (error) { throw new Error(generationErrorMessage(error)); }
  };
  return {
    async getGenerationState() {
      return decodeGenerationSnapshot(isNative() ? await command("get_generation_state") : browser.read());
    },
    async pickGenerationDirectory() {
      return decodeGenerationDirectory(isNative() ? await command("pick_generation_directory") : browser.pickDirectory());
    },
    async startGeneration(input) {
      const request = validateGenerationRequest(input);
      const snapshot = requireGenerationSnapshot(isNative() ? await command("start_generation", { request }) : browser.start(request));
      if (snapshot.scaleFactor !== request.scaleFactor || snapshot.directoryName !== request.directoryName
        || snapshot.tables.join() !== request.tables.join() || snapshot.formats.join() !== request.formats.join()
        || !sameGenerationFormatOptions(snapshot.formatOptions, request.formatOptions)) {
        throw new Error("Generation start returned a different request");
      }
      return snapshot;
    },
    async cancelGeneration(jobId) {
      const snapshot = requireGenerationSnapshot(isNative() ? await command("cancel_generation", { jobId }) : browser.cancel(jobId));
      if (snapshot.jobId !== jobId) throw new Error("Generation cancellation returned a different job");
      return snapshot;
    },
    async openGeneratedTarget(jobId, outputId, openRequestId) {
      if (!isNative()) return browserOpen(openRequestId, () => browser.open(jobId, outputId), 340, discardBrowserOpenResult);
      const overview = normalizeOverview(await command("open_generated_target", { jobId, outputId, openRequestId }));
      if (!overview) throw new Error("Generated target Open did not return an overview");
      return overview;
    },
    async revealGenerationDirectory(jobId) {
      if (isNative()) await command("reveal_generation_directory", { jobId }); else browser.reveal(jobId);
    },
  };
}
