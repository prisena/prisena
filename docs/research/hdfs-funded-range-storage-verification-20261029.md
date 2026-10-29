# Funded range storage source verification

Parent5496a9e3fd7e4e4dea39bed2c2c6e8ec60b41b05 contains original reading live
escrow. This four-file increment installs patch
8e079ff8c7a2f1f08afe77039743af9746d0fc4b8a20e9373fc162ba3358661c.
All input and resulting sources matched the independently reviewed final
candidate. This supplies local subdivision/storage code awaiting authentic
original Host-debit import; no cross-process Host loan is installed or acquired.

## Source identity

- SDK range_storage.rs:
  1588f853c61f2d2b1c154a2bd2cc8e890f1503b7dd0e2eb5ed6722c01ebdeb82.
- Runtime source_range.rs:
  7909b93aa488f903fdcd2ce7c204506082b195c16a38482b1d560a031dac8d89.
- SDK range_channel.rs:
  153246cd647a0940900ab3a215f0cbcf867d7839e38036cf227373eb1c944f36.
- SDK lib.rs:
  8fe14f81b1e03f0fe0483cab588cd8c69dd67d2444895a84633cb8324bad8504.

Pinned bytes1.12.1 production ownership source is
  eee15c02105022837d6ed01c6863fee58802ce7bd7c300e158521c9ae61257fc.
Its actual From<Vec>, Shared, promotion/unique/drop paths were inspected. No
provider/upstream test semantics or stopped protocol source was inspected.

## Concrete ownership and closed native authority

Runtime's `ImportedHostFormatPartition` has private fields and no constructor,
Clone, Default, decoder or Budget conversion. There is no production instance.
Shape/deadline accessors grant no actual Host credit/source authority. Existing
Worker supply still refuses. The real native factory must authenticate the
original actual Job/account/Task, complete source/witness/current authority and
original Host debit before creating a future import; equal resource identifiers
alone do not authenticate any of those facts.

The registry uses the existing actual SDK `QueryWorkingOwner`, TaskContext
resource validation and `reserve`; W retains its original P. Actual Local tasks
use the existing Local encoding-scope W bridge, rather than an ordinary Query
pool. No alternative Task, pool, account or global is created. Native original
Job/source binding remains separate from resource-context equality.

Private Format and Quarantine capacity checks retain their actual original
subdivision loans. Construction permanently withholds Format control. Each
named channel and payload pays its exact selected original W quote and matching
local subdivision before construction. These loans cannot create/increase or
refund the Host escrow, assign transport shares or issue a JobAck/EOF receipt.
The original16/128/256 MiB caps and source authority remain unchanged.

Concrete mutable quarantines are private. Binding is one-use and compares the
complete immutable Client FrozenSource. Only the named channel exposes reads:
actual read_into, exact body/token validation, seal and post-seal native
current-authority check remain one trusted SDK transaction. This resolved an
independent P2 finding where an earlier public seal could accept a reused token
with caller-supplied same-range bytes. The existing generic trusted-buffer seam
is unchanged; no digest or new trust policy is invented.

## Physical storage and release

Raw data/slots use prepaid checked nonzero exact Global Layouts. Data is fully
initialized; Slot constructors are infallible. Vec takes sole allocator-matched
ownership with exact len/capacity, avoiding a post-reserve capacity excess. Null
raw allocations return a bounded funding error. Recoverability is limited to
these raw allocations: Arc, std Mutex and bytes Shared retain their existing
infallible allocator semantics.

Vec becomes Bytes without copying. A private first clone forces the one pinned
Shared promotion before publication; its24-byte selected layout is prepaid.
The complete full-range Bytes stays in a private fixed-capacity registry. Only
an actually unique anchor is removed under an exclusive lock; outside the lock,
complete Bytes/backing/Shared destruction precedes both original loans.
Provisional guards preserve that physical-bytes-first order. This uses no
Bytes::from_owner callback or guessed payload-Arc count.

Private State strong aliases expose no Weak/raw Arc. Its final Arc::into_inner
frees ArcInner, then State destroys its actual Slot Vec and selected warmed
Darwin Mutex backing before construction W retires. Lost keeper/remaining
aliases conservatively retain actual original W/P and self-retained anchors;
retirement refuses outstanding slots/loans. No hidden task/timer reaper exists.

Selected named quotes include overlapping quarantine/publication/Bytes controls.
They are not a complete compiler frame, allocator-native/platform or RSS bound.
Arrow's extra control/owner allocations require separate original constructor
payments; Bytes uniqueness alone does not prove their retirement. Canonical
value ownership, actual engine/source join, Job zero, final native receipt and
Host refund remain distinct unfinished gates.

## Checks actually performed

Locked/offline Rust1.98.1, one job, incremental0:

- SDK/runtime production check0; log SHA
  4ec21708dcfefbfa23f289eb69464dfb252e46d913559ba6e915fc948a1bb251.
- Exactly two SDK allocation helper tests execute and pass; log
  1074a8d106b384ecc9f36f890cfa0a6e78f226d18d72a959383b52cecaf90266.
  They check initialized exact capacity, alignment and actual zero-copy Vec/Bytes
  promotion/uniqueness. They construct no Host import, Task pool/fake payer,
  native source or receipt and do not qualify full anchor/payment/native behavior.
- SDK/runtime strict production Clippy0; log
  2aac17d64856ba3aa2d19e47c487b376fba3a47163aa743575edd6e21e9694f1.
- SDK unit-test-target strict Clippy0; log
  5ca3ee555d5babf68a6f2edc47be52e44ad58e7608b8593bf37b8860a2a7da31.
- Production Parquet/Query/Generate Worker check0; log
  d37467439d5ac3ef8c061c28565da1a03d19222527b98f1913e3792c331a93ec.

Production Worker strict Clippy0; log
c15b438e912f07d676be2274224d8923afa9618fd4645dd23d4d99395a362a83.
Canonical wire:check0 and all eight engine-free Host/schema graph cases pass;
logs e1c8409db409ef2a42c7c242d95ce95d9f8f0fb837d6f04856ebd583fd0adb22
and a2c989b2684807916ba9db606709af7003c33602e12733d5eb4804c2fdde7b94.
All four Rust files pass rustfmt, whitespace checks pass and actual compiler
Cargo-home Bytes production source exactly matches the independently reviewed
source. Root locks, current Host/reading account, contract and capabilities stay
byte-identical to the parent.

Two final exact-source independent reviews found no remaining P1/P2 after the
private-API correction. This source adds no dependency/package, Tauri capability,
WebView DTO, client JVM or MIT/Heimdal path. Contract source/BUILD_ID stays at the
previous54f016c3833627e3; this is not a library hash attestation or verified native
artifact pair. No runtime HDFS/source, native vault, Docker/auth or stopped
fault/replay/tamper/stress/sanitizer workload ran. Manual native credential
acceptance remains deferred. Application directory/Parquet/Preview/SQL remains
unavailable pending real source/import/producer/final-retirement qualification.
