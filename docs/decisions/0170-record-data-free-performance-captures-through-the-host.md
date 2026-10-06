# ADR-0170: Record data-free performance captures through the Host

- **Status:** Accepted by owner product decisions, 2026-10-06; first implementation
  PR is stacked and awaits Lead review and native GUI acceptance.
- **Date:** 2026-10-06
- **Extends:** ADR-0155 Rust-owned generated wire types and the bounded V1 timing record.
- **Relates to:** ADR-0119/0125 Workspace-owned Editor Windows, ADR-0164 operation
  diagnostics and ADR-0168 ordered Job channels.

## Context

V1 terminal timing reached opt-in stderr only. Users need a local performance
capture while source paths, SQL, values, raw errors, real identities and calendar
 timestamps must stay out of exported evidence. The combined observability design
rejects generic tracing subscribers, free-text logs, uploads and placing large
segments on the already bounded Worker control lane.

## Decision

Ordinary product builds provide manual 60-second recording, optional extension
until Jobs accepted during the first 60 seconds settle (absolute 600-second cap),
explicit Watching with Save Last 30 Seconds, preview, native export and Copy Summary.
Collection starts Off and is never enabled automatically or persisted. One active
capture belongs to one Workspace owner; Frozen is an independent, owner-bound
snapshot with a 600-second TTL. Another owner may Watch alongside it but cannot
replace it before expiry, discard or owner destruction. Watching continues through saving, cancellation,
discard and Frozen expiry. Diagnostics never change Job results or fence workers.

Use a Host-owned bounded typed recorder with an exhaustive stage/kind/count table
and closed failure-code enum. Rust owns generated WebView segment requests and
replies. Bound actual raw input bytes plus retained strings/lists before allocation;
apply per-source quotas, rate limits, global capacity and bounded identity/dedup
maps. Malformed identifiable input closes its diagnostic realm; unparseable input
closes the calling owner's diagnostic ingress. If the bounded 64-owner closure
registry saturates, diagnostic ingress fails closed globally until a new capture
generation. Controls and business endpoints remain available.

Export only closed vocabulary, numeric settings, immutable build/declared-plugin
identity, dense ordinals and relative times. Structural/transport counters remain
exact; data cardinalities export only logarithmic buckets (`structuralExact`).
Four timestamp clock proofs align eligible WebViews to Host with stated uncertainty;
unaligned/reloaded realms use distinct relative axes. Worker terminal durations
without observed starts remain unplaced and are never projected as guessed spans.

Produce one local JSON, `traceEvents` plus `prisena` canonical records/report/manifest,
≤16 MiB with explicit omission reasons. Only NSSavePanel supplies the output path.
Use a same-directory exclusive no-follow 0600 candidate and atomic replacement;
clean it on failure, preserve Frozen on cancellation and never upload. No new Tauri
permissions, network capabilities, subscriber dependency or log migration is needed.
The [implementation contract](../research/observability-phase2-contract-20261006.md)
owns numeric limits, commands, stage table and safety/validation detail.

## Consequences

The capture is bounded evidence rather than a complete profiler. Reports separate
failures, missing starts, calibration/coverage limits and unavailable metrics. Off
stops opt-in Host/lane/WebView collection, while fixed Worker terminal timing remains
always enabled until a later measured policy change. Independent Worker diagnostic
FDs, in-progress stages, queue reasons, accountable Worker/Query memory and spill,
Editor presentation and baseline analysis remain phases 3b/4/5.

Native menu/WKWebView/save-panel acceptance is required separately from unit tests,
spawned Worker checks and Browser Mock presentation. No release performance SLA or
whole-application memory ceiling follows from bounded recorder arenas.

## Alternatives and revisit conditions

Generic tracing and unrestricted logs risk private payloads and change framework
behavior. Bundled ZIP or scratch export adds authority and dependencies without
helping the single-file capture. Revisit only with measured limits or new evidence
requirements; any broader content or authority requires a new decision record.
