import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  StorageCodecEncodingSummary,
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypePair,
  StorageTypeTag,
} from "../src/components/primitives/StorageSemantics";

describe("storage semantic tags", () => {
  test("draws the family the Adapter reported, and keeps the label exactly", () => {
    const markup = renderToStaticMarkup(
      <StorageTypePair
        physical="INT32"
        physicalFamily="number"
        logical="Timestamp(μs, UTC)"
        logicalFamily="temporal"
      />,
    );

    expect(markup).toContain(">INT32</span>");
    expect(markup).toContain(">Timestamp(μs, UTC)</span>");
    // Both the colour selector and drawing use the Adapter's family.
    expect(markup.match(/storage-mark--data-type/g)?.length).toBe(2);
    expect(markup).toContain('data-type-family="number"');
    expect(markup).toContain('data-type-family="temporal"');
    expect(markup).not.toContain("storage-type-tag--");
    expect(markup.match(/storage-summary-evidence__icon/g)?.length).toBe(2);
    expect(markup).toContain("storage-type-pair__arrow");
    expect(markup).toContain('aria-label="INT32 → Timestamp(μs, UTC)"');
  });

  test("never reads the label to choose a family", () => {
    // The label says "interval" and the Adapter says text: the Adapter wins,
    // because the regular expression this replaced would have drawn the
    // temporal mark for a column that merely mentions an interval.
    const text = renderToStaticMarkup(
      <StorageTypeTag value="interval_notes" family="text" layer="logical" />,
    );
    const other = renderToStaticMarkup(
      <StorageTypeTag value="Timestamp(μs, UTC)" family="other" layer="logical" />,
    );
    expect(text).toContain(">interval_notes</span>");
    expect(text).toContain('data-type-family="text"');
    expect(text).not.toBe(other);
    expect(other).toContain(">Timestamp(μs, UTC)</span>");
    expect(other).toContain("storage-mark--data-type");
    expect(other).toContain('data-type-family="other"');
  });

  test("distinguishes logical text, codecs, and encodings without status tones", () => {
    const markup = renderToStaticMarkup(
      <div>
        <StorageTypeTag value="Dictionary(Int8, Utf8)" family="text" layer="logical" />
        <StorageCodecTag codec="ZSTD" />
        <StorageEncodingTag encoding="RLE_DICTIONARY" />
      </div>,
    );

    expect(markup).toContain("storage-mark--data-type");
    expect(markup).toContain("storage-mark--compression-codec");
    expect(markup).toContain("storage-mark--value-encoding");
    // Colour is registry-driven through CSS, not a caller's inline palette.
    expect(markup).not.toContain("style=");
    expect(markup).not.toContain("storage-codec-tag--");
    expect(markup).not.toContain("storage-encoding-tag--");
    expect(markup).not.toContain("tag--positive");
    expect(markup).not.toContain("tag--warning");
  });

  test("retains exact evidence without making every bounded type pair a landmark", () => {
    const markup = renderToStaticMarkup(
      <StorageTypePair
        physical="BYTE_ARRAY"
        physicalFamily="binary"
        logical="Dictionary(Int8, Utf8)"
        logicalFamily="text"
        scrollable
      />,
    );

    expect(markup).toContain("storage-type-pair is-scrollable");
    expect(markup).not.toContain('role="region"');
    expect(markup).not.toContain('tabindex="0"');
    expect(markup).toContain(
      'aria-label="BYTE_ARRAY → Dictionary(Int8, Utf8)"',
    );
    expect(markup).toContain(">BYTE_ARRAY</span>");
    expect(markup).toContain(">Dictionary(Int8, Utf8)</span>");
  });

  test("projects codec and encoding summary with icons while retaining exact evidence", () => {
    const markup = renderToStaticMarkup(
      <StorageCodecEncodingSummary values={["ZSTD", "RLE_DICTIONARY"]} />,
    );

    expect(markup).toContain('aria-label="ZSTD · RLE_DICTIONARY"');
    expect(markup).toContain('title="ZSTD · RLE_DICTIONARY"');
    expect(markup).toContain("storage-mark--compression-codec");
    expect(markup).toContain("storage-mark--value-encoding");
    // The exact source token is never abbreviated, which is what lets the
    // drawing be shared: RLE_DICTIONARY and PLAIN_DICTIONARY read alike and say
    // different things.
    expect(markup).toContain(">ZSTD</code>");
    expect(markup).toContain(">RLE_DICTIONARY</code>");
    expect(markup.match(/storage-summary-evidence__icon/g)?.length).toBe(2);
    expect(markup).toContain('aria-hidden="true"');
  });

  test("places a summary token by the registry's bindings, not its spelling", () => {
    // An unnamed token is read as a codec and wears the codec namespace's
    // `other` mark with the unnamed flag; a named encoding is placed as one
    // even though nothing in its spelling says so.
    const markup = renderToStaticMarkup(
      <StorageCodecEncodingSummary values={["BIT_PACKED", "SOMETHING_NEW"]} />,
    );
    expect(markup).toContain("storage-mark--value-encoding");
    expect(markup).toContain("storage-mark--compression-codec is-unnamed");
  });

  test("does not render empty-looking summary evidence", () => {
    const markup = renderToStaticMarkup(
      <StorageCodecEncodingSummary values={[]} />,
    );

    expect(markup).toBe("");
  });
});
