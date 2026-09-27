/**
 * A production bundle carries no Browser Mock recording (ADR-0155 P6).
 *
 *   bun run scripts/check-dist-assets.ts [directory]   # default: dist
 *
 * `bun run build:bundle` runs it after `vite build`, and the selected-frontend
 * audit (`bun run frontend-selection:check`) runs it on every profile it
 * builds. The recordings under `test-data/mock/` are development evidence
 * that only Vite's dev server serves, under `/__prisena-mock/`. A build output
 * fails when it holds a recording's bytes or name (a hashed asset such as
 * `open-<hash>.json`, `projection-001-<hash>.json` or `rows-000-<hash>.bin`),
 * any `.bin` file, or code that names the recordings' path.
 */
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { basename, dirname, extname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export interface BuiltFile {
  /** Relative to the build output. */
  readonly path: string;
  readonly bytes: Uint8Array;
}

export interface Recording {
  /** The file name, such as `projection-001.json`. */
  readonly name: string;
  readonly sha256: string;
}

const repositoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const RECORDINGS_ROOT = join(repositoryRoot, "test-data/mock");
/** Text that only the development loader and server spell. */
const RECORDING_PATH_MARKERS = ["__prisena-mock", "test-data/mock"] as const;
const TEXT_EXTENSIONS = new Set([".css", ".html", ".js", ".json", ".map", ".mjs", ".txt"]);

function sha256(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

function filesUnder(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    return entry.isDirectory() ? filesUnder(path) : entry.isFile() ? [path] : [];
  });
}

/** Every recording under `root`, by name and content. */
export function recordingsUnder(root: string = RECORDINGS_ROOT): Recording[] {
  return filesUnder(root).map((path) => ({ name: basename(path), sha256: sha256(readFileSync(path)) }));
}

/** The files of one build output. */
export function builtFiles(directory: string): BuiltFile[] {
  return filesUnder(directory).map((path) => ({ path: relative(directory, path), bytes: readFileSync(path) }));
}

/** `open-<hash>.json` is Vite's hashed copy of the recording `open.json`. */
function namesRecording(file: string, recording: string): boolean {
  const extension = extname(recording);
  if (extname(file) !== extension) return false;
  const name = basename(file);
  if (name === recording) return true;
  const stem = recording.slice(0, recording.length - extension.length);
  const suffix = name.slice(stem.length + 1, name.length - extension.length);
  return name.startsWith(`${stem}-`) && /^[A-Za-z0-9_-]+$/.test(suffix);
}

/** Why each file of a build output may not ship; empty when none. */
export function recordingViolations(built: readonly BuiltFile[], recordings: readonly Recording[]): string[] {
  const byContent = new Map(recordings.map((recording) => [recording.sha256, recording.name]));
  const violations: string[] = [];
  for (const file of built) {
    if (extname(file.path) === ".bin") violations.push(`${file.path} is a binary recording file`);
    const named = recordings.find((recording) => namesRecording(file.path, recording.name));
    if (named) violations.push(`${file.path} is named like the recording ${named.name}`);
    const copied = byContent.get(sha256(file.bytes));
    if (copied) violations.push(`${file.path} holds the bytes of the recording ${copied}`);
    if (TEXT_EXTENSIONS.has(extname(file.path))) {
      const text = new TextDecoder().decode(file.bytes);
      for (const marker of RECORDING_PATH_MARKERS) {
        if (text.includes(marker)) violations.push(`${file.path} names the recordings' path ${marker}`);
      }
    }
  }
  return violations;
}

/** Check one build output; returns how many files it holds. */
export function checkBuildOutput(directory: string, recordings: readonly Recording[] = recordingsUnder()): number {
  const built = builtFiles(directory);
  if (built.length === 0) throw new Error(`${directory} holds no build output`);
  const violations = recordingViolations(built, recordings);
  if (violations.length > 0) {
    throw new Error(`${directory} carries Browser Mock recordings:\n  ${violations.join("\n  ")}`);
  }
  return built.length;
}

if (import.meta.main) {
  const directory = resolve(process.argv[2] ?? "dist");
  try {
    const count = checkBuildOutput(directory);
    process.stdout.write(`${relative(process.cwd(), directory) || "."}: ${count} files, no Browser Mock recording\n`);
  } catch (error) {
    process.stderr.write(`check-dist-assets: ${error instanceof Error ? error.message : String(error)}\n`);
    process.exitCode = 1;
  }
}
