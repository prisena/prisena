import type { PaimonAccountPage, PaimonDataFileIdentityItem, QuickLookAccount, QuickLookCell, QuickLookHead } from "../../types";

/** A level account is complete independently of its bounded file window. */
export interface PaimonLsmLevel {
  head: QuickLookHead;
  level: number | null;
  cell: QuickLookCell | undefined;
  files: PaimonDataFileIdentityItem[];
}

export function paimonBucketFileWindow(account: QuickLookAccount, page: PaimonAccountPage | null) {
  return account.subject.kind === "paimonBucket"
    && page?.kind === "dataFileIdentities"
    && page.parent?.kind === "bucketCoordinate"
    && page.parent.bucketCoordinateReference === account.subject.bucketCoordinateReference
    && page.status === "available"
    ? page
    : null;
}

export function paimonLsmLevels(account: QuickLookAccount, page: PaimonAccountPage | null): PaimonLsmLevel[] {
  const window = paimonBucketFileWindow(account, page);
  const reference = account.subject.kind === "paimonBucket" ? account.subject.bucketCoordinateReference : null;
  const filesByLevel = new Map<number, PaimonDataFileIdentityItem[]>();
  for (const file of window?.items ?? []) {
    if (file.membership !== "active" || file.bucketCoordinateReference !== reference) continue;
    const files = filesByLevel.get(file.level) ?? [];
    files.push(file);
    filesByLevel.set(file.level, files);
  }
  const cells = new Map(account.cells.filter((cell) => cell.row === 0).map((cell) => [cell.column, cell]));
  return account.columns.map((head, column) => {
    const match = head.folded === null ? /^level:(-?\d+)$/.exec(head.key) : null;
    const level = match ? Number(match[1]) : null;
    return { head, level, cell: cells.get(column), files: level === null ? [] : filesByLevel.get(level) ?? [] };
  });
}

/** The model never reconstructs file authority or primary-key intervals. */
export function paimonFileBytes(file: PaimonDataFileIdentityItem): number | null {
  if (file.fileBytes === null) return null;
  const bytes = Number(file.fileBytes);
  return Number.isFinite(bytes) && bytes >= 0 ? bytes : null;
}
