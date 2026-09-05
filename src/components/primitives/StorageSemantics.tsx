import { useEffect, useRef, useState } from "react";
import { cx } from "../../shared/classNames";
import { StorageMark } from "./Glyphs";
import { storageMarkFor, storageTokenIsNamed } from "./storageMarkAdapter";
import { WorkbenchIcon } from "./WorkbenchIcon";
import type { DataTypeFamily } from "../../types";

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
          const namespace = storageSummaryNamespace(value);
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
  physicalFamily,
  logical,
  logicalFamily,
  scrollable = false,
}: {
  physical: string;
  physicalFamily: DataTypeFamily;
  logical: string;
  logicalFamily: DataTypeFamily;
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
      <StorageTypeTag value={physical} family={physicalFamily} layer="physical" />
      <span className="storage-type-pair__arrow" aria-hidden="true"><WorkbenchIcon name="flow" /></span>
      <StorageTypeTag value={logical} family={logicalFamily} layer="logical" />
    </span>
  );
}

/**
 * A type tag: the family's mark, then the exact type label.
 *
 * The family is the Format Adapter's typed fact, reported beside the label
 * (`DataTypeFamily`), so nothing here reads the label to decide. What this
 * replaces did: a regular expression over the rendered text picked the
 * temporal mark for a column called `interval_notes`, and a physical
 * `FIXED_LEN_BYTE_ARRAY(5)` had its parameter torn back off to be classified.
 * The label stays exactly what the decoder rendered.
 *
 * Physical and logical layers share one family vocabulary and one colour —
 * ADR-0104 gives the Data Type namespace a single token — and differ only in
 * the corner radius, which is what tells the two halves of a pair apart.
 */
export function StorageTypeTag({
  value,
  family,
  layer,
}: {
  value: string;
  family: DataTypeFamily;
  layer: TypeLayer;
}) {
  return (
    <code
      className={cx("storage-type-tag", "storage-mark--data-type", `is-${layer}`)}
      title={value}
    >
      <StorageMark markId={storageMarkFor("data-type", family)} />
      <span className="storage-tag__label">{value}</span>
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
      title={named ? value : `${value} — not named by the mark vocabulary`}
    >
      <StorageMark markId={markId} />
      <span className="storage-tag__label">{value}</span>
    </code>
  );
}

export function StorageCodecTag({ codec }: { codec: string }) {
  return <StorageTag namespace="compression-codec" value={codec} className="storage-codec-tag" />;
}

export function StorageEncodingTag({ encoding }: { encoding: string }) {
  return <StorageTag namespace="value-encoding" value={encoding} className="storage-encoding-tag" />;
}

/**
 * Which sub-namespace a footer summary token belongs to.
 *
 * The footer's `codecSummary` is one list holding both the codecs and the
 * encodings a file uses, so the token has to be placed before it can be
 * drawn. It is placed by the registry's own bindings — a token the Value
 * Encoding vocabulary names is an encoding, otherwise it is read as a codec,
 * which is where an unnamed token draws its `other` mark and says so — rather
 * than by the regular expression that used to guess from its spelling.
 */
function storageSummaryNamespace(value: string): "value-encoding" | "compression-codec" {
  return storageTokenIsNamed("value-encoding", value) ? "value-encoding" : "compression-codec";
}

