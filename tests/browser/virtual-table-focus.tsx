// Development-only real React/DOM regression; never imported by the app.
import { StrictMode } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { VirtualTable } from "../../src/components/table/VirtualTable";
import "../../src/styles.css";

const report = document.querySelector<HTMLPreElement>("#report")!;
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
const outside = document.querySelector<HTMLButtonElement>("#outside")!;
document.body.style.cssText = "height:auto;overflow:auto;padding:16px";
fixture.style.cssText = "width:480px;height:200px";
const root = createRoot(fixture);
const results: string[] = [];
const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
const settle = async () => { await frame(); await frame(); };
function check(condition: boolean, message: string) {
  if (!condition) throw new Error(message);
  results.push(`PASS ${message}`);
}
let selected: number | undefined;
try {
  flushSync(() => root.render(<StrictMode><I18nProvider>
    <VirtualTable columns={[{ key: "row", label: "Row", width: 480, render: row => row }]}
      rows={Array.from({ length: 100 }, (_, index) => index)} rowKey={row => row}
      height="fill" ariaLabel="Focus regression rows" onSelect={row => { selected = row; }} />
  </I18nProvider></StrictMode>));
  await settle();
  const table = fixture.querySelector<HTMLDivElement>(".virtual-table")!;
  const viewport = fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
  const pointer = (target: EventTarget, type: string) => target.dispatchEvent(
    new PointerEvent(type, { bubbles: true, pointerId: 1, button: 0 }),
  );
  const scrollAway = async () => {
    viewport.scrollTop = 850;
    flushSync(() => viewport.dispatchEvent(new Event("scroll", { bubbles: true })));
    await settle();
    check(!table.hasAttribute("aria-activedescendant"), "the active first row starts outside the virtual window");
  };
  const expectRestored = async (message: string) => {
    flushSync(() => table.focus());
    await settle();
    const active = document.getElementById(table.getAttribute("aria-activedescendant") ?? "");
    check(document.activeElement === table && viewport.scrollTop === 0 && active?.textContent === "0", message);
  };
  // A release in another surface may stop bubbling before it reaches the
  // document. The table must still retire its pointer-focus suppression.
  outside.addEventListener("pointerup", event => event.stopPropagation());
  outside.addEventListener("pointercancel", event => event.stopPropagation());
  for (const end of ["pointerup", "pointercancel", "blur"] as const) {
    outside.focus();
    pointer(table, "pointerdown");
    if (end === "blur") window.dispatchEvent(new Event("blur"));
    else pointer(outside, end);
    await scrollAway();
    await expectRestored(`${end} outside the table restores the active row on keyboard re-entry`);
  }
  // Preserve the reason for suppressing pointer-induced focus: clicking a
  // scrolled, unfocused table must select the row under the pointer.
  outside.focus();
  await scrollAway();
  const row = fixture.querySelector<HTMLDivElement>('.virtual-table__row[aria-rowindex="30"]')!;
  pointer(row, "pointerdown");
  flushSync(() => table.focus());
  check(viewport.scrollTop === 850, "pointer focus leaves the pressed row under the pointer");
  pointer(row, "pointerup");
  flushSync(() => row.dispatchEvent(new MouseEvent("click", { bubbles: true })));
  await settle();
  check(selected === 28 && document.activeElement === table, "the pointer click selects its row and keeps table focus");
  report.dataset.result = "passed";
  report.textContent = results.join("\n");
} catch (error) {
  report.dataset.result = "failed";
  report.textContent = [...results, `FAIL ${String(error)}`].join("\n");
} finally {
  root.unmount();
}
