# Delta held checkpoint rows source continuation (2026-10-26)

This source-only continuation is based on `88552b375e6b76488f6f76ba116507538852cee1`.
The new Rust and all new tests are **UNCOMPILED / UNRUN**. Prior JSON-tail,
constructor, metadata and row evidence keeps its original source identity.
The pull-request record owns later exact-source execution and review. Normal
Delta declarations and policy remain metadata-only: no Engine/Rows/Some is added.
This finite NoDV/NoMapping/NoEvolution family is not complete P4 or a new C/P/W
qualification. DV, mapping, evolution and the other approved semantic scope remain.

## Original capture and authority

The original Add model retains `Option<BTreeMap<...>>` at JSON/typed-checkpoint
capture: absent or null is `None`, `{}` is `Some(empty)`. Remove/sidecar/root tags
keep their previous map contracts. The existing reducer and capture meter still
own parsing, paths, values and first errors. File Properties reports absent/null
as absent, and a declared empty map as count0. Every Add `.len`/iteration/copy
uses its actual map, rather than Option's0/1 iteration/count. Retained audits use
the actual new DeltaFile Vec Layout and the existing declared-map policy envelope.

Immediately after closing the genuine checkpoint base and before replaying a
JSON tail, the same reducer prepays and retains `DeltaCheckpointState`: actual
Protocol, id/schemaString/partition-column subset, format provider/options and
configuration. This is expressly not complete base Metadata: name, description
and createdTime are not copied into this subset; the original captured members
remain retained. The current complete Metadata continues to come from replay.
No base value is replaced with a current value, default, mutable bool or JSON row.

The native caller borrows its immutable original CoveredSession, unique original
RecipeBinding/member id, exact captured bytes and held witness. All roots, parts,
sidecars, tail commits and active data files remain Required. No file reopens or
second checkpoint decoder appear. Checkpoint Adds retain true `(version, member,
physical row)` origins with unknown original Add version; JSON origins use their
actual Version and physical line including blanks. JSON original path and tags
presence are compared to the held source line. Typed Parquet optional tags come
from that original capture; no purported source JSON is synthesized.

## Exact recipe and bounded source invoices

The same official constructor receives genuine checkpoint parts and only the
actual contiguous tail. A base-only table has no fabricated v0/latest commit.
The source family admits roots R1..32, tail T0..64, sidecars S0..32 and the existing
128 metadata-member ceiling. Parsed roots+tail are at most96. Original JSON root
and tail bytes together stay within32KiB; original Parquet members stay under
existing leaf checkpoint/physical ceilings. Up to16 active Adds and the existing
flat boolean/int/long/string/binary and optional String partition family remain.
Protocol is exact1/2 or checkpoint3/7 with `v2Checkpoint` and optional writer
`domainMetadata`. Current properties are the explicit known neutral checkpoint,
appendOnly=false/true, disabled CDF/DV and mapping=none forms. Checkpoint intervals must also fit the locked parser's positive i64 domain,
so an overflowing u64 cannot fall through into an unpriced unknown-property map.
Unknown properties remain outside this native constructor family. Actual feature String extents and
configuration entry/key/value extents are included before typed copies. Actual
base and current format/configuration both have to be reader-neutral.

Locked `buoyant_kernel0.28.1` is used throughout (source0.22.2 is not evidence).
`path.rs::try_from`, `LogSegment::try_new` and core `reconciled.rs` derive these
separate requests; the original public seven-component calculator is unchanged:

| Request family | Source-derived checkpoint history |
| --- | --- |
| ParsedLogPath Vec bodies | native exact T and R, core clones exact T and R: `2*(T+R)` typed slots |
| Member URL clones | two per original root/tail (core listed clone and core reparse), plus three latest-tail clones iff T>0 |
| Filename + extension | three per original root/tail, plus three latest-tail copies iff T>0 |
| Suffix Vec histories | original+reparse per root/tail: JSON1/classic2/UUID3/multipart4 logical suffixes, plus latest reparse1; selected Vec growth is explicit |
| UUID temporary strings | two36B requests per genuine UUID root (native parse and core reparse) |
| URL joins/root paths | each real naming family's Url::join growth, original root/log-root work, core comparison root and selected configuration/materialized-root clones |
| Sidecars | borrowed exact original bytes/witness; never fake ParsedLogPaths or commits |
| JSON Add scratch/path copies | actual JSON-origin active Add count only; selected physical lines are distinct and their lengths fit aggregate original JSON bytes |

`CheckpointRecipeLayout` is pure reflection, not admission. Direct C, kernel
metadata P and DF metadata P have explicit checkpoint counterparts. The JSON
public native APIs retain their1..64 domain and the full e5bd direct DF getter
regression. The actual Scope scan and FileSource metric/control paths select
from the same sealed original recipe and stored input dimensions, without
repeating a process-history diagnostic check or constructing a replacement Task.
The original owner/receipt, original P/C/W, source drain, value last-alias and
final Required fences remain unchanged. Policy ceilings remain ceilings; their
unused capacity pays no unlisted request.

The two actual LogSegment validations each eagerly create a23B no-files String
on success. A root ancestor named `_delta_log` instead makes genuine checkpoint
ParsedLogPaths Unknown and fails at the first45B checkpoint-type String before
those calls. Complete original part/version/count and contiguous tail checks
exclude formatted count/gap/end diagnostics; checkpoint's own maximum is
`max(45,2*23)=46`. JSON retains Root's independently explained `max(47,46)=47`.
All actual new static native member/origin errors retain their first cause and
are included in the native first-error prefix. This does not recycle the old
JSON mutual-exclusion proof for a different base.

## Written tests awaiting execution

- Original JSON absent/null/empty/nullable tags and original typed-cell optional
  maps; truthful Document presence and retained audit; copied base subset and
  original pre-copy invoice; unsafe base format/configuration refusal.
- Pure checkpoint C/kernel-P/DF-P domain and recipe-family regressions, including
 128 metadata members and mismatches/0/one-over; legacy JSON64/65 stays distinct.
- Actual ordinary Host with genuine classic, multipart, V2 JSON/Parquet sidecar,
 UUID inline and classic-name V2 bodies, each base-only and with contiguous tail.
 Real Parquet files have distinct37/513/1025-row geometry and independent sum/
 sorted-window oracles; intentionally false Add stats never supply the oracle.
 Repeated COUNT/SUM/window uses default8192/automatic partitions and the existing
 original central Query wrapper. Genuine empty base/tail returns COUNT0 and no
 manufactured file/carrier row.
- Reuse of the actual central-Job ConstructorQuoteAdapter/TLS for exact C q and
 q−1 before construction on genuine base/tail checkpoints, preserving source,
 seed owner, final Required, last-payment/Job cleanup and FD assertions.
- Every Required root/part/sidecar/tail/data mutation remains stale after byte
 restoration until new Open; missing part/sidecar/data or an internal tail gap
 cannot silently fall back. Restored new Open recovers in the same actual Host.

No new compiled Layout, allocator, private bootstrap, cold-child, native app or
full source-budget qualification is claimed by this document. Source/cohort,
locked dual core modes, actual native/Host tests and strict gates must execute
on the combined source before any new acceptance can be recorded.
