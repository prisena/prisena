import { expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import { I18nProvider } from "../src/i18n";
import {
  EDITOR_WINDOW_EXPLANATION_DELAY_MS,
  EditorWindowApp,
  explainEditorWindowWaitAfterDelay,
} from "../src/components/workbench/EditorWindowApp";

/**
 * ADR-0125's D4 and its R3 follow-up. The window is now revealed bare and
 * filled afterwards, so its first frames must read as the window arriving
 * rather than as a stall, and a wait is explained only where a reader could
 * actually be looking at it.
 */
test("a warm Editor Window's first frame is a bare themed surface, not a message", () => {
  const markup = renderToStaticMarkup(
    <I18nProvider locale="en"><EditorWindowApp id="editor-1" /></I18nProvider>,
  );
  expect(markup).toContain("editor-window-root");
  expect(markup).not.toContain("role=\"status\"");
  expect(markup).not.toContain("Opening editor window");
  expect(markup).not.toContain("Could not open the editor window");
});

function timerFixture() {
  const scheduled: Array<{ delay: number; run: () => void }> = [];
  const cleared: number[] = [];
  return {
    scheduled,
    cleared,
    timers: {
      setTimeout(run: () => void, delay: number) {
        scheduled.push({ delay, run });
        return scheduled.length;
      },
      clearTimeout(handle: number) { cleared.push(handle); },
    },
  };
}

test("a window nobody has been shown explains nothing, however long its Tab takes", () => {
  const f = timerFixture();
  let explained = 0;
  const dispose = explainEditorWindowWaitAfterDelay(false, () => { explained += 1; }, f.timers);
  expect(dispose).toBeUndefined();
  expect(f.scheduled).toEqual([]);
  expect(explained).toBe(0);
});

test("a presented window is bare for 400 ms, explains once, and stops when the document goes", () => {
  const f = timerFixture();
  let explained = 0;
  const dispose = explainEditorWindowWaitAfterDelay(true, () => { explained += 1; }, f.timers);
  expect(EDITOR_WINDOW_EXPLANATION_DELAY_MS).toBe(400);
  expect(f.scheduled.map(({ delay }) => delay)).toEqual([EDITOR_WINDOW_EXPLANATION_DELAY_MS]);
  expect(explained).toBe(0);
  f.scheduled[0]!.run();
  expect(explained).toBe(1);
  dispose?.();
  expect(f.cleared).toEqual([1]);
});
