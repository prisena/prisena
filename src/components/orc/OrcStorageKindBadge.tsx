import type { CSSProperties } from "react";
import { useI18n, type MessageKey } from "../../i18n";
import type { OrcStorageEntryKind } from "../../types";
import {
  WorkbenchIcon,
  type WorkbenchIconName,
} from "../primitives/WorkbenchIcon";

const messageKeyByKind: Record<OrcStorageEntryKind, MessageKey> = {
  uncompressedExtent: "orc.uncompressedExtent",
  originalChunk: "orc.originalChunk",
  compressedChunk: "orc.compressedChunk",
};

/**
 * Framing is a closed format token, so the tone is declared per kind rather
 * than derived from "is it compressed" — a derived tone reads as a judgement
 * band (good/neutral) when the distinction is purely how ORC wrote the bytes.
 */
const toneByKind: Record<OrcStorageEntryKind, string> = {
  uncompressedExtent: "var(--type-other)",
  originalChunk: "var(--type-binary)",
  compressedChunk: "var(--semantic-data)",
};

const iconByKind: Record<OrcStorageEntryKind, WorkbenchIconName> = {
  uncompressedExtent: "range",
  originalChunk: "dataFile",
  compressedChunk: "move",
};

export function orcStorageKindLabel(
  kind: OrcStorageEntryKind,
  t: ReturnType<typeof useI18n>["t"],
): string {
  return t(messageKeyByKind[kind]);
}

/**
 * The same icon-and-text grammar the Stream kind uses, so the two format
 * tokens two columns apart in the physical-entries table read as the same
 * class of fact.
 */
export function OrcStorageKindBadge({ kind }: { kind: OrcStorageEntryKind }) {
  const { t } = useI18n();
  return (
    <span
      className="evidence-kind-badge"
      style={{ "--evidence-kind-tone": toneByKind[kind] } as CSSProperties}
      title={kind}
    >
      <WorkbenchIcon name={iconByKind[kind]} />
      <span>{orcStorageKindLabel(kind, t)}</span>
    </span>
  );
}
