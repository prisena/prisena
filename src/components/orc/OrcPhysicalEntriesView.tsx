import { useI18n } from "../../i18n";
import { pageWindow } from "../../shared/paging";
import type { OrcStorageEntry, OrcStreamDetail } from "../../types";
import { Panel } from "../primitives/Panel";
import { Tag } from "../primitives/Tag";
import { evidenceColumns } from "../table/columns";
import {
  VirtualTable,
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";

/**
 * ORC's format-native Physical entries variant. It presents only exact
 * compression framing captured by Stream Introspect; Row Index and Bloom
 * postings remain separate native evidence and no Page-entry model is shared.
 */
export function OrcPhysicalEntriesView({
  detail,
  height,
  showMetadataColumns,
}: {
  detail: OrcStreamDetail;
  height: ViewportHeight;
  showMetadataColumns: boolean;
}) {
  const { formats, t } = useI18n();
  const page = detail.storageEntries;
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcStorageEntry>[] = [
    ...(showMetadataColumns ? [
      { key: "stripe", label: t("orc.stripe"), width: 84, render: () => <code>#{detail.stream.stripeOrdinal}</code> },
      { key: "stream", label: t("orc.stream"), width: 88, render: () => <code>#{detail.stream.streamOrdinal}</code> },
      { key: "column", label: t("orc.column"), width: 88, render: () => <code>#{detail.stream.columnId}</code> },
      { key: "stream-kind", label: t("orc.kind"), width: 148, render: () => <Tag tone="neutral">{detail.stream.kind}</Tag> },
    ] satisfies VirtualColumn<OrcStorageEntry>[] : []),
    { key: "entry", label: t("orc.storageEntry"), width: 100, align: "end", sortValue: (entry) => entry.ordinal, render: (entry) => <code>#{entry.ordinal}</code> },
    { key: "framing", label: t("orc.storageKind"), width: 176, minWidth: 148, maxWidth: 260, sortValue: (entry) => entry.kind, render: (entry) => <Tag tone={entry.kind === "compressedChunk" ? "accent" : "neutral"}>{t(storageKindKey(entry.kind))}</Tag> },
    measured.bytes({ key: "relative", label: t("orc.streamRelativeOffset"), width: 142, value: (entry) => entry.streamRelativeOffset }),
    measured.bytes({ key: "file", label: t("orc.fileOffset"), width: 130, value: (entry) => entry.fileOffset }),
    measured.bytes({ key: "header", label: t("orc.headerBytes"), width: 118, value: (entry) => entry.headerBytes }),
    measured.bytes({ key: "payload", label: t("orc.payloadBytes"), width: 124, value: (entry) => entry.payloadBytes }),
    measured.bytes({ key: "stored", label: t("orc.storedBytes"), width: 120, value: (entry) => entry.storedBytes }),
    measured.bytes({ key: "decoded", label: t("orc.decodedBytes"), width: 130, value: (entry) => entry.decodedBytes }),
  ];
  const window = pageWindow({
    offset: page.offset,
    limit: page.limit,
    total: page.total,
    itemCount: page.items.length,
  });
  return (
    <Panel
      title={t("orc.storageEntriesTitle")}
      subtitle={t("orc.storageEntriesSubtitle", {
        first: formats.number(window.first),
        last: formats.number(window.last),
        total: formats.number(page.total),
      })}
      flush
      surface="metadata"
      className="adaptive-data-panel"
    >
      <VirtualTable
        ariaLabel={t("orc.storageEntriesAria")}
        columns={columns}
        rows={page.items}
        rowKey={(entry) => entry.ordinal}
        emptyLabel={t("orc.storageEntriesEmpty")}
        height={height}
      />
    </Panel>
  );
}

function storageKindKey(kind: OrcStorageEntry["kind"]):
  | "orc.uncompressedExtent"
  | "orc.originalChunk"
  | "orc.compressedChunk" {
  if (kind === "uncompressedExtent") return "orc.uncompressedExtent";
  if (kind === "originalChunk") return "orc.originalChunk";
  return "orc.compressedChunk";
}
