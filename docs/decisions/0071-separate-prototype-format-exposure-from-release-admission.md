# ADR-0071: Separate prototype format exposure from release admission

- **Status:** Accepted and implemented on 2026-08-24
- **Amends:** ADR-0066's rule that an unpassed family gate must remain hidden
- **Relates to:** ADR-0050 through ADR-0056 and ADR-0067 through ADR-0070

## Context

ADR-0066 deliberately made a complete scale, adversarial, accounting, timing,
local/contained-remote, and native-presentation matrix the condition for a
release support claim. Implementation of the same checked leaf Modules also
provides useful local prototype inspection and deterministic remote contract
evidence before every shipping gate is available. Treating those two claims as
identical would either hide working prototype behavior or misstate incomplete
release evidence.

## Decision

The local-only Prisena prototype may expose a supported ORC or Avro child when
the exact Session Open passed the frozen hard parser rules, common Open
envelope, family count/string/retained limits, containment checks, and final
Revision validation. The child receives a walk-minted File Reference, retains
one complete format-native arena, projects native structure and Preview inside
the Paimon Table Tab, and may open as an independent leaf Target. A contained
remote child must additionally remain in the one frozen object closure and one
Paimon Open ledger.

This prototype availability does not change ADR-0066's release gate. Product,
developer, and shipping documentation must continue to say the family is not
release-accepted until every fixed-scale, worst-legal, adversarial, accounting,
timing, deterministic-remote, real-Silo, native WKWebView, signing, and artifact
exclusion requirement passes. A missing gate cannot be described as inferred
from the ordinary test suite.

Open-time payload boundaries remain strict. ORC retains Row Index and Bloom
coverage descriptors but reads their postings only on explicit Stream
Introspect. Avro retains Block framing but reads its 64-byte stored sample only
on explicit Block Introspect. Preview and Query are separate purpose-bound Live
operations. CSV is not a Paimon physical family.

## Evidence and remaining boundary

Local and deterministic contained-remote ORC/Avro Paimon tests cover retained
structure, Preview, whole-table Query, independent-target Open, final object
validation, and safe summaries. Standalone contained-S3 ORC, Avro, and CSV
Open/Preview/Query tests and mounted Workspace activation pass.

The production scale observer has exact Avro 1,000/10,000/100,000-Block
candidates below the 64 MiB family and 2,048-member closure limits, plus one
exact 1,000-record ORC candidate. The complete ORC 10,000/100,000 layouts and
the rest of ADR-0066's activation matrix remain pending, as recorded in
`docs/research/orc-avro-physical-scale-measurement.md`. Therefore neither
family is release-accepted by this ADR.

