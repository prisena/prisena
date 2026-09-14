import { expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { bootstrapPrisena } from "../src/bootstrap";
import {
  FormatFrontendError,
  FormatFrontendProvider,
  bundledFormatFrontends,
  loadFormatPluginStartup,
  useAdmittedFormatFunctions,
  type FormatPluginStartup,
} from "../src/formats/frontend";

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

test("does not mount React before startup admission resolves", async () => {
  const gate = deferred<FormatPluginStartup>();
  const mounted: unknown[] = [];
  const pending = bootstrapPrisena({
    loadStartup: () => gate.promise,
    mount: (content) => {
      mounted.push(content);
    },
    currentEditorWindowId: () => null,
  });
  await Promise.resolve();
  expect(mounted).toHaveLength(0);

  gate.resolve(await loadFormatPluginStartup({ native: false }));
  await pending;
  expect(mounted).toHaveLength(1);
});

test("a blocked startup mounts only the host-owned failure surface", async () => {
  let content: ReactNode = null;
  await bootstrapPrisena({
    loadStartup: async () => ({
      status: "blocked",
      diagnostics: [{
        code: "artifactIdentityMismatch",
        subject: "parquet-worker",
      }],
    }),
    mount: (value) => {
      content = value;
    },
  });
  const markup = renderToStaticMarkup(content);
  expect(markup).toContain("Format support could not start");
  expect(markup).toContain("artifactIdentityMismatch");
  expect(markup).not.toContain("prototype-root");
});

test("format presentation without an explicit startup provider fails closed", () => {
  function Probe() {
    useAdmittedFormatFunctions();
    return null;
  }
  expect(() => renderToStaticMarkup(<Probe />)).toThrow(FormatFrontendError);
  expect(() => renderToStaticMarkup(
    <FormatFrontendProvider admitted={bundledFormatFrontends}>
      <Probe />
    </FormatFrontendProvider>,
  )).not.toThrow();
});
