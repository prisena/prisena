# ADR-0020: Keep the current prototype English-only

- **Status:** Accepted
- **Date:** 2026-08-05

## Context

The typed catalog centralizes static application copy, but there is no product
localization requirement, locale selector, translation review workflow, or
second maintained catalog. Adding a nominal second catalog by copying English
strings would hide missing translation work rather than validate it.

## Decision

Keep `en` as the only supported locale for the current prototype. All static
production UI copy, including evidence display labels such as the rendered
`NULL` marker, must still use typed catalog keys. Source paths, schema values,
plans, metrics, warnings, SQL, and backend errors remain untranslated evidence.

A second locale requires a product milestone that names its target language,
translation owner, fallback behavior, locale selection behavior, and a catalog
parity test. Throwaway prototypes may remain English-only, but graduated UI
must satisfy the production catalog contract.

## Consequences

- Typed key coverage remains enforceable without pretending the product is
  localized.
- There is no runtime locale selector yet.
- The decision must be superseded before advertising multilingual support.
