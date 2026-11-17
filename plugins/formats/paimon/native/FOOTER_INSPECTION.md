# Held Paimon data-file footer pages

`paimon.physical` is one local LiveRead over a data file that the Open holds
for rows: an append table's files, or a primary-key table's base files. It
draws that file's Parquet footer through the shared
`prisena-parquet-footer-document` leaf
([ADR-0233](../../../../docs/decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)):
the data file, its physical schema, its Row Groups, each Row Group with its
Column Chunks, and each Column Chunk, 32 records to a window. It reads only
the footer Metadata of that one member. It uses no Column Chunk, provider,
row, path reopen or new source, and grants no row or profile authority.

The read uses the Preview's local operational profile (512 MiB, one active
Job). It has Rust, Host, conformance and spawned confined checks. Native
acceptance is outstanding; the 4719 record does not cover it.

## Route and request

- An active data file's page under Data files links "Parquet footer" when the
  Open's row admission holds that file. A metadata-only table has no link.
- The private request names `entry` (the file's manifest entry ordinal, as
  the Data files page lists it), `section` (`file`, `schema`, `rowGroups`,
  `rowGroup` or `columnChunk`), `offset`, `rowGroup`, `column` and `revision`.
  An unknown field or another section name is `privateSchemaMismatch`.
- The request stays in the native crate, as Delta's and Iceberg's do: its
  section names are the leaf's, and the schema export may not compile the
  leaf.
- Page ids name the entry, section, Row Group, Column Chunk and window:
  `paimon-held-data-{entry}-{section}-rg-{rg}-col-{col}-window-{offset}`.

Before any Required or member read, in this order:
1. the operation and the request's size;
2. the actual local context and its account;
3. the owned Session and window;
4. the source authority (a local table root with the Session's source
   reference) and the current-source binding;
5. held row bindings, else `held-data-files`;
6. the request's revision equal to the Open's, else `sourceChanged`;
7. a selector on the leaf's grid, and a held entry;
8. the binding's extent equal to the capture's.

A change on disk after the Open is found by the reads and by the Required
verification, not by these checks.

## Original P

The callback admits one P on its actual Task. A pool without room is
`queryMemoryExhausted`. The admission is the sum of:

| Family | Bound |
| --- | --- |
| P and read controls | `QueryPlanningOwner::control_bytes` and `QueryTableReads::control_bytes` |
| Required verification | twice the source's `required_verification_attempt_bytes`: one remembered failure overlapping the final attempt |
| Helper | `PhysicalLimits::default().max_working_bytes`, the helper's inherited joint ceiling |
| Page model | `upper_bytes::<PlanningLease>` over 1,194 requests, the largest one request and the first error's storage |
| Request decoding | 36 bytes per request byte, plus the serde error's owner and its fixed field-list text |

This is a ceiling to admit, never credit to spend. Decoding, every footer
read, every helper working request and every page request each pays its own
bytes from this P before it is made.

Reads are Metadata only: `metadata_bytes` is the footer's maximum input plus
12, `data_bytes` is 0. The source refuses, before any read:
- a range that is not framing or footer, such as a Column Chunk;
- a range longer than one read quantum, or past the member's extent;
- scratch smaller than the SDK's read storage.

## Page model

- **Requests.** The leaf's 512 own requests and 68 links of ten requests
  each, plus the page id and the envelope: 1,194 in all. A link pays its
  request map, that map's validation scratch, its id, title, kind, icon,
  function and descriptor Box, and a data file page action its own label
  and icon.
- **Ways back.** The data file page offers the file's own rows (`{ "entry":
  n }`) when its Data file page does, then that page ("Manifest entry"), the
  same id, title and request the Data files listing opens (D21).
- **Largest request.** The leaf's 9,216-byte bound, a request map at a
  128-byte revision, four times the 256-byte longest private request (the
  validator's scratch), or a descriptor.
- **Request maps.** One SerializeStruct of at most six fields, priced as the
  larger of one BTree node and an IndexMap of six entries and eight raw
  buckets. Its key, section and revision Strings and five decimal Strings are
  paid with it.
- **First error.** One Document error, its JSON or IO classification, its
  native copy and its message Box. No source text or error chain is kept.

## Result, drain and failures

The encoded page's length is counted on serde's write path without
allocating, checked against the frozen payload bound (`resultTooLarge`), and
written to the LiveRead result receiver, which pays its own owner. The
model's leases outlive every value they paid for, and the prepared footer
drops before the final fence. On every outcome the reads close and drain.
Success needs the final Required verification, no data bytes and nothing in
flight; the P, Session and request then drop before completion and mint.

The first cause decides the failure:
- cancellation is `canceled`;
- a source error keeps the SDK's own failure, so a grown held file or a
  rewritten Required member is `sourceChanged`, as is the SDK's own
  source-changed refusal;
- P capacity is `queryMemoryExhausted`, a foreign account
  `queryAccountInvalid`, any other P failure `paimonBudgetExceeded`;
- an IO error is `sourceReadFailed`;
- anything else is `paimonPhysicalFooterRefused` with its subject.

## Checks

- Plugin unit tests: the closed request and its refused earlier names, the
  longest request within its bound, distinct page ids, and every page of a
  real official append data file prepared from memory.
- [Plugin-owned Worker Host tests](host_tests/footer_host_tests.rs):
  - every held file of the append, MOR and DV tables, metadata only and with
    no new source FD;
  - the schema, Row Groups, Row Group and Column Chunk pages, each leading
    back to its file;
  - each refusal failing alone, then a read of the same Session: unknown
    entry, off-grid window, a Row Group or Column Chunk past the footer, a
    stale revision, an earlier section name, an unknown field;
  - a grown held file and a rewritten Required member as `sourceChanged`,
    then a new Open;
  - cancellation with no result, then the same Session;
  - the actual P, Task and account retired after each read.
- The operation conformance case reads one footer through the real runtime.
  The spawned confined gate reads every held footer of each table through a
  branch-built `paimon-development` Worker.
