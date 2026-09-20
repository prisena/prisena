import type { FileOverview, GeneratedOutput, GenerationRequest, GenerationSnapshot, GenerationTable } from "../types";
import {
  BUILD_GENERATE_AVRO,
  BUILD_GENERATE_CSV,
  BUILD_GENERATE_DELTA,
  BUILD_GENERATE_ICEBERG,
  BUILD_GENERATE_PAIMON,
  BUILD_GENERATE_PARQUET,
} from "../buildSelection";
import { GENERATION_TARGET_KINDS, generationIsActive } from "../generator/generationModel";
import { browserSessions, browserWorkspaceRoots, freshMockOverview } from "./browserFixtures";
import { mockOverview, mockPaimonOverview, mockWorkspaceRoot } from "../mockData";
import { mockAvroOverview, mockCsvOverview } from "./formatBrowserFixtures";
import { mockQueryableIcebergOverview } from "./icebergBrowserFixtures";
import { mockDeltaOverview } from "./deltaBrowserFixtures";

/** Presentation fixture only: no generator, filesystem, runtime, or native acceptance. */
export function createBrowserGenerator({
  now = Date.now,
  scenario = () => typeof window === "undefined" ? "completed" : new URLSearchParams(window.location?.search ?? "").get("generatorScenario") ?? "completed",
  workspacePath = (rootId: string) => browserWorkspaceRoots.has(rootId) ? mockWorkspaceRoot.displayPath : null,
}: {
  now?: () => number;
  scenario?: () => string;
  workspacePath?: (rootId: string) => string | null;
} = {}) {
  let sequence = 0;
  let startedAt = 0;
  let canceledAt: number | null = null;
  let current: GenerationSnapshot | null = null;
  const publishedNames = new Set<string>();
  const clone = (snapshot: GenerationSnapshot | null) => snapshot ? structuredClone(snapshot) : null;
  const fail = (code: string, message: string): never => { throw { code, message }; };
  const outputRows = (table: GenerationTable, scale: number) => {
    if (table === "region") return 5;
    if (table === "nation") return 25;
    return Math.floor(({ supplier: 10000, customer: 150000, part: 200000, partsupp: 800000, orders: 1500000, lineitem: 6000000 }[table]) * scale);
  };
  const completeOutputs = (snapshot: GenerationSnapshot): GeneratedOutput[] => snapshot.formats.flatMap((format) => snapshot.tables.map((table) => {
    const path = `${snapshot.destinationDisplayPath}/${format}/${table}${["parquet", "avro", "csv"].includes(format) ? `.${format}` : ""}`;
    const rowCount = outputRows(table, Number(snapshot.scaleFactor));
    return { outputId: `${snapshot.jobId}.${format}.${table}`, table, format, rowCount, bytes: rowCount * 72, displayPath: path, targetKind: GENERATION_TARGET_KINDS[format] };
  }));

  const read = (): GenerationSnapshot | null => {
    if (!current || !generationIsActive(current.phase)) return clone(current);
    if (canceledAt !== null) {
      current = { ...current, phase: now() - canceledAt >= 500 ? "canceled" : "canceling" };
      return clone(current);
    }
    const elapsed = now() - startedAt;
    if (scenario() === "failed" && elapsed >= 1300) {
      current = { ...current, phase: "failed", error: { code: "writeFailed", message: "Illustrative write failure. The owned staging directory was removed." } };
    } else if (elapsed >= 4700) {
      current = { ...current, phase: "completed", completedOutputs: current.totalOutputs, outputs: completeOutputs(current) };
      publishedNames.add(current.destinationDisplayPath);
    } else if (elapsed >= 4200) {
      current = { ...current, phase: "finalizing", completedOutputs: current.totalOutputs };
    } else if (elapsed >= 600) {
      const fraction = (elapsed - 600) / 3600;
      const completedOutputs = Math.min(current.totalOutputs - 1, Math.floor(fraction * current.totalOutputs));
      const table = current.tables[completedOutputs % current.tables.length];
      const format = current.formats[Math.floor(completedOutputs / current.tables.length)];
      current = { ...current, phase: "generating", currentTable: table, currentFormat: format, completedOutputs,
        rowsWritten: Math.floor(outputRows(table, Number(current.scaleFactor)) * (fraction * current.totalOutputs - completedOutputs)) };
    }
    return clone(current);
  };
  return {
    read,
    pickDirectory: () => ({ directoryId: "mock-generation-directory", displayPath: "/Users/demo/Generated data" }),
    start(request: GenerationRequest): GenerationSnapshot {
      if (current && generationIsActive(current.phase)) return fail("busy", "A generation is already running.");
      const parent = request.destination.kind === "workspace" ? workspacePath(request.destination.rootId)
        : request.destination.directoryId === "mock-generation-directory" ? "/Users/demo/Generated data" : null;
      if (!parent) return fail("directoryUnavailable", "Choose a local output folder.");
      const path = `${parent}/${request.directoryName}`;
      if (publishedNames.has(path)) return fail("nameConflict", "That folder already exists. Choose a new name.");
      startedAt = now(); canceledAt = null;
      current = { jobId: `mock-generation-${++sequence}`, phase: "preparing", scaleFactor: request.scaleFactor,
        formatOptions: structuredClone(request.formatOptions),
        tables: [...request.tables], formats: [...request.formats], directoryName: request.directoryName,
        destinationDisplayPath: path, currentTable: null, currentFormat: null, rowsWritten: 0,
        completedOutputs: 0, totalOutputs: request.tables.length * request.formats.length, outputs: [], error: null };
      return structuredClone(current);
    },
    cancel(jobId: string): GenerationSnapshot {
      read();
      if (!current || current.jobId !== jobId) return fail("notFound", "The generation is no longer available.");
      if (generationIsActive(current.phase)) { canceledAt = now(); current = { ...current, phase: "canceling" }; }
      return structuredClone(current);
    },
    open(jobId: string, outputId: string): FileOverview {
      const output = current?.jobId === jobId && current.phase === "completed" ? current.outputs.find((item) => item.outputId === outputId) : null;
      if (!output) return fail("notFound", "The generated target is not available.");
      const templates: Partial<Record<GeneratedOutput["format"], FileOverview>> = {
        ...(BUILD_GENERATE_PARQUET ? { parquet: mockOverview } : {}),
        ...(BUILD_GENERATE_AVRO ? { avro: mockAvroOverview } : {}),
        ...(BUILD_GENERATE_CSV ? { csv: mockCsvOverview } : {}),
        ...(BUILD_GENERATE_PAIMON ? { paimon: mockPaimonOverview } : {}),
        ...(BUILD_GENERATE_ICEBERG ? { iceberg: mockQueryableIcebergOverview() } : {}),
        ...(BUILD_GENERATE_DELTA ? { delta: mockDeltaOverview() } : {}),
      };
      const template = templates[output.format];
      if (!template) return fail("unsupportedFormat", "That generated format is not in this application build.");
      const opened = freshMockOverview(template);
      const overview = { ...opened, sourceName: output.displayPath.split("/").pop() ?? output.table, sourcePath: output.displayPath };
      const session = browserSessions.get(overview.sessionId);
      if (session) browserSessions.set(overview.sessionId, { ...session, overview });
      return overview;
    },
    reveal(jobId: string): void {
      if (current?.jobId !== jobId || current.phase !== "completed") fail("notFound", "The generated directory is not available.");
    },
  };
}
