# Pure Rust service-only Reader capsule — staged verification

This change is source/compile work on top of Reader foundation Draft PR891,
base `b861676fe0b57cf6910de51b0fcc10d395aa854f`. It enables no application HDFS
action, native private-supply caller or Reader source. Native input Draft PR877
and its positive manual vault gate remain unchanged.

## Exact concrete source and source review

The contract's `hdfs_reader_supply` is a positional private binary codec with
complete frame cap 16 MiB, at most 65 exact endpoint/service members, ticket
1..64 KiB, client/service canonical spellings at most 1024 UTF-8 bytes and
actual ticket/key type20 with32 key bytes. It retains full original startup
Correlation, build, bootstrap digest, supply nonce and local deadline. Expected
independent principals, endpoint/service membership, issuer/local validity,
counts, reserved fields and trailing bytes are exact; no free profile/cache/
path/KDC locator is accepted. These bytes are never a WebView DTO.

Core's `hdfs_reader_export` pays scratch and the complete secret output owner
through the same original OperationAccount Kerberos dimension before copying.
Auth's `reader_supply` binds its paid receive owner to correlation/nonce/deadline
and burns the slot on the first import attempt. It performs full codec, independent
identity and every ticket DER preflight before materializing any credential,
then reserves and imports the complete set or returns no set. Frame/credential/
collection destruction precedes payment release. Subsequent borrowing repeats
current/local/issuer checks. No keytab, TGT or raw Credentials is exported.

ReaderFunding remains a mandatory authenticated original Host partition with no
implementation. It cannot be supplied by a Reader-local Core/global singleton.
This is concrete codec/import code with an unimplemented native composition, not
claimed cross-process enforcement. It is not the complete source/witness/access
or block-token envelope and creates no final Host receipt.

Independent review of exact v2 source/index
`a95bb3d66b3f448ea078d99ffb20985b5213251a1d72afbc3e42cdc8fabd8a9b`
found zero P1/P2. Report SHA256:
`d82a2d658416266d02dfde66df45f93e16073793d961d5b001d3d9e97714d7b1`;
facts `4ec89107d2d1a95bf45e1e7473cf67012a34023491b5efe26c2bc9b9cb9d83fa`.
It covers exact preflight/ownership paths, not native authority or a complete
memory/cohort qualification. Provider semantic inspection was limited to explicit
controlled production files, byte-split before any test marker; original tests/
fixtures remain opaque copy/hash bytes and were never run.

## Complete maintained provider refreeze

Provider v8 retains the service-only borrowed view and allocation-free checked
preflight. The old validation/copy bodies remain intact. It corrects ten actual
v7 production MSRV diagnostics with equivalent fixed-divisor predicates and
complete fixed-width chunk iteration, preserving the declared Rust1.85 floor,
manifest/features/dependencies, algorithms, IO and numeric quotes. This source
review does not imply unchanged codegen or complete bounds.

Full inventory `cd1be9b2f952e6004fcd61c78b676e09faa29b4d29336c0952893abc69b68438`
binds full patch `866e8c971774de9171d8ffea198b3b780d43b7f9a2d3ec6e1dd52dbd7fac8ec6`.
The exact516,135-byte original archive SHA256 is
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`.
The complete verifier and fresh archive-plus-patch reconstruction pass:143
published files,25 controlled additions and2 control files,170 files and
4,742,998 bytes within8 MiB. There are13 changed published files; v8 restores
three files completely to original bytes. Original manifests/licenses/history,
member set, modes and test/data bytes remain preserved. There is no recursive
v6/v7 history copy; immutable Git f9f2847197240327ef70702e81594b80adc68772
retains the historical source and published proof.

Independent finite review of the ten MSRV corrections reported zero P1/P2,
record SHA `67f949b36b0f24126f31682ac03693d2cb009dfd74772a7a0bcb17b5137020e9`.
Semantic review used guarded production prefixes. The two profile sites used
only explicitly authorized actual non-test compiler primary spans and bounded
continuations; all other bytes stayed opaque and identical. Full archive/patch
handling is mechanical copy/hash/mode/diff. No original test or example ran;
this does not claim zero test contact throughout the historical conversation.

Historical HOST_WORKING_BOUND remains unchanged at
`00435b38c8cffca573b4871da8018e90d3a50cc85817a75dcb97888ea22c017a`.
It does not qualify the new source, encoder/import/future/caller or native role.
The10 MiB Working,16 MiB Kerberos,128 MiB Job and256 MiB aggregate stay unchanged.
A hidden unbounded path still blocks activation; no old proof is transferred or
allocation reclassified to make the limit pass.

## Actual compile, strict and nonsecret codec gates

The earlier fresh source snapshot compiled reviewed v2 unchanged; Core/Auth/
FormatContract production --lib check and project strict Clippy passed. Full
offline metadata added only Core→Auth and Auth→FormatContract/zeroize edges.
All834 package identity/source/checksum tuples match the base; current lock SHA
is `332310f547188e08aacda549a0307a7b33f37dba9b4874ff88eb8a48d7bd2d18`.

The actual installed v7 production check passed, but the full-provider driver
with true package MSRV1.85 failed with ten incompatible_msrv diagnostics.
Preserved failed log SHA:
`e90f426daca205146645ac4196ca5aacdef54b2730833aa3d0885e89e68e64ff`.
Historical lint zeros do not turn that run into a pass. v8 fixes and refreezes the
exact reported production sites, without floor raises or lint suppression.

The actual installed v8 checks then passed, with all247 monitored source/docs
files identical at the post-compiler fence:

- Root production Core/Auth/provider --lib check0; log
  `40c5ae0c8b84662d9a94a6b026341eb4608bc72e6bc3c583d92cdbc95bcf1736`.
- The actual captured krb5 library dispatch, exact three selected features and
  nonsecret package environment were replayed through Rust1.98.1 clippy-driver
  from the original Root cwd. Package MSRV1.85 was retained, cap-lints absent and
  -D warnings applied. Isolated metadata output, exit0, zero diagnostics; log
  `23af82a5cf58c7b5f5927f47f35db1d2a205fc975fd63bc3cf9bf6756e5b30ab`.
- Core/Auth/FormatContract project strict Clippy0; log
  `55c54589544ccaf908f9a29b90bd6f2121e382ca570e2a0a799abbb3cf2fbb20`.

This is actual provider compilation and full strict-driver evidence, not Cargo
Fresh. It is not a full Rust1.85 compiler build, new complete Working/layout/
artifact qualification or native Reader proof. The inventoried provider guide/
verification metadata remain the immutable refreeze-time record; these later
actual checks belong to this external owning record.

A subsequent narrow hardening requires ReaderFunding::Payment and RangeAuthority
holds to be Send+'static, independently owning the original debit until release;
forgetting a hold must retain the debit. There is still no native implementation,
and a static bound alone does not prove genuine cross-role funding. Narrow
source review reported zero P1/P2, SHA
`09b94ab0a1b1a0303b43c696271f4ae7cc62f74bd035e5aef74f2077f7bb5f66`.

Two new positive nonsecret contract-codec tests pass: complete metadata roundtrip
and two endpoint members sharing one named service. Their opaque fixture bytes
are not credentials and never reach ticket import/authentication. The first run
failed because its fixture monotonic timestamp exceeded the unchanged300-second
operation bound; only the fixture timestamp was corrected. Final2/2 pass,
54 filtered; log `5448fc70b8d6cbbecb7cd31b22200551a68b6ba74d7dea5cb95fb98280aff926`.
No auth-fault or stopped workload substitute was added.

After those changes, actual Core/Auth/FormatContract/WorkerRuntime/SDK production
strict Clippy passed; log
`7e2c5e34cedd89c73e4bf926c0c4a4b6b7f154da4944518c5c8aad94197298e9`.
Seven changed workspace Rust files pass rustfmt with skip_children; original
provider test bytes were not formatted. Native/runtime/authentication,
provider tests/examples/all-targets and stopped fault/replay/tamper/stress/
sanitizer workloads were not executed.

The initial Host graph correctly rejected the new auth edge in8 selected graphs.
Its explicit named allowlist is updated for the checked service export only;
no file-source, Reader runtime, plugin/format or engine allowance is added.
The final8 Host/schema selections on aarch64/x86_64 pass, log SHA
`8f2eb30850c6b1ba87fd0732a4a23e5f94055616e3fb1e7c846f34cb8c14fb8d`.
The actual complete provider verifier passes again and all834 locked package
identity/source/checksum tuples match the base. git diff --check passes.

## Native and adoption gates still open

The exact new source/feature/artifact/codegen and complete simultaneous caller
layout must qualify before invocation. Actual post-confinement Hello/private FD
and SCM_RIGHTS delivery, native current Job/readiness/source/Connection Revision/
Binding/Generation/revocation, authenticated disjoint Host-controlled debits,
full original witness/access vectors, Reader HDFS IO/final fences, source quiescence,
process stop/join/reap and last-alias/account retirement remain unfinished. A
capsule fingerprint is no source authority. Application directory browsing,
Parquet inspection/Preview/read-only SQL and the full native workflow are not
accepted by this component change. The stacked PR remains Draft.
