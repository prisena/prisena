# ADR-0088: Decode Hudi DataFusion file URIs once

- **Status:** Accepted and implemented 2026-09-03; focused regression, 64-output integration and vendored verification pass
- **Relates to:** ADR-0085, ADR-0086, ADR-0091

## Context

The Generator-to-Prisena integration matrix successfully generated all eight
formats beneath a local parent containing spaces and Chinese characters.
Parquet, ORC, Avro, CSV, Paimon, Iceberg and Delta passed their actual Query
checks. Hudi Open succeeded, but its DataFusion provider passed `Url::path()`
directly to `PartitionedFile::new`. That constructor creates an object-store
Path from an already escaped URL path and encodes it again. The contained Hudi
reader correctly rejected the resulting mismatched path.

## Decision

Keep the audited Hudi upstream snapshot and all dependency pins. Add a narrow
documented patch to its DataFusion adapter: derive the object-store location
with `Path::from_url_path`, decoding the URI representation exactly once.
Record the patch in the vendored provenance and cover escaped names with a
focused regression and the generated-output Open/Query matrix.

Preserve the core's existing path normalization and containment checks.
Allowing double-encoded paths in core would hide an invalid provider request
and change the meaning of legitimate percent characters. Restricting user
output parents to ASCII would leave the underlying reader bug intact.

## Consequences

This is an additional audited patch on the existing Hudi source identity,
not an upstream revision change or expanded table-format capability. Future
upstream replacement must retain the correct URI-to-object-store conversion
and pass both focused and end-to-end path regressions.
