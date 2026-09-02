import type { Formatters } from "../../format";
import { AccountAction } from "../primitives/AccountAction";
import { DrillLink } from "../primitives/DrillLink";
import { EvidenceValueView } from "../primitives/StructureLedger";
import type {
  EvidenceRank,
  EvidenceRow,
  EvidenceValue,
} from "../primitives/structureEvidence";
import { evidenceColumns } from "./columns";
import type { VirtualColumn } from "./VirtualTable";

/**
 * One retained account's rows, as columns derived from the readings themselves.
 *
 * Every row on an account page is the same kind of item, so a reading's term
 * names a column rather than a label repeated in every cell. That is the whole
 * reason such a page can be a table: a single "Value" cell held a count, a byte
 * size and an opaque reference side by side with one weight, and nothing
 * downstream could align, sort, or right-edge them again.
 *
 * Extracted from Paimon once Iceberg needed the same derivation (ADR-0082
 * admits a shared presentation mechanic after two formats prove the seam). The
 * mechanic is shared; the nouns are not. Column headings and action names
 * arrive already translated in `copy`, because "Manifest occurrence" and "File
 * identity" are each one format's evidence and a shared module that named them
 * would be naming that format's domain for every other.
 */

export interface AccountRow {
  key: string;
  /** What the row is evidence of, in words: its heading and its drill's name. */
  evidence: string;
  /**
   * Every reading the row reports, each carrying its own kind. A single joined
   * string put a record count, a byte size and an opaque reference in one cell
   * with one weight, and no presentation downstream could tell them apart
   * again.
   */
  readings: readonly EvidenceRow[];
  /**
   * Who produced the reading, spelled exactly as the account recorded it.
   *
   * Optional because not every format records provenance per item. One that
   * does not would otherwise get a column repeating a single constant on every
   * row, which states nothing and costs the width a reading needs.
   */
  provenance?: EvidenceValue;
  rawReference?: string;
  onActivate?(): void;
  actions?: readonly AccountRowAction[];
}

export interface AccountRowAction {
  key: string;
  label: string;
  onInvoke(): void;
}

/** Every word the ledger's own frame states, translated by its format. */
export interface AccountLedgerCopy {
  evidence: string;
  provenance: string;
  actions: string;
  /** The accessible name of a row's drill, given what the row is evidence of. */
  openEvidence(evidence: string): string;
  /** What stands in for a reading a row did not report at all. */
  notReported: string;
  /** The raw-value control, when rows carry retained references. */
  rawValue?: {
    label: string;
    title(evidence: string): string;
  };
}

interface AccountReadingColumn {
  term: string;
  rank: EvidenceRank;
  /**
   * The one kind every reported reading of this term carries, or null when the
   * page's readings disagree about it.
   */
  kind: EvidenceValue["kind"] | null;
  /**
   * What this page calls an item that reported no such reading at all, or null
   * when the page has more than one word for it: one shared stand-in cannot
   * speak for two different silences.
   */
  absent: string | null;
}

const READING_RANK_ORDER: Record<EvidenceRank, number> = {
  lead: 0,
  support: 1,
  trace: 2,
};

export function accountReadingColumns(
  rows: readonly AccountRow[],
): AccountReadingColumn[] {
  const order: string[] = [];
  const ranks = new Map<string, EvidenceRank>();
  // Gathered rather than collapsed: what a term's readings look like as a whole
  // is only known once every row has been seen, and the first row is not
  // entitled to decide it for the rest.
  const kinds = new Map<string, Set<EvidenceValue["kind"]>>();
  const absences = new Map<string, Set<string>>();
  for (const row of rows) {
    for (const reading of row.readings) {
      if (!ranks.has(reading.term)) {
        order.push(reading.term);
        ranks.set(reading.term, reading.rank ?? "support");
        kinds.set(reading.term, new Set());
        absences.set(reading.term, new Set());
      }
      if (reading.value.kind === "missing") {
        absences.get(reading.term)!.add(reading.value.label);
      } else {
        kinds.get(reading.term)!.add(reading.value.kind);
      }
    }
  }
  const only = <T,>(values: Set<T>): T | null => (
    values.size === 1 ? [...values][0]! : null
  );
  // Rank says what a reader reaches for first, which in a table is column
  // order; without it the headline reading would sit wherever the row happened
  // to declare it.
  return order
    .map((term): AccountReadingColumn => ({
      term,
      rank: ranks.get(term)!,
      kind: only(kinds.get(term)!),
      absent: only(absences.get(term)!),
    }))
    .sort((left, right) => (
      READING_RANK_ORDER[left.rank] - READING_RANK_ORDER[right.rank]
    ));
}

export function readingOf(row: AccountRow, term: string): EvidenceValue | null {
  return row.readings.find((reading) => reading.term === term)?.value ?? null;
}

function readingGeometry(kind: AccountReadingColumn["kind"]) {
  if (kind === "count") return { width: 132, minWidth: 96, maxWidth: 220 } as const;
  if (kind === "bytes") return { width: 140, minWidth: 104, maxWidth: 240 } as const;
  if (kind === "code") {
    return { width: 250, minWidth: 150, maxWidth: 520, grow: 1 } as const;
  }
  if (kind === "chips") return { width: 120, minWidth: 90, maxWidth: 200 } as const;
  return { width: 190, minWidth: 130, maxWidth: 340 } as const;
}

export function sortableReading(value: EvidenceValue): string | number {
  switch (value.kind) {
    case "count":
    case "bytes":
    case "coverage":
      return value.value;
    case "text":
    case "code":
      return value.value;
    case "chips":
      return value.values.join(" ");
    case "status":
    case "rendered":
    case "missing":
      return value.label;
  }
}

/**
 * The account records magnitudes as decimal strings because the source declares
 * them as 64-bit integers. One that cannot cross into a JavaScript number keeps
 * its exact digits instead of being formatted into a rounded lie.
 */
export function numericReading(
  raw: string | null,
  kind: "count" | "bytes",
  absent: string,
): EvidenceValue {
  if (raw === null) return { kind: "missing", label: absent };
  const parsed = Number(raw);
  return Number.isSafeInteger(parsed)
    ? { kind, value: parsed }
    : { kind: "code", value: raw };
}

export function accountLedgerColumns(
  rows: readonly AccountRow[],
  {
    copy,
    formats,
    disabled,
    activeRawReference = null,
    onOpenRawValue,
  }: {
    copy: AccountLedgerCopy;
    formats: Formatters;
    disabled: boolean;
    activeRawReference?: string | null;
    onOpenRawValue?(reference: string): void;
  },
): VirtualColumn<AccountRow>[] {
  const measured = evidenceColumns(formats);
  const readingColumns = accountReadingColumns(rows).map((reading): VirtualColumn<AccountRow> => {
    const geometry = readingGeometry(reading.kind);
    const absent = reading.absent === null
      ? undefined
      : <EvidenceValueView value={{ kind: "missing", label: reading.absent }} />;
    if (reading.kind === "count" || reading.kind === "bytes") {
      const kind = reading.kind;
      const spec = {
        key: `reading:${reading.term}`,
        label: reading.term,
        ...geometry,
        // Safe only because this branch is reached when the term's reported
        // readings all share `kind`: the sole thing a non-matching value could
        // become here is `undefined`, and `undefined` is spelled with another
        // row's absent label.
        value: (row: AccountRow) => {
          const value = readingOf(row, reading.term);
          return value?.kind === kind ? value.value : undefined;
        },
        absent,
      };
      return kind === "count" ? measured.number(spec) : measured.bytes(spec);
    }
    return {
      key: `reading:${reading.term}`,
      label: reading.term,
      ...geometry,
      sortValue: (row) => {
        const value = readingOf(row, reading.term);
        return value === null ? null : sortableReading(value);
      },
      render: (row) => (
        <EvidenceValueView
          value={readingOf(row, reading.term) ?? {
            kind: "missing",
            label: reading.absent ?? copy.notReported,
          }}
        />
      ),
    };
  });

  const rawValue = copy.rawValue;
  const hasActions = rows.some((row) => (
    (row.actions && row.actions.length > 0) || (rawValue && row.rawReference)
  ));
  const hasProvenance = rows.some((row) => row.provenance !== undefined);

  return [
    {
      key: "evidence",
      label: copy.evidence,
      width: 300,
      minWidth: 200,
      maxWidth: 560,
      grow: 2,
      sortValue: (row) => row.evidence,
      render: (row) => row.onActivate
        ? (
          <DrillLink
            disabled={disabled}
            aria-label={copy.openEvidence(row.evidence)}
            onClick={row.onActivate}
          >
            <span title={row.evidence}>{row.evidence}</span>
          </DrillLink>
        )
        : <span title={row.evidence}>{row.evidence}</span>,
    },
    ...readingColumns,
    ...(hasProvenance
      ? [{
          key: "provenance",
          label: copy.provenance,
          width: 170,
          minWidth: 120,
          maxWidth: 300,
          tone: "metadata",
          sortValue: (row: AccountRow) => (
            row.provenance ? sortableReading(row.provenance) : null
          ),
          render: (row: AccountRow) => (
            row.provenance
              ? <EvidenceValueView value={row.provenance} />
              : <EvidenceValueView value={{ kind: "missing", label: copy.notReported }} />
          ),
        } satisfies VirtualColumn<AccountRow>]
      : []),
    // A page whose rows offer nothing to invoke states no actions column at
    // all: an empty column is a control the reader keeps looking for.
    ...(hasActions
      ? [{
          key: "actions",
          label: copy.actions,
          width: 210,
          minWidth: 150,
          maxWidth: 340,
          render: (row: AccountRow) => {
            const reference = row.rawReference;
            return (
              <span className="tag-row">
                {row.actions?.map((action) => (
                  <AccountAction
                    key={action.key}
                    kind="reveal"
                    label={action.label}
                    disabled={disabled}
                    onInvoke={action.onInvoke}
                  />
                ))}
                {rawValue && reference && onOpenRawValue && (
                  <AccountAction
                    kind="reveal"
                    label={rawValue.label}
                    title={rawValue.title(row.evidence)}
                    disabled={disabled}
                    pressed={activeRawReference === reference}
                    onInvoke={() => onOpenRawValue(reference)}
                  />
                )}
              </span>
            );
          },
        } satisfies VirtualColumn<AccountRow>]
      : []),
  ];
}
