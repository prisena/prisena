# ADR-0006: Keep brand exploration in GitHub Issues

- **Status:** Accepted
- **Date:** 2026-07-29
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes in part:** ADR-0004 for storage of icon exploration and
  reference bitmaps

## Context

The brand-foundation investigation produced multiple generated candidate
bitmaps and Markdown comparison notes. After Prisena and the Solar Through Ice
direction were selected, only two images remained useful: A — Prism Stack as a
composition reference and Solar Through Ice as a lighting and material
reference.

Neither bitmap is a deterministic design source or a shippable application
asset. Keeping the complete exploration in the repository would preserve large,
discarded generated files beside the application while duplicating the
discussion already owned by the GitHub issue tracker.

## Decision

- Use [GitHub Issue #8](https://github.com/prisena/prisena/issues/8) as the
  source for the current icon references, reconstruction constraints, and
  prototype discussion.
- Retain A — Prism Stack and Solar Through Ice as GitHub issue attachments only.
- Do not commit generated brand candidates, AI reference bitmaps, or superseded
  exploration notes to the repository.
- Keep formal, durable product and architecture decisions under
  `docs/decisions/`; an issue attachment is supporting evidence, not an ADR.
- Commit a deterministic layered design source, normalized master, and generated
  Tauri desktop assets only after Issue #8 records their approval and the assets
  pass the documented small-size and platform checks.

## Consequences

Positive consequences:

- The repository does not accumulate discarded generated imagery.
- Current working references remain visible beside their discussion and status.
- Reference studies cannot be mistaken for build inputs or production artwork.
- Formal decisions remain versioned and reviewable with the codebase.

Negative consequences:

- Viewing the exploratory bitmaps requires access to the GitHub issue.
- The reference imagery is not available from an offline clone.
- GitHub user-attachment URLs are an external availability dependency until a
  deterministic production source is approved and committed.

## Alternatives considered

### Commit every generated candidate

Rejected because the discarded images and comparison rounds are process
artifacts, not application assets or durable architecture evidence.

### Commit only the two retained reference bitmaps

Rejected because both images are non-authoritative studies. Storing them beside
future production assets would blur the boundary between inspiration and build
input.

### Use a separate repository or third-party asset host

Not selected because the GitHub issue already owns the prototype discussion and
supports the required reference attachments without adding another storage
surface.

## Revisit conditions

Revisit this decision when:

- Issue #8 accepts an editable deterministic design source;
- the application begins packaging or distributing production icon assets;
- offline access to brand evidence becomes a release or compliance requirement;
- GitHub issue attachments no longer meet the repository's access or retention
  needs.
