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
  test("keeps native type evidence unchanged while assigning visual families", () => {
    const markup = renderToStaticMarkup(
      <StorageTypePair physical="INT32" logical="Timestamp(μs, UTC)" />,
    );

    expect(markup).toContain(">INT32</code>");
    expect(markup).toContain(">Timestamp(μs, UTC)</code>");
    expect(markup).toContain("storage-type-tag--number");
    expect(markup).toContain("storage-type-tag--temporal");
    expect(markup).toContain("storage-type-pair__arrow");
  });

  test("distinguishes logical text, codecs, and encodings without status tones", () => {
    const markup = renderToStaticMarkup(
      <div>
        <StorageTypeTag value="Dictionary(Int8, Utf8)" layer="logical" />
        <StorageCodecTag codec="ZSTD" />
        <StorageEncodingTag encoding="RLE_DICTIONARY" />
      </div>,
    );

    expect(markup).toContain("storage-type-tag--text");
    // ADR-0100 replaced the per-family class with one token per namespace, so
    // the codec and encoding tags no longer carry a family in their class at
    // all — the family is in the core drawing and the colour says which column.
    expect(markup).toContain("storage-mark--compression-codec");
    expect(markup).toContain("storage-mark--value-encoding");
    expect(markup).not.toContain("storage-codec-tag--");
    expect(markup).not.toContain("storage-encoding-tag--");
    expect(markup).not.toContain("tag--positive");
    expect(markup).not.toContain("tag--warning");
  });

  test("retains exact evidence without making every bounded type pair a landmark", () => {
    const markup = renderToStaticMarkup(
      <StorageTypePair
        physical="BYTE_ARRAY"
        logical="Dictionary(Int8, Utf8)"
        scrollable
      />,
    );

    expect(markup).toContain("storage-type-pair is-scrollable");
    expect(markup).not.toContain('role="region"');
    expect(markup).not.toContain('tabindex="0"');
    expect(markup).toContain(
      'aria-label="BYTE_ARRAY → Dictionary(Int8, Utf8)"',
    );
    expect(markup).toContain(">BYTE_ARRAY</code>");
    expect(markup).toContain(">Dictionary(Int8, Utf8)</code>");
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

  test("does not render empty-looking summary evidence", () => {
    const markup = renderToStaticMarkup(
      <StorageCodecEncodingSummary values={[]} />,
    );

    expect(markup).toBe("");
  });
});
