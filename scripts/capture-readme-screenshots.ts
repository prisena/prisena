/**
 * Captures the README screenshots from the Browser Mock.
 *
 *   bun run readme:screenshots [output-directory]   # default: docs/assets/readme
 *
 * The script starts Vite's dev server without the Status Bar's development
 * performance line (`PRISENA_DEV_STATUS=0`), drives headless Chrome through
 * the DevTools protocol and writes each page in the light and the dark
 * appearance as a lossless WebP image, 1440x900 at device scale 2.
 *
 * The Browser Mock replays responses the real Worker recorded for
 * `test-data/prisena-demo.parquet`; it reads no file and runs no query. Every
 * screenshot keeps the Status Bar's "Browser mock" label, and the README
 * says where its screenshots come from. They are presentation, never native
 * evidence.
 *
 * Chrome is read from `CHROME`, else from its default macOS location. A step
 * that cannot find its control fails with the control's name; update the
 * steps below when the page changes.
 */
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const CHROME = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const DEV_SERVER_PORT = 1426;
const DEBUG_PORT = 9334;
const BASE = `http://127.0.0.1:${DEV_SERVER_PORT}/`;
const WIDTH = 1440;
const HEIGHT = 900;
const SCHEMES = ["light", "dark"] as const;

interface Shot {
  /** The file stem: `<name>-light.webp` and `<name>-dark.webp`. */
  readonly name: string;
  /** Statements run in the page after it loads, with the helpers below. */
  readonly steps: string;
}

/** Helpers every shot's steps may call; each wait names what it waited for. */
const PAGE_HELPERS = `
const sleep = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));
const waitFor = async (probe, label, milliseconds = 10000) => {
  const started = Date.now();
  for (;;) {
    const value = probe();
    if (value) return value;
    if (Date.now() - started > milliseconds) throw new Error("timed out waiting for " + label);
    await sleep(100);
  }
};
const click = async (selector) => { (await waitFor(() => document.querySelector(selector), selector)).click(); };
const clickText = async (selector, pattern) => {
  const node = await waitFor(
    () => [...document.querySelectorAll(selector)].find((element) => pattern.test((element.textContent || "").trim())),
    selector + " " + pattern,
  );
  node.click();
};
const expandOutline = async (pattern) => {
  const node = await waitFor(
    () => [...document.querySelectorAll(".inspection-session-outline__disclosure")]
      .find((button) => pattern.test(button.getAttribute("aria-label") || "")),
    "the Outline disclosure " + pattern,
  );
  node.click();
  await sleep(700);
};
const ready = () => waitFor(() => document.querySelector("[role=treeitem]"), "the Outline");
`;

const SHOTS: readonly Shot[] = [
  {
    // The Overview page with the Structure overview: the file's layout to
    // scale and the Row Group by column matrix.
    name: "overview",
    steps: `
      await ready();
      await click('button[aria-label="Collapse Explorer"]');
      await click('button[aria-label="Close Panel"]');
      await expandOutline(/^Expand File$/);
      await expandOutline(/^Expand Row Groups/);
      await sleep(1500);
    `,
  },
  {
    // A dictionary Page's Bytes page with the Selected bytes Tool. The
    // Primary Side Bar is hidden to give the byte grid its width.
    name: "page-bytes",
    steps: `
      await ready();
      await expandOutline(/^Expand File$/);
      await expandOutline(/^Expand Row Groups/);
      await expandOutline(/^Expand Row Group #0/);
      await clickText("[role=treeitem]", /^#1 pickup_at/);
      await sleep(1200);
      await clickText("button.document-link", /^Page #0$/);
      await sleep(1500);
      await clickText("button.document-page-action", /^Bytes$/);
      await waitFor(() => document.querySelector(".document-bytes"), "the Bytes page");
      await sleep(2500);
      await click('button[aria-label="Toggle Primary Side Bar"]');
      await sleep(1200);
    `,
  },
  {
    // The recorded Run: its executed plan as a map, the selected operator
    // and its result rows.
    name: "query-run",
    steps: `
      await ready();
      await click("#inspection-tab-run-tab-1");
      await sleep(1500);
      await click('button[aria-label="Collapse Explorer"]');
      await sleep(1500);
    `,
  },
];

interface ProtocolReply {
  readonly id?: number;
  readonly result?: Record<string, unknown>;
  readonly error?: { readonly message?: string };
}

/** One DevTools protocol connection to a page. */
class PageSession {
  private nextId = 0;
  private readonly pending = new Map<number, { resolve: (value: Record<string, unknown>) => void; reject: (error: Error) => void }>();

  private constructor(private readonly socket: WebSocket) {
    socket.addEventListener("message", (event) => {
      const reply = JSON.parse(String(event.data)) as ProtocolReply;
      if (reply.id === undefined) return;
      const waiter = this.pending.get(reply.id);
      if (!waiter) return;
      this.pending.delete(reply.id);
      if (reply.error) waiter.reject(new Error(reply.error.message ?? "DevTools protocol error"));
      else waiter.resolve(reply.result ?? {});
    });
  }

  static async open(url: string): Promise<PageSession> {
    const socket = new WebSocket(url);
    await new Promise<void>((resolveOpen, rejectOpen) => {
      socket.addEventListener("open", () => resolveOpen());
      socket.addEventListener("error", () => rejectOpen(new Error("could not connect to Chrome's DevTools socket")));
    });
    return new PageSession(socket);
  }

  send(method: string, params: Record<string, unknown> = {}): Promise<Record<string, unknown>> {
    const id = ++this.nextId;
    return new Promise((resolveSend, rejectSend) => {
      this.pending.set(id, { resolve: resolveSend, reject: rejectSend });
      this.socket.send(JSON.stringify({ id, method, params }));
    });
  }

  async evaluate(expression: string): Promise<void> {
    const reply = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    const failure = reply.exceptionDetails as { exception?: { description?: string } } | undefined;
    if (failure) throw new Error(failure.exception?.description ?? "the page's steps failed");
  }

  close(): void {
    this.socket.close();
  }
}

const sleep = (milliseconds: number) => new Promise((resolveSleep) => setTimeout(resolveSleep, milliseconds));

async function waitForHttp(url: string, label: string): Promise<void> {
  for (let attempt = 0; attempt < 300; attempt++) {
    try {
      if ((await fetch(url)).ok) return;
    } catch {
      // Not listening yet.
    }
    await sleep(100);
  }
  throw new Error(`${label} did not answer at ${url}`);
}

/** Starts a process in its own group so that its children stop with it. */
function start(command: string, args: readonly string[], env: NodeJS.ProcessEnv = process.env): ChildProcess {
  return spawn(command, args, { cwd: ROOT, env, stdio: "ignore", detached: true });
}

function stop(child: ChildProcess): void {
  if (child.pid === undefined || child.exitCode !== null) return;
  try {
    process.kill(-child.pid, "SIGTERM");
  } catch {
    // The group has already exited.
  }
}

async function capture(shot: Shot, scheme: (typeof SCHEMES)[number], outputDirectory: string): Promise<void> {
  const created = await fetch(`http://127.0.0.1:${DEBUG_PORT}/json/new?about:blank`, { method: "PUT" });
  const target = await created.json() as { id: string; webSocketDebuggerUrl: string };
  const session = await PageSession.open(target.webSocketDebuggerUrl);
  try {
    await session.send("Page.enable");
    await session.send("Runtime.enable");
    await session.send("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: 2, mobile: false });
    await session.send("Emulation.setEmulatedMedia", { media: "", features: [{ name: "prefers-color-scheme", value: scheme }] });
    // Every shot starts from the page's defaults: the shots share one Chrome
    // profile, so anything an earlier shot left in page storage is cleared.
    await session.send("Page.navigate", { url: BASE });
    await sleep(1500);
    await session.evaluate("localStorage.clear(); sessionStorage.clear();");
    await session.send("Page.navigate", { url: BASE });
    await sleep(2500);
    await session.evaluate(`(async () => { ${PAGE_HELPERS}\n${shot.steps}\n await document.fonts.ready; })()`);
    await sleep(500);
    // Chrome encodes WebP at quality 100 losslessly.
    const image = await session.send("Page.captureScreenshot", { format: "webp", quality: 100, captureBeyondViewport: false });
    const path = join(outputDirectory, `${shot.name}-${scheme}.webp`);
    writeFileSync(path, Buffer.from(String(image.data), "base64"));
    console.log(`wrote ${path}`);
  } finally {
    session.close();
    await fetch(`http://127.0.0.1:${DEBUG_PORT}/json/close/${target.id}`).catch(() => undefined);
  }
}

async function main(): Promise<void> {
  if (!existsSync(CHROME)) {
    throw new Error(`Chrome was not found at ${CHROME}. Install Google Chrome or set CHROME to its executable.`);
  }
  const outputDirectory = resolve(ROOT, process.argv[2] ?? "docs/assets/readme");
  mkdirSync(outputDirectory, { recursive: true });

  const profile = mkdtempSync(join(tmpdir(), "prisena-readme-screenshots-"));
  const server = start(
    process.execPath,
    ["run", "dev:browser", "--", "--port", String(DEV_SERVER_PORT), "--strictPort", "--host", "127.0.0.1"],
    { ...process.env, PRISENA_DEV_STATUS: "0" },
  );
  const chrome = start(CHROME, [
    `--remote-debugging-port=${DEBUG_PORT}`,
    "--headless=new",
    `--user-data-dir=${profile}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--hide-scrollbars",
    `--window-size=${WIDTH},${HEIGHT}`,
    "about:blank",
  ]);
  try {
    await waitForHttp(BASE, "Vite's dev server");
    await waitForHttp(`http://127.0.0.1:${DEBUG_PORT}/json/version`, "Chrome's DevTools port");
    for (const shot of SHOTS) {
      for (const scheme of SCHEMES) {
        await capture(shot, scheme, outputDirectory);
      }
    }
  } finally {
    stop(chrome);
    stop(server);
    await sleep(300);
    rmSync(profile, { recursive: true, force: true });
  }
}

await main();
