# ADR-0004: Use Prisena as the product name

- **Status:** Accepted
- **Date:** 2026-07-29
- **Decision owners:** Repository owner and prototype maintainers
- **Superseded in part by:** ADR-0006 for storage of icon exploration and
  reference bitmaps

## Context

The prototype began under the descriptive repository name DataFusion Visual
Inspector. Naming explorations included Formatglass, DataAperture, and several
engine- or data-led compounds. Those names either constrained the product to a
specific format, over-described the category, or were difficult to distinguish
from existing products.

The intended product is broader than a Parquet viewer. It is a macOS data-
engineering workbench for physical data structures, Arrow representations,
query plans, runtime evidence, additional formats, lakehouse tables, and future
database tools.

## Decision

Use **Prisena** as the product name.

Prisena is a coined brand word informed by *prism*, *scene*, and *schema*. It
does not bind the application to DataFusion, Arrow, Parquet, one storage format,
or one query engine. Its optical association supports the selected layered-
glass identity without requiring the product category to appear literally in
the name.

Use **Prisena** in user-facing product copy. Keep technical names such as
DataFusion, Arrow, and Parquet only where they identify implemented
integrations or inspected evidence.

The selected icon direction is **Solar Through Ice**. At acceptance time, its
working description lived under `assets/brand/`. ADR-0006 later moved that
exploration and its reference bitmaps to GitHub Issue #8. The current AI image
remains a reference study, not a production asset.

This decision records the name and brand direction. Renaming Cargo packages,
bundle identifiers, repository paths, application metadata, and generated icon
sets is a separate implementation change and must preserve compatibility where
needed.

## Consequences

Positive consequences:

- The name remains suitable as support expands across formats, lakehouse
  systems, execution engines, and database workflows.
- The brand can express inspection and transformation through its icon rather
  than through a long descriptive compound.
- The coined word is more distinguishable than a common dictionary term.

Negative consequences:

- The name does not explain the product category without supporting copy.
- Pronunciation and meaning must be established through consistent use.
- Public-name screening performed during exploration is not a trademark or
  legal clearance.

## Follow-up

- Use the pronunciation `pri-SEE-na` consistently in English guidance.
- Define concise product-positioning copy alongside the first branded build.
- Perform appropriate trademark, domain, package-registry, and application-
  store checks before public distribution.
- Reconstruct and approve the Solar Through Ice icon before generating Tauri
  and macOS application assets.
