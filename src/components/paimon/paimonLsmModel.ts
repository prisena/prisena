import type {
  PaimonAccountPage,
  PaimonDataFileIdentityItem,
  QuickLookAccount,
  QuickLookCell,
  QuickLookHead,
  QuickLookIdentity,
} from "../../types";

type PaimonDataFileIdentity = Extract<QuickLookIdentity, { kind: "paimonDataFile" }>;

const PAIMON_LEVEL_KEY = /^level:(0|-?[1-9]\d*)$/;
const I32_MIN = -2_147_483_648;
const I32_MAX = 2_147_483_647;

/** A level account is complete independently of its bounded file window. */
export interface PaimonLsmLevel {
  head: QuickLookHead;
  level: number | null;
  cell: QuickLookCell | undefined;
  files: PaimonDataFileIdentityItem[];
}

/**
 * The exact level classified by one retained bucket-account column.
 *
 * Quick Look's format-neutral head DTO does not carry a Paimon-only `level`
 * field. The native projection does, however, mint this one canonical key from
 * its typed `i32`. Keep that unavoidable boundary here and reject every other
 * spelling: a UI regex that merely returned `null` made a changed or damaged
 * contract look like a bucket with no files.
 */
export function paimonLsmLevel(head: QuickLookHead): number | null {
  if (head.folded !== null) return null;
  const match = PAIMON_LEVEL_KEY.exec(head.key);
  if (match === null) {
    throw new Error(`Paimon LSM exact level head has invalid key: ${head.key}`);
  }
  const level = Number(match[1]);
  if (!Number.isSafeInteger(level) || level < I32_MIN || level > I32_MAX) {
    throw new Error(`Paimon LSM level is outside the retained i32 contract: ${head.key}`);
  }
  return level;
}

/** The typed identity a retained file card opens and shares with Outline. */
export function paimonLsmFileIdentity(
  file: PaimonDataFileIdentityItem,
): PaimonDataFileIdentity {
  return {
    kind: "paimonDataFile",
    dataFileIdentityReference: file.dataFileIdentityReference,
    fileName: file.fileName,
  };
}

/**
 * One file card's Quick Look hover key.
 *
 * A level cell has no identity when it contains several files, so its cell key
 * cannot identify any of their cards. Keying the typed file identity directly
 * keeps every retained file independently linkable in that common case.
 */
export function paimonLsmFileNodeKey(identity: PaimonDataFileIdentity): string {
  return `paimon-data-file:${identity.dataFileIdentityReference}`;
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
  if (account.subject.kind !== "paimonBucket") {
    throw new Error("Paimon LSM requires a retained bucket Quick Look account");
  }
  const window = paimonBucketFileWindow(account, page);
  const reference = account.subject.bucketCoordinateReference;
  const filesByLevel = new Map<number, PaimonDataFileIdentityItem[]>();
  for (const file of window?.items ?? []) {
    if (file.membership !== "active" || file.bucketCoordinateReference !== reference) continue;
    const files = filesByLevel.get(file.level) ?? [];
    files.push(file);
    filesByLevel.set(file.level, files);
  }
  const cells = new Map(account.cells.filter((cell) => cell.row === 0).map((cell) => [cell.column, cell]));
  const exactLevels = new Set<number>();
  const levels = account.columns.map((head, column) => {
    const level = paimonLsmLevel(head);
    if (level !== null && exactLevels.has(level)) {
      throw new Error(`Paimon LSM account repeats exact level L${level}`);
    }
    if (level !== null) exactLevels.add(level);
    return {
      head,
      level,
      cell: cells.get(column),
      files: level === null ? [] : filesByLevel.get(level) ?? [],
    };
  });
  if (account.detail === "all") {
    for (const level of filesByLevel.keys()) {
      if (!exactLevels.has(level)) {
        throw new Error(`Paimon LSM file window names unaccounted level L${level}`);
      }
    }
  }
  return levels;
}

/** The model never reconstructs file authority or primary-key intervals. */
export function paimonFileBytes(file: PaimonDataFileIdentityItem): number | null {
  if (file.fileBytes === null) return null;
  const bytes = Number(file.fileBytes);
  return Number.isFinite(bytes) && bytes >= 0 ? bytes : null;
}

/**
 * Where a level's files are, when the window on screen holds none of them.
 *
 * Only answerable when the window's items are level-monotonic: a page whose
 * levels rise as its items do puts every file of a lower level before it and
 * every file of a higher level after it, so "earlier" and "later" are facts
 * about the sequence rather than guesses about it. A window in any other order
 * says nothing, and the caller states the generic sentence instead — as does a
 * window at the sequence's own end, where there is no earlier or later page to
 * send a reader to.
 *
 * It lived beside the matrix's arithmetic until that arithmetic became the
 * shared picture's (Phase 13). This reading never was shared: it is about a
 * bucket's own file window, which is the one collection a picture pages.
 */
export type PaimonLevelDirection = "earlier" | "later" | null;

export function paimonLevelWindowDirection(
  items: readonly { level: number }[],
  level: number,
  window: { offset: number; total: number },
): PaimonLevelDirection {
  if (items.length === 0) return null;
  for (let index = 1; index < items.length; index += 1) {
    if (items[index].level < items[index - 1].level) return null;
  }
  const first = items[0].level;
  const last = items[items.length - 1].level;
  if (level < first) return window.offset > 0 ? "earlier" : null;
  if (level > last) {
    return window.offset + items.length < window.total ? "later" : null;
  }
  return null;
}
