import type { ReactNode } from "react";
import type { Formatters } from "../../format";
import { useI18n } from "../../i18n";
import type { DocumentLinkTarget, DocumentValue } from "../../types";
import type { EvidenceValue } from "../primitives/structureEvidence";

type Translate = ReturnType<typeof useI18n>["t"];

/** Follows one link value; absent when the Session cannot read. */
export type DocumentLinkOpener = (target: DocumentLinkTarget, label: string) => void;

/**
 * One Document value as the Account Grid's typed evidence. Numbers, byte
 * counts, durations and timestamps go through the i18n formatters; text,
 * paths and revisions are evidence and stay exactly as the plugin wrote them;
 * a link is its label, followed through `openLink` when the Session can read.
 */
export function documentEvidenceValue(
  value: DocumentValue,
  t: Translate,
  formats: Formatters,
  openLink?: DocumentLinkOpener,
): EvidenceValue {
  switch (value.kind) {
    case "text":
      return { kind: "text", value: value.value };
    case "number":
      return { kind: "count", value: value.value };
    case "bytes":
      return { kind: "bytes", value: value.value };
    case "duration":
      return { kind: "text", value: formats.duration(value.value) };
    case "timestamp":
      return { kind: "text", value: formats.sourceDateTime(value.value) };
    case "boolean":
      return { kind: "text", value: t(value.value ? "document.valueTrue" : "document.valueFalse") };
    case "path":
    case "revision":
      return { kind: "code", value: value.value };
    case "link":
      return {
        kind: "rendered",
        label: value.label,
        content: <DocumentLink label={value.label} target={value.target} openLink={openLink} />,
      };
    case "absent":
      return { kind: "missing", label: value.reason };
  }
}

/** One Document value as plain text, formatted the same way. */
export function documentValueText(value: DocumentValue, t: Translate, formats: Formatters): string {
  switch (value.kind) {
    case "number":
      return formats.number(value.value);
    case "bytes":
      return formats.bytes(value.value);
    case "duration":
      return formats.duration(value.value);
    case "timestamp":
      return formats.sourceDateTime(value.value);
    case "boolean":
      return t(value.value ? "document.valueTrue" : "document.valueFalse");
    case "link":
      return value.label;
    case "absent":
      return value.reason;
    case "text":
    case "path":
    case "revision":
      return value.value;
  }
}

/** The sortable reading of one value: its number, else its words. */
export function documentValueSortKey(value: DocumentValue): string | number | boolean | null {
  switch (value.kind) {
    case "number":
    case "bytes":
    case "duration":
    case "boolean":
      return value.value;
    case "link":
      return value.label;
    case "absent":
      return null;
    case "text":
    case "timestamp":
    case "path":
    case "revision":
      return value.value;
  }
}

/**
 * A link value. It names where it leads in its accessible name; while the
 * Session cannot read, it stays as its label rather than a control that
 * would do nothing.
 */
export function DocumentLink({ label, target, openLink }: {
  label: string;
  target: DocumentLinkTarget;
  openLink?: DocumentLinkOpener;
}) {
  const { t } = useI18n();
  if (!openLink) return <span className="document-link is-inert">{label}</span>;
  const destination = target.kind === "rows"
    ? t("document.linkRows", { label })
    : t("document.linkPage", { label: target.kind === "page" ? label : target.page.title });
  return (
    <button
      type="button"
      className={`document-link is-${target.kind}`}
      aria-label={destination}
      title={destination}
      onClick={() => openLink(target, label)}
    >
      {label}
    </button>
  );
}

/** One value in a table cell or tree row. */
export function DocumentValueView({ value, openLink }: {
  value: DocumentValue;
  openLink?: DocumentLinkOpener;
}): ReactNode {
  const { t, formats } = useI18n();
  if (value.kind === "link") return <DocumentLink label={value.label} target={value.target} openLink={openLink} />;
  const text = documentValueText(value, t, formats);
  if (value.kind === "absent") return <span className="document-cell is-absent" title={text}>{text}</span>;
  if (value.kind === "path" || value.kind === "revision") {
    return <code className="document-cell" title={text}>{text}</code>;
  }
  return <span className={`document-cell is-${value.kind}`} title={text}>{text}</span>;
}
