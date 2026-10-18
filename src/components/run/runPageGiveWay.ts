import { useLayoutEffect, useRef, type RefObject } from "react";

/*
 * What a Run's page gives way when its own size cannot hold everything
 * (#651 layout E, with #659 D1–D3 as #656 scenario 37 applies them to the
 * Run page). The page's width and height bands — 576px, 380px, 320px and
 * 300px of width, 240px of height; 576px, 320px and 240px are the editor
 * page's too — stay in the stylesheet: each band declares, as a custom property,
 * the steps its page always takes. These measures add the steps a band's
 * contents still need, because one band holds "Run 1" and "Run 1,234", a
 * Profile count of "1K" and one of "not kept" alike: nothing on the page is
 * ever clipped or wrapped instead.
 */

/**
 * The head line's steps, in the order they are taken: the duration (a
 * pending Run's clock), the Capture Outcome's word, the state's word — its
 * light stays — the name, and last Use this SQL. Each leaves the line and
 * stays reachable: the facts in the status's live-region words and its
 * title, the capture again on Profile's Tab, the state on the Run Tab, the
 * name on the Run Tab and as the page's heading for assistive technology,
 * Use this SQL in the Run Tab's menu, the Query menu and the editor's Runs
 * menu. Edit SQL and Cancel never give way.
 */
export const RUN_HEAD_STEPS = ["duration", "capture", "state", "name", "use"] as const;
export type RunHeadStep = (typeof RUN_HEAD_STEPS)[number];

/**
 * The evidence Tabs' steps: their counts (each Tab's name and hover keep its
 * count), then their marks, then — only on a short page, where the actions
 * sit beside the Tabs — Use this SQL. A Tab's name never gives way.
 */
export const RUN_TABS_STEPS = ["counts", "marks", "use"] as const;
export type RunTabsStep = (typeof RUN_TABS_STEPS)[number];

/**
 * The folded SQL's line: its label reads SQL instead of "SQL · metrics off"
 * (the whole stays its words, its hover, and Profile's Tab and view). The
 * first line of SQL ellipsizes before it, whole in its hover.
 */
export const RUN_SQL_STEPS = ["sql"] as const;
export type RunSqlStep = (typeof RUN_SQL_STEPS)[number];

export type RunPageStep = RunHeadStep | RunTabsStep | RunSqlStep;

/** The custom property a band declares its page's floor in, on the page's layout. */
export const RUN_PAGE_FLOOR_PROPERTY = "--run-page-give-way";

/**
 * The steps one ladder takes: the band's floor, then each further step in
 * order until `fits` holds. A later step can make room for an earlier one —
 * Use this SQL leaving a 218px head leaves room for the name — so the steps
 * taken beyond the floor are then offered back, the latest first, and each
 * that still fits returns. When nothing fits, every step is taken.
 */
export function chooseGiveWaySteps<Step extends string>(
  order: readonly Step[],
  floor: ReadonlySet<string>,
  fits: (steps: readonly Step[]) => boolean,
): readonly Step[] {
  let taken: readonly Step[] = order.filter((step) => floor.has(step));
  if (fits(taken)) return taken;
  let fitted = false;
  for (const step of order) {
    if (taken.includes(step)) continue;
    const next = taken;
    taken = order.filter((each) => each === step || next.includes(each));
    if (fits(taken)) {
      fitted = true;
      break;
    }
  }
  if (!fitted) return taken;
  // Give back, the latest first: never the floor, and never the step that made it fit.
  const last = taken.at(-1);
  for (let index = order.length - 1; index >= 0; index -= 1) {
    const step = order[index]!;
    if (step === last || floor.has(step) || !taken.includes(step)) continue;
    const without = taken.filter((each) => each !== step);
    if (fits(without)) taken = without;
  }
  return taken;
}

/** The tokens a custom property holds, as the stylesheet wrote them. */
function declared(element: Element, property: string): ReadonlySet<string> {
  return new Set(getComputedStyle(element).getPropertyValue(property).trim().split(/\s+/u).filter(Boolean));
}

const EDGE = 0.5;

function child(parent: Element, className: string): HTMLElement | null {
  for (const each of parent.children) if (each.classList.contains(className)) return each as HTMLElement;
  return null;
}

/** Whether an element takes part in the line: drawn, and not kept only for assistive technology. */
function inLine(element: Element): boolean {
  const style = getComputedStyle(element);
  if (style.display === "none" || style.position === "absolute") return false;
  const box = element.getBoundingClientRect();
  return box.width > 0 || box.height > 0;
}

/**
 * An element's right edge as laid out. A transform does not count: a turning
 * spinner's bounding box turns with it, 13px to 18px by frame, and a fit that
 * read it would settle by chance. Its centre stays put, so its laid-out width
 * is measured about it.
 */
function layoutRight(element: Element): number {
  const box = element.getBoundingClientRect();
  if (!(element instanceof HTMLElement) || getComputedStyle(element).transform === "none") return box.right;
  return box.left + box.width / 2 + element.offsetWidth / 2;
}

/** The right edge of what a line draws, its parts' own (a status's counted one by one). */
function drawnEnd(line: HTMLElement): number {
  let end = line.getBoundingClientRect().left;
  for (const part of line.children) {
    if (!inLine(part)) continue;
    const nested = part.classList.contains("run-page__status") ? [...part.children].filter(inLine) : [];
    for (const each of nested.length > 0 ? nested : [part]) end = Math.max(end, layoutRight(each));
  }
  return end;
}

/** The content box's right edge: inside its padding. */
function contentRight(element: HTMLElement): number {
  const box = element.getBoundingClientRect();
  return box.right - parseFloat(getComputedStyle(element).paddingRight || "0");
}

/**
 * Whether the head line holds its parts: every part the head draws inside
 * the head's content box (its inline padding is the state light's halo), and
 * the actions beside it inside the page.
 */
function headFits(layout: HTMLElement): boolean {
  const head = child(layout, "run-page__head");
  if (head === null || !inLine(head)) return true;
  if (drawnEnd(head) > contentRight(head) + EDGE) return false;
  const actions = child(layout, "run-page__actions");
  return actions === null || actions.getBoundingClientRect().right <= contentRight(layout) + EDGE;
}

/**
 * Whether the evidence Tabs hold every Tab whole, and the actions beside
 * them (a short page's) stay inside the page.
 */
function tabsFit(layout: HTMLElement): boolean {
  const tabs = child(layout, "run-page__tabs");
  if (tabs === null) return true;
  if (tabs.scrollWidth > tabs.clientWidth + EDGE) return false;
  const actions = child(layout, "run-page__actions");
  return actions === null || actions.getBoundingClientRect().right <= contentRight(layout) + EDGE;
}

/** Whether the folded SQL's line holds its label and Show SQL inside its own box. */
function sqlFits(layout: HTMLElement): boolean {
  const sql = child(layout, "run-page__sql");
  const line = sql === null ? null : child(sql, "run-page__sql-head");
  if (line === null || !inLine(line)) return true;
  return drawnEnd(line) <= contentRight(line) + EDGE;
}

/** Whether the actions share the Tabs' row: a short page's, whose head gave way. */
function actionsBesideTabs(layout: HTMLElement): boolean {
  const head = child(layout, "run-page__head");
  return child(layout, "run-page__tabs") !== null && (head === null || !inLine(head));
}

/**
 * Takes the fewest steps that hold the head line, the evidence Tabs and the
 * folded SQL's line whole, on the page's layout as `data-give-way`, and
 * returns them. The three ladders are independent: the head is drawn only
 * where the actions sit beside it, and Use this SQL leaves the Tabs' row only
 * where it sits there.
 */
export function fitRunPage(page: HTMLElement): readonly RunPageStep[] {
  const layout = child(page, "run-page__layout");
  if (layout === null) return [];
  const floor = declared(layout, RUN_PAGE_FLOOR_PROPERTY);
  let head: readonly RunHeadStep[] = [];
  let tabs: readonly RunTabsStep[] = [];
  let sql: readonly RunSqlStep[] = [];
  const taken = () => [...new Set<RunPageStep>([...head, ...tabs, ...sql])];
  const apply = () => { layout.dataset.giveWay = taken().join(" "); };
  const tabOrder = actionsBesideTabs(layout) ? RUN_TABS_STEPS : RUN_TABS_STEPS.filter((step) => step !== "use");
  tabs = chooseGiveWaySteps(tabOrder, floor, (steps) => {
    tabs = steps;
    apply();
    return tabsFit(layout);
  });
  head = chooseGiveWaySteps(RUN_HEAD_STEPS, floor, (steps) => {
    head = steps;
    apply();
    return headFits(layout);
  });
  sql = chooseGiveWaySteps(RUN_SQL_STEPS, floor, (steps) => {
    sql = steps;
    apply();
    return sqlFits(layout);
  });
  apply();
  // Keyboard focus never stays on Use this SQL once it leaves the page: it
  // moves to Edit SQL beside it.
  const active = page.ownerDocument.activeElement;
  if (taken().includes("use") && active instanceof HTMLElement && active.classList.contains("run-page__use-sql")
    && layout.contains(active)) {
    layout.querySelector<HTMLElement>(".run-page__edit-sql")?.focus();
  }
  return taken();
}

/**
 * Keeps a Run page's steps current with its own size and with what it says.
 * `content` names everything that changes the head's and the Tabs' widths:
 * the Run's state, its facts, its actions and its evidence.
 */
export function useRunPageGiveWay(ref: RefObject<HTMLElement | null>, content: string): void {
  const observerRef = useRef<ResizeObserver | null>(null);
  useLayoutEffect(() => {
    const page = ref.current;
    if (page === null || typeof ResizeObserver === "undefined") return;
    // A step changes no line's height, so it never changes the page's own
    // box: this cannot loop. Its width and, filling its Pane, its height
    // decide its bands.
    const observer = new ResizeObserver(() => { fitRunPage(page); });
    observer.observe(page);
    observerRef.current = observer;
    // An icon font that loads later widens the parts, not the page.
    let live = true;
    void document.fonts?.ready.then(() => { if (live) fitRunPage(page); });
    return () => {
      live = false;
      observer.disconnect();
      observerRef.current = null;
    };
  }, [ref]);
  useLayoutEffect(() => {
    const page = ref.current;
    if (page === null) return;
    // A pending Run's clock gains a digit ("99.00 s" to "100.00 s") while the
    // page keeps its size: its own box is watched too. The fit it starts ends
    // where it began when nothing else changed, so it cannot loop either.
    const clock = page.querySelector(".run-page__clock");
    if (clock !== null) observerRef.current?.observe(clock);
    fitRunPage(page);
  }, [ref, content]);
}
