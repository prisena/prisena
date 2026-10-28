# v2 — release paid Arc backing before account retirement

Frozen 2026-10-29. This is a new TMP deliverable; the original v1 sources/evidence were not modified. No repository, authentication, network, credentials, test, server or Docker runtime changed.

## Fix and proof

The independent review correctly found v1's remaining P2: `RootInner::drop` and `OperationInner::drop` retired their control payment before the containing `ArcInner<T>` was deallocated. Destroying the separately allocated mutex first was insufficient for that Arc allocation.

The corrected `ledger-fixed.rs` uses private `AccountArc<T>(Option<Arc<T>>)` for **every** Root/Operation strong alias. It has a manual Clone without `T: Clone`, exposes only `Deref<Target=T>`, and never exposes an Arc, Weak or raw pointer. The only `Arc::new` and `Arc::clone` calls are inside this wrapper; Root/Operation constructors remain after original complete control admission. Drop takes its one Arc and executes `drop(Arc::into_inner(arc))`.

The installed exact Rust1.98.1 `alloc/src/sync.rs` (SHA256 `5df6230fefb967e2059a97de56d50bf2452f4805b22009f603faaa89c027a0d1`) implements `into_inner` by decrementing the strong count, returning None for a non-last strong alias, or reading T, dropping the implicit Weak (and thereby deallocating ArcInner when no external Weak exists), then returning Some(T). Every strong alias is private and uses into_inner, and no external Weak can exist. Consequently the final extracted Inner finalizer runs **after actual Arc backing/header free**. It then destroys the owned platform mutex backend and finally removes its original control payment. Concurrent non-last aliases retire no control. This is the selected immutable toolchain's actual API/implementation ordering, not a semantic relabelling of last Drop.

All v1 Darwin paid-backend corrections, global 71-byte persistent baseline, original shared 192-attempt allowance, and unchanged original 16 MiB Kerberos total remain. `ledger-v1-to-v2.patch` is incremental; complete patches from original Host-access and shared-attempt sources are included as well. All three TMP apply checks reconstruct this source exactly.

## Actual source/compile evidence

Production shipping-flags rustc `--emit=mir,llvm-ir -D warnings`, actual direct strict Clippy driver, and Rustfmt pass for this exact source. Compiler/source/body equality and all 22 const layouts are recorded. No candidate function was invoked. Complete source/dependency/command/IR/MIR/log hashes are in `SOURCE_INDEX.json`.

Actual selected dependencies are the now-valid original candidate provider `libkrb5-374fa2730944ae34.rlib` and original NN `libprisena_hdfs_nn-89785d1b4dad5a17.rlib`, plus libc only for the separate compile-time ABI table. The deployable source adds no dependency; it exactly matches the source probe prefix before the table. The helper's actual Arc::into_inner<RootInner/OperationInner>, wrapper constructors, manual clones, dereferences and Drops all have emitted concrete definitions, indexed in `accountarc-defined-instances.json`.

Layouts: RootInner216, OperationInner456 (v1 was448: outer Option<RootAccount> no longer has the original Arc pointer niche), Permit96/align8, RootAccount8, OperationAccount8, both AccountArc instantiations8. Their original control quote uses current `size_of::<Inner>()`, so the larger operation backing is paid. KdcAllowance160 and NnFunding240 are unchanged from v1.

## Conservative composition rule

The new shipping graph shares a different set of standard generic bodies upstream, so its 237 emitted namespace-selected definitions/72,681 bytes must **not** replace v1's larger complete 322-definition ledger component/154,865 bytes. Instead retain the full v1 complete supplement182,820 bytes, and add every emitted v2 definition72,681 bytes. The **v2 supplement upper is255,501 bytes**, deliberately counting the obsolete v1 finalizer path and many generic helpers twice. All recorded emitted types are known. This is a source/IR fixed-value upper, not measured machine stack/RSS, allocator usable size/metadata or secure erasure.

The new private-type Arc/into_inner helpers are concretely emitted. The unchanged standard scalar/array helpers remain covered by the prior full census and the sibling whole standard-helper proof. Old v1 order-invalid source is retained only as a numerical over-sum of unchanged fixed helpers, not as an accepted owning implementation.

The root must install v2 in its actual Host source, regenerate the whole concrete caller/provider poll/helper graph, and recompute the complete Working sum. Do not reuse v1's whole Working total or label an arithmetic replacement as that refreshed check. No claim here approves 4 MiB or converts existing Linux component results to new cohort/native acceptance.
