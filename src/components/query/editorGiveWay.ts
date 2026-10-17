import { useLayoutEffect, useRef, type RefObject } from "react";

/*
 * What the Query editor page gives way when its own size cannot hold
 * everything (#659 D1, D3, Q1–Q5). The page's width and height bands — 576px,
 * 320px and 240px — stay in the stylesheet: each band declares, as a custom
 * property, the steps its page always takes. These measures add the steps
 * the band's contents still need, because one band holds "Run 1" and
 * "Run 1,234" alike: nothing on the page is ever clipped instead.
 */

/**
 * The run line's give-way steps, in the order they are taken (#659 D1): the
 * idle line's explanatory clause; the Current Run's duration; its name, which
 * "Go to Run N" carries while it is present (D2); the words of SQL changed,
 * of the Runs menu and of Go to Run N, each down to its icon; the Runs count;
 * and last, the name even without Go to Run N. The Current Run's state is
 * never one: it is the line's reason to exist.
 */
export const RUN_LINE_STEPS = ["help", "duration", "name", "sql", "runs", "go", "count", "identity"] as const;
export type RunLineStep = (typeof RUN_LINE_STEPS)[number];

/** The custom property a width band declares its run line's floor in. */
export const RUN_LINE_FLOOR_PROPERTY = "--query-run-line-give-way";
/** The custom property a width or height band declares its refusal's form in. */
export const REFUSAL_FLOOR_PROPERTY = "--query-refusal-form";

/**
 * The steps a run line takes: the band's floor, then each further step in
 * order until `fits` holds. When none does, every step is taken.
 */
export function chooseRunLineSteps(
  floor: ReadonlySet<string>,
  fits: (steps: readonly RunLineStep[]) => boolean,
): readonly RunLineStep[] {
  let taken: readonly RunLineStep[] = RUN_LINE_STEPS.filter((step) => floor.has(step));
  if (fits(taken)) return taken;
  for (const step of RUN_LINE_STEPS) {
    if (taken.includes(step)) continue;
    const next = taken;
    taken = RUN_LINE_STEPS.filter((each) => each === step || next.includes(each));
    if (fits(taken)) return taken;
  }
  return taken;
}

/** The tokens a custom property holds, as the stylesheet wrote them. */
function declared(element: Element, property: string): ReadonlySet<string> {
  return new Set(getComputedStyle(element).getPropertyValue(property).trim().split(/\s+/u).filter(Boolean));
}

/**
 * Takes the fewest run-line steps that show the line's leading part whole,
 * on the line itself as `data-give-way`, and returns them.
 */
export function fitRunLine(line: HTMLElement): readonly RunLineStep[] {
  const taken = chooseRunLineSteps(declared(line, RUN_LINE_FLOOR_PROPERTY), (steps) => {
    line.dataset.giveWay = steps.join(" ");
    return runLineFits(line);
  });
  line.dataset.giveWay = taken.join(" ");
  return taken;
}

/**
 * Whether the line's leading part — the Current Run's status, or the idle
 * line — draws every part it shows inside its own box. The line's buttons
 * are never squeezed, so a line that is too narrow overflows here first.
 */
function runLineFits(line: HTMLElement): boolean {
  const lead = [...line.children].find((child) => child.classList.contains("query-run-line__status")
    || child.classList.contains("query-run-line__idle"));
  if (lead === undefined) return true;
  const box = lead.getBoundingClientRect();
  let end = box.left;
  for (const part of lead.children) {
    // A part that gave way is out of flow, kept only for assistive technology.
    if (getComputedStyle(part).position === "absolute") continue;
    const rect = part.getBoundingClientRect();
    if (rect.width === 0 && rect.height === 0) continue;
    end = Math.max(end, rect.right);
  }
  return end <= box.right + 0.5;
}

/**
 * Keeps a run line's steps current with its own width and with what it says.
 * `content` names everything that changes the line's widths; the draft's
 * text does not, so typing measures nothing.
 */
export function useRunLineGiveWay(ref: RefObject<HTMLElement | null>, content: string): void {
  useLayoutEffect(() => {
    const line = ref.current;
    if (line === null || typeof ResizeObserver === "undefined") return;
    // Taking a step never changes the line's own box, so this cannot loop.
    const observer = new ResizeObserver(() => { fitRunLine(line); });
    observer.observe(line);
    // An icon font that loads later widens the line's parts, not the line.
    let live = true;
    void document.fonts?.ready.then(() => { if (live) fitRunLine(line); });
    return () => {
      live = false;
      observer.disconnect();
    };
  }, [ref]);
  useLayoutEffect(() => {
    if (ref.current !== null) fitRunLine(ref.current);
  }, [ref, content]);
}

export type RefusalForm = "full" | "compact";

/**
 * The form a refused submission takes on the page (#659 Q3, Q4), set on the
 * page as `data-refusal`: compact wherever the page's own width or height
 * band asks for it, and wherever the full alert would push the run line
 * below the page's foot. Before the page scrolls, the SQL keeps its floor and
 * the reason moves into the run line.
 */
export function fitRefusal(page: HTMLElement): RefusalForm {
  page.dataset.refusal = "full";
  const panel = page.querySelector<HTMLElement>(".query-editor-panel");
  const body = panel === null ? undefined : [...panel.children].find((child) => child.classList.contains("panel__body"));
  const line = body === undefined ? undefined : [...body.children].find((child) => child.classList.contains("query-run-line"));
  let form: RefusalForm = "full";
  if (panel !== null && declared(panel, REFUSAL_FLOOR_PROPERTY).has("compact")) form = "compact";
  else if (body !== undefined && line !== undefined
    && line.getBoundingClientRect().bottom > body.getBoundingClientRect().bottom + 0.5) form = "compact";
  page.dataset.refusal = form;
  return form;
}

/**
 * Keeps a refusal's form current with the page's size, its refusal and the
 * rows around it. `onForm` hears every settled form with the one before it:
 * `null` for a refusal's first, so a crossing is one with both set.
 */
export function useRefusalForm(
  pageRef: RefObject<HTMLElement | null>,
  refusal: object | null,
  layout: unknown,
  onForm: (form: RefusalForm, previous: RefusalForm | null) => void,
): void {
  const onFormRef = useRef(onForm);
  onFormRef.current = onForm;
  const formRef = useRef<{ refusal: object; form: RefusalForm } | null>(null);
  useLayoutEffect(() => {
    const page = pageRef.current;
    if (page === null) return;
    if (refusal === null) {
      delete page.dataset.refusal;
      formRef.current = null;
      return;
    }
    const settle = () => {
      const form = fitRefusal(page);
      const previous = formRef.current?.refusal === refusal ? formRef.current.form : null;
      formRef.current = { refusal, form };
      onFormRef.current(form, previous);
    };
    settle();
    if (typeof ResizeObserver === "undefined") return;
    // The page's own box is its Pane's; a form never changes it.
    const observer = new ResizeObserver(settle);
    observer.observe(page);
    return () => observer.disconnect();
  }, [pageRef, refusal, layout]);
}
