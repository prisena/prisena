import type { RunRecord, RunState, RuntimeMetricsCapture } from "../types";

/**
 * A Session's Run Records (ADR-0180 decision 6): pure rules the reducer and
 * the editor page share, so the Runs menu, the run line and the reducer read
 * one Current Run.
 */

/** At most this many closed Runs stay in a Session's Runs menu. */
export const MAX_CLOSED_RUN_RECORDS = 100;

/** The metrics choice of a newly opened file (ADR-0180 decision 9). */
export const DEFAULT_RUNTIME_METRICS: RuntimeMetricsCapture = "collect";

/** Whether a Run is still queued or running. */
export function runStateIsPending(state: RunState): boolean {
  return state === "queued" || state === "running";
}

/** The Session's most recently accepted Run, whatever its state. */
export function currentRunRecord(records: readonly RunRecord[]): RunRecord | null {
  return records.at(-1) ?? null;
}

/**
 * Append a newly accepted Run. A record whose Tab is open always stays; of
 * the closed ones only the newest 100 do, and the oldest goes silently.
 */
export function appendRunRecord(records: readonly RunRecord[], record: RunRecord): readonly RunRecord[] {
  return capClosedRunRecords([...records, record]);
}

/** Replace one record, by Run id; the list is unchanged when none matches. */
export function updateRunRecord(
  records: readonly RunRecord[],
  runId: string,
  update: (record: RunRecord) => RunRecord,
): readonly RunRecord[] {
  const index = records.findIndex((record) => record.runId === runId);
  if (index < 0) return records;
  const next = update(records[index]);
  if (next === records[index]) return records;
  const updated = [...records];
  updated[index] = next;
  return updated;
}

/**
 * A Run Tab closed: its record stays, without a Tab, under the closed-record
 * bound. Records keep acceptance order (the last is the Current Run); the
 * bound drops the record whose Tab closed longest ago.
 */
export function closeRunRecord(records: readonly RunRecord[], tabId: string): readonly RunRecord[] {
  const index = records.findIndex((record) => record.tabId === tabId);
  if (index < 0) return records;
  const closedSequence = records.reduce((latest, record) => Math.max(latest, record.closedSequence ?? 0), 0) + 1;
  const closed = [...records];
  closed[index] = { ...records[index], tabId: null, closedSequence };
  return capClosedRunRecords(closed);
}

function capClosedRunRecords(records: readonly RunRecord[]): readonly RunRecord[] {
  const order = records
    .filter((record) => record.tabId === null)
    .map((record) => record.closedSequence ?? 0)
    .sort((left, right) => left - right);
  const excess = order.length - MAX_CLOSED_RUN_RECORDS;
  if (excess <= 0) return records;
  // Sequences are unique within a Session, so this drops exactly `excess`.
  const cutoff = order[excess - 1];
  return records.filter((record) => record.tabId !== null || (record.closedSequence ?? 0) > cutoff);
}

/**
 * Whether the draft and a Run's SQL differ in more than whitespace. Space
 * inside a quoted string or identifier is part of the statement and counts.
 */
export function sqlDiffersBeyondWhitespace(draft: string, sql: string): boolean {
  return statementWithoutSpacing(draft) !== statementWithoutSpacing(sql);
}

function statementWithoutSpacing(sql: string): string {
  let out = "";
  let quote: "'" | "\"" | null = null;
  for (const character of sql) {
    if (quote !== null) {
      out += character;
      if (character === quote) quote = null;
    } else if (character === "'" || character === "\"") {
      quote = character;
      out += character;
    } else if (!/\s/u.test(character)) {
      out += character;
    }
  }
  return out;
}
