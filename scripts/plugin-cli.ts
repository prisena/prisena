import { spawnSync } from "node:child_process";
import { join, resolve } from "node:path";
import { buildWorker, cargoTargetDirectory, WORKER } from "./build-worker";

const root = resolve(import.meta.dir, "..");
const args = process.argv.slice(2);
if (args[0] === "--") args.shift();

let config: string | null = null;
if (args[0] === "--config") {
  args.shift();
  config = args.shift() ?? null;
  if (config === null) {
    console.error("plugin: --config requires a build selection file");
    process.exit(2);
  }
}

const help = args.length === 1 && (args[0] === "--help" || args[0] === "-h");
const worker = help ? null : buildWorker({ config, release: false, sidecar: false }, true);
const harness = "prisena-plugin-harness";
const cargoArgs = ["build", "--locked", "-p", harness, "--bin", "prisena-plugin"];
if (worker === null) {
  cargoArgs.push("--features", "cli");
} else {
  // Resolve the CLI with the selected Worker's engine features. --bin keeps
  // the CLI as the only build target in this invocation.
  const features = [`${harness}/cli`, ...worker.features.map((feature) => `${WORKER}/${feature}`)];
  cargoArgs.push("-p", WORKER, "--no-default-features", "--features", features.join(","));
}
const build = spawnSync("cargo", cargoArgs, {
  cwd: root,
  stdio: "inherit",
});
if (build.error || build.status !== 0) {
  if (build.error) console.error("plugin: " + build.error.message);
  process.exit(build.status ?? 1);
}

const directory = worker?.targetDirectory ?? cargoTargetDirectory();
if (worker !== null) {
  args.push("--worker", worker.binary);
  if (worker.developerDetail) args.push("--developer-detail");
}

const child = Bun.spawn([join(directory, "debug", "prisena-plugin"), ...args], {
  stdin: "inherit", stdout: "inherit", stderr: "inherit",
});
const interrupt = () => {
  if (child.exitCode === null) child.kill("SIGINT");
};
process.on("SIGINT", interrupt);
try {
  process.exitCode = await child.exited;
} finally {
  process.off("SIGINT", interrupt);
}
