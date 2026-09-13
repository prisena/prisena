import test from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseCargoTimingHtml, parseMacTime, parseArguments } from './measure-dev-build.mjs';

test('Cargo JSON preserves units, absent codegen, overlap semantics, and string brackets', () => {
  const html = `<script>const UNIT_DATA = [
    {"name":"prisena-core","target":"bin [test]","duration":12,"start":1,"codegen_start":3,"codegen_time":9},
    {"name":"serde","duration":2,"start":0}
  ]; globalThis.mustNotRun = true;</script>`;
  const parsed = parseCargoTimingHtml(html, [{ name: 'prisena-core', path: 'crates/prisena-core' }]);
  assert.equal(parsed.localUnits.length, 1);
  assert.equal(parsed.localUnits[0].durationSeconds, 12);
  assert.equal(parsed.localUnits[0].codegenSeconds, 9);
  assert.equal(parsed.units[1].codegenSeconds, null);
  assert.match(parsed.semantics.durationSeconds, /not a linker-only/);
  assert.equal(globalThis.mustNotRun, undefined);
  assert.equal(parseCargoTimingHtml('const UNIT_DATA = [];').unitCount, 0);
  const sectionUnit = parseCargoTimingHtml('const UNIT_DATA = [{"name":"x","duration":9,"sections":[["frontend",{"start":0,"end":3}],["codegen",{"start":3,"end":9}]]}];').units[0];
  assert.equal(sectionUnit.codegenSeconds, 6);
  assert.equal(sectionUnit.codegenSource, 'sections.codegen');
  assert.throws(() => parseCargoTimingHtml('const UNIT_DATA = [process.exit()];'));
  assert.throws(() => parseCargoTimingHtml('const UNIT_DATA = [{"name":"x","duration":-1}];'));
});

test('macOS time counters and constrained options', () => {
  assert.deepEqual(parseMacTime('build log\nreal 1.25\nuser 2.10\nsys 0.2\n 4096 maximum resident set size\n'), {
    realSeconds: 1.25, userSeconds: 2.1, systemSeconds: 0.2, maximumResidentSetSizeBytes: 4096,
  });
  const flags = ['--label', 'test', '--cwd', '.', '--output-dir', '/tmp/measurement-test'];
  assert.equal(parseArguments([...flags, '--env', 'CARGO_PROFILE_DEV_DEBUG=0', '--', 'echo', 'a;b']).command[1], 'a;b');
  assert.throws(() => parseArguments([...flags, '--env', 'AWS_SECRET_ACCESS_KEY=no', '--', 'true']));
  assert.throws(() => parseArguments([...flags, '--min-free-gib', 'NaN', '--', 'true']));
});

test('runner captures literal argv, propagates failures, rejects collisions, and gates disk', () => {
  const script = join(dirname(fileURLToPath(import.meta.url)), 'measure-dev-build.mjs');
  const cwd = resolve(dirname(script), '..');
  const root = execFileSync('git', ['-C', cwd, 'rev-parse', '--show-toplevel'], { encoding: 'utf8' }).trim();
  const temp = mkdtempSync(join(tmpdir(), 'prisena-build-harness-test-'));
  const child = join(temp, 'child.mjs');
  writeFileSync(child, 'console.log(process.argv[2]); console.error("test stderr"); process.exit(7);\n');
  const output = join(temp, 'failed');
  const args = [script, '--label', 'smoke', '--cwd', cwd, '--output-dir', output, '--min-free-gib', '0', '--', process.execPath, child, 'literal;$(touch MUST_NOT_EXIST)'];
  const result = spawnSync(process.execPath, args, { encoding: 'utf8' });
  assert.equal(result.status, 7, result.stderr || result.stdout);
  const summary = JSON.parse(readFileSync(join(output, 'summary.json'), 'utf8'));
  assert.equal(summary.status, 'failed');
  assert.equal(summary.source.root, root);
  assert.match(summary.source.sha, /^[a-f0-9]{40}$/);
  assert.equal(readFileSync(join(output, 'stdout.log'), 'utf8'), 'literal;$(touch MUST_NOT_EXIST)\n');
  assert.match(readFileSync(join(output, 'stderr.log'), 'utf8'), /test stderr/);
  assert.equal(Object.hasOwn(summary, 'environment'), false);
  assert.match(spawnSync(process.execPath, args, { encoding: 'utf8' }).stderr, /collision/);
  const diskArgs = [...args];
  diskArgs[diskArgs.indexOf(output)] = join(temp, 'disk-rejected');
  diskArgs[diskArgs.indexOf('0')] = '999999999';
  const disk = spawnSync(process.execPath, diskArgs, { encoding: 'utf8' });
  assert.equal(disk.status, 1);
  assert.match(JSON.parse(readFileSync(join(temp, 'disk-rejected', 'summary.json'))).errors[0], /Free disk below/);
});
