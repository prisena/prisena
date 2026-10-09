import { beforeEach } from "bun:test";
import { readFile } from "node:fs/promises";
import { Window } from "happy-dom";

// Radix selects its browser layout-effect hook when imported. DOM interaction
// tests install their own Window later, so expose a Document before imports.
Object.defineProperty(globalThis, "document", { configurable: true, writable: true, value: new Window().document });

/**
 * `bun test` is a development realm, as Vite's dev server is
 * (`vite.config.ts`): it defines `__PRISENA_BROWSER_MOCK__` true and serves
 * the Browser Mock's recordings under `/__prisena-mock/` from
 * `test-data/mock/`, refusing any other path below it. Production builds do
 * neither. Preloaded by `bunfig.toml` before any test module.
 */

const ROOT = new URL("../test-data/mock/", import.meta.url);
const PREFIX = "/__prisena-mock/";
/** One path segment of a recording, as the recording index names it. */
const SEGMENT = /^(?!.*\.\.)[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/;

Object.defineProperty(globalThis, "__PRISENA_BROWSER_MOCK__", { value: true });

async function serveRecording(path: string): Promise<Response> {
  const segments = path.slice(PREFIX.length).split("/");
  if (segments.length > 8 || !segments.every((segment) => SEGMENT.test(segment))) {
    return new Response(null, { status: 404 });
  }
  try {
    return new Response(await readFile(new URL(segments.join("/"), ROOT)));
  } catch {
    return new Response(null, { status: 404 });
  }
}

const networkFetch = globalThis.fetch;
globalThis.fetch = Object.assign(
  (input: string | URL | Request, init?: RequestInit): Promise<Response> => {
    const target = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    return target.startsWith(PREFIX) ? serveRecording(target) : networkFetch(input, init);
  },
  networkFetch,
);

// Every test starts from an empty Workbench State Document, as a new
// application realm does: a layout or presentation choice one test remembers
// must never become the next test's starting point (ADR-0173). Imported per
// test, after the Document above exists.
beforeEach(async () => {
  const { resetWorkbenchStateForTests } = await import("../src/workbenchState");
  resetWorkbenchStateForTests();
});
