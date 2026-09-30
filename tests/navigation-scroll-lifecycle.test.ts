import { describe, expect, test } from "bun:test";
import { attachNavigationScroll } from "../src/components/workbench/useNavigationScroll";
import type { NavigationLocation } from "../src/types";
import { navigationLocationKey } from "../src/workbench/navigationHistory";
import { createNavigationScrollMemory } from "../src/workbench/navigationScroll";

/** A main page surface with real EventTarget dispatch and controllable layout. */
function pageSurface() {
  const observers: TestResizeObserver[] = [];
  class TestResizeObserver {
    readonly observed = new Set<Element>();
    constructor(private readonly callback: ResizeObserverCallback) { observers.push(this); }
    observe(element: Element) { this.observed.add(element); }
    disconnect() { this.observed.clear(); }
    deliver() { this.callback([], this as unknown as ResizeObserver); }
  }
  class Surface extends EventTarget {
    scrollHeight = 450;
    readonly clientHeight = 400;
    readonly firstElementChild = {} as Element;
    readonly ownerDocument = { defaultView: { ResizeObserver: TestResizeObserver } };
    readonly subscriptions = new Map<string, Set<EventListenerOrEventListenerObject>>();
    private top = 0;
    get scrollTop() { return this.top; }
    set scrollTop(value: number) {
      const next = Math.min(Math.max(0, value), Math.max(0, this.scrollHeight - this.clientHeight));
      if (next === this.top) return;
      this.top = next;
      this.dispatchEvent(new Event("scroll"));
    }
    override addEventListener(type: string, callback: EventListenerOrEventListenerObject | null, options?: AddEventListenerOptions | boolean) {
      if (callback) {
        const listeners = this.subscriptions.get(type) ?? new Set();
        listeners.add(callback);
        this.subscriptions.set(type, listeners);
      }
      super.addEventListener(type, callback, options);
    }
    override removeEventListener(type: string, callback: EventListenerOrEventListenerObject | null, options?: EventListenerOptions | boolean) {
      if (callback) this.subscriptions.get(type)?.delete(callback);
      super.removeEventListener(type, callback, options);
    }
  }
  const surface = new Surface();
  return {
    surface,
    element: surface as unknown as HTMLElement,
    observers,
    resize(height: number) {
      surface.scrollHeight = height;
      surface.scrollTop = surface.scrollTop; // layout can clamp before the observer runs
      for (const observer of observers) if (observer.observed.size > 0) observer.deliver();
    },
    input(kind: string) {
      const event = new Event(kind, { cancelable: true });
      if (kind === "keydown") Object.assign(event, { key: "PageDown", isComposing: false });
      surface.dispatchEvent(event);
    },
  };
}

function fixture() {
  const location: NavigationLocation = { kind: "opening", tabId: "opening" };
  const key = navigationLocationKey(location);
  let entries: readonly NavigationLocation[] = [location];
  let intent = 1;
  const memory = createNavigationScrollMemory(() => entries, () => intent);
  memory.write(key, 600);
  return {
    ...pageSurface(), key, memory,
    changeIntent() { intent++; },
    retain(retained: boolean) { entries = retained ? [location] : []; },
  };
}

describe("main page scroll subscription lifecycle", () => {
  test("programmatic and layout clamping preserve the destination until content can restore it", () => {
    const f = fixture();
    const dispose = attachNavigationScroll(f.element, f.memory, f.key);
    expect(f.surface.scrollTop).toBe(50);
    expect(f.memory.read(f.key)).toBe(600);
    f.resize(410);
    expect(f.surface.scrollTop).toBe(10);
    expect(f.memory.read(f.key)).toBe(600);
    f.resize(1400);
    expect(f.surface.scrollTop).toBe(600);
    expect(f.memory.read(f.key)).toBe(600);
    expect(f.observers.every((observer) => observer.observed.size === 0)).toBe(true);
    f.surface.scrollTop = 700;
    expect(f.memory.read(f.key)).toBe(700);
    dispose();
  });

  test("reader input at the boundary saves the visible position even without a scroll event", () => {
    for (const kind of ["wheel", "pointerdown", "touchstart", "keydown"]) {
      const f = fixture();
      const dispose = attachNavigationScroll(f.element, f.memory, f.key);
      f.input(kind);
      expect(f.surface.scrollTop).toBe(50);
      expect(f.memory.read(f.key)).toBe(50);
      f.resize(1400);
      expect(f.surface.scrollTop).toBe(50);
      dispose();
      // Returning to this page must not resume the abandoned 600px restore.
      const disposeAgain = attachNavigationScroll(f.element, f.memory, f.key);
      expect(f.surface.scrollTop).toBe(50);
      disposeAgain();
    }
  });

  test("a newer navigation intent prevents late layout from changing the page or its saved offset", () => {
    const f = fixture();
    const dispose = attachNavigationScroll(f.element, f.memory, f.key);
    f.changeIntent();
    f.resize(1400);
    expect(f.surface.scrollTop).toBe(50);
    expect(f.memory.read(f.key)).toBe(600);
    expect(f.observers.every((observer) => observer.observed.size === 0)).toBe(true);
    // A fresh reader interaction with this still-visible page can remember it.
    f.input("wheel");
    expect(f.memory.read(f.key)).toBe(50);
    dispose();
  });

  test("input from a page whose final history reference vanished cannot recreate its memory", () => {
    const f = fixture();
    const dispose = attachNavigationScroll(f.element, f.memory, f.key);
    f.retain(false);
    f.input("pointerdown");
    expect(f.memory.read(f.key)).toBe(0);
    f.retain(true);
    expect(f.memory.read(f.key)).toBe(0);
    dispose();
  });

  test("disposal removes listeners and observers and makes queued layout callbacks inert", () => {
    const f = fixture();
    const dispose = attachNavigationScroll(f.element, f.memory, f.key);
    dispose();
    expect([...f.surface.subscriptions.values()].every((listeners) => listeners.size === 0)).toBe(true);
    expect(f.observers.every((observer) => observer.observed.size === 0)).toBe(true);
    f.resize(1400);
    f.surface.scrollTop = 200;
    f.input("wheel");
    for (const observer of f.observers) observer.deliver();
    expect(f.surface.scrollTop).toBe(200);
    expect(f.memory.read(f.key)).toBe(600);
  });
});
