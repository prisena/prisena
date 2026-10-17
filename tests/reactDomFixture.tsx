import { Window } from "happy-dom";
import { act, type ReactNode } from "react";

/**
 * Real React events/effects in a disposable DOM; restore the SSR suites' globals.
 * `overrides` replaces a global for this mount, such as a ResizeObserver a
 * test drives by hand where happy-dom lays nothing out.
 */
export async function mountReactDom(children: ReactNode, overrides: Record<string, unknown> = {}) {
  const browser = new Window({ url: "http://localhost/" });
  const globals: Record<string, unknown> = {
    window: browser, document: browser.document, navigator: browser.navigator,
    Node: browser.Node, NodeFilter: browser.NodeFilter, Document: browser.Document, DocumentFragment: browser.DocumentFragment,
    Element: browser.Element, HTMLElement: browser.HTMLElement, SVGElement: browser.SVGElement, ShadowRoot: browser.ShadowRoot,
    HTMLInputElement: browser.HTMLInputElement, HTMLSelectElement: browser.HTMLSelectElement,
    HTMLDialogElement: browser.HTMLDialogElement, Event: browser.Event,
    MouseEvent: browser.MouseEvent, KeyboardEvent: browser.KeyboardEvent, CustomEvent: browser.CustomEvent,
    MutationObserver: browser.MutationObserver, ResizeObserver: browser.ResizeObserver,
    getComputedStyle: browser.getComputedStyle.bind(browser),
    requestAnimationFrame: browser.requestAnimationFrame.bind(browser),
    cancelAnimationFrame: browser.cancelAnimationFrame.bind(browser),
    IS_REACT_ACT_ENVIRONMENT: true,
    ...overrides,
  };
  const previous = new Map(Object.keys(globals).map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]));
  for (const [key, value] of Object.entries(globals)) Object.defineProperty(globalThis, key, { configurable: true, writable: true, value });
  const { createRoot } = await import("react-dom/client");
  const container = document.createElement("div");
  document.body.append(container);
  const root = createRoot(container);
  const update = async (next: ReactNode) => { await act(async () => { root.render(next); }); };
  const dispose = async () => {
    try { await act(async () => { root.unmount(); }); await browser.happyDOM.close(); }
    finally {
      for (const [key, descriptor] of previous) {
        if (descriptor) Object.defineProperty(globalThis, key, descriptor);
        else Reflect.deleteProperty(globalThis, key);
      }
    }
  };
  try { await update(children); } catch (error) { await dispose(); throw error; }
  return {
    container, update,
    async click(element: HTMLElement) { await act(async () => { element.click(); }); },
    async select(element: HTMLSelectElement, value: string) {
      await act(async () => { element.value = value; element.dispatchEvent(new Event("change", { bubbles: true })); });
    },
    async input(element: HTMLInputElement, value: string) {
      await act(async () => {
        // Bypass React's value tracker, as a real keyboard edit does.
        Object.getOwnPropertyDescriptor(browser.HTMLInputElement.prototype, "value")!.set!.call(element, value);
        element.dispatchEvent(new Event("input", { bubbles: true }));
      });
    },
    dispose,
  };
}

export function buttonNamed(container: ParentNode, name: string): HTMLButtonElement {
  const button = [...container.querySelectorAll<HTMLButtonElement>("button")]
    .find(element => element.textContent?.trim() === name || element.getAttribute("aria-label") === name);
  if (!button) throw new Error(`Missing button: ${name}`);
  return button;
}
