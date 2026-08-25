import { useI18n } from "../../i18n";
import type { OrcStorageEntry, OrcStreamDetail } from "../../types";
import { evidenceColumns } from "../table/columns";
import { PagedEvidenceTable } from "../table/PagedEvidenceTable";
import {
  type ViewportHeight,
  type VirtualColumn,
} from "../table/VirtualTable";
import { OrcStorageKindBadge } from "./OrcStorageKindBadge";
import { OrcStreamKindBadge } from "./OrcStreamKindBadge";

/**
 * ORC's format-native Physical entries variant. It presents only exact
 * compression framing captured by Stream Introspect; Row Index and Bloom
 * postings remain separate native evidence and no Page-entry model is shared.
 */
export function OrcPhysicalEntriesView({
  detail,
  height,
  showMetadataColumns,
  onPageChange,
}: {
  detail: OrcStreamDetail;
  height: ViewportHeight;
  showMetadataColumns: boolean;
  onPageChange?(offset: number): void;
}) {
  const { formats, t } = useI18n();
  const page = detail.storageEntries;
  const measured = evidenceColumns(formats);
  const columns: VirtualColumn<OrcStorageEntry>[] = [
    ...(showMetadataColumns ? [
      { key: "stripe", label: t("orc.stripe"), width: 84, render: () => <code>#{detail.stream.stripeOrdinal}</code> },
      { key: "stream", label: t("orc.stream"), width: 88, render: () => <code>#{detail.stream.streamOrdinal}</code> },
      { key: "column", label: t("orc.column"), width: 88, render: () => <code>#{detail.stream.columnId}</code> },
      { key: "stream-kind", label: t("orc.kind"), width: 148, render: () => <OrcStreamKindBadge kind={detail.stream.kind} /> },
    ] satisfies VirtualColumn<OrcStorageEntry>[] : []),
    { key: "entry", label: t("orc.storageEntry"), width: 100, align: "end", sortValue: (entry) => entry.ordinal, render: (entry) => <code>#{entry.ordinal}</code> },
    { key: "framing", label: t("orc.storageKind"), width: 176, minWidth: 148, maxWidth: 260, sortValue: (entry) => entry.kind, render: (entry) => <OrcStorageKindBadge kind={entry.kind} /> },
    measured.bytes({ key: "relative", label: t("orc.streamRelativeOffset"), width: 142, value: (entry) => entry.streamRelativeOffset }),
    measured.bytes({ key: "file", label: t("orc.fileOffset"), width: 130, value: (entry) => entry.fileOffset }),
    measured.bytes({ key: "header", label: t("orc.headerBytes"), width: 118, value: (entry) => entry.headerBytes }),
    measured.bytes({ key: "payload", label: t("orc.payloadBytes"), width: 124, value: (entry) => entry.payloadBytes }),
    measured.bytes({ key: "stored", label: t("orc.storedBytes"), width: 120, value: (entry) => entry.storedBytes }),
    measured.bytes({ key: "decoded", label: t("orc.decodedBytes"), width: 130, value: (entry) => entry.decodedBytes }),
  ];
  return (
    <PagedEvidenceTable
      title={t("orc.storageEntriesTitle")}
      ariaLabel={t("orc.storageEntriesAria")}
      page={page}
      columns={columns}
      rowKey={(entry) => entry.ordinal}
      emptyLabel={t("orc.storageEntriesEmpty")}
      previousLabel={t("orc.previousStoragePage")}
      nextLabel={t("orc.nextStoragePage")}
      onPageChange={onPageChange}
      height={height}
      formatRange={(window) => t("orc.storageEntriesSubtitle", {
        first: formats.number(window.first),
        last: formats.number(window.last),
        total: formats.number(page.total),
      })}
    />
  );
}
