# Retained Query value ownership: component verification

The shared Query/SDK/Worker prerequisite in
[ADR-0220](../decisions/0220-retain-original-query-value-owners-through-result-encoding.md)
keeps an original admitted value-only hold through retained rows, an empty typed
schema, trimming and Results IPC encoding or failure. Source stop, actual drain,
Required final verification, original Task/payment and terminal account-zero
remain separate and retain their order. No production guard opts into Some in
this change; existing production callers retain the default None behavior.

## Source binding and review

The reviewed code was committed as
`5175c35b46cd7003425073a0d6cf5058fe832961`, then integrated with published main
`3b216dc4ea9e31bce105fe340cce7e424e4b91cf`. Seven of the eight changed Rust
runtime/test files remain byte-identical; SDK `adapter.rs` changes only its ADR
reference comment. The unpublished decision was renumbered to 0220,
changing only its heading and references. Published standalone-lease decision 0217,
DuckDB dependency proposal 0218 and P3 neutral-binding reservation 0219 are preserved,
as is every published decision body including 0216. The next unreserved decision
is 0221. Main's descriptor/scratch, standalone-lease and COW leaf changes are retained;
no runtime conflict or dependency/pin change was introduced.

Independent review found one missing transparent forwarding hook in the
preparation test guard; its repair and a real original-P Some-owner regression
are included. That test proves the value hold survives wrapper/binding/Task/
runtime destruction and then reaches pool-zero. No unresolved component findings
remain. Source-equivalence and final input hashes, exact commands, logs and
compiler-origin records are retained in the local verification packet.

## Actual post-main component gates

All commands used locked/offline Cargo, jobs2, dev/test debug0 and incremental0.

| Gate | Actual result |
| --- | --- |
| `cargo test -p prisena-query --lib` | 75 passed, 0 failed, 2 ignored |
| `cargo test -p prisena-plugin-sdk --lib` | 135 passed, 0 failed |
| `cargo test -p prisena-default-worker --features plugin-parquet,query --lib query_` | 96 passed, 0 failed, 16 ignored |
| Query/SDK/Worker all-target Clippy, `plugin-parquet,query`, `-D warnings` | Passed |
| Inherited plugin registration, Rust schemas/TS wire validators and engine-free Host graphs | Passed |
| Rust format, local links and diff checks | Passed |

The Worker feature pair is explicit: plugin-parquet alone does not enable the
preparation/Query resource harness. Tests cover retained clone/slice, trim-to-empty,
empty schema, actual IPC schema/batch/finish writer failures, frame refusal,
planning/execution/final-fence failure, interrupted drains, and plan/value/payment
Drop order. A real never-polled preparation regression first failed; grouping
DataFrame before owner in one private future input repaired it. Original callback
and source error semantics are preserved.

A shared target reused other worktrees' local SDK/Host artifacts despite Git
source guards; those earlier runs are retained as observations and do not qualify
this source. The final target is dedicated to this worktree. Before its fresh
cohort all 36 metadata-selected source==None packages within this repository were
cleaned, including workspace and vendored path patches; immutable external
registry/Git caches were retained. Post-main changes then rebuilt normally in
that same isolated target. Compiler artifact manifest/source paths are checked;
Fresh reuse requires a unit already rebuilt in the isolated cohort. The 69 distinct
reached local depfiles contain no foreign worktree or primary-checkout paths.
Existing dependency/linker/future-compatibility warnings remain in logs; affected
strict checks exited 0. No artifact, log or target directory is committed.

Main's standalone-lease admission, SDK manifest field, checked descriptor delivery
and generated declaration/wire fields are inherited from published 3b216dc4 and
remain governed by [ADR-0217](../decisions/0217-admit-declared-standalone-file-read-leases.md).
Its seven production policies remain absent. Registration, schema/validator and
Host-graph checks above validate that inherited composition; they are not fresh
native lease acceptance. This retained-value API adds no declaration or wire
field and grants no additional source scope.

## Pending application and row acceptance

Fresh full workspace/selection gates and a matching app/Worker build at the final
source, plus native Query/cancel/recovery/retained-Run smoke, are **PENDING**.
These component results are not native acceptance and do not relabel any older
native source. The draft PR remains gated on fresh application qualification.

This hold does not attach original W to arbitrary escaped bare Arrow/SchemaRef
aliases or fund a physical reader. Public raw extraction needs independent
covering owners. Original C/P/W construction/overlap, complete actual source and
history closure, held member/revision identity, schema/physical readers, provider
adoption and native COW/MOR rows remain required separate work. This prerequisite
adds no source, Preview or row authority.
