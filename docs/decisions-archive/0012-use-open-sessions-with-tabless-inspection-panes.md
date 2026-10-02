# ADR-0012: Use Open Sessions with tabless inspection Panes

- **Status:** Superseded by ADR-0013
- **Date:** 2026-08-02
- **Decision owners:** Repository owner and prototype maintainers
- **Supersedes:** ADR-0010 and ADR-0011 clauses that represent an Inspection
  Session as a File Tab or make a Pane own Tab order and activation
- **Preserves:** Revision-bound independent Inspection Sessions, the recursive
  Split Tree, movement without rereading, ADR-0011 Query Context ownership, and
  typed Source Reveal semantics
- **Scope:** Accepted information architecture; the current Pane-local File Tab
  runtime remains unchanged until a separately verified implementation slice

## Context

The selected Activity Workspaces design already exposes open Inspection Sessions
and the active Session's format-native structure in one persistent left
navigator. Repeating those same Sessions as File Tabs above the right content
Pane creates two competing selectors and makes Pane layout appear to own Session
lifecycle. Removing only the visual strip is insufficient because the existing
model also assigns Tab order and active-Tab state to each Pane.

## Decision

- Make **Open Sessions** in the Structure Inspection navigator the sole Session
  selector and lifecycle surface. Each Session has one Open Session Entry even
  when equal paths or Revisions are also open independently.
- Give the right content surface no File Tab bar. It shows only the assigned
  Session's identity, exact Revision, Structural Breadcrumb, format-native
  structure, and evidence.
- Make each Structure Inspection Pane a Split Tree leaf with layout position,
  focus, and at most one **Pane Assignment** to an open Inspection Session. A
  Pane owns neither the Session collection nor Session navigation state.
- Let selection activate the Pane already presenting that Session, or assign an
  otherwise unassigned Session to the focused Pane. Dragging an Entry to another
  Pane or choosing Open to Side moves the Assignment without native I/O.
- Assign one Inspection Session to at most one Pane at a time. Inspecting the
  same path or Revision independently in two Panes requires opening a second
  Session; this preserves independent route, selection, scroll, and lifetime
  without introducing a separate Inspection View model.
- Distinguish layout lifetime from Session lifetime. Closing or contracting a
  Pane removes its Assignment but keeps the Session in Open Sessions. Only
  closing the Open Session Entry releases the native Session.
- Resolve a typed Source Reveal to the exact Run Revision. It activates or
  assigns a matching open Session, or offers to open that exact Revision when it
  remains accessible. It never creates a hidden File Tab or substitutes latest
  bytes.
- Keep ordinary assignment, movement, and splitting separate from Comparison;
  none of them imply equality, alignment, synchronized navigation, or reread.

## Consequences

Session choice and lifecycle have one visible home, while a Pane becomes a
simple presentation destination. The main content gains vertical space and the
same navigation model works for one or two Panes without duplicating selectors.

The current reducer, `WorkspacePaneBinding`, Pane-local Tab bars, drag behavior,
close lifecycle, and native cleanup flow do not yet implement this decision.
Migration must replace Tab collections with Workspace-owned Open Sessions and
Pane Assignments while preserving stale-completion guards and explicit native
Session release.

## Alternative considered

Allowing one Session to appear simultaneously in several Panes was rejected for
this slice because independent route, selection, expansion, and scroll would
then require a new Inspection View identity. A second independently opened
Session remains the explicit way to inspect the same target twice.
