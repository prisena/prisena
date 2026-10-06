import { expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { runCommand } from "../scripts/perf/process";

function alive(pid: number) { try { process.kill(pid, 0); return true; } catch { return false; } }
async function exited(pid: number) {
  const until = performance.now() + 1_000;
  while (alive(pid) && performance.now() < until) await Bun.sleep(10);
  return !alive(pid);
}
function fixture() {
  const directory = mkdtempSync(join(tmpdir(), "prisena-p5-process-"));
  const pidfile = join(directory, "pid");
  return {
    pidfile,
    pid: () => Number(readFileSync(pidfile, "utf8")),
    clean: () => {
      if (existsSync(pidfile)) {
        const pid = Number(readFileSync(pidfile, "utf8"));
        try { process.kill(pid, 9); } catch {}
      }
      rmSync(directory, { recursive: true });
    },
  };
}

test.each(["stdout", "stderr"] as const)("%s overflow kills and reaps a child ignoring SIGTERM", async stream => {
  const f = fixture();
  try {
    const code = `process.on('SIGTERM',()=>{});process.${stream}.on('error',()=>{});require('node:fs').writeFileSync(${JSON.stringify(f.pidfile)},String(process.pid));process.${stream}.write('x'.repeat(3*1024*1024));setInterval(()=>{},1000);`;
    await expect(runCommand([process.execPath, "-e", code], process.env, 4_096, 1_000)).rejects.toThrow("byte limit");
    expect(await exited(f.pid())).toBe(true);
  } finally { f.clean(); }
}, 5_000);

test("deadline rejects a child which handles TERM by exiting zero", async () => {
  const f = fixture();
  try {
    const code = `process.on('SIGTERM',()=>process.exit(0));require('node:fs').writeFileSync(${JSON.stringify(f.pidfile)},String(process.pid));process.stdout.write('ready');setInterval(()=>{},1000);`;
    const started = performance.now();
    await expect(runCommand([process.execPath, "-e", code], process.env, 4_096, 200)).rejects.toThrow("exceeded its deadline");
    expect(await exited(f.pid())).toBe(true);
    expect(performance.now() - started).toBeLessThan(4_500);
  } finally { f.clean(); }
}, 5_000);

test("deadline kills inherited-pipe descendants after the leader exits zero", async () => {
  const f = fixture();
  try {
    const grand = "process.on('SIGTERM',()=>{});process.stdout.write('ready');setInterval(()=>{},1000);";
    const code = `const c=Bun.spawn([process.execPath,'-e',${JSON.stringify(grand)}],{stdout:'inherit',stderr:'inherit'});require('node:fs').writeFileSync(${JSON.stringify(f.pidfile)},String(c.pid));process.exit(0);`;
    const started = performance.now();
    await expect(runCommand([process.execPath, "-e", code], process.env, 4_096, 200)).rejects.toThrow("exceeded its deadline");
    expect(await exited(f.pid())).toBe(true);
    expect(performance.now() - started).toBeLessThan(4_500);
  } finally { f.clean(); }
}, 6_000);

test("exact environment and both successful streams remain intact", async () => {
  const result = await runCommand([process.execPath, "-e", "process.stdout.write(process.env.PRISENA_P5_PROCESS_VALUE);process.stderr.write(String(Object.keys(process.env).length));"], { PRISENA_P5_PROCESS_VALUE: "exact" }, 4_096, 1_000);
  expect(result).toEqual({ out: "exact", err: "1" });
});

test("invalid UTF-8 uses a closed error and still cleans up", async () => {
  await expect(runCommand([process.execPath, "-e", "process.stdout.write(Buffer.from([0xff]));"], process.env, 4_096, 1_000)).rejects.toThrow("not valid UTF-8");
});

test("nonzero exit and spawn failure use closed errors", async () => {
  await expect(runCommand([process.execPath, "-e", "process.stderr.write('PRIVATE_SENTINEL');process.exit(1);"], process.env, 4_096, 1_000)).rejects.toThrow("Local process failed; this experiment is incomplete.");
  await expect(runCommand(["/private/nonexistent/prisena-private-sentinel"], process.env, 4_096, 1_000)).rejects.toThrow("Local process could not be started.");
});

test("successful leader cannot leave same-group background descendants", async () => {
  const f = fixture();
  try {
    const code = `const c=Bun.spawn([process.execPath,'-e','setInterval(()=>{},1000);'],{stdout:'ignore',stderr:'ignore'});require('node:fs').writeFileSync(${JSON.stringify(f.pidfile)},String(c.pid));process.exit(0);`;
    expect(await runCommand([process.execPath, "-e", code], process.env, 4_096, 1_000)).toEqual({ out: "", err: "" });
    expect(await exited(f.pid())).toBe(true);
  } finally { f.clean(); }
});

test("escaped groups are a harness responsibility but cannot hold pipe cleanup open", async () => {
  const f = fixture();
  try {
    const grand = "process.on('SIGTERM',()=>{});process.stdout.write('ready');setInterval(()=>{},1000);";
    const code = `const c=Bun.spawn([process.execPath,'-e',${JSON.stringify(grand)}],{stdout:'inherit',stderr:'inherit',detached:true});require('node:fs').writeFileSync(${JSON.stringify(f.pidfile)},String(c.pid));process.exit(0);`;
    const started = performance.now();
    await expect(runCommand([process.execPath, "-e", code], process.env, 4_096, 200)).rejects.toThrow("exceeded its deadline");
    expect(alive(f.pid())).toBe(true);
    expect(performance.now() - started).toBeLessThan(4_500);
  } finally { f.clean(); }
}, 6_000);

test("per-stream output boundary is exact", async () => {
  expect(await runCommand([process.execPath, "-e", "process.stdout.write('x'.repeat(4096));process.stderr.write('y'.repeat(4096));"], process.env, 4_096, 1_000)).toEqual({ out: "x".repeat(4096), err: "y".repeat(4096) });
  await expect(runCommand([process.execPath, "-e", "process.stdout.write('x'.repeat(4097));"], process.env, 4_096, 1_000)).rejects.toThrow("byte limit");
});
