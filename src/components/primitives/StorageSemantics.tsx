import { useEffect, useRef, useState } from "react";
import { cx } from "../../shared/classNames";

type TypeLayer = "physical" | "logical";

/**
 * A compact visual projection of the footer-provided codec/encoding summary.
 * The accessible name and tooltip always retain the exact source evidence.
 */
export function StorageCodecEncodingSummary({
  values,
}: {
  values: readonly string[];
}) {
  const evidence = values.join(" · ");

  if (values.length === 0) return null;

  return (
    <span
      className="storage-summary-evidence"
      aria-label={evidence}
      title={evidence}
    >
      <span className="storage-summary-evidence__visual" aria-hidden="true">
        {values.map((value, index) => {
          const kind = storageSummaryKind(value);
          const family = kind === "encoding"
            ? storageEncodingFamily(value)
            : storageCodecFamily(value);
          return (
            <span key={`${value}-${index}`} className="storage-summary-evidence__part">
              {index > 0 && (
                <span className="storage-summary-evidence__separator">·</span>
              )}
              <span
                className={`storage-summary-evidence__item storage-${kind}-tag--${family}`}
              >
                {kind === "encoding" ? <EncodingGlyph /> : <CompressionGlyph />}
                <code>{value}</code>
              </span>
            </span>
          );
        })}
      </span>
    </span>
  );
}

export function StorageTypePair({
  physical,
  logical,
  scrollable = false,
}: {
  physical: string;
  logical: string;
  /**
   * Makes the exact pair a keyboard-scrollable evidence region when its
   * compact visual tags cannot fit in a bounded card.
   */
  scrollable?: boolean;
}) {
  const evidence = `${physical} → ${logical}`;
  const viewportRef = useRef<HTMLSpanElement>(null);
  const [overflowing, setOverflowing] = useState(false);

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!scrollable || !viewport) {
      setOverflowing(false);
      return;
    }
    const update = () => {
      setOverflowing(viewport.scrollWidth > viewport.clientWidth + 1);
    };
    update();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(update);
    observer.observe(viewport);
    return () => observer.disconnect();
  }, [logical, physical, scrollable]);

  return (
    <span
      ref={viewportRef}
      className={cx(
        "storage-type-pair",
        scrollable && "is-scrollable",
        overflowing && "is-overflowing",
      )}
      aria-label={evidence}
      title={evidence}
      role={overflowing ? "region" : undefined}
      tabIndex={overflowing ? 0 : undefined}
      onKeyDown={overflowing
        ? (event) => {
            const viewport = event.currentTarget;
            const maximum = Math.max(0, viewport.scrollWidth - viewport.clientWidth);
            const next = event.key === "ArrowLeft"
              ? viewport.scrollLeft - 48
              : event.key === "ArrowRight"
              ? viewport.scrollLeft + 48
              : event.key === "Home"
              ? 0
              : event.key === "End"
              ? maximum
              : null;
            if (next === null) return;
            event.preventDefault();
            viewport.scrollLeft = Math.max(0, Math.min(maximum, next));
          }
        : undefined}
    >
      <StorageTypeTag value={physical} layer="physical" />
      <span className="storage-type-pair__arrow" aria-hidden="true">→</span>
      <StorageTypeTag value={logical} layer="logical" />
    </span>
  );
}

export function StorageTypeTag({
  value,
  layer,
}: {
  value: string;
  layer: TypeLayer;
}) {
  const family = storageTypeFamily(value);
  return (
    <code
      className={`storage-type-tag storage-type-tag--${family} is-${layer}`}
      title={value}
    >
      {value}
    </code>
  );
}

export function StorageCodecTag({ codec }: { codec: string }) {
  return (
    <code
      className={`storage-codec-tag storage-codec-tag--${storageCodecFamily(codec)}`}
      title={codec}
    >
      {codec}
    </code>
  );
}

export function StorageEncodingTag({ encoding }: { encoding: string }) {
  return (
    <code
      className={`storage-encoding-tag storage-encoding-tag--${storageEncodingFamily(encoding)}`}
      title={encoding}
    >
      {encoding}
    </code>
  );
}

function storageTypeFamily(value: string) {
  const normalized = value.toUpperCase();
  if (/TIMESTAMP|DATE|TIME|INTERVAL/.test(normalized)) return "temporal";
  if (/BOOLEAN|\bBOOL\b/.test(normalized)) return "boolean";
  if (/UTF8|STRING|CHAR|VARCHAR/.test(normalized)) return "text";
  if (/DECIMAL|INT|FLOAT|DOUBLE|NUMBER|UINT/.test(normalized)) return "number";
  if (/STRUCT|LIST|MAP|GROUP|UNION/.test(normalized)) return "nested";
  if (/BYTE_ARRAY|BINARY|FIXED_LEN/.test(normalized)) return "binary";
  return "other";
}

function storageCodecFamily(value: string) {
  const normalized = value.toUpperCase();
  if (normalized.includes("ZSTD")) return "zstd";
  if (normalized.includes("SNAPPY")) return "snappy";
  if (normalized.includes("GZIP")) return "gzip";
  if (normalized.includes("BROTLI")) return "brotli";
  if (normalized.includes("LZ4")) return "lz4";
  if (normalized.includes("UNCOMPRESSED")) return "plain";
  return "other";
}

function storageEncodingFamily(value: string) {
  const normalized = value.toUpperCase();
  if (normalized.includes("DICTIONARY")) return "dictionary";
  if (normalized.includes("DELTA")) return "delta";
  if (normalized.includes("RLE")) return "rle";
  if (normalized.includes("PLAIN")) return "plain";
  return "other";
}

function storageSummaryKind(value: string): "codec" | "encoding" {
  const normalized = value.toUpperCase();
  return /(?:DICTIONARY|DELTA|(?:^|_)RLE(?:_|$)|PLAIN|BIT_PACKED|BYTE_STREAM_SPLIT)/.test(normalized)
    ? "encoding"
    : "codec";
}

function CompressionGlyph() {
  return (
    <svg
      className="storage-summary-evidence__icon"
      viewBox="0 0 12 12"
      aria-hidden="true"
    >
      <path d="M2 2.25h8M3 6h6M4 9.75h4" />
      <path d="m2 4 1.5 1.5L5 4m2 4 1.5 1.5L10 8" />
    </svg>
  );
}

function EncodingGlyph() {
  return (
    <svg
      className="storage-summary-evidence__icon"
      viewBox="0 0 12 12"
      aria-hidden="true"
    >
      <path d="M2 2.25h3.25v3.25H2zM6.75 2.25H10V5.5H6.75zM2 7h3.25v2.75H2zM6.75 7H10v2.75H6.75z" />
    </svg>
  );
}
