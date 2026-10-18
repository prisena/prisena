import { describe, expect, test } from "bun:test";
import { act } from "react";
import { I18nProvider } from "../src/i18n";
import { ProfileGrid } from "../src/components/run/profile/ProfileGrid";
import {
  MAX_SCROLL_HEIGHT,
  revealScrollTop,
  rowTop,
  scrollReach,
  virtualGeometry,
  virtualRows,
} from "../src/components/run/profile/virtualWindow";
import { mountReactDom } from "./reactDomFixture";

/**
 * Profile's long lists are never paged or capped (#655 Q4), however many
 * rows a Run has: past what an engine lays out (Chrome clamps `scrollHeight`
 * at 33,554,428 px, about 1.29 million 26-pixel rows), rows are laid out in
 * at most 15 million pixels and a scroll position stands for its share of
 * them, the first and last rows each reachable, "a–b of N" exact and the
 * keys still reaching every row.
 */

const ROW = 26;
const VIEW = 520;
const ROWS_IN_VIEW = VIEW / ROW;

describe("where a long list's rows sit", () => {
  test("below the limit a scroll position is the rows' own offset", () => {
    const geometry = virtualGeometry(1_000, ROW, VIEW);
    expect(geometry).toMatchObject({ bodyHeight: 26_000, scale: 1 });
    expect(virtualRows(geometry, 2_600, 0)).toMatchObject({ first: 101, last: 120, start: 100, end: 120 });
    expect(rowTop(geometry, 2_600, 100)).toBe(2_600);
    expect(revealScrollTop(geometry, 0, 500)).toBe(500 * ROW + ROW - VIEW);
    expect(revealScrollTop(geometry, 2_600, 101)).toBe(2_600);
  });

  test("three million rows fit in the most an engine lays out, the first and the last row each reachable", () => {
    const count = 3_000_000;
    const geometry = virtualGeometry(count, ROW, VIEW);
    expect(geometry.bodyHeight).toBe(MAX_SCROLL_HEIGHT);
    expect(MAX_SCROLL_HEIGHT).toBeLessThan(33_554_428);
    expect(geometry.scale).toBeCloseTo((count * ROW - VIEW) / (MAX_SCROLL_HEIGHT - VIEW), 9);
    expect(virtualRows(geometry, 0, 0)).toMatchObject({ first: 1, last: ROWS_IN_VIEW });
    const reach = scrollReach(geometry);
    expect(virtualRows(geometry, reach, 8)).toMatchObject({ first: count - ROWS_IN_VIEW + 1, last: count, end: count });
    // The last row is laid out at the end of the body, in view.
    expect(rowTop(geometry, reach, count - 1)).toBe(MAX_SCROLL_HEIGHT - ROW);
    for (const scrollTop of [1, 1_234_567, 7_499_740.5, reach - 1]) {
      const rows = virtualRows(geometry, scrollTop, 0);
      // "a–b" are the rows in view, laid out where the view is.
      expect(rows.last - rows.first + 1).toBeLessThanOrEqual(ROWS_IN_VIEW + 1);
      const top = rowTop(geometry, scrollTop, rows.first - 1);
      expect(top).toBeLessThanOrEqual(scrollTop);
      expect(top + ROW).toBeGreaterThan(scrollTop);
      const bottom = rowTop(geometry, scrollTop, rows.last - 1);
      expect(bottom).toBeLessThan(scrollTop + VIEW);
      expect(bottom + ROW).toBeGreaterThanOrEqual(scrollTop + VIEW);
    }
  });

  test("revealing any row brings it wholly into view, wherever the engine rounds the scroll position", () => {
    const count = 3_000_000;
    const geometry = virtualGeometry(count, ROW, VIEW);
    const reach = scrollReach(geometry);
    for (const index of [0, 1, 19, 20, 999_999, 1_500_000, count - 21, count - 2, count - 1]) {
      for (const from of [0, 5_000_000, reach]) {
        const to = revealScrollTop(geometry, from, index);
        expect(to).toBeGreaterThanOrEqual(0);
        expect(to).toBeLessThanOrEqual(reach);
        for (const landed of new Set([Math.floor(to), Math.ceil(to)].map((value) => Math.min(reach, value)))) {
          const top = rowTop(geometry, landed, index);
          expect(top).toBeGreaterThanOrEqual(landed);
          expect(top + ROW).toBeLessThanOrEqual(landed + VIEW);
        }
      }
    }
  });
});

describe("a grid of three million rows", () => {
  test("lays them out within the limit, and End reaches the last row with an exact a–b of N", async () => {
    const count = 3_000_000;
    const rows = Int32Array.from({ length: count }, (_, index) => index);
    const picked: number[] = [];
    const dom = await mountReactDom(
      <I18nProvider>
        <ProfileGrid
          ariaLabel="Rows"
          className="profile-grid--observations"
          rows={rows}
          columns={[{ key: "row", label: "Row", render: (row) => String(row) }]}
          selected={null}
          onPick={(row) => picked.push(row)}
          windowLabel={(first, last, total) => `${first}–${last} of ${total}`}
          emptyLabel="No rows"
        />
      </I18nProvider>,
    );
    try {
      const scroller = dom.container.querySelector<HTMLElement>('[role="grid"]')!;
      const body = dom.container.querySelector<HTMLElement>(".profile-grid__body")!;
      expect(body.style.height).toBe(`${MAX_SCROLL_HEIGHT}px`);
      // The view the engine would lay out: twenty rows under the sticky header.
      Object.defineProperty(scroller, "clientHeight", { configurable: true, value: VIEW + ROW });
      const scrolled = async () => { await act(async () => { scroller.dispatchEvent(new Event("scroll")); }); };
      await scrolled();
      const foot = () => dom.container.querySelector(".profile-grid__foot")!.textContent;
      expect(foot()).toBe(`1–${ROWS_IN_VIEW} of ${count}`);
      await act(async () => { scroller.dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true, cancelable: true })); });
      await scrolled();
      expect(scroller.scrollTop).toBe(MAX_SCROLL_HEIGHT - VIEW);
      expect(foot()).toBe(`${count - ROWS_IN_VIEW + 1}–${count} of ${count}`);
      const last = scroller.querySelector<HTMLElement>(`[aria-rowindex="${count + 1}"]`)!;
      expect(last.classList.contains("is-active")).toBe(true);
      expect(last.style.transform).toBe(`translateY(${MAX_SCROLL_HEIGHT - ROW}px)`);
      expect(scroller.getAttribute("aria-activedescendant")).toBe(last.id);
      await act(async () => { scroller.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })); });
      expect(picked).toEqual([count - 1]);
      // Halfway down, the rows in view are the middle million's, exactly.
      scroller.scrollTop = (MAX_SCROLL_HEIGHT - VIEW) / 2;
      await scrolled();
      const middle = virtualRows(virtualGeometry(count, ROW, VIEW), scroller.scrollTop, 0);
      expect(foot()).toBe(`${middle.first}–${middle.last} of ${count}`);
      expect(middle.first).toBeGreaterThan(1_499_000);
      expect(middle.last).toBeLessThan(1_501_000);
    } finally { await dom.dispose(); }
  });
});
