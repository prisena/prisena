import { createHash } from "node:crypto";
import { createReadStream, readFileSync, readdirSync, statSync, realpathSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve, sep } from "node:path";
import { homedir } from "node:os";
import { validatePerformanceBuildProofV1 } from "../../src/generated/wire/validators";
import type { PerformanceBuildArtifactRoleV1, PerformanceBuildProofV1 } from "../../src/generated/wire/types";
import { runCommand } from "./process";
export async function hashArtifact(path: string): Promise<string> {
  if (statSync(path).size > 2 * 1024 ** 3) throw new Error("Artifact exceeds its hash budget.");
  const expected = statSync(path).size; let n = 0;
  const h = createHash("sha256"); for await (const c of createReadStream(path)) { n += c.length; if (n > expected || n > 2 * 1024 ** 3) throw new Error("Artifact grew during hashing."); h.update(c); }
  if (n !== expected) throw new Error("Artifact changed during hashing."); return h.digest("hex");
}
export function parseBuildJSON(raw: string): unknown {
  try { return JSON.parse(raw) as unknown; } catch { throw new Error("Build output is not valid JSON."); }
}
/** Make prerequisites, never output targets/comments, establish source ownership. */
export function auditDependency(content: string, root: string): boolean {
  const ownedRoot = realpathSync(root);
  const canonicalExisting = (path: string) => { try { return realpathSync(path); } catch { return path; } };
  const caches = [resolve(process.env.CARGO_HOME || resolve(homedir(), ".cargo"), "registry/src"),
    resolve(process.env.CARGO_HOME || resolve(homedir(), ".cargo"), "git/checkouts"),
    resolve(process.env.RUSTUP_HOME || resolve(homedir(), ".rustup"), "toolchains")].map(canonicalExisting);
  const beneath = (directory: string, path: string) => path === directory || path.startsWith(directory + sep);
  let owned = false;
  for (const line of content.replace(/\\\n/g, " ").split("\n")) {
    if (!line || line.startsWith("#")) continue;
    const colon = line.search(/(?<!\\):/);
    if (colon < 0) throw new Error("Malformed dependency evidence.");
    const rhs = line.slice(colon + 1);
    const words = rhs.match(/(?:\\.|[^\s])+/g) ?? [];
    for (const word of words) {
      const prerequisite = word.replace(/\\(.)/g, "$1");
      let path = resolve(root, prerequisite);
      try { path = realpathSync(path); } catch { throw new Error("Missing prerequisite source evidence."); }
      if (beneath(ownedRoot, path)) {
        if (!beneath(canonicalExisting(resolve(ownedRoot, "target")), path)) owned = true;
      } else if (!caches.some(cache => beneath(cache, path))) {
        throw new Error("Dependency prerequisites include foreign source inputs.");
      }
    }
  }
  return owned;
}
export function workspaceInputs(root: string) {
  const directory = resolve(root, "target/release/deps"); const h = createHash("sha256"); let count = 0;
  for (const file of readdirSync(directory).filter(x => x.endsWith(".d")).sort()) {
    const path = resolve(directory, file); if (statSync(path).size > 4 * 1024 * 1024) throw new Error("Dependency evidence exceeds its byte bound.");
    const content = readFileSync(path, "utf8");
    if (auditDependency(content, root)) { if (++count > 10000) throw new Error("Too many workspace dependency files."); h.update(file); h.update(content); }
  }
  if (count === 0) throw new Error("No workspace compiler inputs were found.");
  return { count, sha256: h.digest("hex") };
}
async function command(argv: string[], env: Record<string, string | undefined>, max = 32 * 1024 * 1024) {
  return runCommand(argv, env, max, 60 * 60 * 1000);
}

/** Reject conflicting spellings; these are actual compiler words, not directory names. */
export function compilerFacts(line: string) {
  const words = (line.match(/'[^']*'|"(?:\\.|[^"\\])*"|[^\s]+/g) ?? []).map(w => (w.startsWith("'") && w.endsWith("'")) || (w.startsWith('"') && w.endsWith('"')) ? w.slice(1, -1) : w);
  const codegen = new Map<string, string>(); const features: string[] = [];
  for (let i = 0; i < words.length; i++) {
    const w = words[i]; let arg: string | undefined;
    if (w === "-C" || w === "--codegen") arg = words[++i];
    else if (w.startsWith("-C")) arg = w.slice(2);
    else if (w.startsWith("--codegen=")) arg = w.slice(10);
    if (arg !== undefined) {
      const at = arg.indexOf("="); const key = at < 0 ? arg : arg.slice(0, at); const value = at < 0 ? "" : arg.slice(at + 1);
      if (codegen.has(key)) throw new Error("Conflicting compiler codegen options."); codegen.set(key, value);
    }
    if (w === "--cfg" && words[i + 1]?.startsWith('feature="')) features.push(words[++i].slice(9, -1));
  }
  if (codegen.get("opt-level") !== "3" || codegen.has("incremental") || (codegen.has("debuginfo") && codegen.get("debuginfo") !== "0")) throw new Error("Actual compiler invocation does not prove the expected optimized build.");
  return { features: features.sort() };
}

export function rejectCompilerOverrides(env: Record<string, string | undefined>) {
  if (["RUSTC", "CARGO_BUILD_RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER"].some(k => env[k])) throw new Error("Compiler overrides or wrappers are incompatible with this baseline.");
}
export async function buildProof() {
  const root = resolve(process.cwd());
  rejectCompilerOverrides(process.env);
  const target = resolve(root, "target"); mkdirSync(target, { recursive: true });
  if (realpathSync(target) !== target) throw new Error("Baseline target must be private to this worktree.");
  const environment = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("CARGO_PROFILE_") && !["CARGO_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"].includes(k)));
  Object.assign(environment, { CARGO_PROFILE_RELEASE_DEBUG: "0", CARGO_INCREMENTAL: "0", CARGO_BUILD_JOBS: "1", CARGO_TARGET_DIR: target });
  const source = (await command(["git", "rev-parse", "HEAD"], environment)).out.trim();
  if ((await command(["git", "status", "--porcelain"], environment)).out.trim()) throw new Error("Build proof requires clean committed source.");
  const compiler = (await command(["rustup", "which", "rustc"], environment)).out.trim();
  Object.assign(environment, { RUSTC: compiler, CARGO_BUILD_RUSTC: compiler, RUSTC_WRAPPER: "", RUSTC_WORKSPACE_WRAPPER: "", CARGO_BUILD_RUSTC_WRAPPER: "", CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER: "" });
  const compilerHash = await hashArtifact(compiler);
  const rust = (await command([compiler, "--version"], environment)).out.match(/^rustc (\d+\.\d+\.\d+)/)?.[1]; if (!rust) throw new Error("No toolchain version.");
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
    const workerFeatures = role === "spawnedHarness" ? "plugin-parquet,query,generate,test-support" : "plugin-parquet,query,generate";
    const argv = ["cargo", ...action, "-p", pkg, "--release", "--locked", "-vv", "--message-format=json", ...(selected ? ["--no-default-features", "--features", workerFeatures] : [])];
    const result = await command(argv, environment);
    writeFileSync(resolve(directory, `${role}.log`), result.err, { mode: 0o600 });
    const crate = pkg === "prisena" ? "prisena_lib" : pkg.replaceAll("-", "_");
    const calls = result.err.split("\n").filter(l => l.includes("Running `") && l.includes(`--crate-name ${crate} `) && (role === "worker" ? l.includes("--crate-type bin") : l.includes("--test")));
    if (calls.length !== 1 || !calls[0].includes(`${compiler} --crate-name`)) throw new Error("Missing unique actual compiler invocation.");
    const cfg = compilerFacts(calls[0]).features;
    if (selected && JSON.stringify(cfg) !== JSON.stringify(workerFeatures.split(",").sort())) throw new Error("Actual Worker features do not match the requested selection.");
    let executable: string | undefined;
    for (const line of result.out.split("\n")) {
      if (!line.startsWith("{")) continue;
      const value = parseBuildJSON(line);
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
  const proof = { schemaVersion: "prisena-performance-build-proof-v1", sourceSha: source, rustVersion: rust, compilerSha256: compilerHash, workspaceInputsSha256: inputs.sha256, workspaceDependencyFiles: inputs.count, fixtureSha256: await hashArtifact(fixture), fixtureBytes: statSync(fixture).size, artifacts };
  if (!validatePerformanceBuildProofV1(proof) || (await command(["git", "rev-parse", "HEAD"], environment)).out.trim() !== source || (await command(["git", "status", "--porcelain"], environment)).out.trim()) throw new Error("Build source changed or proof is invalid.");
  writeFileSync(resolve(root, "target/release/observability-build-proof.json"), JSON.stringify(proof), { mode: 0o600 });
  writeFileSync(resolve(directory, "executables.json"), JSON.stringify(paths), { mode: 0o600 });
  return { sourceSha: source, artifacts: artifacts.length, workspaceDependencyFiles: inputs.count, fixtureSha256: await hashArtifact(fixture) };
}
if (import.meta.main) { try { console.log(JSON.stringify(await buildProof())); } catch (e) { console.error(e instanceof Error && !("code" in e) ? e.message : "Baseline build failed; existing evidence was preserved."); process.exitCode = 1; } }
