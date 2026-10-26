# Official Java partition BinaryRow/path observations

`oracle.json` is the unchanged actual output of the pinned Paimon 2.1 helper.
Its 108 cases include 104 within the proposed bounded scalar profile and 4
nonlegacy DATE observations outside 0001..9999. The latter remain official
behavior evidence, not required Rust support. Two separate `negativeCases`
record actual empty-default path refusals. `PROVENANCE.json` binds the helper,
loaded classes, nine JARs, tools, temporary run and literal oracle.

The schema describes full source fields; `partitionFields`, `values` and the
BinaryRow wire use only ordered `partitionKeys`. Paths retain the official
trailing slash; `partitionName` is a distinct official output. Runtime values
include exact JSON i64 numbers and are trusted test data, not WebView payloads.
No data files or application/provider/native row authority are established.

Regeneration instructions are in the Java writer spike README. Generate into
a fresh temporary directory; verify identities and review semantics before
explicitly replacing these tracked artifacts. Expanded machine classpaths
remain in temporary run evidence only.
