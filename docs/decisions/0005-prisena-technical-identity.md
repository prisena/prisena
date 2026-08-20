# ADR-0005: Align the technical identity with Prisena

- **Status:** Accepted
- **Date:** 2026-07-29
- **Amended:** 2026-08-15
- **Decision owners:** Repository owner and prototype maintainers
- **Follows:** ADR-0004
- **Supersedes in part:** ADR-0003 for the canonical fixture path only

## Context

ADR-0004 selected Prisena as the product name while deliberately leaving the
existing package, bundle, directory, and fixture identifiers for a separate
implementation change. Keeping the former descriptive prototype name in
runtime metadata would expose inconsistent product identity and retain an
inappropriate `org.apache` bundle namespace.

The application remains an experimental local prototype. On 2026-08-15 the
repository owner selected `prisena.app` as its intended long-term namespace;
the registry returned no domain record at the time of selection, but control
has not yet been acquired. There is still no signing identity, release channel,
or compatibility promise.

## Decision

- Use `prisena` as the frontend package and Rust package name.
- Use `prisena_lib` as the Rust library crate name.
- Use `Prisena` as the Tauri product name and user-facing application title.
- Use `app.prisena.desktop` as the stable Tauri application identifier.
- Reserve `app.prisena.connection-credential.v1` as the fixed macOS Keychain
  generic-password service for Connection credentials. The suffix versions the
  credential-item contract, not the application release.
- Permit this namespace for local prototype work now, but do not create
  distributable builds or real persistent Keychain items until control of
  `prisena.app` is registered and verified. A later identity change requires an
  explicit settings, Keychain, signing, and application-container migration.
- Use `test-data/prisena-demo.parquet` as the canonical fixture path and embed
  Prisena-specific fixture metadata when regenerating it.
- Use `~/Source/prisena` as the local repository directory. This workstation
  location is operational context, not a portable build assumption, and must
  not be hard-coded into project files.
- Preserve DataFusion, Arrow, Parquet, and Inspector terminology wherever it
  describes a real integration, evidence type, or domain interface.
- Preserve former names in dated research and accepted decision context.

## Consequences

Positive consequences:

- Runtime metadata, source packages, documentation, and the local repository
  agree on one product identity.
- The project no longer implies Apache ownership through its bundle identifier.
- Technical integration names remain precise instead of being obscured by a
  global text replacement.

Negative consequences:

- Existing local build caches may retain artifacts under the former crate name.
- Scripts or editor workspaces outside the repository that point to the former
  directory must be updated separately.
- Registration and renewal of `prisena.app` become release prerequisites.
- Existing local prototype preferences or files under
  `app.prisena.prototype` are not migrated implicitly; no durable Connection
  settings or credential items exist under that provisional namespace.
- Changing either stable identifier after persistent credentials exist carries
  an explicit migration obligation.

## Verification

- Build the frontend from the renamed repository.
- Run Rust formatting, locked tests, and Clippy from the renamed repository.
- Regenerate and smoke-query a disposable fixture, then regenerate the tracked
  fixture from the same generator.
- Search current code and documentation for obsolete runtime identifiers while
  retaining deliberate historical references.
- Confirm Git root, branch, HEAD, and worktree state survive the directory
  rename.
- Confirm the Tauri configuration uses `app.prisena.desktop`, and keep the
  Keychain service literal centralized in the future native adapter.

## Revisit conditions

Block packaging, signing, notarization, distribution, real persistent Keychain
items, and any update channel until control of `prisena.app` and the signing
identity are verified. Revisit either identifier only through an explicit
migration decision.
