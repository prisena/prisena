# ADR-0233: Build held Parquet footer pages in one shared leaf

- **Date:** 2026-10-28
- **Status:** Accepted. The owner accepted decision D7 of the
  [table-format Document alignment plan](../TABLE_DOCUMENT_ALIGNMENT_PLAN.md)
  on 2026-10-28, including this record.
- **Scope:** the Inspection Document pages that a table plugin draws for a
  held Parquet data file's checked footer. Source authority, funding sources,
  native admission and each format's supported profiles are unchanged.
- **Related:** ADR-0155 (format-generic plugins), ADR-0156–0160 and ADR-0175
  (page sections), ADR-0177 (figures, one picture, details), ADR-0188 (local
  table plugins), ADR-0192 (the shared Parquet footer protocol).

## Context

The neutral Parquet helper (`prisena-parquet-admission`, feature `physical`)
lends a table plugin a borrowed `FooterEvidence` for one held data file.
Delta and Iceberg each turned it into "Footer record #n" cards of `Debug`
text, in two ~700-line copies with different funding code. Paimon and Hudi
have no footer view. The Parquet plugin draws the same declarations as Row
Group and Column Chunk pages, built from its own inspection types.

Both copies already follow one discipline: everything the page owns is
borrowed from the checked footer or paid from the caller's original planning
P before it is allocated, and the page never reads the source.

## Decision

1. A new workspace leaf, `prisena-parquet-footer-document`, builds those
   pages. It depends only on `prisena-model` and on `prisena-parquet-admission`
   with `physical`. It performs no I/O. It holds no source, Session, Task,
   account or funding authority, and it never reaches a table provider or a
   format leaf.
2. A held data file has five pages, in the Parquet plugin's page grammar:
   - the **data file**: figures, the compressed bytes per leaf column, and
     its footer declarations;
   - the **physical schema**, a window of its nodes in depth-first order;
   - the **Row Groups**, with the compressed bytes per Row Group and a window
     of the listing;
   - each **Row Group**, with the compressed bytes per Column Chunk and a
     window of its Column Chunks;
   - each **Column Chunk**.

   Every value is a footer declaration. Statistics stay `NotCaptured`, and
   no Page level, stored Bytes, physical Preview, applied delete or logical
   row is drawn or inferred.
3. The consumer supplies two things through traits:
   - a `Payer`, which reserves each request from the consumer's own original
     P before the builder makes it, and may bracket each request for
     allocation tracing;
   - a `Navigator`, which mints page ids and deferred links. The consumer owns
     the operation id and its private request. Each page id names the member
     (and role), the page kind, the Row Group, the Column Chunk and the window,
     so one window never replaces another.
4. The builder's funding contract:
   - It makes every allocation through the consumer's model. A String is paid
     at its byte length, or at the counted length of formatter output written
     into an exact buffer. A Vec is paid at its typed `Layout` with fixed
     capacity, and never grows past it.
   - It makes at most `MAX_REQUESTS` requests per page, besides the
     consumer's own requests inside each of at most `MAX_LINKS` links. No
     single request exceeds `MAX_REQUEST_BYTES`.
   - A consumer derives its prior P admission from these bounds and its own
     per-link cost.
   - The encoded size is counted, without allocating, after the page is
     built, and checked against the frozen result bound before any result
     storage is reserved.
5. Source text longer than 512 bytes, or holding control characters, becomes
   Absent with a fixed reason. No truncated value is labelled complete.
   The builder refuses a footer beyond the helper's default schema, Row
   Group or column bounds, rather than allocating in proportion to it.
6. Delta and Iceberg replace their footer models with the leaf. Paimon and
   Hudi gain held data-file footer reads through it later, each under its own
   plan's source authority and gates.

## Consequences

- Held footers read like Parquet's own Row Group and Column Chunk pages,
  with figures, a picture, typed values and a Row Group → Column Chunk trail.
- Delta pays one request at a time from its existing footer planning owner
  instead of reserving a single prior quote. Its prior P admission stays a
  finite, named bound.
- The private `delta.physical` and `iceberg.physical` requests gain a column
  selector and new section names. Their page ids, Browser Mock recordings and
  footer tests change. Each plugin's scoped native footer gates run again on
  a Worker built from the change.

## Alternatives

- **Keep a copy per plugin.** Rejected: Paimon and Hudi would add two more
  copies of the same funding-sensitive code, and none would follow the page
  grammar.
- **Reuse the Parquet plugin's builder.** Rejected: it is built on the Parquet
  plugin's own inspection types, and a table plugin may not reach another
  format's leaf.
- **Serve footer pages as retained projections.** Rejected for the reason
  recorded against D8: a held footer is read on demand by a LiveRead, and its
  pages are small.

## Revisit when

- the helper admits Page headers, stored Bytes or statistics for a held
  member;
- a consumer needs a footer bound larger than the helper's defaults.
