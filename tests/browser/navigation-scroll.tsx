// Development-only real React/ResizeObserver regression. Never a build asset.
import { useRef } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { useNavigationScroll } from "../../src/components/workbench/useNavigationScroll";
import { createNavigationScrollMemory } from "../../src/workbench/navigationScroll";
import { navigationLocationKey } from "../../src/workbench/navigationHistory";
import type { NavigationLocation } from "../../src/types";

const report = document.querySelector<HTMLPreElement>("#report")!;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
const locations: NavigationLocation[] = [
  { kind: "opening", tabId: "moved" }, { kind: "opening", tabId: "other" },
];
let intent = 1;
const memory = createNavigationScrollMemory(() => locations, () => intent);
const key = navigationLocationKey(locations[0]);
const otherKey = navigationLocationKey(locations[1]);
memory.write(key, 305);
const root = createRoot(fixture);
function Page({ pageKey }: { pageKey: string }) {
  const ref = useRef<HTMLDivElement>(null);
  useNavigationScroll(ref, memory, pageKey);
  return <div ref={ref} data-scroll-page style={{ width: 400, height: 200, overflow: "auto" }}>
    <div style={{ height: 1000 }}>A retained page, unrelated to source I/O</div>
  </div>;
}
const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
const settleLayout = async () => { await frame(); await frame(); };
const render = (pageKey: string) => flushSync(() => root.render(<Page pageKey={pageKey} />));
const surface = () => fixture.querySelector<HTMLDivElement>("[data-scroll-page]")!;
const passed: string[] = [];
function check(condition: boolean, message: string) {
  if (!condition) throw new Error(message);
  passed.push(`PASS ${message}`);
}
try {
  // A hidden spare WKWebView commits the Tab before its native window becomes
  // key. That focus changes the owner's intent while this exact page survives.
  fixture.style.display = "none";
  render(key);
  check(surface().scrollTop === 0 && memory.read(key) === 305, "hidden layout preserves the saved destination");
  intent++;
  fixture.style.display = "block";
  render(key);
  await settleLayout();
  check(surface().scrollTop === 305, "same-page native focus resumes restoration after reveal");
  check(memory.read(key) === 305, "reveal retains the latest shared offset");
  // An actual route change retires the prior subscription and starts from the
  // new page's own memory; an old ResizeObserver callback cannot pull it back.
  intent++;
  render(otherKey);
  await settleLayout();
  check(surface().scrollTop === 0, "a different page starts at its own offset");
  check(memory.read(key) === 305, "route changes leave the former page offset intact");
  // A later intent can rerender the still-visible page without resetting the
  // reader's latest chosen offset.
  surface().dispatchEvent(new WheelEvent("wheel"));
  surface().scrollTop = 175;
  surface().dispatchEvent(new Event("scroll"));
  intent++;
  render(otherKey);
  await settleLayout();
  check(surface().scrollTop === 175 && memory.read(otherKey) === 175, "new focus preserves the reader's latest position");
  report.dataset.result = "passed";
  report.textContent = passed.join("\n");
} catch (error) {
  report.dataset.result = "failed";
  report.textContent = [...passed, `FAIL ${String(error)}`].join("\n");
} finally {
  root.unmount();
}
