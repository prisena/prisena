# Pure Rust HDFS Kerberos owner-budget verification

This correction addresses the provider's deterministic quote conflict: its old
16 MiB Working payment occupied the entire selected 16 MiB Kerberos-owner total
before separately paid service outputs could be admitted. The total remains
16 MiB. Working is now 10 MiB, derived from a complete exact-source calculation;
no result is reclassified outside the total and original output payments remain.
Application HDFS access and native credential/Reader acceptance stay disabled.

## Final source-bound calculation

The first 4 MiB temporary proposal was not proved or adopted. Subsequent manual
partial sums were not adopted. The final numeric Host/KdcIo/v2 ledger cohort was
rebuilt after the Darwin Mutex and Arc retirement corrections, then rebuilt
again after the actual full-provider lint normalization. Its complete returned
future is 3,584 bytes; RootInner 216, OperationInner 456, Permit 96, reply 120.
The supplied private type/future gates remain compile-time checks, not proof
that an arbitrary callback qualifies.

The production shipping build and diagnostic emission are separate. Only the
latter uses `-Zshare-generics=no` to expose helper definitions; this is not a
shipping compiler setting. Exact Rust 1.98.1 shipping core/alloc/std bitcode
closes external generic/native standard-helper bodies. The mechanical ABI-object
sum counts all defined functions, including unused/duplicate objects and inline
helpers, plus separately retained payload/wrapper/crypto/callback rows. Selected
wire recursion is paid for 18 active frames; selected formatting reentry is
separately added. There are no unknown types or dynamic allocas in this census.

| Component | Bytes |
| --- | ---: |
| Five actual production modules, 11,413 definitions | 8,364,190 |
| All retained heap/wrapper rows | 1,766,705 |
| Prior provider MIR conservative overlap | 17,103 |
| External crypto/chrono fixed objects | 31,488 |
| Final v2 callback/zeroize/standard supplement | 255,501 |
| Additional 17 wire recursion frames | 30,362 |
| getrandom error backing | 4 |
| Two additional selected format subtrees | 8,192 |
| Complete upper | **10,473,545** |
| Working reservation | **10,485,760** |

Working plus all 65 separately paid maximum outputs (5,326,880) and maximum
member backing (133,120) totals 15,945,760 bytes. The remaining 831,456 bytes is
not a grant: actual separately paid caller owners, original deadline/aggregate
and smaller headroom can refuse earlier. Preparation retains its separate
256 KiB original Job payment. GSS contexts retain their own original payments;
actual acquisition/IO retirement precedes release, not merely future Drop.

This is a requested Rust/layout bound for the exact macOS Apple Silicon source,
compiler, features and caller, not machine stack/spill, allocator usable-size,
whole-app RSS, Linux layout or arbitrary framework/callback behavior. Source
changes require renewed checks; neither a numeric margin nor a type gate
replaces them. Original/fresh output/caller owners remain simultaneously paid.

The [reviewable proof package](../../spikes/hdfs-pure-rust-client/host-working-proof/README.md)
preserves the actual source/receipt indices, complete function/object tables,
retained arithmetic, original compiler records and lossless census data without
shipping large LLVM artifacts or a second provider library. Source-only static
verification and exact 239-input reconstruction passed. Its opt-in compiler
replay entry was only syntax/help checked during packaging, not rerun.

The renewed final source study is indexed locally at
`/private/tmp/prisena-hdfs-owner-final-v3-refresh-20261029`. Its FINAL_BOUND SHA256
is `97bc62ec8994c106fd601f060ab618c323e3dea8e2234ca36726c30545c11b72`;
SOURCE_INDEX is
`a5edb7c7805bccdd26a930fcaf3ba77519e787b82da0015a5fd2f8ddd5f151c7`.
The prior final-v2 10,463,377-byte result is historical, not the final source.

## Concrete caller retirement corrections

The source study's caller ledger now pays Darwin's 64-byte/alignment-8 lazy
Mutex backend with 71 original control bytes and initializes it before alias
publication. It destroys the backend before returning control credits.
A private AccountArc owns all strong aliases and exposes no Weak/raw/Arc escape.
Its final `Arc::into_inner` frees actual Arc backing before the moved Inner's
finalizer destroys the backend and retires the original control payment.
The singleton retains an explicit 71-byte process baseline, distinct from each
operation's zero; a counter alone is not a producer/process cleanup receipt.
KDC and NN physical-attempt admissions share the unchanged original 192 cap.
This caller source is still a separately reviewed integration foundation, not
an installed native application/runtime qualification.

## Installed provider selection and actual gates

The root still selects krb5 =1.0.0 with defaults disabled and the maintained
source path. All published files, original manifests/licenses and opaque
upstream testdata remain. The v5 guide, verification, inventory and exact patch
are preserved under history/v5. v6 inventory SHA256 is
`2e8fcae49b2c8f9de53926e43eb10baa9005f60e22deacecdf481191857594ca`;
exact complete patch is
`5d70c58b3a054f9b5aca31b4027d87396aae489f37b14b2d5d87a088815715e9`.
The original archive remains 516,135 bytes, SHA256
`88241ff2879375cc1b11d1ce7c80fc20d584e5c1b785799b097abb7173636f09`.
The complete source verifier actually passed against that archive. A temporary
Git-archive reconstruction exposed archive permission normalization; modes were
restored from the original inventory before the final package was frozen. No
mode change is part of the maintained derivative.

Production root provider/auth checks passed using explicit Rust 1.98.1,
locked/offline. Actual provider `clippy-driver` with cap-lints removed and
`-D warnings` exited zero; its output was isolated from Cargo's dependency cache.
The first replay used the package directory for a workspace-relative source path
and failed; corrected replay then found 20 previously unexamined upstream style
warnings. Those were fixed using equivalent let chains, divisibility checks and
fixed chunk iterators. Two mutable loops retain iter_mut, the four-byte PAC copy
is explicit, and the redundant whole-block identity conversion was removed.
No algorithm, accepted identity/value/protection or selected authority changed.
Unused legacy modules remain unselected; their style edits grant no authority.
The original warning failures and intermediate compile corrections are retained.

These new actual lint results do not retroactively validate earlier Cargo
Fresh/zero-exit reports. No source lint suppression, dependency substitution,
original manifest change or provider workspace membership workaround was used.
Independent review of the final source correction and renewed calculation is
recorded separately; only source/codegen evidence is claimed here.

Original upstream tests/examples, authentication/network and the stopped
SASL/fault/replay/tamper/stress/sanitizer workloads were not executed by these
gates. Earlier source-extractor contact with inline cfg(test)/doc text during
formatting is disclosed in its local handoff; those results were discarded and
not used as proof, and final test/tail bytes are unchanged. Do not describe this
study as zero test-text contact.

## Normal runtime and application acceptance

The new [application-file normal cohort](../../spikes/hdfs-pure-rust-client/app-auth-file-normal/README.md)
now binds actual auth/file-observation/mapped-storage source at
`e55cfaa8fe05fe2dae87b7b578e75a133314431a` and this final provider inventory.
Its separately reconstructed static Linux client passed genuine keytab AS/TGS,
protected native NN/DN reads and complete single-RPC before/after content
witnesses. The strict selected-payment ledger remained 16,777,216 bytes; its
actual peak was 10,782,403 and live payments reached zero after all real owners
were dropped. This is selected-payment retirement, not an allocator/RSS or
native Job account-zero assertion. The old 32 MiB fixture remains historical.

The new run read the six-block 346,300-byte oracle and five ranges totaling
1,133 bytes, with 13 actual DN operations/EOFs and verified CRC32C. All 20 owned
children actually waited zero; NN stop/join, DN shutdown, planned KDC stop,
private-state removal and container exit/removal succeeded without forced
termination. The 202 actual root bindings and all 228 reconstructed inputs
including the index matched before/after. Parent and fixture receipts are
published with the compact reproducible package. Only fixed public receipts
were inspected; raw authentication/service logs were not read.

This is a normal Linux component result in a single test process. It does not
qualify the v3 macOS layout calculation by runtime measurement, a Host/Reader
boundary, the full selected application artifact, context/socket reuse, native
vault input or complete protection/source/resource acceptance. Native vault,
concrete Host/Reader authority, source/security matrices, app browse/Parquet/
Preview/SQL and distribution retain their separate gates.
