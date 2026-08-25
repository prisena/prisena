/**
 * Byte-sample encoding shared by every format that retains one.
 *
 * Backends hand back a bounded sample as base64; `ByteSampleView` reads hex.
 * The conversion sits here rather than beside that view because the view lives
 * under a format's folder, and a format should not have to depend on another
 * format's page semantics to spell its own bytes.
 *
 * An undecodable payload yields "" rather than throwing: a sample is evidence
 * the reader was offered, not evidence the route depends on, so a malformed one
 * should show as an empty sample and leave the rest of the route standing.
 */
export function base64ToHex(value: string): string {
  try {
    return Array.from(atob(value), (character) => (
      character.charCodeAt(0).toString(16).padStart(2, "0")
    )).join("");
  } catch {
    return "";
  }
}
