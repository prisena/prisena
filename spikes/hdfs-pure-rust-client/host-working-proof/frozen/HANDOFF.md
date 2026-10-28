# Final v3 provider source refresh — completed 2026-10-29

**The final refreshed Working upper is 10,473,545 bytes. The 10 MiB Working reservation (10,485,760) still suffices, with 12,215 bytes of upward rounding. The original 16 MiB total Kerberos owner remains unchanged.** Nothing was removed or reduced to force this result below 10 MiB.

This is source/layout and production-library code-generation evidence on macOS Apple Silicon, Rust 1.98.1. It grants no normal Docker/native/application acceptance. This round executes no authentication, network, entropy, test, fault/replay/tamper/stress/sanitizer, example, or candidate function. Upstream test/testdata bytes were only cloned/hashed as opaque inventory; no prohibited SASL source was inspected. The actual repository was not edited.

## Final exact source

`provider/` is a complete byte/mode clone of the actual working tree's `third_party/krb5`, including root's final production lint corrections and the extra `pac.rs` / `profile.rs` typed-array corrections. `provider-root-byte-equality.json` confirms every copied file and mode still matched actualroot at freeze. `changed-production-source-hashes.json` records exactly **12 changed production Rust files** against the previous v2 provider using opaque hashes; no new source-context inspection of upstream tests was needed.

The provider's installed 10 MiB Host source is unchanged, SHA256 **07c5f62f61e01c24a7fa580f216fc98f92d20e51a1c099ddeead619a24998c40**. `checks/core/`, `nn/`, auth and contract are copies of the prior actual source cohort with only manifest-path redirects. The exact v2 ledger is retained at `checks/core/src/connection_registry/hdfs_access/ledger.rs`, SHA256 **6832e23324b2e3f13a6c0e930d9b963e236ffff2ae9b5c41b0f181a0b454d7c9**. Its private AccountArc frees backing before original control retirement.

`FINAL_SOURCE_INDEX.json` freezes all source bytes/modes. Source-before/source-after equality and the unchanged original standalone Cargo.lock were checked after the full actual build and emissions. All **529 registry + 1 pinned Git external package** identities/sources/checksums match current app lock. No dependency policy changed.

**The old source inventory is intentionally still mismatched for root's new delta. This handoff does not call source-check passed.** Root must freeze the new exact inventory/patch before claiming that gate.

## Real Clippy provenance

Root's new actual direct `clippy-driver` invocation removed cap-lints and denied warnings. Its genuine success and arguments are preserved as `root-provider-strict-clippy.json` / `.log`, copied from `/private/tmp/prisena-hdfs-provider-direct-clippy-20261029.{json,log}`. The args explicitly contain `-D warnings` and no cap-lints. Its output directory is isolated from Cargo dependencies. Earlier claimed passes that had not covered the 20 upstream style warnings are not used here. Root separately reviews semantic equivalence of the style/typed-array changes; this mechanical refresh does not replace that review.

## New actual compilation and diagnostic analysis

The previous task-private v2 APFS COW target was reused through `target/`; the original shared target and the normal agent's native-credential target were not written. The explicitly pinned Rust 1.98.1 **locked offline production --lib** build compiled the new actual provider + Host/KdcIo/v2-ledger forced-poll graph successfully in **9.17 seconds**, with no source changes. Minimum free space **24,821,760,000 bytes** stayed above the enforced 20 GiB floor. Logs/results/actual commands are frozen here.

Fresh direct rustc invocations then used the captured new shipping source/cfg/feature/target/dependency arguments, with output redirected and only analysis `-Zshare-generics=no` added under RUSTC_BOOTSTRAP=1. Provider/concrete analysis emissions took **2.10 / 0.40 seconds**. This flag exposes shared generic helper bodies for accounting; the ordinary new `concrete-shipping.ll` is retained separately. `actual-shipping-rustc-argv.json` and `direct-compiler-inputs.json` pin all ten actual direct metadata inputs. There was no subsequent Cargo rebuild and no shared-cache overwrite.

## Fully recomputed fixed census

The LLVM C API census was rerun for the new source. It charges every fixed alloca plus alignment padding, every SSA result/argument/return at `max(16, ABI-size + alignment - 1)`, and every sret/byval target again. Inline helpers expanded into parent functions are covered by summing every definition in the full modules, including unused functions and duplicate instantiations. Unknown/unsized types or dynamic allocas abort; none occurred.

| Production module | Definitions | Fixed charge |
| --- | ---: | ---: |
| Final v3 provider unshared LLVM | **7,506** | **5,333,601** |
| Fresh actual Host/KdcIo/v2 ledger concrete LLVM | 1,821 | 1,484,985 |
| Exact shipping Rust liballoc bitcode | 116 | 85,025 |
| Exact shipping Rust libcore bitcode | 620 | 396,849 |
| Exact shipping Rust libstd bitcode | 1,350 | 1,063,730 |
| **Total** | **11,413** | **8,364,190** |

The final provider changes add **18 definitions / 10,168 bytes** relative to v2; concrete fixed charge is unchanged. Final module hashes are in `FINAL_BOUND.json` and all per-function objects remain in the census JSON files.

Actual shipping and diagnostic layouts independently retain the complete run future **3,584/align8**, Permit **96/8**, PaidReply **120/8**, RootInner **216/8**, OperationInner **456/8**. The actual caller still instantiates the original 8 KiB future and other type/alignment gates.

The refreshed graph still has 12 direct recursive components. The selected `host::wire::walk` is unchanged: MAX_DEPTH=16 checks before descending; depths0..17 allow18 frames. Its actual frame is still1,786 bytes; **17 additional frames = 30,362 bytes** supplement the first in the module sum. Other recursive components remain outside the selected immutable empty-config/no-DNS/no-default-transport/no-acceptor acquisition. Serial AS/service loops do not multiply fixed helper frames. The specifically proved two extra selected formatter T4 subtrees remain charged for finite indirect formatting reentry, rather than accepting arbitrary Display/subscriber/callback functions.

## Complete final account

The original full heap/wrapper sum remains **1,766,705 bytes** after removing only the old superseded future and unproved synchronous rows. DER, TGT, checked reply copy, outer parser, decrypt, inner materialization, retained TGS checks, setup, crypto/time/error backings and wrapper/payment rows all remain unchanged. Root's stated heap algorithm equivalence and unchanged external primitive dependency sources are the premises; current profile function objects are directly included in the new whole LLVM census. The earlier provider MIR row remains only an extra conservative duplicate, not authority for changed source.

| Component | Bytes |
| --- | ---: |
| Newly refreshed five-module fixed over-sum | **8,364,190** |
| Complete retained heap/wrapper rows | 1,766,705 |
| Conservative duplicate earlier provider MIR addition | 17,103 |
| External crypto/chrono fixed subtree | 31,488 |
| Final v2 ledger/zeroize/std supplement | 255,501 |
| Additional17 wire recursion frames | 30,362 |
| Additional getrandom error Box backing | 4 |
| Two extra selected formatter T4 subtrees | 8,192 |
| **Final source/layout upper** | **10,473,545** |
| **Working permit** | **10,485,760 (10 MiB)** |

The obsolete203,704-byte poll MIR row is not double-added: the complete new actual constructor/poll/future and inline parents are already in the regenerated module sum. The AS heap alternative remains below the TGS upper; both sets of fixed functions are already counted together.

10 MiB Working + maximum65 output quotes5,326,880 + gated member backing133,120 = **15,945,760**, under original16,777,216. The remaining **831,456 bytes** are not exempt: raw/preparation/config/reply/socket/task/controller/ledger owners still need actual original claims, and the controller must reject before allocation if a combination does not fit. Not all maxima are promised to coexist. Later NN/GSS contexts begin after actual acquisition/IO retirement or compete under the original caps. The documented256 KiB auth preparation keeps its original outer Job/aggregate payment and competes under the Kerberos sublimit wherever caller policy puts it there.

This is a requested/source Rust-value layout proof, not physical machine stack, allocator usable size/metadata, C/OS stack, RSS or secure erasure. The macOS ABI result is not a Linux source/layout qualification. Any new source/callback/feature/target/toolchain requires a refreshed proof. Root can now freeze the exact new controlled source inventory/patch, complete its separate semantic review and run the newly source-bound normal Docker verification. This handoff does not extend scope beyond that step.
