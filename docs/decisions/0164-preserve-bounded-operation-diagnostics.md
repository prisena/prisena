# ADR-0164: Preserve bounded operation diagnostics

- **Status:** Accepted for the owner-requested plugin reliability work
- **Date:** 2026-10-03
- **Extends:** ADR-0142 and ADR-0155 failure transport; preserves source
  authority, stable failure codes and the existing control-message ceiling

> [ADR-0294](0294-own-local-worker-failure-diagnostics.md) selects a separate
> local developer channel while preserving this record's public contract.
> See the [delivery plan](../DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md)
> for implementation status.

Query planning discarded useful engine explanations, while retained projection
failures lost their adapter code and subject when reduced to a transport status.
Forwarding arbitrary error strings would also expose IO, provider context or
backtraces. Preserve explicitly classified domain evidence through a shared,
bounded contract instead.

`OperationFailureV1` keeps `code` and `subject`, an optional
`OperationDiagnosticV1` (`stage`, `message`, `truncated`), and `detailOmitted`.
Stages are the closed vocabulary `planning`, `execution`, `projection`.
Current Query producers expose only typed DataFusion SQL-parser and SchemaError
leaves. They unwrap at most 16 Context/Diagnostic/Shared wrappers or singleton
collections, ignoring wrapper prose and backtrace fields. Arbitrary Plan,
Execution, Internal, IO, object-store and External text is not public detail;
unclassified failures retain their existing code. Execution still gives the
Session's recorded source failure precedence.

Messages contain at most 2 KiB of UTF-8, cut at a character boundary with
`truncated` stated. Control characters other than tab, CR and LF refuse detail.
The size bound is not a sanitizer: a producer must classify its source first.
Engine words remain verbatim; no structured SQL span or editor range is added.

Jobs carry the optional detail in their existing failed event. A projection
uses a marked, bounded protobuf failure in its gRPC status details; unmarked
statuses remain transport errors. `SelectedHostError` preserves its original
code/subject and adds the optional domain failure. Rust owns the JSON types and
generated frontend validators. Invalid marked projection failures fence the
actual connection, on both initial and streaming replies; invalid diagnostics
in polling or submission lookup follow the same protocol-failure fence.
Legitimate domain refusals keep the connection usable.

The Host polls in internal batches of eight. The Worker protocol still accepts
256 requested Jobs and enforces the 64 KiB encoded control-response ceiling.
It deterministically removes later-requested diagnostic detail first, marking
`detailOmitted`, while retaining the response's snapshots and their code/subject.
If the base response still exceeds the ceiling, it returns `ResourceExhausted`.
This is enforcement, not a guarantee that every response fits: large successful
result-reference envelopes are not fragmented by this change.

The additive protobuf fields update the pinned descriptor hash and contract
build identity; paired Host/Worker rebuilds remain required. There is no new
RPC, independent plugin version negotiation, Tauri permission or general raw
error channel. Smaller Host batches trade more control calls for predictable
failure-message capacity; later polling experiments must measure that cost.
General error-string forwarding, regex-based extraction and raising the
control-message ceiling were rejected.

Current behavior is owned by [the plugin guide](../PLUGINS.md#operation-failures).
[Verification](../research/plugin-operation-diagnostics-acceptance-20261003.md)
is separate from this decision. Revisit the public-detail whitelist when a new
typed producer needs it; structured SQL ranges require binding to the submitted
statement, and oversized base responses require a separate transport design.
