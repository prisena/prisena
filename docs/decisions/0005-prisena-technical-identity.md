# ADR-0005: Align the technical identity with Prisena

- **Status:** Accepted
- **Date:** 2026-07-29
- **Decision owners:** Repository owner and prototype maintainers
- **Follows:** ADR-0004
- **Supersedes in part:** ADR-0003 for the canonical fixture path only

## Context

ADR-0004 selected Prisena as the product name while deliberately leaving the
existing package, bundle, directory, and fixture identifiers for a separate
implementation change. Keeping the former descriptive prototype name in
runtime metadata would expose inconsistent product identity and retain an
inappropriate `org.apache` bundle namespace.

The application remains an experimental local prototype. It has no verified
domain, signing identity, release channel, or compatibility promise.

## Decision

- Use `prisena` as the frontend package and Rust package name.
- Use `prisena_lib` as the Rust library crate name.
- Use `Prisena` as the Tauri product name and user-facing application title.
- Use `app.prisena.prototype` as a provisional, non-Apache Tauri identifier.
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
- The provisional bundle identifier must change if public distribution adopts
  an owner-controlled reverse-DNS namespace.

## Verification

- Build the frontend from the renamed repository.
- Run Rust formatting, locked tests, and Clippy from the renamed repository.
- Regenerate and smoke-query a disposable fixture, then regenerate the tracked
  fixture from the same generator.
- Search current code and documentation for obsolete runtime identifiers while
  retaining deliberate historical references.
- Confirm Git root, branch, HEAD, and worktree state survive the directory
  rename.

## Revisit conditions

Revisit the Tauri identifier when an owner-controlled domain or signing team is
available, before enabling packaging, signing, notarization, distribution, or
an update channel.
