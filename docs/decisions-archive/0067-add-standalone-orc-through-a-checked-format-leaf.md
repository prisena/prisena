# ADR-0067: Add standalone ORC through a checked format leaf

- **Status:** Accepted and implemented for local and contained-S3 prototype sources on 2026-08-24
- **Relates to:** ADR-0050 through ADR-0052 and ADR-0066
- **Remote status:** guarded exact-range adapter implemented; release acceptance remains pending

## Decision

Add `prisena-orc` as an explicit leaf Module. It owns ORC-native File, Schema,
Stripe, Column, Stream, Row Index, and Bloom evidence and the immutable checked
decoder handoff; it owns no Session, path authority, credential, Tauri command,
or DataFusion Run. `prisena-core` owns the source binding, Revision witness,
Open Attempt, final admission, and a private streaming provider.

The initial implementation pinned `hhhizzz/orc-rust` at
`78b735f292490e999164deda48afdcdeb129a92c` and the caller-destination LZO fork
at `c8d5ba03a8babbf782dcb27c24c6f9032069c0b9`. The 2026-08-24 decoder-security
follow-up supersedes that dependency pair: the application now pins
`hhhizzz/orc-rust` at `72e0363b74e1cba85d0368163ff72827d0c0cf7b`, which consumes
`prisena/lzo` at `066436897b8932dfa57b744a9ab4e8046b315d74`. Open reads Header, Postscript,
Footer, Metadata, and Stripe Footer, retaining one declared coverage record for
each Row Index or Bloom Stream but not their payload postings. Explicit Stream
Introspect performs the exact bounded reread and never
retains a complete Bloom bitset.

The shell exposes ten ORC commands and `orcFile` remains a closed Session kind.
SQL predicate pruning is unsupported; DataFusion residual filtering stays
exact. Local and frozen-closure remote Paimon ORC File References project the
same native hierarchy and may open an independent ORC Target. ADR-0071 allows
that prototype exposure without claiming ADR-0066's complete release gate.

## Evidence

The real `test-data/paimon/orc_append` child passes retained structure,
bounded Preview, Stream Introspect, streaming Query, and native WKWebView
acceptance. The debug app displayed 2 rows, 1 Stripe, 6 Streams and a completed
two-row `SELECT * FROM data` Run.

The 2026-08-24 presentation refinement reuses the Parquet presentation grammar
without reusing Parquet terminology: four Overview metrics, grouped native
evidence, virtualized/paged Schema/Stripe/Column/Stream collections, shared
Preview/Introspect actions, exact request lifecycle, and a direct
`Stream > Stored payload` child. One format-aware Data File Identity route now
serves Current Revision, Outline, Breadcrumb, and Manifest activation; the same
active identity also offers an explicit independent ORC Target. Explicit
`browserMock` fixtures cover this interaction in the web test page but do not
replace native acceptance.

A later 2026-08-24 refinement applies ADR-0045's Editor/Tool separation to ORC
without sharing Parquet's entry model. Stream identity, retained-sample status,
and index/Bloom counts stay inline. Explicit Introspect now also returns a
bounded page of exact ORC storage framing: compressed chunks, original framed
chunks, or one uncompressed extent. The discriminated ORC variant appears in
the contextual Physical entries Tool in the Bottom Panel. Every compressed
chunk is derived from its exact three-byte header and checked payload span;
decoded size remains absent rather than inferred. Stored payload stays the
Stream's direct typed child and performs no second read.
