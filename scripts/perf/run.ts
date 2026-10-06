import { createHash } from "node:crypto";
import { createReadStream, mkdirSync, readdirSync, writeFileSync, statSync, readFileSync } from "node:fs";
import { cpus, loadavg, totalmem } from "node:os";
import { resolve, relative, dirname } from "node:path";
import { decode, readBounded, summarize } from "./analyze";
import { validateWorkerDescriptionV1, validatePerformanceBuildProofV1 } from "../../src/generated/wire/validators";
import { workspaceInputs } from "./build-proof";
import type { PerformanceComparisonContextV1, PerformanceBuildArtifactRoleV1 } from "../../src/generated/wire/types";

function closedJSON(text: string): unknown { try { return JSON.parse(text) as unknown; } catch { throw new Error("Probe or build proof is not valid JSON."); } }
const PREFIX = "prisena-performance-baseline ";
const probes = {
  host: "plugin_performance::tests::observability_host_off_microbaseline",
  stderr: "plugin_performance::tests::observability_v1_stderr_microbaseline",
  lane: "operation::tests::observability_lane_off_microbaseline",
  worker: "tests::observability_worker_off_microbaseline",
  timing: "timing::tests::observability_fixed_timing_microbaseline",
  execution: "job::tests::observability_execution_off_microbaseline",
  warm: "host_query_tests::observability_baselines::observability_spawned_baselines",
  cold: "host_query_tests::observability_baselines::observability_spawned_baselines",
} as const;
type Kind = keyof typeof probes | "webview";
async function digest(path: string): Promise<string> {
  const size = statSync(path).size;
  if (size > 2 * 1024 ** 3) throw new Error("Artifact exceeds the hashing byte limit.");
  const hash = createHash("sha256"); let n = 0;
  for await (const chunk of createReadStream(path, { highWaterMark: 64 * 1024 })) {
    n += chunk.length; if (n > size) throw new Error("Artifact changed during hashing."); hash.update(chunk);
  }
  if (n !== size) throw new Error("Artifact changed during hashing.");
  return hash.digest("hex");
}
async function drain(stream: ReadableStream<Uint8Array>, max: number): Promise<Uint8Array> {
  const reader = stream.getReader(); const chunks: Uint8Array[] = []; let length = 0;
  while (true) { const { value, done } = await reader.read(); if (done) break;
    length += value.byteLength; if (length > max) { await reader.cancel(); throw new Error("Probe output exceeded its byte limit."); } chunks.push(value);
  }
  const result = new Uint8Array(length); let offset = 0;
  for (const c of chunks) { result.set(c, offset); offset += c.byteLength; }
  return result;
}
async function command(argv: string[], env: Record<string, string | undefined> = {}, max = 2 * 1024 * 1024) {
  const child = Bun.spawn(argv, { env: { ...process.env, ...env }, stdout: "pipe", stderr: "pipe" });
  let escalation: ReturnType<typeof setTimeout> | undefined;
  const timeout = setTimeout(() => { child.kill(); escalation = setTimeout(() => child.kill(9), 2000); }, 15 * 60 * 1000);
  try {
    const [out, err, status] = await Promise.all([drain(child.stdout, max), drain(child.stderr, max), child.exited]);
    if (status !== 0) throw new Error("Local probe failed; this experiment is incomplete.");
    return { out: new TextDecoder("utf-8", { fatal: true }).decode(out), err: new TextDecoder("utf-8", { fatal: true }).decode(err) };
  } catch (error) { child.kill(); throw error; } finally { clearTimeout(timeout); if (escalation) clearTimeout(escalation); }
}
function safeArtifact(value: unknown): void {
  const json = JSON.stringify(value);
  if (new TextEncoder().encode(json).length + 1 > 16 * 1024 * 1024) throw new Error("Evidence exceeds the capture byte limit.");
  for (const sentinel of ["/Users/", "/tmp/", "SELECT COUNT", "raw-job-sentinel", "raw-epoch-sentinel", "raw-error-sentinel", "1791244800000"]) {
    if (json.includes(sentinel)) throw new Error("Evidence failed its data-free sentinel check.");
  }
}
function publish(path: string, value: unknown): void {
  safeArtifact(value);
  writeFileSync(path, JSON.stringify(value) + "\n", { flag: "wx", mode: 0o600 });
}
function auditInputs(root: string, worker: string, harness: string, javascript: boolean) {
  for (const binary of [worker, ...(javascript ? [] : [harness])]) {
    const subpath = relative(root, binary);
    if (subpath.startsWith("../") || !subpath.startsWith("target/release/")) throw new Error("Native baselines require this worktree's private release artifacts.");
    const d = `${binary}.d`;
    const candidates = [d, `${dirname(binary)}/${binary.split("/").at(-1)!.replaceAll("-", "_")}.d`];
    const dependency = candidates.find(path => { try { return statSync(path).isFile(); } catch { return false; } });
    if (!dependency) throw new Error("Missing artifact dependency evidence.");
    if (statSync(dependency).size > 4 * 1024 * 1024) throw new Error("Artifact input evidence exceeds its byte bound.");
    const text = readFileSync(dependency, "utf8");
    if (text.length > 4 * 1024 * 1024 || !text.includes(`${root}/`)) throw new Error("Artifact source evidence does not identify this worktree.");
    for (const match of text.matchAll(/\/[^\s]*\.claude\/worktrees\/[^\s:]+/g)) {
      if (!match[0].startsWith(`${root}/`)) throw new Error("Artifact includes another worktree's source inputs.");
    }
  }
}

export async function runBaseline(args: readonly string[]) {
  const [rawKind, rawWorker, rawHarness, rawFixture, rawOutput, captureMode, ...extra] = args;
  if (!rawKind || !(rawKind in probes || rawKind === "webview") || !rawWorker || !rawHarness || !rawFixture || !rawOutput || extra.length ||
    ((rawKind === "warm" || rawKind === "cold") ? !["recording", "watching"].includes(captureMode ?? "") : captureMode !== undefined)) {
    throw new Error("Usage: bun scripts/perf/run.ts <host|stderr|lane|worker|timing|execution|webview|warm|cold> <worker> <harness> <fixture> <new-output-directory> [recording|watching]");
  }
  const kind = rawKind as Kind;
  const root = resolve(process.cwd());
  const worker = resolve(rawWorker), harness = resolve(rawHarness), fixture = resolve(rawFixture), output = resolve(rawOutput);
  const source = (await command(["git", "rev-parse", "HEAD"])).out.trim();
  if (!/^[0-9a-f]{40}$/.test(source) || (await command(["git", "status", "--porcelain"])).out.trim()) throw new Error("Baseline requires a committed clean source tree.");
  auditInputs(root, worker, harness, kind === "webview");
  const [workerHash, harnessHash, fixtureHash] = await Promise.all([digest(worker), digest(harness), digest(fixture)]);
  const proof = closedJSON(new TextDecoder().decode(readBounded(resolve(root, "target/release/observability-build-proof.json"))));
  const inputs = workspaceInputs(root);
  if (!validatePerformanceBuildProofV1(proof) || proof.sourceSha !== source || proof.workspaceInputsSha256 !== inputs.sha256 || proof.workspaceDependencyFiles !== inputs.count || proof.fixtureSha256 !== fixtureHash || proof.fixtureBytes !== statSync(fixture).size) throw new Error("Missing, stale or inconsistent compiler/source build proof.");
  const role: PerformanceBuildArtifactRoleV1 = kind === "webview" ? "productionJavascript" : ["warm", "cold"].includes(kind) ? "spawnedHarness" : kind === "host" || kind === "stderr" ? "hostHarness" : kind === "lane" ? "laneHarness" : kind === "worker" ? "diagnosticsHarness" : "runtimeHarness";
  for (const [expectedRole, hash] of [["worker", workerHash], [role, harnessHash]] as const) {
    const artifact = proof.artifacts.find(a => a.role === expectedRole && a.sha256 === hash);
    if (!artifact || !artifact.optimized || artifact.debugInfo || artifact.incremental || (expectedRole === "worker" && !artifact.selectedProductFeatures)) throw new Error("Artifact hash or actual compiler configuration lacks proof.");
  }
  const description = closedJSON((await command([worker, "--describe"], { PRISENA_TRACE_PLUGIN_PERF: undefined }, 1024 * 1024)).out);
  if (!validateWorkerDescriptionV1(description) || !/^[0-9a-f]{16}$/.test(description.buildId) || description.plugins.length !== 1 || description.plugins[0].id !== "parquet" ||
    !description.plugins[0].operationCatalog.operations.some(o => o.class === "engineExecution") ||
    !description.plugins[0].operationCatalog.operations.some(o => o.class === "generation")) throw new Error("Worker does not prove the required selected build.");
  const compiler = (await command(["rustup", "which", "rustc"])).out.trim();
  if (await digest(compiler) !== proof.compilerSha256) throw new Error("Compiler artifact does not match the build proof.");
  const rust = (await command([compiler, "--version"])).out.match(/^rustc (\d+\.\d+\.\d+)/)?.[1];
  if (!rust || rust !== proof.rustVersion) throw new Error("Could not establish the runtime toolchain version.");
  const javascript = kind === "webview";
  const spawned = kind === "warm" || kind === "cold";
  const config = {
    CargoLockSha256: await digest(resolve(root, "Cargo.lock")), bunLockSha256: await digest(resolve(root, "bun.lock")),
    workerFeatures: ["plugin-parquet", "query", "generate"], profile: "release", incremental: false, debug: 0,
    harness: kind, warmupsPerBlock: spawned ? 2 : 0, samplesPerCondition: 24,
    executorThreads: 2, targetPartitions: 1, executionBackstopSeconds: 120,
    defaultQuerySettings: true, fixtureRole: spawned ? "validatedWide128Columns96RowGroups96000Rows" : "unusedControlProvenance", osCacheFlushed: false,
    untimedMinimumStartCadenceMs: spawned ? 250 : 0, compilerProofSha256: await digest(resolve(root, "target/release/observability-build-proof.json")),
  };
  const context: PerformanceComparisonContextV1 = {
    sourceSha: source, sourceDirty: false, workerSha256: workerHash, harnessSha256: harnessHash,
    buildId: description.buildId, configurationSha256: createHash("sha256").update(JSON.stringify(config)).digest("hex"),
    fixtureSha256: fixtureHash, fixtureBytes: statSync(fixture).size,
    features: ["parquet", "query", "generate"], profile: javascript ? "productionJavascript" : "testRelease",
    frontend: javascript ? "normal" : "nativeOnly", workload: kind === "warm" ? "warmQuery" : kind === "cold" ? "coldWorkerOpen" : "offGates",
    rustVersion: rust, architecture: process.arch === "arm64" ? "arm64" : "x86_64",
    logicalCores: cpus().length, physicalMemoryBytes: totalmem(), backgroundLoad: "unavailable", stderr: "disabled",
    runtime: javascript ? "bunProductionModules" : spawned ? "confinedWorkerProbe" : "inProcessRustProbe",
    runtimeVersion: javascript ? Bun.version : rust, frontendSha256: javascript ? harnessHash : null,
    loadAverage1m: loadavg()[0],
  };
  // Refuse reuse; all evidence writes are create-only and owner-readable.
  mkdirSync(output, { mode: 0o700 });
  const captures = resolve(output, "captures"); mkdirSync(captures, { mode: 0o700 });
  const arms = kind === "stderr" ? [false, true] : [false];
  const pending: [string, unknown][] = []; let pendingBytes = 0;
  const stage = (path: string, value: unknown) => {
    safeArtifact(value); pendingBytes += new TextEncoder().encode(JSON.stringify(value)).length + 1;
    if (pending.length >= 12 || pendingBytes > 48 * 1024 * 1024) throw new Error("Experiment exceeds its total evidence budget.");
    pending.push([path, value]);
  };
  for (const stderr of arms) {
    const argv = javascript ? [process.execPath, harness] : [harness, probes[kind as keyof typeof probes], "--exact", "--ignored", "--nocapture", "--test-threads=1"];
    const result = await command(argv, {
      PRISENA_TRACE_PLUGIN_PERF: stderr ? "1" : undefined,
      PRISENA_SMOKE_WORKER: worker, PRISENA_BASELINE_FIXTURE: fixture,
      PRISENA_BASELINE_WORKLOAD: spawned ? kind : undefined,
      PRISENA_BASELINE_CAPTURE_MODE: captureMode,
      PRISENA_BASELINE_CAPTURE_DIRECTORY: spawned ? captures : undefined,
    });
    const lines = result.out.split("\n").filter(line => line.startsWith(PREFIX));
    if (lines.length !== 1) throw new Error("Probe did not emit exactly one typed observation file.");
    const file = decode(new TextEncoder().encode(lines[0].slice(PREFIX.length)));
    if (!("series" in file) || file.comparisonContext !== null) throw new Error("Unexpected probe output.");
    const performanceLines = result.err.split("\n").filter(line => line.startsWith("prisena-plugin-performance "));
    if (performanceLines.length !== (stderr ? 768 : 0)) throw new Error("V1 output did not match the declared sink condition.");
    const complete = { ...file, comparisonContext: { ...context, stderr: stderr ? "enabled" : "disabled" } };
    const checked = decode(new TextEncoder().encode(JSON.stringify(complete)));
    stage(resolve(output, stderr ? "baseline-stderr.json" : "baseline.json"), checked);
    stage(resolve(output, stderr ? "summary-stderr.json" : "summary.json"), summarize(checked));
    stage(resolve(output, stderr ? "sink-stderr.json" : "sink.json"), {
      performanceLines: performanceLines.length,
      performanceBytes: new TextEncoder().encode(performanceLines.join("\n") + (performanceLines.length ? "\n" : "")).length,
      backgroundLoad1mBefore: context.loadAverage1m, backgroundLoad1mAfter: loadavg()[0],
    });
  }
  const filenames = readdirSync(captures);
  const expectedCaptures = spawned ? [`${kind}-${captureMode}-b1.json`, `${kind}-${captureMode}-b2.json`] : [];
  if (JSON.stringify([...filenames].sort()) !== JSON.stringify(expectedCaptures.sort())) throw new Error("Missing or unexpected capture evidence.");
  for (const name of filenames) {
    const raw = readBounded(resolve(captures, name)); pendingBytes += raw.length;
    if (pendingBytes > 48 * 1024 * 1024) throw new Error("Raw and verified evidence exceed the total budget.");
    const file = decode(raw);
    if ("series" in file) throw new Error("Expected a single capture JSON.");
    const withContext = { ...file, prisena: { ...file.prisena, manifest: { ...file.prisena.manifest, comparisonContext: context } } };
    const checked = decode(new TextEncoder().encode(JSON.stringify(withContext)));
    // Preserve the raw producer file; publish the independently validated form.
    stage(resolve(output, `verified-${name}`), checked);
  }
  if ((await command(["git", "rev-parse", "HEAD"])).out.trim() !== source || (await command(["git", "status", "--porcelain"])).out.trim() ||
    await digest(worker) !== workerHash || await digest(harness) !== harnessHash || await digest(fixture) !== fixtureHash) throw new Error("Source or artifact changed; evidence is invalid.");
  for (const [path, value] of pending) publish(path, value);
  return { kind, sourceSha: source, workerSha256: workerHash, harnessSha256: harnessHash, captureFiles: filenames.length };
}
if (import.meta.main) {
  try { console.log(JSON.stringify(await runBaseline(Bun.argv.slice(2)))); }
  catch (error) { console.error(error instanceof Error && !('code' in error) ? error.message : "Baseline could not be produced; existing evidence was preserved."); process.exitCode = 1; }
}
