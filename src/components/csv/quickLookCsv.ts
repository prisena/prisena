/**
 * CSV's Quick Look adapter (ADR-0087).
 *
 * One function, and it is here rather than written twice as a literal for the
 * same reason the other formats' adapters exist: the Session I/O module asks
 * for a subject when a Route changes and the page looks the same subject up,
 * and two copies of even a constant mapping can drift into a page reading a key
 * nobody requested — which looks exactly like a picture that never loads.
 *
 * There is nothing else in it. CSV mints no identity, so it names no Outline
 * node and opens no address: the account it asks for is `notApplicable`, and a
 * card with no body is the whole of what CSV's picture has to say. The reason
 * travels in the account rather than being written here, because it is the
 * projection's claim about the format and not the adapter's.
 */
import type { CsvFileRoute, QuickLookSubject } from "../../types";

/**
 * Which node of the retained CSV arena a page draws a picture for.
 *
 * Always the target, on both of CSV's pages, because both are readings of the
 * same whole: `csv-standard-v1` declares rows and columns and no physical layer
 * beneath them, so there is no second node to address and the target's own
 * account is the one that says so.
 */
export function csvQuickLookSubject(_route: CsvFileRoute): QuickLookSubject {
  return { kind: "target" };
}
