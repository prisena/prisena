# Architecture Decision Records

This index replaces the prototype's original one-page UI decision note. Its
decision and rationale are preserved in ADR-0002.

Accepted records:

- [ADR-0001: Use Tauri with a Rust-native data implementation](docs/decisions/0001-tauri-rust-react.md)
- [ADR-0002: Use the Inspector Workbench interaction model](docs/decisions/0002-inspector-workbench.md)
- [ADR-0003: Depend on published DataFusion releases](docs/decisions/0003-published-datafusion-release.md)
- [ADR-0004: Use Prisena as the product name](docs/decisions/0004-prisena-product-name.md)
- [ADR-0005: Align the technical identity with Prisena](docs/decisions/0005-prisena-technical-identity.md)
- [ADR-0006: Keep brand exploration in GitHub Issues](docs/decisions/0006-brand-exploration-in-github-issues.md)

## Record policy

Architecture Decision Records capture decisions that are expensive to reverse
or define a durable project constraint. Each record contains status, context,
decision, consequences, alternatives, and revisit conditions.

Accepted records are historical evidence. Do not silently rewrite their
decision or rationale after implementation changes. Add a new record that
supersedes the old one and link both records.

Product scope and delivery order belong in the
[Product Map](docs/PRODUCT_MAP.md). Current implementation contracts belong in
[Architecture](docs/ARCHITECTURE.md).
