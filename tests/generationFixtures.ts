import { createDefaultGenerationFormatOptions } from "../src/generator/formatOptions";
import { createGenerationDraft, generationIsActive } from "../src/generator/generationModel";
import type { GeneratorController } from "../src/generator/useGenerator";
import type { GenerationSnapshot } from "../src/types";

/** One TPC-H generation snapshot in the requested phase, for state and page tests. */
export function generationJob(
  phase: GenerationSnapshot["phase"],
  overrides: Partial<GenerationSnapshot> = {},
): GenerationSnapshot {
  const completed = phase === "completed";
  return {
    jobId: "job-1",
    phase,
    scaleFactor: "0.01",
    tables: ["region", "nation"],
    formats: ["orc"],
    directoryName: "tpch-0.01-20260904-1711",
    formatOptions: createDefaultGenerationFormatOptions(),
    destinationDisplayPath: "/Data/tpch-0.01-20260904-1711",
    currentTable: phase === "generating" ? "nation" : null,
    currentFormat: phase === "generating" ? "orc" : null,
    rowsWritten: phase === "generating" ? 12 : 0,
    completedOutputs: completed ? 2 : phase === "generating" ? 1 : 0,
    totalOutputs: 2,
    outputs: completed
      ? [
          { outputId: "out-region", table: "region", format: "orc", rowCount: 5, bytes: 100, displayPath: "/Data/tpch-0.01-20260904-1711/orc/region.orc", targetKind: "orcFile" },
          { outputId: "out-nation", table: "nation", format: "orc", rowCount: 25, bytes: 1024, displayPath: "/Data/tpch-0.01-20260904-1711/orc/nation.orc", targetKind: "orcFile" },
        ]
      : [],
    error: phase === "failed" ? { code: "writeFailed", message: "Native output failed." } : null,
    ...overrides,
  };
}

/**
 * A generation controller that answers but starts nothing. The Workspace owner
 * runs the real one (ADR-0121); a test rendering the Workbench on its own still
 * has to hand it the controller every window now receives.
 */
export function idleGeneratorController(
  snapshot: GenerationSnapshot | null = null,
): GeneratorController {
  return {
    draft: createGenerationDraft(),
    snapshot,
    busy: null,
    failure: null,
    active: snapshot !== null && generationIsActive(snapshot.phase),
    edit() {}, async pickDirectory() {}, async start() {}, async cancel() {},
    async useOutput() {}, async retryStatus() {}, newBatch() {}, show() {},
  };
}
