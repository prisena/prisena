import { createHash } from "node:crypto";
import { createReadStream, readFileSync, readdirSync, statSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { validatePerformanceBuildProofV1 } from "../../src/generated/wire/validators";
import type { PerformanceBuildArtifactRoleV1, PerformanceBuildProofV1 } from "../../src/generated/wire/types";
export async function hashArtifact(path: string): Promise<string> {
  if (statSync(path).size > 2 * 1024 ** 3) throw new Error("Artifact exceeds its hash budget.");
  const h = createHash("sha256"); for await (const c of createReadStream(path)) h.update(c); return h.digest("hex");
}
export function workspaceInputs(root: string) {
  const directory = resolve(root, "target/release/deps"); const h = createHash("sha256"); let count = 0;
  for (const file of readdirSync(directory).filter(x => x.endsWith(".d")).sort()) {
    const path = resolve(directory, file); if (statSync(path).size > 4 * 1024 * 1024) throw new Error("Dependency evidence exceeds its byte bound.");
    const content = readFileSync(path, "utf8");
    const roots = [...content.matchAll(/\/[^\s]*\.claude\/worktrees\/[^\s:]+/g)];
    if (roots.some(x => !x[0].startsWith(`${root}/`))) throw new Error("Dependency inputs include another worktree.");
    if (content.includes(`${root}/`)) { if (++count > 10000) throw new Error("Too many workspace dependency files."); h.update(file); h.update(content); }
  }
  if (count === 0) throw new Error("No workspace compiler inputs were found.");
  return { count, sha256: h.digest("hex") };
}
async function command(argv: string[], env: Record<string, string | undefined>, max = 32 * 1024 * 1024) {
  const child = Bun.spawn(argv, { env, stdout: "pipe", stderr: "pipe" });
  const bounded = async (stream: ReadableStream<Uint8Array>) => {
    const chunks: Uint8Array[] = []; let n = 0; const reader = stream.getReader(); while (true) { const { value: c, done } = await reader.read(); if (done) break; if ((n += c.length) > max) { child.kill(9); throw new Error("Build log exceeded its budget."); } chunks.push(c); }
    const out = new Uint8Array(n); let at = 0; for (const c of chunks) { out.set(c, at); at += c.length; } return new TextDecoder().decode(out);
  };
  const [out, err, status] = await Promise.all([bounded(child.stdout), bounded(child.stderr), child.exited]);
  if (status !== 0) throw new Error("The explicit baseline build failed; inspect the local build log.");
  return { out, err };
}
export async function buildProof() {
  const root = resolve(process.cwd());
  const environment = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("CARGO_PROFILE_") && !["CARGO_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"].includes(k)));
  Object.assign(environment, { CARGO_PROFILE_RELEASE_DEBUG: "0", CARGO_INCREMENTAL: "0", CARGO_BUILD_JOBS: "1" });
  const source = (await command(["git", "rev-parse", "HEAD"], environment)).out.trim();
  if ((await command(["git", "status", "--porcelain"], environment)).out.trim()) throw new Error("Build proof requires clean committed source.");
  const rust = (await command(["rustc", "--version"], environment)).out.match(/^rustc (\d+\.\d+\.\d+)/)?.[1]; if (!rust) throw new Error("No toolchain version.");
  const packages = ["prisena", "prisena-core", "prisena-model", "prisena-format-plugin-contract", "prisena-format-plugin-host", "prisena-format-worker-runtime", "prisena-worker-diagnostics", "prisena-default-worker", "prisena-parquet", "prisena-query", "prisena-generator", "prisena-plugin-sdk", "prisena-plugin-parquet", "prisena-plugin-parquet-wire"];
  await command(["cargo", "clean", "--release", ...packages.flatMap(p => ["-p", p])], environment);
  const directory = resolve(root, "target/perf-build"); mkdirSync(directory, { recursive: true, mode: 0o700 });
  const artifacts: PerformanceBuildProofV1["artifacts"][number][] = [];
  const paths: Record<string, string> = {};
  const builds: [PerformanceBuildArtifactRoleV1, string, string[]][] = [
    ["worker", "prisena-default-worker", ["build", "--bin", "prisena-default-worker"]],
    ["spawnedHarness", "prisena-default-worker", ["test", "--lib", "--no-run"]],
    ["hostHarness", "prisena", ["test", "--lib", "--no-run"]],
    ["laneHarness", "prisena-format-plugin-host", ["test", "--lib", "--no-run"]],
    ["runtimeHarness", "prisena-format-worker-runtime", ["test", "--lib", "--no-run"]],
    ["diagnosticsHarness", "prisena-worker-diagnostics", ["test", "--lib", "--no-run"]],
  ];
  for (const [role, pkg, action] of builds) {
    const selected = pkg === "prisena-default-worker";
    const argv = ["cargo", ...action, "-p", pkg, "--release", "--locked", "-vv", "--message-format=json", ...(selected ? ["--no-default-features", "--features", "plugin-parquet,query,generate"] : [])];
    const result = await command(argv, environment);
    writeFileSync(resolve(directory, `${role}.log`), result.err, { mode: 0o600 });
    const crate = pkg === "prisena" ? "prisena_lib" : pkg.replaceAll("-", "_");
    const calls = result.err.split("\n").filter(l => l.includes("Running `") && l.includes(`--crate-name ${crate} `) && (role === "worker" ? l.includes("--crate-type bin") : l.includes("--test")));
    if (calls.length !== 1 || !calls[0].includes("-C opt-level=3") || calls[0].includes("-C incremental=") || /-C debuginfo=[1-9]/.test(calls[0])) throw new Error("Actual compiler invocation does not prove the expected optimized build.");
    const cfg = [...calls[0].matchAll(/--cfg 'feature="([^"]+)"'/g)].map(x => x[1]).sort();
    if (selected && JSON.stringify(cfg) !== JSON.stringify(["generate", "plugin-parquet", "query"])) throw new Error("Actual Worker features do not match the normal product selection.");
    let executable: string | undefined;
    for (const line of result.out.split("\n")) {
      if (!line.startsWith("{")) continue;
      const value: unknown = JSON.parse(line);
      if (value && typeof value === "object" && "reason" in value && value.reason === "compiler-artifact" && "target" in value && value.target && typeof value.target === "object" && "name" in value.target && value.target.name === crate && "executable" in value && typeof value.executable === "string") executable = value.executable;
      if (role === "worker" && value && typeof value === "object" && "executable" in value && typeof value.executable === "string" && value.executable.endsWith("/prisena-default-worker")) executable = value.executable;
    }
    if (!executable || !executable.startsWith(`${root}/target/release/`)) throw new Error("No matching release executable.");
    paths[role] = executable;
    artifacts.push({ role, sha256: await hashArtifact(executable), compilerInvocationSha256: createHash("sha256").update(calls[0]).digest("hex"), optimized: true, incremental: false, debugInfo: false, selectedProductFeatures: selected });
    console.log(`Built ${role}.`);
  }
  const js = await Bun.build({ entrypoints: [resolve(root, "scripts/perf/webview-off.ts")], outdir: resolve(root, "target/release/perf-js"), target: "bun", minify: true, define: { __PRISENA_DIAGNOSTICS__: "false", __PRISENA_REACT_PROFILING__: "false", "import.meta.env.DEV": "false" } });
  if (!js.success || js.outputs.length !== 1) throw new Error("Production JS probe build failed.");
  paths.productionJavascript = js.outputs[0].path;
  artifacts.push({ role: "productionJavascript", sha256: await hashArtifact(js.outputs[0].path), compilerInvocationSha256: createHash("sha256").update(`bun${Bun.version}:normal:dev=false:profiling=false`).digest("hex"), optimized: true, incremental: false, debugInfo: false, selectedProductFeatures: false });
  const fixture = resolve(Bun.argv[2] ?? "");
  if (!Bun.argv[2]) throw new Error("A new disposable fixture path is required.");
  await command(["cargo", "run", "--release", "--locked", "-p", "prisena-parquet", "--example", "generate_plugin_perf_fixture", "--", fixture], environment);
  const inputs = workspaceInputs(root);
  const proof = { schemaVersion: "prisena-performance-build-proof-v1", sourceSha: source, rustVersion: rust, workspaceInputsSha256: inputs.sha256, workspaceDependencyFiles: inputs.count, artifacts };
  if (!validatePerformanceBuildProofV1(proof) || (await command(["git", "rev-parse", "HEAD"], environment)).out.trim() !== source || (await command(["git", "status", "--porcelain"], environment)).out.trim()) throw new Error("Build source changed or proof is invalid.");
  writeFileSync(resolve(root, "target/release/observability-build-proof.json"), JSON.stringify(proof), { mode: 0o600 });
  writeFileSync(resolve(directory, "executables.json"), JSON.stringify(paths), { mode: 0o600 });
  return { sourceSha: source, artifacts: artifacts.length, workspaceDependencyFiles: inputs.count, fixtureSha256: await hashArtifact(fixture) };
}
if (import.meta.main) { try { console.log(JSON.stringify(await buildProof())); } catch (e) { console.error(e instanceof Error ? e.message : "Baseline build failed."); process.exitCode = 1; } }
