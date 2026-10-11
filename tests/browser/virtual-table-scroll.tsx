// Real client/DOM regression for precise native scrolling with bounded React work.
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { I18nProvider } from "../../src/i18n";
import { VirtualTable, type VirtualColumn } from "../../src/components/table/VirtualTable";
import "../../src/styles.css";

type Row = { id: number; label: string };
const rows: Row[] = Array.from({ length: 100 }, (_, id) => ({ id, label: `Row ${id}` }));
const fixture = document.querySelector<HTMLDivElement>("#fixture")!;
const report = document.querySelector<HTMLDivElement>("#report")!;
const outside = document.querySelector<HTMLButtonElement>("#outside")!;
const theme = new URLSearchParams(location.search).get("theme");
if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
document.body.style.cssText = "height:auto;overflow:auto;padding:16px";
fixture.style.cssText = "width:480px;height:240px";
const root = createRoot(fixture);
let cellRenders = 0;
const offsets: number[] = [];
const columns: VirtualColumn<Row>[] = Array.from({ length: 15 }, (_, column) => ({
  key: `column-${column}`, label: `Column ${column}`, width: 160,
  sortValue: column === 0 ? row => row.id : undefined,
  render: row => { cellRenders += 1; return `${row.label} / ${column}`; },
}));
const rowKey = (row: Row) => row.id;
const onSelect = () => {};
const onScrollTopChange = (offset: number) => { offsets.push(offset); };
const frame = () => new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
const settle = async () => { await frame(); await frame(); await frame(); };
const viewport = () => fixture.querySelector<HTMLDivElement>(".virtual-table__viewport")!;
const table = () => fixture.querySelector<HTMLDivElement>(".virtual-table")!;
type Props = Partial<Parameters<typeof VirtualTable<Row>>[0]>;
const render = (props: Props = {}, key = "main") => flushSync(() => root.render(<I18nProvider>
  <VirtualTable key={key} ariaLabel="Scroll regression rows" columns={columns} rows={rows}
    rowKey={rowKey} height={160} rowHeight={32} selectedKey={2} onSelect={onSelect}
    onScrollTopChange={onScrollTopChange} {...props} />
</I18nProvider>));
const results: string[] = [];
let failures = 0;
function check(condition: boolean, message: string) {
  results.push(`${condition ? "PASS" : "FAIL"} ${message}`);
  if (!condition) failures += 1;
}
async function scrollTo(offset: number) {
  viewport().scrollTop = offset;
  await settle();
  return viewport().scrollTop;
}
function activeRow() {
  return document.getElementById(table().getAttribute("aria-activedescendant") ?? "");
}
function visibleRowIds(): number[] {
  const bounds = viewport().getBoundingClientRect();
  const bodyTop = bounds.top + fixture.querySelector<HTMLElement>(".virtual-table__header")!.offsetHeight;
  return [...fixture.querySelectorAll<HTMLElement>(".virtual-table__row")].filter(row => {
    const bounds = row.getBoundingClientRect();
    return bounds.bottom > bodyTop && bounds.top < viewport().getBoundingClientRect().bottom;
  }).map(row => Number(row.getAttribute("aria-rowindex")) - 2);
}
const suppression = document.createElement("style");
document.head.append(suppression);
try {
  render({ frozenColumns: 2 });
  await settle();
  const frozenCells = [...fixture.querySelectorAll<HTMLElement>(".is-frozen")];
  const pinnedLefts = frozenCells.map(cell => cell.getBoundingClientRect().left);
  const movingCell = fixture.querySelector<HTMLElement>(".virtual-table__row .virtual-table__cell:nth-child(3)")!;
  const movingLeft = movingCell.getBoundingClientRect().left;
  let maximumDrift = 0;
  let maximumMovingError = 0;
  let styleWrites = 0;
  const styles = new MutationObserver(records => { styleWrites += records.length; });
  styles.observe(table(), { attributes: true, attributeFilter: ["style"], subtree: true });
  cellRenders = 0;
  for (const offset of [1, 17, 63, 127, 240, 400, viewport().scrollWidth, 73, 0]) {
    viewport().scrollLeft = offset;
    // Native scrolling can paint before a main-thread scroll callback. Check
    // geometry in that gap, not only after the callback has caught up.
    frozenCells.forEach((cell, index) => {
      maximumDrift = Math.max(maximumDrift, Math.abs(cell.getBoundingClientRect().left - pinnedLefts[index]));
    });
    maximumMovingError = Math.max(maximumMovingError,
      Math.abs(movingCell.getBoundingClientRect().left - (movingLeft - viewport().scrollLeft)));
    await settle();
    frozenCells.forEach((cell, index) => {
      maximumDrift = Math.max(maximumDrift, Math.abs(cell.getBoundingClientRect().left - pinnedLefts[index]));
    });
  }
  styles.disconnect();
  check(maximumDrift < 0.5, `frozen headers and body cells stay pinned before scroll callbacks (maximum drift ${maximumDrift}px)`);
  check(maximumMovingError < 0.5, "non-frozen cells move with the native horizontal offset");
  check(styleWrites === 0 && cellRenders === 0,
    `horizontal scrolling writes no inline styles and rebuilds no cells (${styleWrites} writes, ${cellRenders} cell renders)`);

  function frozenTracksAlign(): boolean {
    const headers = [...fixture.querySelectorAll<HTMLElement>(".virtual-table__cell--header.is-frozen")];
    if (headers.length !== 2) return false;
    let expectedLeft = viewport().getBoundingClientRect().left;
    return headers.every((header, column) => {
      const expected = expectedLeft;
      expectedLeft += header.getBoundingClientRect().width;
      const cells = fixture.querySelectorAll<HTMLElement>(`.virtual-table__row .virtual-table__cell:nth-child(${column + 1})`);
      return cells.length > 0 && Math.abs(header.getBoundingClientRect().left - expected) < 0.5
        && [...cells].every(cell => Math.abs(cell.getBoundingClientRect().left - expected) < 0.5);
    });
  }
  const firstHeader = fixture.querySelector<HTMLElement>(".virtual-table__cell--header.is-frozen")!;
  const originalWidth = firstHeader.getBoundingClientRect().width;
  const resize = firstHeader.querySelector<HTMLElement>(".virtual-table__resize-handle")!;
  flushSync(() => resize.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
  await settle();
  viewport().scrollLeft = 300;
  check(firstHeader.getBoundingClientRect().width > originalWidth && frozenTracksAlign(),
    "resizing a frozen column updates every following frozen header and body inset");
  await scrollTo(600);
  viewport().scrollLeft = 450;
  check(frozenTracksAlign(), "new virtual rows retain frozen alignment during two-axis scrolling");
  render({ frozenColumns: 0 });
  await settle();
  check(fixture.querySelectorAll(".is-frozen").length === 0
    && Math.abs(firstHeader.getBoundingClientRect().left - (viewport().getBoundingClientRect().left - viewport().scrollLeft)) < 0.5,
    "disabling freezing restores native horizontal motion at the current offset");

  render({}, "vertical");
  await settle();
  cellRenders = 0;
  offsets.length = 0;
  const precise: number[] = [];
  for (const offset of [1, 7, 19, 31, 33, 63, 127, 223]) precise.push(await scrollTo(offset));
  check(cellRenders === 0, `pixel scrolling inside the committed row window rebuilds no cells (observed ${cellRenders})`);
  check(JSON.stringify(offsets) === JSON.stringify(precise), "every native scroll reports its exact offset, including moves within one row window");
  await scrollTo(600);
  check(visibleRowIds().includes(19) && visibleRowIds().includes(23), "crossing a row window materializes the actual viewport rows");
  check(!table().hasAttribute("aria-activedescendant"), "an off-window active row is never named as a mounted descendant");

  await scrollTo(21);
  outside.focus();
  flushSync(() => table().focus());
  await settle();
  check(viewport().scrollTop === 21, "keyboard focus preserves the latest pixel offset when the active row is already visible");
  flushSync(() => table().dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })));
  await settle();
  check(viewport().scrollTop === 21 && activeRow()?.textContent?.includes("Row 3 / 0") === true,
    "ArrowDown uses the live offset and a real mounted active descendant");
  flushSync(() => table().dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true })));
  await settle();
  check(visibleRowIds().includes(99) && activeRow()?.textContent?.includes("Row 99 / 0") === true,
    "End scrolls and materializes the final keyboard row");

  render({ scrollTop: 17 }); await settle();
  render({ scrollTop: 29 }); await settle();
  check(viewport().scrollTop === 29, "restoration applies exact 17-to-29 pixel changes within the same row window");
  render(); await settle();
  await scrollTo(600);
  const sortButton = fixture.querySelector<HTMLButtonElement>(".virtual-table__sort-button")!;
  flushSync(() => sortButton.click()); await settle();
  flushSync(() => sortButton.click()); await settle();
  check(viewport().scrollTop === 0 && fixture.querySelector(".virtual-table__row")?.textContent?.includes("Row 99 / 0") === true,
    "sorting resets the viewport and paints the newly ordered rows");

  render({ height: "fill" }, "resize"); await settle();
  await scrollTo(550);
  render({ height: "fill", rowHeight: 16 }, "resize"); await settle();
  check(visibleRowIds().includes(35) && visibleRowIds().includes(45), "changing row height recomputes the window from the actual scroll position");
  fixture.style.height = "360px";
  await settle();
  check(visibleRowIds().includes(53), "growing the viewport materializes its newly exposed rows");
  const replacement = rows.map(row => ({ ...row, label: `Page two ${row.id}` }));
  render({ height: "fill", rowHeight: 16, rows: replacement }, "resize"); await settle();
  check([...fixture.querySelectorAll<HTMLElement>(".virtual-table__row")].every(row => row.textContent?.includes("Page two")),
    "replacing a page paints new evidence even when row keys and scroll range stay the same");

  fixture.style.height = "240px";
  suppression.textContent = "#fixture .virtual-table__row { visibility:hidden } #fixture .virtual-table__row[aria-rowindex='8'] { visibility:visible }";
  let pending = true;
  let commits = 0;
  const probe = { pending: () => pending, committed: () => { pending = false; commits += 1; } };
  render({ visibleRowsProbe: probe }, "probe"); await settle();
  check(commits === 0, "an overscan-only visible row does not complete the grid probe");
  await scrollTo(64);
  check(commits === 1, "native scrolling that keeps the row window completes a pending probe when its existing row becomes visible");
  const target = viewport();
  const originalBounds = target.getBoundingClientRect.bind(target);
  let geometryReads = 0;
  target.getBoundingClientRect = () => { geometryReads += 1; return originalBounds(); };
  await scrollTo(65);
  check(commits === 1 && geometryReads === 0, "a completed probe performs no visibility geometry reads on later micro-scrolls");
  target.getBoundingClientRect = originalBounds;
} catch (error) {
  failures += 1;
  results.push(`FAIL ${String(error)}`);
} finally {
  suppression.remove();
  root.unmount();
  report.dataset.result = failures === 0 ? "passed" : "failed";
  report.replaceChildren(...results.map(line => {
    const paragraph = document.createElement("p"); paragraph.textContent = line; return paragraph;
  }));
}
