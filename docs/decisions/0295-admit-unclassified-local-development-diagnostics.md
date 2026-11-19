# ADR-0295: Admit unclassified local development diagnostics

- **Date:** 2026-11-19
- **Status:** Accepted direction in [#1052](https://github.com/prisena/prisena/issues/1052).
  The [delivery plan](../FORMAT_EXTENSION_AND_DEV_DIAGNOSTICS_PLAN.md) tracks implementation and verification.
- **Refines:** [ADR-0294](0294-own-local-worker-failure-diagnostics.md) for
  unclassified Developer Detail, Worker Log records and CLI standard streams.
  Extends the producer whitelist under the revisit clause of
  [ADR-0164](0164-preserve-bounded-operation-diagnostics.md).

First-party classification keeps product failures safe to show. At the
review baseline it also left local developers with code-only Query errors,
panic locations without messages and no way to see a development note from a
confined Worker. Local development needs useful causes while preserving the
provenance and ownership checks that govern diagnostic disclosure.

## Developer Detail

All four conditions must hold before producing and admitting Unclassified
Detail, a panic message or a Development Note.

1. The Worker is compiled with `developer-detail`.
2. The Host admits a development build selection.
3. The admitted catalog grants only local filesystem authority.
4. The operation's authority is positively known to be local or source-free.

The Worker gates production on its compile feature and the actual grant.
The Host independently gates admission on the selected build, admitted
catalog and verified operation authority. Missing or unknown provenance
defaults to withholding developer content. Provider and credential errors
remain excluded.

Label eligible cause-chain text and string panic messages as **Unclassified
Detail**. Write them directly into a fixed-capacity buffer with at most
2 KiB of UTF-8 after escaping control characters. Stop traversal and
formatting at the bound, cut at a character boundary and report truncation.
Borrow the panic message while preserving the original payload's ownership
and Drop order. A prepaid path may use static text or storage covered by the
original payment. Keep the existing encoding budgets and discard Developer
Detail before public Operation Diagnostic when a reply exceeds its budget.

Workbench and CLI display the label with the evidence as text. Retain this
content in bounded, owner-scoped memory. Persist it only through the user's
explicit export, with the same label and Window/attempt authorization as the
Worker Log. Exclude it from rotating files and performance capture. Product
selection replies, logs and exports carry only the public and safe metadata
defined by the diagnostic contracts.

## Development Note and stderr

A Development Note is a bounded first-party observation delivered over the
existing diagnostic channel. It is subject to the four conditions above.
The Host correlates it to the actual Worker Epoch and owning Job or Session.
Producers use the finite nonwaiting handoff. The log reports observable loss
and unavailable coverage. Use the same bounded display and export rules as
for Unclassified Detail. Notes are independent of Job results and ordering.

An explicit harness CLI launch option may inherit the caller's blocking
stderr as the confined Worker's fd 2 for interactive diagnosis. The caller
owns the raw output and its destination. Application supervision uses
`/dev/null` for Worker standard streams. Keep the inheritance option
unreachable from the application dependency graph, and keep raw stderr out of
the diagnostic channel and Worker Log.

## Public Query planning diagnostics

Add two classified, first-party planning producers for every build selection.
The unknown-table diagnostic may name identifiers parsed from the submitted
SQL and the accepted Session's registered tables. The rejected-statement
diagnostic comes from the read-only admission decision and explains the
read-only requirement. Both use first-party text within the existing 2 KiB
public diagnostic contract. Arbitrary DataFusion Plan text stays outside the
public diagnostic. Retain stable failure codes, subjects, actual source
failure precedence and the existing validation fences.
