import { describe, expect, test } from "bun:test";
import { renderToStaticMarkup } from "react-dom/server";
import {
  CompressionRatioIndicator,
  compressionRatioBand,
  SortingDirectionLabel,
} from "../src/components/primitives/StorageEvidenceSemantics";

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
});
