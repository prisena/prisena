> **Arrow 60 follow-up (2026-12-01, proposed):**
> [ADR-0301](0301-upgrade-the-engine-to-datafusion-56-and-arrow-60.md)
> proposes one more maintained manifest delta. No published orc-rust release
> requires Arrow 60 yet, so the manifests raise `arrow` from 59.0 to 60.0 and
> the dev-only `arrow-ipc` / `arrow-json` from 58.0 to 60.0, as the open
> upstream upgrade datafusion-contrib/orc-rust#91 does. The published sources
> compile unchanged. Until it is accepted, the body below remains the selected
> snapshot.

# ADR-0186: Adopt an inventoried checked ORC reader

- **Status:** Accepted on 2026-10-21 under the owner's instruction to finish
  the staged ORC/Avro reintroduction of [ADR-0184](0184-reintroduce-orc-and-avro-through-generic-plugins.md).
- **Date:** 2026-10-21
- **Supersedes:** ADR-0185's registry-only ORC source choice; its bounded
  metadata capture and separation from unchecked readers still apply.

## Context

The published `orc-rust =0.9.0` declarations serve bounded metadata capture,
but its ordinary row reader does not provide the arithmetic, allocation,
codec-output, cancellation or terminal-error guarantees required for user
input. P1 rejected that reader for application admission. Preview and Query
need real, source-backed scans within the existing Arrow 59.3.0 / DataFusion
55.1.0 cohort; collecting a whole file into a memory table is insufficient.

## Decision

Maintain the exact published `orc-rust-0.9.0.crate` snapshot under
`third_party/orc-rust`, selected by one root Cargo patch. The immutable archive
SHA-256 is `e54c163f843c4f0fcfca65b9b73ca6f93c37c8e86736d5a1e578c6e843eed0a0`,
whose source records upstream commit
`d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307`. Preserve the published manifest
dependencies/features and original lock; the maintained manifests explicitly
raise their Rust floor from 1.73 to the application's 1.94. Retain Apache-2.0
attribution, the complete source inventory and exact maintained patch, including
that manifest delta. The application lock continues to govern the resolved
graph; this exception does not change the published engine policy or the
credential adapter pin.

Only the snapshot's `bounded` API is admitted for application rows.
`prisena-orc` supplies the exact allocation-preflighted protobuf messages and
the measured tail framing proof from its own capture. The checked handoff
validates schema/reference/encoding and source extents before Arrow conversion.
It must not infer original encoded lengths by re-encoding messages or fill in
absent evidence. The application retains the validated metadata and Arrow
schema under Session admission; every scan uses the Host-delivered source,
without reopening a path or rereading metadata through the legacy reader.

The checked reader freezes explicit stream, Stripe, dictionary, array,
value, batch and codec bounds. It checks source/cancellation callbacks during
reads and decoding, fails contextual malformed or unsupported input, and
terminates permanently after its first failure. Its resource estimates are
component admission accounts, not RSS claims. The application narrows limits
to the captured file where safe and reserves the conservative working bound
before constructing a Query producer. A SQL LIMIT, canceled consumer or error
closes and drains every registered blocking producer before the Query guard's
final source Revision check. The shared Query executor and Run evidence
contracts remain unchanged.

Keep default features disabled. Legacy reader builders, async/predicate/index
paths and writer capabilities remain outside application authority. Index and
Bloom extents do not prove decoded entries or justify fabricated evidence.
No remote source, Generate capability or default-product promotion follows
from this decision.

## Verification and maintenance

`bun run orc-source:check` verifies the snapshot against the original archive,
its complete hashes and the exact patch without network or source mutation.
The archive can come from Cargo's registry cache or an explicit verifier
`--archive` path. Run the snapshot's locked adversarial tests and strict
Clippy, application locked tests, Host/Worker dependency gates and native
Preview/Query acceptance before admission. An update changes the inventory,
patch and application lock together, repeats source review and these gates,
and records a new source-policy decision when its origin or trust boundary
changes. The owning plugin/build guides state current limits and acceptance;
this decision alone is not a passing native check.

## Consequences

The repository owns a narrow maintained decoder surface and its security
regressions until upstream provides equivalent checked seams. The preserved
snapshot and verifier make that maintenance reviewable and reproducible.
Revisit this exception when a published release can replace the bounded API
without weakening its source, lifetime or resource guarantees.
