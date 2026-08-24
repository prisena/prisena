# Paimon Deep Inspection prototype evaluation

## Recommendation

Use **Variant A — Evidence Spine** as the implementation direction.

It fits Prisena's existing ownership model with the least translation:

- the active File or Run Tab continues to own the typed Editor Route;
- Outline remains a bounded address projection, not a second route owner;
- Current/History/Change/Physical evidence stays in File Tabs, while Query Scan
  explanation stays on its immutable Run Tab;
- Preview remains the sole home of bounded Physical File Rows; and
- provenance, coverage, terminal availability, and bounded raw authority are
  visible before a user follows a deeper link.

Variant B is strongest at onboarding because it starts with user questions,
but its cross-axis canvas makes route ancestry and large ledgers less obvious.
Borrow its question wording for empty/landing states, not its whole layout.

Variant C is the fastest for expert scanning and makes exact references easy
to compare, but it compresses causal limits into a property rail and is the
most likely to look like a generic metadata browser. Borrow its compact ledger
rows for large retained collections.

## Decision consequences

The production specification should make the four diagnostic workflows typed
File/Run destinations reached from one explanation-first File landing page.
Opening history always creates a new Session/File Tab; only a proven ordered
same-branch relationship enables Revision Change. Query Scan is never a File
structure node. Physical detail remains artifact-family-specific and live-read
bounded. No variant justifies another Tool View, generic byte reader, general
Comparison, catalog surface, write action, or lazy post-publication Structure
read.

This assessment is based only on browser presentation. It is not native,
source, query, decoder, or remote acceptance evidence.
