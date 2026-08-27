import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  boundedRangeSpan,
  pageMarks,
  pageWindow,
  windowOffsetFor,
} from "../src/shared/paging";
import { Pager } from "../src/components/table/Pager";
import { I18nProvider } from "../src/i18n";

describe("pageWindow", () => {
  test("derives bounded navigation and display positions", () => {
    expect(pageWindow({
      offset: 100,
      limit: 100,
      total: 245,
      itemCount: 100,
    })).toEqual({
      // Zero-based and inclusive, the way the rows are labelled and the way a
      // card's coverage chip states the same window.
      first: 100,
      last: 199,
      isEmpty: false,
      page: 2,
      pageCount: 3,
      previousOffset: 0,
      nextOffset: 200,
      hasPrevious: true,
      hasNext: true,
    });
  });

  test("supports byte-limited pages whose next offset follows captured rows", () => {
    expect(pageWindow({
      offset: 50,
      limit: 50,
      total: 500,
      itemCount: 17,
      nextOffset: 67,
    })).toMatchObject({
      first: 50,
      last: 66,
      nextOffset: 67,
      hasNext: true,
    });
  });

  test("represents an empty collection without a zero-page denominator", () => {
    expect(pageWindow({ offset: 0, limit: 0, total: 0, itemCount: 0 }))
      .toMatchObject({ first: 0, last: 0, isEmpty: true, page: 1, pageCount: 1 });
  });

  test("names no range for a window that holds nothing", () => {
    // `first`/`last` still carry numbers, so a caller that prints them without
    // checking would state a one-row window over an empty one.
    const empty = pageWindow({ offset: 200, limit: 50, total: 200, itemCount: 0 });
    expect(empty.isEmpty).toBe(true);
    expect(empty.hasNext).toBe(false);
  });

  test("counts a settled short window by what it holds, not by what it allowed", () => {
    // The final window of 245 rows holds 45. Naming the limit's last ordinal
    // would point at row 249, which is past the end of the sequence.
    expect(pageWindow({ offset: 200, limit: 100, total: 245, itemCount: 45 }))
      .toMatchObject({ first: 200, last: 244, hasNext: false });
  });
});

describe("pageMarks", () => {
  test("offers every window when they all fit", () => {
    expect(pageMarks(1, 7)).toEqual([1, 2, 3, 4, 5, 6, 7]);
  });

  test("always offers both ends, and says where it is skipping", () => {
    expect(pageMarks(1, 32)).toEqual([1, 2, 3, 4, "gap", 32]);
    expect(pageMarks(16, 32)).toEqual([1, "gap", 15, 16, 17, "gap", 32]);
    expect(pageMarks(32, 32)).toEqual([1, "gap", 29, 30, 31, 32]);
  });

  test("never spends more than its budget of slots", () => {
    for (const page of [1, 2, 17, 99, 500]) {
      expect(pageMarks(page, 500).length).toBeLessThanOrEqual(7);
    }
  });

  test("clamps a page outside the sequence rather than inventing marks", () => {
    expect(pageMarks(0, 3)).toEqual([1, 2, 3]);
    expect(pageMarks(9, 3)).toEqual([1, 2, 3]);
  });
});

describe("windowOffsetFor", () => {
  test("names the window that contains an ordinal", () => {
    expect(windowOffsetFor(0, 50)).toBe(0);
    expect(windowOffsetFor(49, 50)).toBe(0);
    expect(windowOffsetFor(50, 50)).toBe(50);
    expect(windowOffsetFor(142, 50)).toBe(100);
  });

  test("counts from the enclosing scope when the tree gave it one", () => {
    // A range node's children are offset from their parent, not from zero, so
    // a scoped snap has to land on the parent's own grid.
    expect(windowOffsetFor(742, 100, 500)).toBe(700);
    expect(windowOffsetFor(500, 100, 500)).toBe(500);
  });

  test("refuses to divide by a width that is not one", () => {
    expect(windowOffsetFor(9, 0)).toBe(0);
    expect(windowOffsetFor(9, -4, 3)).toBe(3);
  });
});

describe("boundedRangeSpan", () => {
  test("keeps a range node at or below the children a node may show", () => {
    expect(boundedRangeSpan(400)).toBe(100);
    // 500 ranges of 100 is exactly the limit; one more item needs a wider span.
    expect(boundedRangeSpan(50_000)).toBe(100);
    expect(boundedRangeSpan(50_001)).toBe(10_000);
  });

  test("terminates when the limit is narrower than the fan-out", () => {
    // The recursion feeds `count = span` back in, so a span above the limit
    // would produce a child no smaller than its parent. Reachable now that a
    // Column limit follows the configurable Evidence window.
    for (const limit of [2, 10, 50, 99]) {
      const span = boundedRangeSpan(10_000, limit);
      expect(Math.ceil(10_000 / span)).toBeLessThanOrEqual(limit);
      expect(boundedRangeSpan(span, limit)).toBeLessThan(span);
    }
  });
});

describe("the window control's placement and grammar", () => {
  const render = (props: Partial<Parameters<typeof Pager>[0]> = {}) =>
    renderToStaticMarkup(
      <I18nProvider>
        <Pager
          offset={200}
          limit={50}
          total={320}
          itemCount={50}
          subject="Row Groups"
          onPageChange={() => {}}
          {...props}
        />
      </I18nProvider>,
    );

  test("offers every window by the offset it opens, not by a page ordinal", () => {
    const markup = render();
    // The mark, the coverage chip and the first row all say 200. A page
    // ordinal would have been a fifth unit for one position.
    expect(markup).toContain(">200</button>");
    expect(markup).toContain(">0</button>");
    expect(markup).toContain(">300</button>");
    expect(markup).not.toContain("5 / 7");
  });

  test("names the rows behind each mark, and which one the reader is on", () => {
    const markup = render();
    expect(markup).toContain('aria-label="Open rows 200–249 of 320"');
    // The final window is short, and naming the limit's last ordinal would
    // point past the end of the sequence.
    expect(markup).toContain('aria-label="Open rows 300–319 of 320"');
    expect(markup).toMatch(/aria-current="true"[^>]*>200</);
  });

  test("announces the window it moved to", () => {
    // Paging used to be silent: the only feedback was rows changing, which a
    // reader who cannot see them never gets.
    expect(render()).toMatch(/role="status"[^>]*>200–249 of 320</);
  });

  test("prints no range of its own beside the marks", () => {
    // Every surface that hosts marks already declares its window — a card's
    // coverage chip, a panel's subtitle — and a second reading beside the first
    // is how the two came to disagree. The range survives only where it cannot
    // be seen: the accessible names, and the live region.
    const markup = render();
    expect(markup).not.toContain("pager__range");
    const seen = markup
      .replace(/<span class="visually-hidden"[\s\S]*?<\/span>/g, "")
      .replace(/<[^>]*>/g, "");
    expect(seen).not.toContain("200–249 of 320");
    // What is left on screen is the marks themselves.
    expect(seen).toContain("200");
  });

  test("keeps a stepped form for the surface that declares nothing", () => {
    const markup = render({ compact: true });
    expect(markup).toContain("200–249 of 320");
    expect(markup).not.toContain("pager__mark");
  });

  test("refuses to step past either end", () => {
    expect(render({ offset: 0 }))
      .toMatch(/aria-label="Previous window of Row Groups"[^>]*disabled/);
    expect(render({ offset: 300, itemCount: 20 }))
      .toMatch(/aria-label="Next window of Row Groups"[^>]*disabled/);
  });

  test("names the collection in its steps, from one sentence with a hole", () => {
    // Twenty-four keys spelled "Previous ORC Stripe page", "Next Avro Block
    // page" and so on for what is one sentence, and every new collection added
    // two more. The subject is the name the collection already carries.
    const markup = render();
    expect(markup).toContain('aria-label="Previous window of Row Groups"');
    expect(markup).toContain('aria-label="Next window of Row Groups"');
  });

  test("draws nothing when the window is the whole sequence", () => {
    // A stepper whose only destination is where the reader stands is a
    // disabled control at rest, and the card header already says `complete`
    // (ADR-0079). Four surfaces each had their own workaround for this.
    expect(render({ offset: 0, limit: 50, total: 3, itemCount: 3 })).toBe("");
    // The compact form is the exception: its range readout is the only window
    // declaration its surface makes, so leaving would remove a reading.
    expect(render({ offset: 0, limit: 50, total: 3, itemCount: 3, compact: true }))
      .toContain("0–2 of 3");
  });
});
