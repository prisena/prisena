import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CompressionRatioIndicator,
  compressionRatioBand,
  SortingDirectionLabel,
} from "../src/components/primitives/StorageEvidenceSemantics";

/**
 * The inner markup of every `<span>` carrying `className`, balanced.
 *
 * Containment is the claim these tests make — which parts a wrap unit holds —
 * and a non-greedy regex cannot check it: it stops at the first `</span>` it
 * meets, which is a nested badge's, so everything reads as "contained".
 */
function spanContents(markup: string, className: string): string[] {
  const found: string[] = [];
  const open = `<span class="${className}">`;
  for (let at = markup.indexOf(open); at > -1; at = markup.indexOf(open, at + 1)) {
    let depth = 1;
    let cursor = at + open.length;
    const start = cursor;
    while (depth > 0 && cursor < markup.length) {
      const next = markup.indexOf("<span", cursor);
      const close = markup.indexOf("</span>", cursor);
      if (close === -1) break;
      if (next > -1 && next < close) {
        depth += 1;
        cursor = next + 5;
      } else {
        depth -= 1;
        cursor = close + 7;
      }
    }
    found.push(markup.slice(start, cursor - "</span>".length));
  }
  return found;
}

describe("storage evidence semantics", () => {
  test("uses stable neutral observation bands at their exact boundaries", () => {
    expect(compressionRatioBand(null)).toBe("unavailable");
    expect(compressionRatioBand(Number.NaN)).toBe("unavailable");
    expect(compressionRatioBand(0.99)).toBe("below-one");
    expect(compressionRatioBand(1)).toBe("low");
    expect(compressionRatioBand(1.49)).toBe("low");
    expect(compressionRatioBand(1.5)).toBe("moderate");
    expect(compressionRatioBand(2.99)).toBe("moderate");
    expect(compressionRatioBand(3)).toBe("elevated");
    expect(compressionRatioBand(5.99)).toBe("elevated");
    expect(compressionRatioBand(6)).toBe("high");
  });

  test("preserves the caller's exact formatted ratio without status semantics", () => {
    const markup = renderToStaticMarkup(
      <CompressionRatioIndicator ratio={3.213456} value="3.21×" />,
    );

    expect(markup).toContain('data-ratio-band="elevated"');
    expect(markup).toContain('title="3.21×"');
    expect(markup).toContain(">3.21×</span>");
    expect(markup).not.toContain("positive");
    expect(markup).not.toContain("warning");
    expect(markup).not.toContain("danger");
  });

  test("decorates terminal ASC and DESC while retaining exact accessible evidence", () => {
    const markup = renderToStaticMarkup(
      <div>
        <SortingDirectionLabel value="pickup_at ASC" />
        <SortingDirectionLabel value="dropoff_at DESC" />
      </div>,
    );

    expect(markup).toContain('title="pickup_at ASC"');
    expect(markup).toContain('title="dropoff_at DESC"');
    expect(markup).toContain("sorting-direction-label__direction is-asc");
    expect(markup).toContain("sorting-direction-label__direction is-desc");
    expect(markup).toContain('class="visually-hidden">pickup_at ASC</span>');
    expect(markup).toContain('class="visually-hidden">dropoff_at DESC</span>');
    expect(markup).toContain("<svg");
  });

  test("renders all native direction and null-placement combinations", () => {
    const value = "pickup_at ASC NULLS LAST, vendor_id DESC NULLS FIRST";
    const markup = renderToStaticMarkup(<SortingDirectionLabel value={value} />);

    expect(markup).toContain(`title="${value}"`);
    expect(markup).toContain("is-asc");
    expect(markup).toContain("is-desc");
    expect(markup).toContain("is-last");
    expect(markup).toContain("is-first");
    expect(markup).toContain("NULLS LAST");
    expect(markup).toContain("NULLS FIRST");
  });

  test("renders unrecognized sorting evidence verbatim without an invented icon", () => {
    const value = "engine-specific ordering";
    const markup = renderToStaticMarkup(<SortingDirectionLabel value={value} />);

    expect(markup).toContain(`>${value}</code>`);
    expect(markup).not.toContain("<svg");
  });

  test("binds a key's qualifiers and its comma into one unbreakable group", () => {
    // The key has to have exactly one place it can wrap: after the name. A
    // break inside the marks would put "where the nulls go" under a key it no
    // longer names, and a comma free to wrap alone would open a line with the
    // punctuation of the line above it.
    const markup = renderToStaticMarkup(
      <SortingDirectionLabel value="pickup_at ASC NULLS LAST, vendor_id DESC" />,
    );
    const marks = spanContents(markup, "sorting-direction-label__marks");

    expect(marks).toHaveLength(2);
    expect(marks[0]).toContain("is-asc");
    expect(marks[0]).toContain("is-last");
    expect(marks[0]).toContain("__separator");
    expect(marks[1]).toContain("is-desc");
    expect(marks[1]).not.toContain("__separator");
    // The field is outside every marks group — it is the one part that yields
    // last, so it must not be bound into the group that yields first.
    expect(marks.join("")).not.toContain("__field");
  });

  test("offers a long name the seams it already has, and no others", () => {
    // A name too long for its width has to break somewhere. Left to the browser
    // it breaks mid-token; the underscores are where the author already said
    // the parts divide.
    const markup = renderToStaticMarkup(
      <SortingDirectionLabel value="dropoff_location_borough_id ASC" />,
    );
    const field = /<code class="sorting-direction-label__field">([\s\S]*?)<\/code>/
      .exec(markup)?.[1] ?? "";

    expect(field).toBe("dropoff_<wbr/>location_<wbr/>borough_<wbr/>id");
    // Every break opportunity follows its underscore, so a wrapped line ends on
    // the separator and reads as unfinished.
    expect(field).not.toContain("<wbr/>_");
    // A `<wbr>` renders as a zero-width space, so the exact name must survive
    // it — this is the string a reader copies and the one the title carries.
    expect(field.replaceAll("<wbr/>", "")).toBe("dropoff_location_borough_id");
    expect(markup).toContain('title="dropoff_location_borough_id ASC"');
    expect(markup).toContain(
      'class="visually-hidden">dropoff_location_borough_id ASC</span>',
    );
  });

  test("leaves a name with no underscores whole", () => {
    const markup = renderToStaticMarkup(<SortingDirectionLabel value="ts DESC" />);
    const field = /<code class="sorting-direction-label__field">([\s\S]*?)<\/code>/
      .exec(markup)?.[1] ?? "";

    expect(field).toBe("ts");
    expect(field).not.toContain("wbr");
  });
});
