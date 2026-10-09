import { expect, test } from "bun:test";
import { act, StrictMode, useLayoutEffect, type ReactNode } from "react";
import { Window } from "happy-dom";
import { EditorWindowApp } from "../src/components/workbench/EditorWindowApp";
import { createEditorWindowHost } from "../src/editorWindows";
import { FormatFrontendProvider, createFixedFormatCapabilityStore } from "../src/formats/frontend";
import { I18nProvider } from "../src/i18n";
import { ThemeProvider } from "../src/theme";
import type { WorkbenchProps } from "../src/types";
import { idleGeneratorController } from "./generationFixtures";
import { completeNativeCapabilities } from "./nativeHostFake";
import { mountReactDom } from "./reactDomFixture";
import { noopWorkspaceActions, sessionBinding } from "./sessionFixtures";
import { paneOf } from "./workbenchFixtures";

function EditorFixture({ setup, children }: { setup(): void; children: ReactNode }) {
  useLayoutEffect(setup, [setup]);
  return <I18nProvider locale="en">{children}</I18nProvider>;
}

test("an Editor Window with no reachable owner explains the failure instead of staying blank", async () => {
  const dom = await mountReactDom(<EditorFixture setup={() => {
    Object.defineProperty(window, "opener", { configurable: true, value: null });
  }}><EditorWindowApp id="editor-1" /></EditorFixture>);
  try {
    await act(async () => { await Promise.resolve(); });
    expect(dom.container.textContent).toContain("Could not open the editor window");
  } finally { await dom.dispose(); }
});

test("a refused Editor connection explains the failure even before a presented callback", async () => {
  const dom = await mountReactDom(<EditorFixture setup={() => {
    Object.defineProperty(window, "opener", { configurable: true, value: {
      __prisenaEditorWindows: {
        connect() { throw new Error("Unknown editor window"); },
        windowClosing() {},
      },
    } });
  }}><EditorWindowApp id="editor-1" /></EditorFixture>);
  try {
    await act(async () => { await Promise.resolve(); });
    expect(dom.container.textContent).toContain("Could not open the editor window");
  } finally { await dom.dispose(); }
});

for (const viewport of [null, { width: 216, height: 70 }, { width: 720, height: 422 }]) {
  test(`a connected Editor commits the retained File in StrictMode at ${viewport ? `${viewport.width}x${viewport.height}` : "ordinary size"}`, async () => {
    const owner = new Window({ url: "http://localhost/" });
    const session = sessionBinding();
    const pane = paneOf(session);
    const snapshot: WorkbenchProps = {
      panes: [pane], layout: { kind: "pane", paneId: pane.id }, activePaneId: pane.id,
      workspaceRoot: null, rootSelectionInFlight: false, runningSessionIds: [],
      error: null, errorCategory: null, generatorController: idleGeneratorController(),
      workspaceActions: noopWorkspaceActions(),
    };
    const moved: string[] = [];
    let host: ReturnType<typeof createEditorWindowHost>;
    let stop: (() => void) | undefined;
    let restoreMeasurement: (() => void) | undefined;
    let expanded = false;
    let resize: (() => void) | undefined;
    let dom: Awaited<ReturnType<typeof mountReactDom>> | undefined;
    try {
      dom = await mountReactDom(<EditorFixture setup={() => {
        if (viewport) {
          const prototype = window.HTMLElement.prototype;
          const measure = prototype.getBoundingClientRect;
          prototype.getBoundingClientRect = function () {
            return this.classList.contains("inspector-workbench")
              ? new window.DOMRect(0, 0, expanded ? 1080 : viewport.width, expanded ? 700 : viewport.height)
              : measure.call(this);
          };
          restoreMeasurement = () => { prototype.getBoundingClientRect = measure; };
          // Drive the same observer that consumes each frame of native growth.
          // Other component observers retain happy-dom's ordinary behavior.
          globalThis.ResizeObserver = class extends ResizeObserver {
            constructor(private readonly update: ResizeObserverCallback) { super(update); }
            override observe(target: Element, options?: ResizeObserverOptions) {
              super.observe(target, options);
              if (target.classList.contains("inspector-workbench")) resize = () => this.update([], this);
            }
          };
        }
        Object.defineProperty(window, "opener", { configurable: true, value: owner });
        owner.open = () => window as unknown as ReturnType<typeof owner.open>;
        host = createEditorWindowHost({
          detach(tabId) { moved.push(tabId); return true; },
          restore() {}, closeTabs() {}, moveTab() {}, focus() {}, reportError() {},
        }, owner as unknown as globalThis.Window);
        stop = host.start();
        void host.open(session.tab.tabId);
      }}>
        <FormatFrontendProvider store={createFixedFormatCapabilityStore(completeNativeCapabilities())}>
          <ThemeProvider><StrictMode><EditorWindowApp id="editor-1" /></StrictMode></ThemeProvider>
        </FormatFrontendProvider>
      </EditorFixture>);
      await act(async () => { host!.publish(() => snapshot); });
      expect(moved).toEqual([session.tab.tabId]);
      expect(dom.container.querySelector('[role="tab"]')?.textContent).toContain(session.tab.sourceName);
      expect(dom.container.querySelector("h1")?.textContent).toBe(session.tab.sourceName);
      expect(dom.container.textContent).not.toContain("Could not open the editor window");
      expect(document.title).toBe(`${session.tab.sourceName} — Prisena`);
      if (viewport) {
        expect(resize).toBeDefined();
        await act(async () => { expanded = true; resize!(); });
        expect(dom.container.querySelector("h1")?.textContent).toBe(session.tab.sourceName);
        expect(moved).toEqual([session.tab.tabId]);
      }
      await act(async () => { host!.publish(() => null); });
      expect(dom.container.querySelector('[role="tab"]')).toBeNull();
    } finally {
      restoreMeasurement?.();
      stop?.();
      await dom?.dispose();
      await owner.happyDOM.close();
    }
  });
}
