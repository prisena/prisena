/**
 * Build the one Format Worker binary for a build configuration (ADR-0155).
 *
 *   bun run scripts/build-worker.ts [--config <path> | --plugins <ids>] [--release] [--sidecar]
 *
 * `--plugins` selects a temporary development profile. The file-backed
 * selection is `--config`, else `PRISENA_BUILD_CONFIG`, else
 * `build-configs/default.json`. Every selected plugin maps to its
 * `plugin-<id>` Cargo feature, `query: true` adds `query` when a selected
 * plugin declares Query, and a nonempty `generate` adds `generate`; the
 * plugins come from `plugins/formats/<id>/plugin.json`. Cargo decides freshness.
 * `--sidecar` copies the binary to
 * `src-tauri/binaries/prisena-default-worker-<target triple>` for the Tauri
 * bundler. Nothing is hashed and no receipt is written.
 */
import { spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync } from "node:fs";
import { isAbsolute, join, relative, resolve } from "node:path";
import { developmentSelectionDocument, parseBuildSelection, workerFeatures } from "./build-selection";
import { loadManifests } from "./format-plugins";

export const WORKER = "prisena-default-worker";
const repositoryRoot = resolve(import.meta.dir, "..");

interface Options {
  config: string | null;
  plugins: string[] | null;
  release: boolean;
  sidecar: boolean;
}

function fail(message: string): never {
  console.error(`build-worker: ${message}`);
  process.exit(1);
}

export function parseArguments(argv: readonly string[]): Options {
  const options: Options = { config: null, plugins: null, release: false, sidecar: false };
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    if (argument === "--release") options.release = true;
    else if (argument === "--sidecar") options.sidecar = true;
    else if (argument === "--config" || argument === "--plugins") {
      if (options.config !== null || options.plugins !== null) throw new Error("choose one --config or --plugins option");
      const value = argv[index + 1];
      if (!value || value.startsWith("--")) throw new Error(argument === "--config" ? "--config requires a build selection file" : "--plugins requires comma-separated plugin IDs");
      if (argument === "--config") options.config = value;
      else {
        options.plugins = value.split(",").map((id) => id.trim());
        if (options.plugins.includes("")) throw new Error("--plugins requires comma-separated, nonempty plugin IDs");
      }
      index += 1;
    } else {
      throw new Error(`unknown or repeated argument ${argument ?? ""}; usage: build-worker.ts [--config <path> | --plugins <ids>] [--release] [--sidecar]`);
    }
  }
  if (options.sidecar && options.plugins !== null) {
    throw new Error("--sidecar requires the app's shared build configuration; use --config or PRISENA_BUILD_CONFIG");
  }
  return options;
}

function display(path: string): string {
  return path.startsWith(`${repositoryRoot}/`) ? relative(repositoryRoot, path) : path;
}

function run(command: string, args: readonly string[], capture = false): string {
  const result = spawnSync(command, args, {
    cwd: repositoryRoot,
    encoding: "utf8",
    stdio: capture ? ["ignore", "pipe", "inherit"] : "inherit",
  });
  if (result.error) fail(`${command} could not start: ${result.error.message}`);
  if (result.status !== 0) fail(`${command} ${args.join(" ")} failed with status ${result.status}`);
  return capture ? result.stdout : "";
}

function hostTriple(): string {
  const host = run("rustc", ["-vV"], true).split("\n").find((line) => line.startsWith("host: "));
  if (host === undefined) fail("rustc -vV did not report a host triple");
  return host.slice("host: ".length).trim();
}

export function cargoTargetDirectory(): string {
  const metadata = JSON.parse(run("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], true)) as {
    target_directory: string;
  };
  return metadata.target_directory;
}

export function buildWorker(options: Options, native = false): {
  binary: string;
  targetDirectory: string;
  developerDetail: boolean;
  features: string[];
} {
  const configured = options.config ?? process.env.PRISENA_BUILD_CONFIG ?? "build-configs/default.json";
  const configPath = isAbsolute(configured) ? configured : resolve(process.cwd(), configured);
  const description = options.plugins === null ? display(configPath) : `--plugins ${options.plugins.join(",")}`;
  let features: string[];
  let developerDetail: boolean;
  try {
    const manifests = loadManifests(repositoryRoot);
    const selection = options.plugins === null
      ? parseBuildSelection(JSON.parse(readFileSync(configPath, "utf8")), manifests)
      : developmentSelectionDocument(options.plugins, manifests);
    features = workerFeatures(selection, manifests);
    developerDetail = selection.developerDetail;
  } catch (error) {
    fail(`${description}: ${(error as Error).message}`);
  }

  // Tauri exports the triple it builds for; build the Worker for the same one.
  const host = hostTriple();
  const target = native ? host : process.env.TAURI_ENV_TARGET_TRIPLE || host;
  const profile = options.release ? "release" : "debug";
  const cargoArgs = ["build", "--locked", "-p", WORKER, "--bin", WORKER, "--no-default-features",
    "--features", features.join(",")];
  if (options.release) cargoArgs.push("--release");
  if (target !== host) cargoArgs.push("--target", target);
  console.error(`build-worker: ${description} -> ${profile} ${target} --features ${features.join(",")}`);
  run("cargo", cargoArgs);

  const targetDirectory = cargoTargetDirectory();
  const binary = target === host
    ? join(targetDirectory, profile, WORKER)
    : join(targetDirectory, target, profile, WORKER);
  if (!existsSync(binary)) fail(`cargo reported success but ${binary} is missing`);
  if (options.sidecar) {
    const binaries = join(repositoryRoot, "src-tauri/binaries");
    mkdirSync(binaries, { recursive: true });
    const sidecar = join(binaries, `${WORKER}-${target}`);
    copyFileSync(binary, sidecar);
    chmodSync(sidecar, 0o755);
    console.error(`build-worker: sidecar ${display(sidecar)}`);
  } else {
    console.error(`build-worker: ${display(binary)}`);
  }
  return { binary, targetDirectory, developerDetail, features };
}

function main(): void {
  try {
    buildWorker(parseArguments(process.argv.slice(2)));
  } catch (error) {
    fail((error as Error).message);
  }
}

if (import.meta.main) main();
