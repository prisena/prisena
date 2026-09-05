import { useEffect, useRef, useState } from "react";
import { cx } from "../../shared/classNames";
import { StorageMark } from "./Glyphs";
import { storageMarkFor, storageMarkToken, storageTokenIsNamed } from "./storageMarkAdapter";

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
          const namespace = storageSummaryKind(value) === "encoding" ? "value-encoding" : "compression-codec";
          const markId = storageMarkFor(namespace, value);
          return (
            <span key={`${value}-${index}`} className="storage-summary-evidence__part">
              {index > 0 && (
                <span className="storage-summary-evidence__separator">·</span>
              )}
              <span
                className={cx(
                  "storage-summary-evidence__item",
                  `storage-mark--${namespace}`,
                  !storageTokenIsNamed(namespace, value) && "is-unnamed",
                )}
                style={{ color: `var(${storageMarkToken(markId)})` }}
              >
                <StorageMark markId={markId} />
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

/**
 * A codec or encoding tag: the mark, then the exact source token.
 *
 * The token is never abbreviated or normalised for display. ADR-0104 collapses
 * fourteen codecs to five drawings on the explicit grounds that the label beside
 * the mark carries the identity, so `LZ4_RAW` and `LZ4` read alike and say
 * different things — which is the whole arrangement working, not a loss.
 */
function StorageTag({
  namespace,
  value,
  className,
}: {
  namespace: "value-encoding" | "compression-codec";
  value: string;
  className: string;
}) {
  const markId = storageMarkFor(namespace, value);
  const named = storageTokenIsNamed(namespace, value);
  return (
    <code
      className={cx(className, `storage-mark--${namespace}`, !named && "is-unnamed")}
      style={{ color: `var(${storageMarkToken(markId)})` }}
      title={named ? value : `${value} — not named by the mark vocabulary`}
    >
      <StorageMark markId={markId} />
      {value}
    </code>
  );
}

export function StorageCodecTag({ codec }: { codec: string }) {
  return <StorageTag namespace="compression-codec" value={codec} className="storage-codec-tag" />;
}

export function StorageEncodingTag({ encoding }: { encoding: string }) {
  return <StorageTag namespace="value-encoding" value={encoding} className="storage-encoding-tag" />;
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

function storageSummaryKind(value: string): "codec" | "encoding" {
  const normalized = value.toUpperCase();
  return /(?:DICTIONARY|DELTA|(?:^|_)RLE(?:_|$)|PLAIN|BIT_PACKED|BYTE_STREAM_SPLIT)/.test(normalized)
    ? "encoding"
    : "codec";
}

