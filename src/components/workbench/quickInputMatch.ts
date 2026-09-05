/**
 * Where a Quick Access query lands inside one piece of row text.
 *
 * The pickers already decide *which* rows survive a query — this decides only
 * which characters to draw bold, so the reader can see why a row is there. It
 * deliberately mirrors the filter's own rule (one case-insensitive substring
 * of the trimmed query) rather than introducing a second, cleverer notion of
 * a match that could disagree with what the list actually contains.
 *
 * The range indexes the original string, not the lower-cased copy, so a caller
 * can slice `text` with it directly. Locale-aware lower-casing can change a
 * string's length, so the search runs over both strings lower-cased and the
 * result is only trusted when the two lengths agree; otherwise there is no
 * highlight rather than a range that would cut a character in half.
 */
export function matchRange(text: string, query: string): [number, number] | null {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return null;
  const haystack = text.toLocaleLowerCase();
  if (haystack.length !== text.length) return null;
  const start = haystack.indexOf(needle);
  if (start === -1) return null;
  return [start, start + needle.length];
}
