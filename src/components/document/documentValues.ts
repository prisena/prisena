import type { Formatters } from "../../format";
import type { useI18n } from "../../i18n";
import type { DocumentValue } from "../../types";
import type { EvidenceValue } from "../primitives/structureEvidence";

type Translate = ReturnType<typeof useI18n>["t"];

/**
 * One Document value as the Account Grid's typed evidence. Numbers, byte
 * counts, durations and timestamps go through the i18n formatters; text,
 * paths and revisions are evidence and stay exactly as the plugin wrote them.
 */
export function documentEvidenceValue(value: DocumentValue, t: Translate, formats: Formatters): EvidenceValue {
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
    case "absent":
      return { kind: "missing", label: value.reason };
  }
}

/** One Document value as table cell text, formatted the same way. */
export function documentValueText(value: DocumentValue, t: Translate, formats: Formatters): string {
  const evidence = documentEvidenceValue(value, t, formats);
  switch (evidence.kind) {
    case "count":
      return formats.number(evidence.value);
    case "bytes":
      return formats.bytes(evidence.value);
    case "missing":
      return evidence.label;
    case "text":
    case "code":
      return evidence.value;
    default:
      return "";
  }
}

/** The sortable reading of one value: its number, else its words. */
export function documentValueSortKey(value: DocumentValue): string | number | boolean | null {
  switch (value.kind) {
    case "number":
    case "bytes":
    case "duration":
      return value.value;
    case "boolean":
      return value.value;
    case "absent":
      return null;
    default:
      return value.value;
  }
}
