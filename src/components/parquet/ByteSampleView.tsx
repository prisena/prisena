import {
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { useI18n } from "../../i18n";
import { EvidenceValueView } from "../primitives/StructureLedger";
import { StorageCodecTag } from "../primitives/StorageSemantics";
import type { EvidenceValue } from "../primitives/structureEvidence";

const BYTES_PER_ROW = 16;

export interface ByteSampleEvidence {
  /**
   * Format-native subject such as "Encoded value stream".
   *
   * This names the view for assistive technology only. The card the view sits
   * in states the same subject on screen, and two of them is one too many.
   */
  subject: string;
  /** A backend-retained, bounded hexadecimal sample. */
  hex: string;
  retainedBytes: number;
  codec?: string;
}

/**
 * Read-only presentation for one already-retained byte sample.
 *
 * It performs no I/O and accepts no file offset. Every displayed offset is
 * relative to the bounded on-disk sample retained by Page Detail.
 *
 * It is always an account card's body (ADR-0075), and that decides what it may
 * say. The card states the subject, how much of the payload was retained and
 * where the bytes came from; the shell above it states the address. So this
 * view renders the bytes and exactly one reading neither of them carries — the
 * codec they are stored under, which is the answer to why the ASCII column
 * reads as noise. It carries no way back either: the breadcrumb and the Outline
 * both hold the Page this payload belongs to, and they are on screen whatever
 * this view does.
 */
export function ByteSampleView({ evidence }: { evidence: ByteSampleEvidence }) {
  const { t } = useI18n();
  const bytes = parseHexBytes(evidence.hex).slice(0, evidence.retainedBytes);
  const [selectedByte, setSelectedByte] = useState(0);
  const byteRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const selectedIndex = bytes.length === 0
    ? -1
    : Math.min(selectedByte, bytes.length - 1);
  const selected = selectedIndex < 0 ? null : bytes[selectedIndex];
  const rows = chunkBytes(bytes, BYTES_PER_ROW);

  const selectAndFocus = (index: number) => {
    const bounded = Math.max(0, Math.min(bytes.length - 1, index));
    setSelectedByte(bounded);
    byteRefs.current[bounded]?.focus();
  };

  const onByteKeyDown = (
    event: KeyboardEvent<HTMLButtonElement>,
    index: number,
  ) => {
    const next = nextByteSelection(event.key, index, bytes.length);
    if (next === null) return;
    event.preventDefault();
    selectAndFocus(next);
  };

  return (
    <section
      className="byte-sample-view"
      aria-label={t("pages.byteViewerAria", { subject: evidence.subject })}
    >
      {/* The badges this used to carry said what the reader could already see —
        * "HEX + ASCII" over columns headed Hex and ASCII, "16 bytes / row" over
        * sixteen of them, and a truncation warning the card's coverage chip had
        * already spelled with a figure attached. The codec is the one reading
        * here that nothing else on the page states, so it is the one that
        * stays, and it wears its own storage semantics rather than borrowing
        * the shape of a judgement that is no longer beside it. */}
      {evidence.codec && (
        <p className="byte-sample-view__legend">
          <StorageCodecTag codec={evidence.codec} />
        </p>
      )}

      {bytes.length === 0
        ? (
            <div className="byte-sample-view__empty" role="status">
              {t("pages.byteViewerEmpty")}
            </div>
          )
        : (
            <div className="byte-sample-view__table-scroll">
              <table className="byte-sample-view__table">
                <thead>
                  <tr>
                    <th scope="col">{t("pages.byteViewerOffset")}</th>
                    <th scope="col">{t("pages.byteViewerHex")}</th>
                    <th scope="col">{t("pages.byteViewerAscii")}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row, rowIndex) => {
                    const rowOffset = rowIndex * BYTES_PER_ROW;
                    return (
                      <tr key={rowOffset}>
                        <th scope="row"><code>+{formatOffset(rowOffset)}</code></th>
                        <td>
                          <div className="byte-sample-view__hex-row">
                            {row.map((byte, columnIndex) => {
                              const index = rowOffset + columnIndex;
                              return (
                                <button
                                  key={index}
                                  ref={(node) => {
                                    byteRefs.current[index] = node;
                                  }}
                                  type="button"
                                  aria-label={t("pages.byteViewerSelectByte", {
                                    offset: `+${formatOffset(index)}`,
                                    value: byte.toString(16).padStart(2, "0").toUpperCase(),
                                  })}
                                  aria-pressed={selectedIndex === index}
                                  tabIndex={selectedIndex === index ? 0 : -1}
                                  onClick={() => setSelectedByte(index)}
                                  onKeyDown={(event) => onByteKeyDown(event, index)}
                                >
                                  {byte.toString(16).padStart(2, "0").toUpperCase()}
                                </button>
                              );
                            })}
                          </div>
                        </td>
                        <td>
                          <code>{row.map(printableAscii).join("")}</code>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}

      {selected !== null && (
        <footer className="byte-sample-view__selection" aria-live="polite">
          <strong>{t("pages.byteViewerSelected")}</strong>
          <dl>
            {selectedByteReadings(selected, selectedIndex, t).map((reading) => (
              <div key={reading.term}>
                <dt>{reading.term}</dt>
                <dd><EvidenceValueView value={reading.value} /></dd>
              </div>
            ))}
          </dl>
        </footer>
      )}
    </section>
  );
}

/**
 * The four readings of one byte, typed rather than hand-rendered.
 *
 * A footer this small still owns its own layout, but nothing here gets to
 * re-decide what a value looks like: the three spellings are the byte written
 * out in a base, so they read as code, while the decimal is a magnitude and
 * goes through the shared number formatting like every other count.
 */
function selectedByteReadings(
  value: number,
  offset: number,
  t: ReturnType<typeof useI18n>["t"],
): Array<{ term: string; value: EvidenceValue }> {
  return [
    {
      term: t("pages.byteViewerOffset"),
      value: { kind: "code", value: `+${formatOffset(offset)}` },
    },
    {
      term: t("pages.byteViewerHex"),
      value: {
        kind: "code",
        value: `0x${value.toString(16).padStart(2, "0").toUpperCase()}`,
      },
    },
    {
      term: t("pages.byteViewerDecimal"),
      value: { kind: "count", value },
    },
    {
      term: t("pages.byteViewerBinary"),
      value: { kind: "code", value: value.toString(2).padStart(8, "0") },
    },
  ];
}

function parseHexBytes(value: string) {
  const compact = value.replace(/\s+/g, "");
  if (!/^[0-9a-f]*$/i.test(compact) || compact.length % 2 !== 0) return [];
  return compact.match(/.{2}/g)?.map((byte) => Number.parseInt(byte, 16)) ?? [];
}

function chunkBytes(bytes: number[], width: number) {
  const rows: number[][] = [];
  for (let offset = 0; offset < bytes.length; offset += width) {
    rows.push(bytes.slice(offset, offset + width));
  }
  return rows;
}

function formatOffset(offset: number) {
  return offset.toString(16).toUpperCase().padStart(4, "0");
}

function printableAscii(byte: number) {
  return byte >= 0x20 && byte <= 0x7e ? String.fromCharCode(byte) : ".";
}

function nextByteSelection(key: string, current: number, total: number) {
  if (total === 0) return null;
  switch (key) {
    case "ArrowLeft": return Math.max(0, current - 1);
    case "ArrowRight": return Math.min(total - 1, current + 1);
    case "ArrowUp": return Math.max(0, current - BYTES_PER_ROW);
    case "ArrowDown": return Math.min(total - 1, current + BYTES_PER_ROW);
    case "Home": return Math.floor(current / BYTES_PER_ROW) * BYTES_PER_ROW;
    case "End": return Math.min(
      total - 1,
      Math.floor(current / BYTES_PER_ROW) * BYTES_PER_ROW + BYTES_PER_ROW - 1,
    );
    default: return null;
  }
}
