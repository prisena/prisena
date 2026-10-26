# Bounded v6 COW selection over caller declarations

`prisena_hudi::cow_selection` implements a pure selection component using the
existing properties, timeline and commit modules and their one shared JSON
parser. It performs no I/O and has no SDK, provider, engine or native dependency.
Its result is an owned declaration arena, not an authoritative native snapshot.
COW and MOR remain the broader plugin targets; MOR and native rows are pending.

`quote(Input, Limits) -> Result<AllocationQuote, QuoteError>` examines bounded
counts and byte extents without allocating or parsing. `select(Input, Limits,
checkpoint) -> Result<OwnedSelection, Error<E>>` recomputes that admission before
its first allocation, runs private borrowed reduction and converts under the
quoted overlap. There is no public borrowed constructor or caller-supplied quote
accepted as payment.

`Input` supplies original properties bytes, immediate `.hoodie` members, the
actually observed `.hoodie/archived` namespace and a whole-table physical
inventory. Names, file/directory kinds, byte extents, optional completed payloads
and `truncated` flags are ordinary declarations. `false` proves no completeness,
path authority or physical identity. The caller must separately admit complete
actual source observations, held descriptors/revisions, no-follow paths, archive
absence/history closure, original Required/Discovery witnesses and final fences.
The leaf refuses omitted/reversed/duplicate declarations it can detect; it cannot
detect a caller inventing mutually consistent input.

## Narrow supported profile and reduction

Properties must declare table6/layout1/COPY_ON_WRITE. Parquet is the default;
an explicit base format must be uppercase `PARQUET`. The supported archive
property is absent or `archived`, resolved to the fixed metadata-relative
`.hoodie/archived`; the observed archive must be empty. No property supplies
filesystem read authority. Nonempty bootstrap source refuses. Dropped partition
columns accepts absent or exact decoded `false` only; `true` is unsupported and
all other present values are invalid. Escaped keys/values and duplicate-last
lookup use the actual properties decoder.

Completed `commit` supports only `UPSERT`; completed `replacecommit` supports
only `INSERT_OVERWRITE_TABLE`, and compacted metadata refuses. Canonical
requested/inflight/completed states group by action and lexical requested
identifier, including the v6 legacy `.inflight` name. A completed occurrence
resolves its pending markers. Distinct write actions at one identifier refuse.
Only an actual completed write chooses latest; clean timestamps and arbitrary
filenames cannot choose it. The empty-fixture result has no completed latest.

Reduction removes replaced file groups before adding writes. Empty overwrite
and later reuse of a replaced ID are covered; replacement is temporal, not a
permanent union of excluded IDs. Updates require their current active predecessor.
Missing selected current files refuse without an older-file fallback; obsolete
versions may be absent. Every supplied surviving base must match a completed
write declaration or an unresolved pending identifier. Older and newer unresolved
pending bases remain pending. Unknown controls, rollback/restore, archive
records, unsupported actions/operations, MOR/logs and unexplained bases refuse.
Clean member ordinals are retained without replaying unqualified clean payloads.

## Bounds, constructors and original failures

All limits only narrow, including zero. Fixed maxima are 128 active entries,
4096 physical members, 256 KiB aggregate supplied active metadata slices including
properties, 4 MiB aggregate active-name/physical-path bytes, 1024 groups, 4096
aggregate writes and replacements, 64 Mi metered work and 16 MiB quoted requested
heap. Aliased active payload slices are counted conservatively. Each active
name is at most 255 bytes; each physical path is at most 4096 bytes. Existing
properties/timeline/commit/JSON source, node, depth, string and work limits also
apply. Source size, logical work and heap Layout are distinct axes.

Count/byte/checked-Layout admission precedes property/payload comparisons and
allocation. Each actual commit decode receives the remaining aggregate writes,
replacements and work, plus its quoted component cap. Reduction scans, decoded
comparisons and conversion replay have metered conservative precharges. The prior
quote loops inspect only shapes bounded by admitted active/physical counts.
`QuoteError` covers policy/count/byte/arithmetic/leaf/heap refusal. `Error<E>`
keeps original properties/timeline/commit classes and offsets, allocation failure,
unsupported/incomplete/conflicting declarations and missing physical/payload
ordinals. Original callback `E` survives without formatting or cloning. Generated
failures use allocation-free enums; existing properties strings/error prefixes
remain in their actual prior quote. Caller callback/E storage, stack, allocator
internals, RSS and native AdapterFailure diagnostics are separate.

For actual array Layout `L<T>(n)`, let N/F be supplied active/physical counts;
A/G/W/R the configured active/group/write/replacement ceilings. Let P be the
existing properties prior peak, T the existing timeline prior peak, and D_i the
commit prior peak for every supplied active payload with per-commit writes and
replacements capped by W/R. Unknown/property/pending payloads are conservatively
included, without parsing to make the quote smaller.

```text
BorrowedReturn = L<BorrowedTransition>(min(A,G)) + L<usize>(A)
               + L<BorrowedSelected>(G) + L<PhysicalBase>(F)
Fixed = P + T + L<&str>(N) + BorrowedReturn
        + L<KnownWrite>(G) + L<KnownWrite>(W)
Owned = L<OwnedTransition>(min(A,G)) + L<OwnedSelected>(G)
        + L<PhysicalBase>(F) + L<usize>(A)
constructor_peak = Fixed + max(D_i, default0)
conversion_peak = BorrowedReturn + Owned
peak = max(constructor_peak, conversion_peak)
cumulative_requests = Fixed + sum(D_i) + Owned
retained_heap_upper = Owned
result_shell = size_of<OwnedSelection>()
```

The conservative all-constructor sum covers properties, names, timeline,
transitions, clean ordinals, current state, complete write catalog, selected and
physical classification arrays, plus one live decoder index/write/replacement
peak. Only one commit decoder is live. On private borrowed return the temporary
properties/name/timeline/current/catalog/decoder families have dropped; the four
returned borrowed arrays remain beside every new owned array during conversion.
Complete count, decoder-source association, locator/range/state checks and full
conversion replay-work admission precede its first owned reservation. Each Vec
reserves fallibly once and guarded pushes never grow. Failed reservations and
all observed cancellation/error prefixes fit these same peak/cumulative families.

## Owned arena and later native ownership

The immutable `OwnedSelection` exposes selected declarations, grouped transitions,
physical classifications, clean ordinals, actual completed latest, schema source,
work and quote/capacity audits. Its four private arrays hold fixed 32-byte inline
instant values and ordinary `TextRange`/`NameRange` source ordinals/ranges.
No heap String, source copy, self-borrow, decoder index, Arc, Job/runtime owner,
read grant or payment/proof token survives. Existing temporary properties Strings
are explicitly priced and drop before return. `retained_heap_bytes()` counts
actual surviving Rust capacities; `result_shell_bytes` is separate so an enclosing
Session counts it once.

`encoded_from`/`text_from` merely bounds-check whichever `Input` is supplied; they
authenticate no source. Physical ordinals are not SDK `TableMemberId`s. Native
integration must bind the arena to its exact actual captured sources/member map,
reserve the prior quote under original Open C, and retain the original source,
SDK, Session, Document, control/error and covering ownership through cleanup.
Actual source recursion/member/FD/budget limits must intersect before admission.
The current raw native capture tuple cannot become complete data membership by
setting a flag. Schema is an outer declaration or explicit absent/fallback need;
inner Avro/Arrow compatibility, checked Parquet, original Query P/W, drain/alias
lifetimes, terminal account-zero and native COW/MOR rows remain separate gates.

## Reproducible fixtures and current versus historical evidence

Seven original `apache/hudi-rs` COW v6 ZIPs at
`cc5365b59a4fc84051718fbb40abe2dd444ce0ba` bind exact properties, namespace and
whole-tree inventories and reviewed selected-path expectations in
[FIXTURE_PROVENANCE.json](checks/cow_selection/FIXTURE_PROVENANCE.json). Only
seven original properties files are added, under original ASF LICENSE/NOTICE.
The twelve original completed JSON payloads are reused from the existing commit
fixtures. Pending payloads are not copied or parsed; original pending names,
kinds and byte extents remain inventory inputs. All Rust fixtures are `cfg(test)`;
no normal fixture constructor, copied Parquet dataset or archived application V1
fixture is introduced. Expected selected paths are semantic regression oracles,
not independent Java/provider row-result evidence.

The reviewed owned source `bb923a3fd55c51fdef77e802f9722f2ef2c67c05815d6e37e855bc50996ff61c`
is adapted by crate-relative imports, the test-only fixture adapter and the one
existing requested-Layout allocator. Original properties/timeline/commit tests,
`properties.rs`/`timeline.rs`/`commit.rs`, allocator, historical record and root lock remain byte-identical.
Reviewed isolated packets and first-RED proofs remain preserved outside the repo.
Fresh Hudi 84 comprises original 56 plus 20 selection and 8 Layout/ownership tests;
JSON 21 stays unchanged. Tests cover replacement/empty overwrite/ID reuse,
older/newer pending coexistence, original seven selections, malformed/escaped
properties, source-independent ownership, exact retention, zero-allocation quote
and invalid shapes, allocation failure at every reached reservation, every reached
cancel prefix, cumulative overlap and original leaf/error classifications.

[Current source provenance](checks/cow_selection/SOURCE_PROVENANCE.json) hashes
the entire current Hudi and JSON crate trees and root manifest/lock/toolchain,
including every runtime, baseline/new test, fixture and verifier input. Both
fixture gates default to this current record and refuse current decoder changes;
they never fall back to accepted Git source. The byte-identical old
[recorded 56 provenance](checks/commit/SOURCE_PROVENANCE.json) remains historical.
Only explicit commit-verifier `--source-mode historical` validates accepted
`384af331` and prints `HISTORICAL ONLY / NO CURRENT-RUNTIME QUALIFICATION`.
Fresh 84 and recorded 56 are separate evidence.

From the repository root, with a small separate target directory:

```sh
cargo test -p prisena-hudi -p prisena-json --locked --offline -j 1
cargo clippy -p prisena-hudi -p prisena-json --all-targets --locked --offline -j 1 -- -D warnings
cargo fmt -p prisena-hudi -p prisena-json -- --check
python3 crates/prisena-hudi/checks/commit/verify_fixtures.py --upstream-root <inventoried-hudi-rs>
python3 crates/prisena-hudi/checks/cow_selection/verify_fixtures.py --upstream-root <inventoried-hudi-rs>
```

Without `--upstream-root`, only local fixture/source binds run and the COW gate
prints that original ZIP verification was not run. ZIP `__MACOSX` and `gold_data`
entries lie outside the selected table root and are never selection inputs.
With it, all seven exact ZIP
hashes, complete table-root member names/kinds/sizes/modes/content hashes and compiled input
inventories are checked. Neither mode extracts or materializes rows. The source
record qualifies pure leaf behavior only; it grants no original C/P/W, actual
native completeness, physical/schema or row authority.
