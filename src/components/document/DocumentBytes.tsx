import { Fragment, useRef, useState, type KeyboardEvent } from "react";
import { useI18n } from "../../i18n";
import type { DocumentBlock, DocumentByteSegment } from "../../types";
import { EvidenceValueView } from "../primitives/StructureLedger";
import type { EvidenceValue } from "../primitives/structureEvidence";
import { WorkbenchIcon } from "../primitives/WorkbenchIcon";
import { documentDetailText, DocumentValueView, type DocumentLinkOpener } from "./documentValues";

type BytesBlock = Extract<DocumentBlock, { type: "bytes" }>;
type KeyValuesBlock = Extract<DocumentBlock, { type: "keyValues" }>;

const BYTES_PER_ROW = 16;

/** The sample's bytes; the schema proved its hexadecimal. */
function sampleBytes(hex: string): number[] {
  const bytes: number[] = [];
  for (let index = 0; index + 1 < hex.length; index += 2) {
    bytes.push(Number.parseInt(hex.slice(index, index + 2), 16));
  }
  return bytes;
}

function formatOffset(offset: number): string {
  return offset.toString(16).toUpperCase().padStart(4, "0");
}

function byteHex(value: number): string {
  return value.toString(16).padStart(2, "0").toUpperCase();
}

function printableAscii(byte: number): string {
  return byte >= 0x20 && byte <= 0x7e ? String.fromCharCode(byte) : ".";
}

/** The named range a byte of the sample falls in, if any. */
function segmentAt(segments: readonly DocumentByteSegment[], index: number): DocumentByteSegment | undefined {
  return segments.find((segment) => index >= segment.offset && index < segment.offset + segment.length);
}

/** Where an arrow key or Home/End moves the selection, within one sample. */
function nextByteSelection(key: string, current: number, total: number): number | null {
  if (total === 0) return null;
  switch (key) {
    case "ArrowLeft": return Math.max(0, current - 1);
    case "ArrowRight": return Math.min(total - 1, current + 1);
    case "ArrowUp": return Math.max(0, current - BYTES_PER_ROW);
    case "ArrowDown": return Math.min(total - 1, current + BYTES_PER_ROW);
    case "Home": return Math.floor(current / BYTES_PER_ROW) * BYTES_PER_ROW;
    case "End": return Math.min(total - 1, Math.floor(current / BYTES_PER_ROW) * BYTES_PER_ROW + BYTES_PER_ROW - 1);
    default: return null;
  }
}

/**
 * One `bytes` block: a bounded sample of stored bytes as the source holds
 * them. Rows of sixteen, each under its sample-relative offset, in
 * hexadecimal and printable ASCII; every byte in a named range is drawn in
 * the range's tone, and the legend names the ranges in the order they
 * start. One byte is selected at a time (arrow keys move it) and read in
 * each base below the rows. It performs no read: the Worker retained the
 * sample, and every offset is relative to its first byte.
 */
export function DocumentBytes({ block, label }: { block: BytesBlock; label: string }) {
  const { t } = useI18n();
  const bytes = sampleBytes(block.hex);
  const segments = block.segments ?? [];
  const [selectedByte, setSelectedByte] = useState(0);
  const byteRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const selectedIndex = bytes.length === 0 ? -1 : Math.min(selectedByte, bytes.length - 1);
  const rows: number[][] = [];
  for (let offset = 0; offset < bytes.length; offset += BYTES_PER_ROW) {
    rows.push(bytes.slice(offset, offset + BYTES_PER_ROW));
  }
  // A range the legend names once, however many runs of it the sample holds.
  const legend = segments.filter((segment, index) => segments.findIndex((other) => (
    other.label === segment.label && other.tone === segment.tone
  )) === index);

  const selectAndFocus = (index: number) => {
    const bounded = Math.max(0, Math.min(bytes.length - 1, index));
    setSelectedByte(bounded);
    byteRefs.current[bounded]?.focus();
  };
  const onByteKeyDown = (event: KeyboardEvent<HTMLButtonElement>, index: number) => {
    const next = nextByteSelection(event.key, index, bytes.length);
    if (next === null) return;
    event.preventDefault();
    selectAndFocus(next);
  };

  const selected = selectedIndex < 0 ? null : bytes[selectedIndex]!;
  const selectedRange = selectedIndex < 0 ? undefined : segmentAt(segments, selectedIndex);
  const readings: Array<{ term: string; value: EvidenceValue }> = selected === null ? [] : [
    { term: t("document.bytesOffset"), value: { kind: "code", value: `+${formatOffset(selectedIndex)}` } },
    { term: t("document.bytesHex"), value: { kind: "code", value: `0x${byteHex(selected)}` } },
    { term: t("document.bytesDecimal"), value: { kind: "count", value: selected } },
    { term: t("document.bytesBinary"), value: { kind: "code", value: selected.toString(2).padStart(8, "0") } },
    ...(selectedRange === undefined ? [] : [{ term: t("document.bytesRange"), value: { kind: "text" as const, value: selectedRange.label } }]),
  ];

  return (
    <section className="document-bytes" aria-label={label}>
      {(legend.length > 0 || block.note !== undefined) && (
        <div className="document-bytes__legend">
          {legend.map((segment) => (
            <span key={`${segment.tone}:${segment.label}`} className={`document-bytes__swatch is-${segment.tone}`}>
              <i aria-hidden="true" />
              {segment.label}
            </span>
          ))}
          {block.note !== undefined && <p className="document-bytes__note">{block.note}</p>}
        </div>
      )}
      {bytes.length === 0
        ? <div className="document-bytes__empty" role="status">{t("document.bytesEmpty")}</div>
        : (
            <div className="document-bytes__scroll">
              <table className="document-bytes__table">
                <thead>
                  <tr>
                    <th scope="col">{t("document.bytesOffset")}</th>
                    <th scope="col">{t("document.bytesHex")}</th>
                    <th scope="col">{t("document.bytesAscii")}</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row, rowIndex) => {
                    const rowOffset = rowIndex * BYTES_PER_ROW;
                    return (
                      <tr key={rowOffset}>
                        <th scope="row"><code>+{formatOffset(rowOffset)}</code></th>
                        <td>
                          <div className="document-bytes__hex-row">
                            {row.map((byte, column) => {
                              const index = rowOffset + column;
                              const range = segmentAt(segments, index);
                              return (
                                <button
                                  key={index}
                                  ref={(node) => { byteRefs.current[index] = node; }}
                                  type="button"
                                  className={range === undefined ? undefined : `is-${range.tone}`}
                                  title={range?.label}
                                  aria-label={t("document.bytesSelect", {
                                    offset: `+${formatOffset(index)}`,
                                    value: byteHex(byte),
                                  })}
                                  aria-pressed={selectedIndex === index}
                                  tabIndex={selectedIndex === index ? 0 : -1}
                                  onClick={() => setSelectedByte(index)}
                                  onKeyDown={(event) => onByteKeyDown(event, index)}
                                >
                                  {byteHex(byte)}
                                </button>
                              );
                            })}
                          </div>
                        </td>
                        <td>
                          <code className="document-bytes__ascii">
                            {row.map((byte, column) => {
                              const range = segmentAt(segments, rowOffset + column);
                              return (
                                <span key={column} className={range === undefined ? undefined : `is-${range.tone}`}
                                  data-selected={selectedIndex === rowOffset + column ? "true" : undefined}>
                                  {printableAscii(byte)}
                                </span>
                              );
                            })}
                          </code>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
      {selected !== null && (
        <footer className="document-bytes__selection" aria-live="polite">
          <strong>{t("document.bytesSelected")}</strong>
          <dl>
            {readings.map((reading) => (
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
 * A `keyValues` block in the `flow` layout: the stages of one path, in order,
 * each its label as a caption over its value, an arrow into the next. What a
 * stage does (its detail) is a line under the path, so the path itself stays
 * one reading of names and values.
 */
export function DocumentFlow({ block, label, openLink }: {
  block: KeyValuesBlock;
  label: string;
  openLink?: DocumentLinkOpener;
}) {
  const { formats } = useI18n();
  const details = block.rows
    .map((row) => ({ label: row.label, detail: documentDetailText(row, formats) }))
    .filter((row): row is { label: string; detail: string } => row.detail !== undefined);
  return (
    <div className="document-flow">
      <ol className="document-flow__stages" aria-label={label}>
        {block.rows.map((row, index) => (
          <Fragment key={`${index}:${row.label}`}>
            {index > 0 && (
              <li className="document-flow__joint" aria-hidden="true"><WorkbenchIcon name="flow" /></li>
            )}
            <li className="document-flow__stage" data-stage={index === block.rows.length - 1 ? "last" : undefined}>
              <small>{row.label}</small>
              <DocumentValueView value={row.value} openLink={openLink} />
            </li>
          </Fragment>
        ))}
      </ol>
      {details.length > 0 && (
        <ul className="document-flow__notes">
          {details.map((row) => (
            <li key={row.label}><strong>{row.label}</strong> {row.detail}</li>
          ))}
        </ul>
      )}
    </div>
  );
}
