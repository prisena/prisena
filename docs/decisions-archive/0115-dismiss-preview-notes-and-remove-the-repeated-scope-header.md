# ADR-0115: Dismiss Preview notes and remove the repeated scope header

- **Status:** Accepted following the owner's 2026-09-08 browser comments
- **Amends:** ADR-0112/ADR-0113's persistent scope placement and note
  collapse/restore presentation; ADR-0025's unavoidable separate row label

Closing a Logical table rows or Physical File Rows explanation now removes
its complete band. It leaves no collapsed title, disclosure arrow or restore
button. The existing independent, application-session dismissal preferences
remain; this adds no persisted setting. Keyboard focus moves into the Preview
data area when its close button disappears. The window metadata still names
the row semantics, and actual read errors and evidence warnings remain visible.

Preview no longer repeats the source/scope above the metadata and data frame.
The existing Metadata rail owns the captured scope, partition/bucket or
physical coordinates and source identity, with no duplicated filename inside
the scope trail. Hiding Metadata also hides those details. It does not alter
the request's scope, File Reference, navigation history, rows or Run ownership.

## Verification — 2026-09-08

The complete frontend gate passes 1,420 tests with 9,486 assertions. The
production frontend build and `git diff --check` pass.

Browser Mock checks at 1417×703 and 1080×700 pass in light and dark appearance:
mouse dismissal of the logical note and keyboard dismissal of the physical
note remove their title, body, restore control and entire layout band; focus
returns to the data area. The repeated scope header is absent, scope remains
inside Metadata, and hiding Metadata leaves no replacement scope row. Returning
to table Preview keeps the explanation dismissed. No document overflow or
console warning/error was observed. The original viewport, System appearance
and visible Metadata were restored. These are presentation checks, not native
parser, transport or distribution acceptance.

A subsequent rebuilt native WKWebView check opens the real remote minute table
at Snapshot 707 / Schema 0 and previews rows 0–49 of an active ORC member.
Dismissing Physical File Rows removes the entire note while preserving the
data window, and no repeated scope header is present. This is focused native
acceptance; it does not replace the broader presentation matrix. The related
[Open accounting record](../research/remote-paimon-open-source-accounting.md)
keeps the real-read results and remaining logical Preview budget limit.
