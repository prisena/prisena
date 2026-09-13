import { spawnSync } from "node:child_process";

type RunScript = (script: string) => number;

const runScript: RunScript = (script) => {
  const result = spawnSync("bun", ["run", script], { stdio: "inherit" });
  if (result.error) {
    console.error(result.error.message);
    return 1;
  }
  return result.status ?? 1;
};

// Tauri sets "true" for build --debug. Missing/unrecognized values retain
// the checked build path so a release invocation cannot silently skip types.
export function buildNativeFrontend(
  debug: string | undefined,
  run: RunScript = runScript,
): number {
  if (debug !== "true") {
    const checked = run("typecheck");
    if (checked !== 0) return checked;
  }
  return run("build:bundle");
}

if (import.meta.main) {
  process.exitCode = buildNativeFrontend(process.env.TAURI_ENV_DEBUG);
}
