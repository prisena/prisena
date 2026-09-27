import { describe, expect, test } from "bun:test";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import {
  DeferredPresentation,
  DeferredPresentationLoadError,
  deferredPresentationModule,
  retryFailedDeferredPresentations,
} from "../src/components/primitives/deferredPresentation";
import { SurfaceBoundary } from "../src/components/workbench/WorkbenchSurfaceBoundary";
import { preloadDeferredPresentations } from "../src/components/workbench/deferredPresentations";
import { parquetPluginCapabilities } from "../src/formats/frontend/parquetCapabilities";
import { parquetVerifierCapabilities } from "../src/formats/frontend/parquetVerifierCapabilities";
import { validatePluginCapabilities } from "../src/formats/frontend/pluginCapabilities";

interface ViewModule {
  readonly View: (scope: string) => ReactNode;
}

/** An import whose settlement the test controls, with a call count. */
function controlledImport() {
  let calls = 0;
  let settle: { resolve(module: ViewModule): void; reject(error: unknown): void } | null = null;
  return {
    load: () => {
      calls += 1;
      return new Promise<ViewModule>((resolve, reject) => { settle = { resolve, reject }; });
    },
    calls: () => calls,
    resolve: () => settle?.resolve({ View: (scope) => <strong>view:{scope}</strong> }),
    reject: (error: unknown) => settle?.reject(error),
  };
}

const markup = (node: ReactNode) => renderToStaticMarkup(<I18nProvider locale="en">{node}</I18nProvider>);

function view(module: ReturnType<typeof deferredPresentationModule<ViewModule>>, scope: string) {
  return <DeferredPresentation module={module} pendingLabel="deferred.planView"
    render={(loaded) => loaded.View(scope)} />;
}

describe("deferred heavy presentations", () => {
  test("a pending view shows only bounded status and never retains its mount scope", async () => {
    const source = controlledImport();
    const module = deferredPresentationModule(source.load);
    expect(module.peek()).toBeNull();
    const pending = markup(view(module, "tab-closed"));
    expect(pending).toContain('role="status"');
    expect(pending).toContain('aria-busy="true"');
    expect(pending).toContain("Loading the Plan view…");
    expect(pending).not.toContain("view:");
    // Every mount shares the one in-flight import.
    markup(view(module, "tab-moved"));
    expect(source.calls()).toBe(1);
    source.resolve();
    await module.load();
    // The resolved module publishes nothing into the scopes that mounted while
    // it loaded; a later mount renders only its own current props.
    const loaded = markup(view(module, "tab-current"));
    expect(loaded).toContain("view:tab-current");
    expect(loaded).not.toContain("tab-closed");
    expect(loaded).not.toContain("tab-moved");
    expect(loaded).not.toContain('role="status"');
    await module.preload();
    expect(source.calls()).toBe(1);
  });

  test("a failed import stays local until an explicit retry reopens it", async () => {
    const source = controlledImport();
    const module = deferredPresentationModule(source.load);
    const first = module.load();
    source.reject(new Error("/private/source/path.parquet exploded"));
    const failure = await first.catch((error: unknown) => error);
    expect(failure).toBeInstanceOf(DeferredPresentationLoadError);
    expect((failure as Error).message).not.toContain("/private");
    // Re-rendering the failed view does not loop through new imports.
    expect(module.load()).toBe(first);
    await module.preload();
    expect(source.calls()).toBe(1);
    expect(module.peek()).toBeNull();

    expect(retryFailedDeferredPresentations()).toBeGreaterThanOrEqual(1);
    const retried = module.load();
    expect(source.calls()).toBe(2);
    source.resolve();
    await retried;
    expect(markup(view(module, "tab-retried"))).toContain("view:tab-retried");
    expect(retryFailedDeferredPresentations()).toBe(0);
  });

  test("the local display retry reopens failed imports before re-rendering", async () => {
    const source = controlledImport();
    const module = deferredPresentationModule(source.load);
    const first = module.load();
    source.reject(new Error("chunk unavailable"));
    await first.catch(() => undefined);
    expect(SurfaceBoundary.getDerivedStateFromError()).toEqual({ failed: true });
    let retry: (() => void) | null = null;
    const boundary = new SurfaceBoundary({
      resetKey: "run-tab",
      fallback: (next) => { retry = next; return null; },
      children: null,
    });
    boundary.state = { resetKey: "run-tab", failed: true };
    const updates: unknown[] = [];
    boundary.setState = (update: unknown) => { updates.push(update); };
    boundary.render();
    if (!retry) throw new Error("The failure surface offered no retry");
    (retry as () => void)();
    expect(updates).toEqual([{ failed: false }]);
    void module.load();
    expect(source.calls()).toBe(2);
  });

  test("the selected Plan and Generate pages stay declared while their code is deferred", async () => {
    validatePluginCapabilities(["open", "metadataPreview", "dataPreview", "query", "generate"],
      parquetPluginCapabilities, "parquet");
    validatePluginCapabilities(["open", "query", "generate"], parquetVerifierCapabilities, "parquet");
    expect(typeof parquetPluginCapabilities.generate?.render).toBe("function");
    expect(parquetPluginCapabilities.generate?.render.name).toBe("DeferredGenerationTabPage");
    await expect(preloadDeferredPresentations()).resolves.toBeUndefined();
  });
});
