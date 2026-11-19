# ADR-0294: Own local Worker failure diagnostics

> [ADR-0295](0295-admit-unclassified-local-development-diagnostics.md) refines
> the rules below for Unclassified Detail, Development Notes and harness CLI
> stderr. It also extends the public Query planning whitelist under ADR-0164.
> The [follow-up plan](../FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md) records
> implementation and verification status.

- **Date:** 2026-11-17
- **Status:** Accepted for the local implementation. See the
  [delivery plan](../DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md) for progress.
- **Extends:** [ADR-0164](0164-preserve-bounded-operation-diagnostics.md).
  Supersedes its single public channel as the only way to explain a failure.

An adapter can lose a useful explanation when it maps a leaf error to a
stable failure code. The Host also loses the process exit status during
supervision. Preserve those observations at their producers so developers
can correlate a failure from the Workbench or the plugin harness.

## Failure evidence

- **Failure Origin** is the validated repository-relative source location
  where a first-party producer constructed or mapped a failure. The producer
  can capture it without allocating. The wire location is at most 160
  printable ASCII bytes, including the line and column. Discard invalid
  paths at the producer. A failure without an observed location leaves it
  absent. Cancellation and a transport refusal do not invent an origin.
- **Operation Diagnostic** retains ADR-0164's existing public producer
  whitelist, classification and 2 KiB UTF-8 limit. Keep its existing
  meaning and omission marker.
- **Developer Detail** is a separate opt-in representation, at most 2 KiB
  of UTF-8 with truncation reported. An approved producer selects what is
  safe to show before bounded formatting. Provider/credential errors,
  unknown provenance, remote operations and unclassified error chains have
  no Developer Detail. Format into bounded storage instead of formatting
  an arbitrary error chain and cutting it afterward. A prepaid path uses
  static text or storage covered by the original payment.

| Surface | Product configuration | Development configuration with detail enabled |
| --- | --- | --- |
| Failed Job, retained projection, typed Host refusal | Stable failure fields and observed origin. Classified Operation Diagnostic where applicable. | Same fields, plus permitted Developer Detail. Host-generated failures contribute only their own observed information. |
| Worker Log | Safe lifecycle and failure records. | Same records, plus bounded approved producer detail. |
| Log window and user-initiated export | Safe records visible to that Window. | Same ownership checks. Label any Developer Detail and use the native save panel for export. |
| Automatic log files | None. | An explicit development opt-in may write rotating local files. |

The Worker and Host both enforce the policy. The compiled Worker detail
feature controls production of the detail. The application accepts and
presents it only for a selected development configuration and an operation
whose authority is positively known as local or source-free. Build Identity
identifies contract sources and does not encode that selection. An unclassified
detail is withheld across the wire, the log, file output and export. These
fields and records are local. They are excluded from performance captures.

The Worker measures encoded failures against the existing control and status
budgets, removing Developer Detail before Operation Diagnostic. The two
omission indicators are independent. Host and Worker keep the existing
validation fences for malformed business protocol messages. Diagnostic
transport loss belongs to the log and cannot fence a Job or connection.

## Worker Log

The Host derives safe lifecycle and exit records from supervision and safe
failure records from validated operation replies. Use a separate best-effort
local channel for diagnostics that the Worker can supply only through an
independent producer, such as a classified panic observation. The channel
carries records from first-party producers. The Worker's standard streams
stay closed to application logs. Capturing arbitrary stderr would bypass
classification and could block a print in an adapter or dependency.

Business threads never wait for the log, perform log I/O under the Job
state lock or join a sender at finalization. Producers use a finite,
nonwaiting handoff. The drain works independently of a slow console, file
writer or log reader. Saturation, disconnect, malformed diagnostic records
and end-of-process loss cause gaps in the log. Report observed truncation
and loss, and identify unavailable coverage when totals cannot be known.
A log write cannot select a Job outcome, change its event order or alter
the panic payload's original ownership and drop order. Keep FD 202's
data-free performance protocol separate. Install no logging framework or
`tracing` subscriber in the Worker.

Bind every record to the Host's actual Worker entry and launch attempt or
epoch, including a start that fails before Hello. Failure records use a
Host-verified owning Window and Job. A retained projection uses its own
request correlation and Session, since it has no Job. Worker-provided
identifiers alone do not authorize a log read. Lifecycle records that carry
no Window data may be shared with all authorized app Windows. An Editor
Window follows its native Workspace owner.

Keep at most 512 records and 256 KiB of normalized text per log, including
at most 4 KiB per record after escaping controls. Keep the current attempt
and one previous attempt per Worker entry. An ended attempt expires after
15 minutes, and a later attempt may evict it sooner. The existing maximum
of 32 entries limits total retained text to at most 16 MiB. A read returns
at most 64 records and 64 KiB of encoded response, with a monotonic cursor
and an explicit coverage gap if it missed evicted records. A native export
is one authorized attempt, at most 1 MiB encoded. If development file
output is enabled, use owner-only permissions and at most two 2 MiB files
for the application, with writes independent of the active Worker.

This decision applies to the confined local Format Workers on `main`.
It preserves descriptor authority, result settlement and the 64 KiB
control ceiling. Format probing, caller-provided error strings and the
paused remote branch grant no new diagnostic authority.
