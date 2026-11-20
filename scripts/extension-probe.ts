import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

import { OUTPUTS, PLUGIN_ID, loadManifests, renderOutputs, staleOutputs } from "./format-plugins";
import { scaffoldDirectoryMarker, scaffoldFixturePath } from "./plugin-new";

const usage = "Usage: bun run extension-probe:check [--audit <baseline> <plugin-id>]";
const generatedPaths: ReadonlySet<string> = new Set(Object.values(OUTPUTS));

type Arguments = { mode: "probe" } | { mode: "help" } | { mode: "audit"; baseline: string; id: string };

export function parseProbeArguments(args: readonly string[]): Arguments {
  if (args.length === 0) return { mode: "probe" };
  if (args.length === 1 && args[0] === "--help") return { mode: "help" };
  if (args.length === 3 && args[0] === "--audit") {
    const [, baseline, id] = args;
    if (baseline && id && id.length <= 64 && PLUGIN_ID.test(id)) return { mode: "audit", baseline, id };
  }
  throw new Error(usage);
}

function run(cwd: string, command: string[], env: NodeJS.ProcessEnv = process.env): string {
  const result = spawnSync(command[0]!, command.slice(1), {
    cwd, env, encoding: "utf8", maxBuffer: 8 * 1024 * 1024,
  });
  if (result.error) throw new Error(`${command[0]} could not run: ${result.error.message}`);
  if (result.status !== 0) {
    const detail = [result.stdout.trim().slice(-3_000), result.stderr.trim().slice(-3_000)]
      .filter(Boolean).join("\n");
    throw new Error(`${command.join(" ")} failed${detail ? "\n" + detail : ""}`);
  }
  return result.stdout;
}

function git(root: string, ...args: string[]): string {
  return run(root, ["git", ...args]);
}

function changedPaths(root: string, base: string): string[] {
  const diff = ["diff", "--name-only", "-z", "--no-renames", "--ignore-submodules=none"];
  const results = [
    git(root, ...diff, base, "HEAD", "--"),
    git(root, ...diff, "--cached", "HEAD", "--"),
    git(root, ...diff, "--"),
    git(root, "ls-files", "--others", "--exclude-standard", "-z", "--"),
  ];
  return [...new Set(results.flatMap((result) => result.split("\0").filter(Boolean)))].sort();
}

/** Find the first path that cannot belong to this one plugin's addition. */
export function unexpectedExtensionPath(paths: readonly string[], id: string, fixtures: readonly string[]): string | undefined {
  const plugin = `plugins/formats/${id}/`;
  return paths.find((path) => path !== "Cargo.lock" && !generatedPaths.has(path)
    && !path.startsWith(plugin) && !fixtures.includes(path));
}

type LockedPackage = { name: string; version: string; source?: string; checksum?: string };

function packageIdentities(lockfile: string): Set<string> {
  const lock = Bun.TOML.parse(lockfile) as { package?: LockedPackage[] };
  if (!Array.isArray(lock.package)) throw new Error("Cargo.lock is missing its package inventory.");
  return new Set(lock.package.map(({ name, version, source, checksum }) => JSON.stringify([name, version, source, checksum])));
}

/** Verify both sides of shared generated changes against the generator. */
export function auditExtension(root: string, baseline: string, id: string): string[] {
  if (!PLUGIN_ID.test(id) || id.length > 64) throw new Error("Expected a valid plugin id.");
  const base = git(root, "rev-parse", "--verify", "--end-of-options", `${baseline}^{commit}`).trim();
  const plugin = `plugins/formats/${id}`;
  if (git(root, "ls-tree", base, "--", plugin).trim()) {
    throw new Error(`${plugin} already exists at the comparison base.`);
  }
  const paths = changedPaths(root, base);
  if (!paths.includes(`${plugin}/plugin.json`)) throw new Error(`Expected a new declaration at ${plugin}/plugin.json.`);
  const manifests = loadManifests(root);
  const manifest = manifests.find((candidate) => candidate.id === id);
  if (!manifest) throw new Error(`Could not load the declaration for ${id}.`);
  const fixtures = manifest.targetShape === "directory"
    ? [`${scaffoldFixturePath(id, null)}/${scaffoldDirectoryMarker}`]
    : manifest.recognition.extensions.map((extension) => scaffoldFixturePath(id, extension));
  const unexpected = unexpectedExtensionPath(paths, id, fixtures);
  if (unexpected) throw new Error(`Shared handwritten change at ${unexpected}.`);

  const stale = staleOutputs(root, renderOutputs(root, manifests));
  if (stale.length !== 0) throw new Error(`Generated output is stale at ${stale[0]}.`);
  const before = new Map(renderOutputs(root, manifests.filter((candidate) => candidate.id !== id))
    .map(({ path, content }) => [path, content]));
  for (const path of paths.filter((path) => generatedPaths.has(path))) {
    if (before.get(path) !== git(root, "show", `${base}:${path}`)) {
      throw new Error(`Shared handwritten change at ${path}.`);
    }
  }
  if (paths.includes("Cargo.lock")) {
    const prior = packageIdentities(git(root, "show", `${base}:Cargo.lock`));
    const current = packageIdentities(readFileSync(join(root, "Cargo.lock"), "utf8"));
    if ([...prior].some((identity) => !current.has(identity))) {
      throw new Error("Cargo.lock changes an existing locked package identity.");
    }
  }
  return paths;
}

function chooseProbeId(root: string): string {
  const manifests = loadManifests(root);
  let ordinal = 0;
  for (;;) {
    const id = ordinal === 0 ? "extension-probe" : `extension-probe-${ordinal}`;
    const format = id.replaceAll("-", "");
    if (!existsSync(join(root, "plugins/formats", id))
      && !existsSync(join(root, scaffoldFixturePath(id, ".extprobe")))
      && !manifests.some((manifest) => manifest.formatId === format)) return id;
    ordinal++;
  }
}

function runProbe(root: string): void {
  const started = performance.now();
  const env: NodeJS.ProcessEnv = { ...process.env };
  for (const key of [
    "GIT_DIR", "GIT_COMMON_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES", "PRISENA_BUILD_CONFIG",
  ]) {
    delete env[key];
  }
  const probeGit = (cwd: string, ...args: string[]) =>
    run(cwd, ["git", "-c", "core.hooksPath=/dev/null", ...args], env);
  const base = probeGit(root, "rev-parse", "HEAD").trim();
  const temporary = mkdtempSync(join(tmpdir(), "prisena-extension-probe-"));
  const repository = join(temporary, "repository.git");
  const checkout = join(temporary, "worktree");
  env.CARGO_TARGET_DIR = join(temporary, "target");
  try {
    // The comparison ref is private to the probe, even on an implementation branch.
    probeGit(temporary, "clone", "--quiet", "--bare", "--shared", "--no-tags", "--", root, repository);
    probeGit(repository, "update-ref", "refs/remotes/origin/main", base);
    probeGit(repository, "worktree", "add", "--quiet", "--detach", checkout, base);
    const id = chooseProbeId(checkout);
    const sample = scaffoldFixturePath(id, ".extprobe");
    console.log(`Probing commit ${base} with ${id}.`);
    run(checkout, ["bun", "run", "plugin:new", id, "--extension", ".extprobe"], env);
    run(checkout, ["bun", "run", "format-plugins:check"], env);
    const audit = ["bun", "run", "scripts/extension-probe.ts", "--audit", base, id];
    run(checkout, audit, env);

    console.log("Running the new plugin's Worker gate.");
    const gate = run(checkout, ["bun", "run", "default-worker:check", "--plugin", id], env);
    const selections = gate.match(/^Worker selections \((\d+)\)\n(?:  [^\n]+\n)+/m);
    if (selections?.[1] !== "5" || !gate.includes(`Scoped Worker plugin ${id} features`)) {
      throw new Error(`Expected five scoped Worker selections for ${id}.\n${selections?.[0] ?? gate.slice(-3_000)}`);
    }
    console.log(selections[0].trimEnd());

    const report = JSON.parse(run(checkout, ["bun", "run", "plugin", "--", "--plugins", id,
      "open", sample, "--plugin", id, "--json"], env)) as {
        schemaVersion?: string;
        outcome?: string;
        worker?: { epochReference?: string };
        session?: unknown;
        steps?: { kind?: string; result?: { pages?: { id?: string }[] } }[];
      };
    if (report.schemaVersion !== "prisena-plugin-cli-v1" || report.outcome !== "succeeded"
      || !report.worker?.epochReference || !report.session || report.steps?.[0]?.kind !== "open"
      || !report.steps[0].result?.pages?.some((page) => page.id === "overview")) {
      throw new Error("The confined CLI did not return an Epoch, Session and Overview.");
    }
    console.log("The confined CLI opened the sample and returned an Epoch, Session and Overview.");
    const paths = run(checkout, audit, env).trim().split("\n");
    console.log("Allowed changes");
    for (const path of paths) console.log(`  ${path}`);
    console.log(`Extension Probe passed with zero shared handwritten edits in ${((performance.now() - started) / 1_000).toFixed(2)} seconds.`);
  } finally {
    // The bare repository and checkout both live under this owned temporary root.
    rmSync(temporary, { force: true, recursive: true });
  }
}

if (import.meta.main) {
  try {
    const args = parseProbeArguments(process.argv.slice(2));
    const root = resolve(import.meta.dir, "..");
    if (args.mode === "help") console.log(usage);
    else if (args.mode === "audit") auditExtension(root, args.baseline, args.id).forEach((path) => console.log(path));
    else runProbe(root);
  } catch (error) {
    console.error(`extension-probe: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 1;
  }
}
