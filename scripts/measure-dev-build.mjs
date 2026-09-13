#!/usr/bin/env node
// Local measurement only: no checkout, cache removal, profile edits, or retries.
// Use non-secret argv and build flags; raw logs and reports stay in the ignored run directory.
import { spawn, spawnSync, execFileSync } from 'node:child_process';
import { open, mkdir, readdir, readFile, writeFile, stat, statfs, copyFile } from 'node:fs/promises';
import { dirname, resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { availableParallelism, cpus, totalmem } from 'node:os';

const BUILD_KEYS = /^(?:MACOSX_DEPLOYMENT_TARGET|CARGO_TARGET_DIR|CARGO_BUILD_JOBS|CARGO_BUILD_TARGET|CARGO_INCREMENTAL|CARGO_PROFILE_(?:DEV|TEST|RELEASE)_(?:DEBUG|OPT_LEVEL|INCREMENTAL|CODEGEN_UNITS|SPLIT_DEBUGINFO|STRIP|LTO|PANIC|DEBUG_ASSERTIONS|OVERFLOW_CHECKS)|RUSTFLAGS|RUSTDOCFLAGS|CARGO_ENCODED_RUSTFLAGS|RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|CC|CXX|CFLAGS|CXXFLAGS|LDFLAGS)$/;
const GiB = 1024 ** 3;
const USAGE = `Usage: node scripts/measure-dev-build.mjs --label NAME --output-dir DIR --cwd DIR
  [--cargo-target-dir DIR] [--min-free-gib 8] [--env BUILD_KEY=VALUE] -- COMMAND [ARG...]
One explicit command, spawned without a shell. Add Cargo --timings to capture unit data.
Output directory must be new or empty; it receives an ignore-all .gitignore.
--cargo-target-dir sets CARGO_TARGET_DIR and selects the report directory.
Only the allowlisted Cargo/Rust/compiler build variables are recorded; never supply secrets.
Cargo duration is a compiler job including link where applicable, never linker-only time.
Use one measurement at a time for a target directory; the latest changed report is copied.\n`;

export function parseArguments(argv) {
  if (argv.length === 1 && argv[0] === '--help') return { help: true };
  const separator = argv.indexOf('--');
  if (separator < 0 || !argv[separator + 1]) throw new Error('An explicit command after -- is required');
  const result = { command: argv.slice(separator + 1), env: {}, minFreeGiB: 8 };
  const names = { '--label': 'label', '--output-dir': 'outputDir', '--cwd': 'cwd', '--cargo-target-dir': 'cargoTargetDir', '--min-free-gib': 'minFreeGiB' };
  for (let i = 0; i < separator; i += 2) {
    const flag = argv[i], value = argv[i + 1];
    if (i + 1 >= separator) throw new Error(`Missing value for ${flag}`);
    if (flag === '--env') {
      const split = value.indexOf('=');
      const key = value.slice(0, split);
      if (split < 1 || !BUILD_KEYS.test(key)) throw new Error('--env accepts only non-secret allowlisted build variables');
      if (Object.hasOwn(result.env, key)) throw new Error(`Duplicate override ${key}`);
      result.env[key] = value.slice(split + 1);
    } else {
      if (!Object.hasOwn(names, flag)) throw new Error(`Unknown option ${flag}`);
      const key = names[flag];
      if (key !== 'minFreeGiB' && Object.hasOwn(result, key)) throw new Error(`Duplicate option ${flag}`);
      result[key] = value;
    }
  }
  if (!/^[a-zA-Z0-9][a-zA-Z0-9._-]*$/.test(result.label ?? '')) throw new Error('A simple nonempty --label is required');
  if (!result.outputDir || !result.cwd) throw new Error('--output-dir and --cwd are required');
  result.minFreeGiB = Number(result.minFreeGiB);
  if (!Number.isFinite(result.minFreeGiB) || result.minFreeGiB < 0) throw new Error('--min-free-gib must be a finite nonnegative number');
  result.cwd = resolve(result.cwd);
  result.outputDir = resolve(result.outputDir);
  if (result.cargoTargetDir) {
    if (Object.hasOwn(result.env, 'CARGO_TARGET_DIR')) throw new Error('Set the target directory only through --cargo-target-dir');
    result.cargoTargetDir = resolve(result.cwd, result.cargoTargetDir);
    result.env.CARGO_TARGET_DIR = result.cargoTargetDir;
  }
  return result;
}

// Read a JSON array only. The HTML is never executed, imported, or evaluated.
export function parseCargoTimingHtml(html, localCrates = []) {
  const marker = /\bconst\s+UNIT_DATA\s*=\s*/g.exec(html);
  if (!marker) throw new Error('Cargo report has no const UNIT_DATA');
  const start = marker.index + marker[0].length;
  if (html[start] !== '[') throw new Error('UNIT_DATA is not a JSON array');
  let depth = 0, quoted = false, escaped = false, end = -1;
  for (let i = start; i < html.length; i++) {
    const character = html[i];
    if (quoted) {
      if (escaped) escaped = false;
      else if (character === '\\') escaped = true;
      else if (character === '"') quoted = false;
    } else if (character === '"') quoted = true;
    else if (character === '[') depth++;
    else if (character === ']' && --depth === 0) { end = i + 1; break; }
  }
  if (end < 0 || !/^\s*;/.test(html.slice(end))) throw new Error('UNIT_DATA is not a terminated JSON array');
  const raw = JSON.parse(html.slice(start, end));
  const locals = new Set(localCrates.map((crate) => crate.name ?? crate));
  const numberOrNull = (value, field) => {
    if (value == null) return null;
    if (typeof value !== 'number' || !Number.isFinite(value) || value < 0) throw new Error(`Invalid Cargo timing ${field}`);
    return value;
  };
  const units = raw.map((unit) => {
    if (!unit || typeof unit.name !== 'string' || typeof unit.duration !== 'number') throw new Error('Invalid Cargo timing unit');
    if (unit.sections != null && !Array.isArray(unit.sections)) throw new Error('Invalid Cargo timing sections');
    const sections = (unit.sections ?? []).map((section) => {
      if (!Array.isArray(section) || section.length !== 2 || typeof section[0] !== 'string' || !section[1]) throw new Error('Invalid Cargo timing section');
      const startSeconds = numberOrNull(section[1].start, 'section.start');
      const endSeconds = numberOrNull(section[1].end, 'section.end');
      if (startSeconds === null || endSeconds === null || endSeconds < startSeconds) throw new Error('Invalid Cargo timing section bounds');
      return { name: section[0], startSeconds, endSeconds, durationSeconds: endSeconds - startSeconds };
    });
    const codegen = sections.find((section) => section.name === 'codegen');
    return {
      name: unit.name, target: unit.target ?? null, mode: unit.mode ?? null,
      version: unit.version ?? null, local: locals.has(unit.name),
      startSeconds: numberOrNull(unit.start, 'start'), durationSeconds: numberOrNull(unit.duration, 'duration'),
      codegenStartSeconds: codegen?.startSeconds ?? numberOrNull(unit.codegen_start, 'codegen_start'),
      codegenSeconds: codegen?.durationSeconds ?? numberOrNull(unit.codegen_time, 'codegen_time'),
      codegenSource: codegen ? 'sections.codegen' : (unit.codegen_time != null ? 'codegen_time' : null),
      sections,
    };
  });
  return {
    semantics: {
      durationSeconds: 'Cargo unit/compiler job elapsed time including link where applicable; not a linker-only measurement. Build-script units measure their own execution.',
      codegenSeconds: 'Cargo codegen section end minus start, or legacy codegen_time; not a separately measured linker duration. Null means Cargo did not expose it.',
      codegenStartSeconds: 'Offset from the start of this compiler unit, matching Cargo section coordinates.',
      sections: 'Cargo-reported section offsets retained separately. Total compiler-job duration is never relabeled as linking.',
      summedDurations: 'Units can overlap; their sum is not build wall time. Cached units may be absent.',
    },
    unitCount: units.length, localCrates, localUnits: units.filter((unit) => unit.local),
    units: units.sort((a, b) => b.durationSeconds - a.durationSeconds),
  };
}

export function parseMacTime(text) {
  const number = '(\\d+(?:\\.\\d+)?)';
  const last = (pattern) => [...text.matchAll(pattern)].at(-1)?.[1];
  const scalar = (label) => {
    const value = last(new RegExp(`^\\s*${label}\\s+${number}\\s*$`, 'gm'));
    return value === undefined ? null : Number(value);
  };
  const rss = last(/^\s*(\d+)\s+maximum resident set size\s*$/gm);
  return { realSeconds: scalar('real'), userSeconds: scalar('user'), systemSeconds: scalar('sys'), maximumResidentSetSizeBytes: rss === undefined ? null : Number(rss) };
}

function git(cwd, args) {
  return execFileSync('git', ['-C', cwd, ...args], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 8 * 1024 * 1024 }).trimEnd();
}

async function localWorkspaceCrates(root) {
  const manifest = await readFile(join(root, 'Cargo.toml'), 'utf8');
  const workspace = manifest.match(/^\[workspace\]\s*\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m)?.[1];
  const members = workspace?.match(/\bmembers\s*=\s*(\[[\s\S]*?\])/s)?.[1];
  if (!members) throw new Error('Expected an explicit Cargo workspace members array');
  const paths = JSON.parse(members.replace(/,\s*\]/, ']'));
  return Promise.all(paths.map(async (path) => {
    const content = await readFile(join(root, path, 'Cargo.toml'), 'utf8');
    const packageSection = content.match(/^\[package\]\s*\n([\s\S]*?)(?=^\[|$(?![\s\S]))/m)?.[1];
    const name = packageSection?.match(/^name\s*=\s*"([^"\n]+)"/m)?.[1];
    if (!name) throw new Error(`Missing package name in workspace member ${path}`);
    return { name, path };
  }));
}

async function freeDisk(path) {
  let existing = path;
  for (;;) {
    try {
      const fs = await statfs(existing);
      return { path, checkedAncestor: existing, availableGiB: fs.bavail * fs.bsize / GiB };
    } catch (error) {
      if (error.code !== 'ENOENT' || dirname(existing) === existing) throw error;
      existing = dirname(existing);
    }
  }
}

async function timingFiles(target) {
  if (!target) return [];
  const directory = join(target, 'cargo-timings');
  let entries;
  try { entries = await readdir(directory); } catch (error) { if (error.code === 'ENOENT') return []; throw error; }
  return Promise.all(entries.filter((entry) => /^cargo-timing.*\.html$/.test(entry)).map(async (name) => {
    const path = join(directory, name), info = await stat(path);
    return { path, mtimeMs: info.mtimeMs, size: info.size };
  }));
}

async function execute(command, cwd, env, outputDir) {
  const stdout = await open(join(outputDir, 'stdout.log'), 'wx');
  const stderr = await open(join(outputDir, 'stderr.log'), 'wx');
  const timed = process.platform === 'darwin';
  const started = performance.now();
  try {
    return await new Promise((resolveRun) => {
      const child = spawn(timed ? '/usr/bin/time' : command[0], timed ? ['-lp', ...command] : command.slice(1), {
        cwd, env, shell: false, stdio: ['ignore', stdout.fd, stderr.fd],
        // Forward interruptions to the complete measured process group on Unix.
        detached: process.platform !== 'win32',
      });
      let spawnError = null;
      const forward = (signal) => {
        try { process.platform === 'win32' ? child.kill(signal) : process.kill(-child.pid, signal); }
        catch (error) { if (error.code !== 'ESRCH') spawnError = error.message; }
      };
      const interrupt = () => forward('SIGINT'), terminate = () => forward('SIGTERM');
      process.on('SIGINT', interrupt); process.on('SIGTERM', terminate);
      child.once('error', (error) => { spawnError = error.message; });
      child.once('close', (exitCode, signal) => {
        process.off('SIGINT', interrupt); process.off('SIGTERM', terminate);
        resolveRun({ exitCode, signal, spawnError, durationSeconds: (performance.now() - started) / 1000, timeCommand: timed ? ['/usr/bin/time', '-lp'] : null });
      });
    });
  } finally { await stdout.close(); await stderr.close(); }
}

export async function measure(options) {
  await mkdir(dirname(options.outputDir), { recursive: true });
  try { await mkdir(options.outputDir); }
  catch (error) {
    if (error.code !== 'EEXIST') throw error;
    if ((await readdir(options.outputDir)).length) throw new Error('Output directory is not empty; refusing a run collision');
  }
  // Exclusive creation also resolves concurrent attempts to use an empty directory.
  await writeFile(join(options.outputDir, '.gitignore'), '*\n', { flag: 'wx' });
  const summary = {
    schemaVersion: 1, label: options.label, status: 'preflight', command: options.command,
    cwd: options.cwd, startedAt: new Date().toISOString(), outputDir: options.outputDir,
    host: { platform: process.platform, architecture: process.arch, cpu: cpus()[0]?.model ?? null, logicalCpus: availableParallelism(), memoryGiB: totalmem() / GiB, node: process.version },
    errors: [],
  };
  try {
    const root = git(options.cwd, ['rev-parse', '--show-toplevel']);
    const status = git(root, ['status', '--porcelain=v1', '--untracked-files=normal']);
    summary.source = { root, sha: git(root, ['rev-parse', 'HEAD']), dirty: status.length > 0, status };
    const localCrates = await localWorkspaceCrates(root);
    const env = { ...process.env, ...options.env };
    summary.effectiveBuildOverrides = Object.fromEntries(Object.entries(env).filter(([key]) => BUILD_KEYS.test(key)));
    summary.suppliedBuildOverrides = options.env;
    const target = options.cargoTargetDir ?? (env.CARGO_TARGET_DIR ? resolve(options.cwd, env.CARGO_TARGET_DIR) : null);
    summary.cargoTargetDir = target;
    summary.diskBefore = await Promise.all([...new Set([options.cwd, options.outputDir, target].filter(Boolean))].map(freeDisk));
    summary.minimumFreeGiB = options.minFreeGiB;
    for (const disk of summary.diskBefore) if (disk.availableGiB < options.minFreeGiB) throw new Error(`Free disk below ${options.minFreeGiB} GiB at ${disk.path}: ${disk.availableGiB.toFixed(2)} GiB`);
    if (process.platform === 'darwin') {
      const probe = spawnSync('/usr/bin/time', ['-lp', '/usr/bin/true'], { encoding: 'utf8', env });
      if (probe.status !== 0 || Object.values(parseMacTime(probe.stderr ?? '')).some((value) => value === null)) {
        throw new Error('/usr/bin/time -lp is unavailable (sandbox may deny sysctl kern.clockrate); run with the required OS permission before measuring');
      }
    }
    const before = new Map((await timingFiles(target)).map((file) => [file.path, file]));
    summary.status = 'running';
    await writeFile(join(options.outputDir, 'summary.json'), `${JSON.stringify(summary, null, 2)}\n`);
    summary.run = await execute(options.command, options.cwd, env, options.outputDir);
    // Preserve Cargo's report immediately before any further command can overwrite it.
    const changed = (await timingFiles(target)).filter((file) => {
      const previous = before.get(file.path);
      return !previous || previous.mtimeMs !== file.mtimeMs || previous.size !== file.size;
    }).sort((a, b) => b.mtimeMs - a.mtimeMs);
    if (changed.length) {
      const report = join(options.outputDir, `${options.label}.cargo-timing.html`);
      await copyFile(changed[0].path, report);
      summary.cargoTiming = { status: 'captured', source: changed[0].path, report };
      const unitPath = join(options.outputDir, 'cargo-units.json');
      await writeFile(unitPath, `${JSON.stringify(parseCargoTimingHtml(await readFile(report, 'utf8'), localCrates), null, 2)}\n`, { flag: 'wx' });
      summary.cargoTiming.units = unitPath;
    } else summary.cargoTiming = { status: target ? 'noNewReport' : 'targetDirectoryNotSupplied' };
    if (process.platform === 'darwin') {
      const stderr = await readFile(join(options.outputDir, 'stderr.log'), 'utf8');
      summary.resourceUsage = parseMacTime(stderr);
      if (Object.values(summary.resourceUsage).some((value) => value === null)) throw new Error('Incomplete /usr/bin/time -lp counters; see stderr.log');
    }
    summary.diskAfter = await Promise.all(summary.diskBefore.map(({ path }) => freeDisk(path)));
    summary.status = summary.run.exitCode === 0 && !summary.run.spawnError ? 'succeeded' : 'failed';
    if (summary.status === 'failed') summary.errors.push(summary.run.spawnError ?? `Command exited with ${summary.run.exitCode ?? summary.run.signal}`);
  } catch (error) { summary.status = 'failed'; summary.errors.push(error.message); }
  summary.finishedAt = new Date().toISOString();
  const summaryPath = join(options.outputDir, 'summary.json');
  await writeFile(summaryPath, `${JSON.stringify(summary, null, 2)}\n`);
  console.log(JSON.stringify({ label: summary.label, status: summary.status, durationSeconds: summary.run?.durationSeconds ?? null, exitCode: summary.run?.exitCode ?? null, summary: summaryPath, outputDir: options.outputDir, errors: summary.errors }));
  return summary.status === 'succeeded' ? 0 : (summary.run?.exitCode || 1);
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href === import.meta.url) {
  try {
    const options = parseArguments(process.argv.slice(2));
    if (options.help) process.stdout.write(USAGE);
    else process.exitCode = await measure(options);
  } catch (error) { console.error(error.message); process.exitCode = 1; }
}
