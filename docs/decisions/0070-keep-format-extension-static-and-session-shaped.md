# ADR-0070: Keep format extension static and Session-shaped

> [!WARNING]
> **Static host dispatch partially superseded by ADR-0141, ADR-0143 and
> [ADR-0145](0145-derive-frontend-capability-availability-from-live-worker-state.md).**
> Preserve Session-shaped format-native modules and discriminated presentation.
> Worker-owned Sessions, catalog-routed qualified operations and the compiled
> frontend/live capability directory replace the closed core/Tauri command
> unions and static availability below. The existing static path remains the
> implementation baseline until the Application Worker Cutover.

- **Status:** Static host dispatch/availability partially superseded as design
  on 2026-09-16; accepted and implemented baseline otherwise
- **Supersedes:** no prior format semantics; refines ADR-0026
- **Scheduled partial supersession:** ADR-0138 preserves Session-shaped,
  source-neutral, format-native modules and replaces closed static host
  unions/commands with startup-selected worker registration only after final
  retirement.

## Decision

New formats enter through explicit leaf Modules and closed exhaustive Session
unions, not a runtime registry or universal Structure tree. Shared callers own
only Session lifecycle, Revision validation, Open admission, Query serialization,
and immutable Run publication. Each leaf owns its source-neutral parser,
format-native arena, paging, Preview semantics, and checked batch reader.

The frontend mirrors that boundary with discriminated `FileOverview`, Route,
Inspector Data, and Actions arms. Navigation and presentation share the
Workbench host but never rename ORC Stripes, Avro Blocks, or the CSV Read
Contract into Parquet levels. Adding a format requires one explicit compile-time
arm at the core and frontend hosts; deletion removes the leaf without a dynamic
registration or downcast path.

The command delta is fixed at ORC +10, Avro +7, and CSV +3 over the 40-command
post-Paimon baseline, for 60 registered commands. Local and mounted Workspace
recognition support `.orc`, `.avro`, and `.csv`. Contained-S3 adapters reuse
the same closed Session arms with core-owned source bindings and purpose
ledgers rather than falling through the Parquet adapter. They remain
prototype-only until the remote shipping gates pass.
