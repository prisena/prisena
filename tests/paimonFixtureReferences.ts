import type { PaimonOpaqueReference } from "../src/types";

/**
 * A branded Paimon reference for a fixture.
 *
 * `src/api/paimonDecode.ts` is the only production module allowed to brand an
 * unknown string, and that rule is about trusting the source: a native string
 * has to have its namespace validated before the frontend may treat it as a
 * reference. A fixture has no source to validate — the literal *is* the
 * fixture — so tests mint theirs here, where the cast is named once and
 * greppable rather than spelled `as` in fifty places, each of which would read
 * like a production module quietly claiming the same privilege.
 */
export function fixtureReference<Namespace extends string>(
  value: string,
): PaimonOpaqueReference<Namespace> {
  return value as PaimonOpaqueReference<Namespace>;
}
