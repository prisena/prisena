# Held Hudi base-file footer pages

`hudi.physical` is one local LiveRead over a Parquet base file that the Open
holds: a frozen COW recipe's selected base files, or a MOR candidate's base
members. It draws that file's footer through the shared
`prisena-parquet-footer-document` leaf
([ADR-0233](../../../../docs/decisions/0233-build-held-parquet-footer-pages-in-one-leaf.md)):
the data file, its physical schema, its Row Groups, each Row Group with its
Column Chunks, and each Column Chunk, 32 records to a window. It reads only
the footer Metadata of that one member, under the helper's Hudi v6 footer
profile. It uses no Column Chunk, log file, provider, row, path reopen or new
source, and grants no row, merge or profile authority.

It is Hudi's first metadata Function, so the declaration gains the
`metadataPreview` capability. The read uses the Preview's local operational
profile (512 MiB, one active Job). It has Rust, Host, conformance and confined
checks for COW. The c0/f7 qualification predates it, and native acceptance is
outstanding.

## Links

The Open draws a "Parquet footer" link for each held base file, at Open, under
the Open's own payment:
- a "Footer" column on the COW recipe's "Selected base members" table;
- the action of each COW file slice page (`cow-slice-n`), while the Document
  has room for those pages;
- a "Footer" column on the MOR association windows: a link on each Base row,
  and the reason "a log file has no Parquet footer" on each Log row.

Each link costs at most `link_bytes()`: its descriptor's Box, every String of
the link and its descriptor, and its request map at the longest Revision. The
COW recipe, COW evidence and MOR evidence quotes add it once per base file
they can list (128, 32 and 96), and the allocator-measured Document tests hold
each quote. A test also measures one real link against `link_bytes()`.

## Request

The private request names `file` (the base file's ordinal in the captured
physical inventory, as the evidence pages list it), `section` (`file`,
`schema`, `rowGroups`, `rowGroup` or `columnChunk`), `offset`, `rowGroup`,
`column` and `revision`. An unknown field or another section name is
`privateSchemaMismatch`. Page ids name the file, section, Row Group, Column
Chunk and window: `hudi-held-data-{file}-{section}-rg-{rg}-col-{col}-window-{offset}`.

Before any Required or member read, in this order:
1. the operation and the request's size;
2. the actual local context and its account;
3. the owned Session and window;
4. the source authority: no credential, a local table root, and the Session's
   own source reference and root path, as Hudi's Preview and Query require;
5. the current-source binding;
6. the request's Revision equal to the Open's, else `sourceChanged`;
7. a selector on the leaf's grid, and a held base file at `file`;
8. the held extent equal to the capture's.

A change on disk after the Open is found by the reads and by the Required
verification, not by these checks.

## Original P

The callback admits one P on its actual Task. A pool without room is
`queryMemoryExhausted`. The admission is the sum of:

| Family | Bound |
| --- | --- |
| P and read controls | `QueryPlanningOwner::control_bytes` and `QueryTableReads::control_bytes` |
| Required verification | twice the source's `required_verification_attempt_bytes`: one remembered failure overlapping the final attempt |
| Helper | `PhysicalLimits::hudi_v6_cow().max_working_bytes`, the helper's inherited joint ceiling |
| Page model | `upper_bytes::<PlanningLease>` over 1,194 requests, the largest one request and the first error's storage |
| Request decoding | 36 bytes per request byte, plus the serde error's owner and its fixed field-list text |

This is a ceiling to admit, never credit to spend. Decoding, every footer
read, every helper working request and every page request each pays its own
bytes from this P before it is made.

Reads are Metadata only. Hudi writes larger footers (bloom filters, the Avro
schema) than the default profile admits, so `metadata_bytes` is the Hudi v6
footer's maximum input (512 KiB) plus 12, and `data_bytes` is 0. The helper
runs with `PhysicalOptions::hudi_v6_cow()`, as Hudi's own row reader does. The
source refuses, before any read:
- a range that is not framing or footer, such as a Column Chunk;
- a range longer than one read quantum, or past the member's extent;
- scratch smaller than the SDK's read storage.

The page model is Paimon's: the leaf's 512 own requests and 68 links of ten
requests each, plus the page id and the envelope; request maps of at most six
fields; the first error's bounded storage.

The data file page leads back (D21). A COW base file's page offers its
slice's rows (`{ "slice": n }`), then "File slice": the slice's own page when
the Open gave it one, else the Slices window that lists it. The Session keeps
which, as `cow_pages`. A MOR base member's page opens the associations window
that lists it. Every target is a page the Open's Document lists.

## Result, drain and failures

The encoded page's length is counted on serde's write path without
allocating, checked against the frozen payload bound (`resultTooLarge`), and
written to the LiveRead result receiver, which pays its own owner. The
prepared footer drops before the final fence. On every outcome the reads
close and drain. Success needs the final Required verification, no data bytes
and nothing in flight; the P, Session and request then drop before completion
and mint.

The first cause decides the failure:
- cancellation is `canceled`;
- a source error keeps the SDK's own failure, so a grown base file or a
  rewritten Required member is `sourceChanged`;
- P capacity is `queryMemoryExhausted`, a foreign account
  `queryAccountInvalid`, any other P failure `hudiBudgetExceeded`;
- an IO error is `sourceReadFailed`;
- anything else is `hudiPhysicalFooterRefused` with its subject.

## Checks

- Plugin unit tests: the closed request, the longest request within its bound,
  distinct page ids, one real link within `link_bytes()`, and every page of a
  real Hudi v6 base file prepared from memory under the Hudi profile. The
  Document tests check the recipe's Footer column and the slice actions over
  the original fixtures, and the MOR maximum shape's Base links and Log
  reasons, each within its measured quote.
- [Plugin-owned Worker Host tests](host_tests/footer_host_tests.rs) on the
  composed v6 COW table:
  - the recipe link and the slice action open the same page, whose Rows are
    the base file's own and whose schema keeps the `_hoodie_` columns;
  - the schema, Row Groups, Row Group and Column Chunk pages lead back to the
    file, metadata only;
  - the data file page offers the slice page's own rows read, then that page;
    the Slices catalog lists the same two links, and the landing bar opens
    the file group's page;
  - each refusal fails alone, then the same Session reads;
  - a grown base file and a rewritten Required commit are `sourceChanged`,
    then a new Open reads;
  - cancellation has no result, then the same Session reads;
  - the actual P, Task and account retire after each read.
- The operation conformance case reads the footer through the real runtime,
  and a new confined gate reads it through a branch-built `hudi-development`
  Worker.
- MOR: the MOR rows gate now reads each held base file's footer, but it needs
  the inventoried hudi-rs archive (`PRISENA_HUDI_UPSTREAM_ROOT`) and has not
  been run with this change.
