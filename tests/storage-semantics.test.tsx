import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  StorageCodecEncodingSummary,
  StorageCodecTag,
  StorageEncodingTag,
  StorageTypePair,
  StorageTypeTag,
} from "../src/components/StorageSemantics";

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
    expect(markup).toContain("storage-codec-tag--zstd");
    expect(markup).toContain("storage-encoding-tag--dictionary");
    expect(markup).not.toContain("tag--positive");
    expect(markup).not.toContain("tag--warning");
  });

  test("projects codec and encoding summary with icons while retaining exact evidence", () => {
    const markup = renderToStaticMarkup(
      <StorageCodecEncodingSummary values={["ZSTD", "RLE_DICTIONARY"]} />,
    );

    expect(markup).toContain('aria-label="ZSTD · RLE_DICTIONARY"');
    expect(markup).toContain('title="ZSTD · RLE_DICTIONARY"');
    expect(markup).toContain("storage-codec-tag--zstd");
    expect(markup).toContain("storage-encoding-tag--dictionary");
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
