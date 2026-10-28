# Reviewable v6 Host Working proof package

This package preserves the **real final-v3 proof**, rather than replacing it with a new summary. The frozen complete upper remains **10,473,545 bytes**, Working **10,485,760**, rounding **12,215**, original total **16,777,216**. Its scope is the exact Rust1.98.1 macOS Apple Silicon numeric Host/KdcIo/v2-ledger cohort. It does not qualify arbitrary callbacks, Linux layout, native Reader/vault, application activation, denial/security matrices or distribution.

## Review without compilation or execution

Run `python3 scripts/verify.py`. It only reads/hash-checks receipts and recorded numeric objects and recomputes arithmetic. It invokes no provider, test, auth, network, Reader or runtime code.

Start with these actual records:

- `frozen/FINAL_BOUND.json` is the original exact97bc62ec… byte file, not the path-normalized installed receipt. `frozen/SOURCE_INDEX.json` is the original285-entry a5edb7c… index; `frozen/FINAL_SOURCE_INDEX.json` is the original239-source-input index.
- `review/functions.tsv` presents all **11,413** recorded functions with complete fixed charges/SSA counts/return charges and readable function names. `review/fixed-objects.tsv` gives every recorded alloca, formal argument and sret/byval target, keyed to function ID. These readable tables index the real evidence below; they do not replace it.
- `frozen/all-functions-census.json.gz` and `frozen/sysroot-std-census.json.gz` decompress to the **exact original JSON bytes** authenticated by the frozen index. Full per-function objects, original SSA aggregate charges, direct/indirect calls and metadata are retained losslessly. Other large JSONs are likewise deterministic gzip with mtime0. No new or guessed fixed-object rows were substituted.
- `frozen/actual-shipping-rustc-argv.json`, compiler input hashes, shipping/diagnostic command/result/log receipts and concrete layout records distinguish actual ordinary codegen from diagnostic `-Zshare-generics=no` emission. The genuine no-cap-lints strict Clippy receipt is also preserved. Earlier false-coverage results are not used.
- `support/` preserves the **actual original** retained-heap/DER arithmetic, crypto fixed-tree source/index, previous conservative MIR tables and both ledger supplements. The old heap document contains superseded4MiB/future/unfinished-fixed proposals as history: the final real calculation removes only its262144 future and65536 unproved-sync rows and retains1766705 heap/wrapper bytes. The final ledger component is255501. Do not adopt those historical proposals by reading their filenames or headings.

The original fixed sum8364190 and final components are mechanically checked. The raw census charges all five production modules, including duplicates/unused definitions and inline parents, plus explicit selected recursive/formatting reentry supplements. The old203704 poll MIR row is not double-added because the newly emitted full constructor/poll/future is included. This is requested/source Rust-object layout, not machine stack, allocator usable-size/metadata or RSS. Caller/reply/config/keytab/controller/task/IO owners retain separate original payments. Maximum65 outputs/member backing +Working=15945760; remaining831456 is not an exemption and combinations can be rejected earlier.

## Compact exact source reconstruction

`source-bindings.json` represents the239 authentic frozen source inputs.193 are read from immutable Git blobs at **e55cfaa8fe05fe2dae87b7b578e75a133314431a**. The package stores only unmatched caller/NN/manifest inputs; four mostly unchanged application Rust files use exact base-blob +unified-diff reconstruction. Large stored metadata is lossless gzip. **No second provider runtime library, upstream archive or original testdata payload is shipped.** Provider sources/testdata are existing repository blobs, consumed only by byte/hash binding here.

To reconstruct every frozen source byte/mode, without codegen:

    python3 scripts/assemble.py --repo /path/to/prisena --output /tmp/hdfs-proof-exact

The output must be new. The assembler runs only Git blob reads and application-source patch application, then verifies all239 bytes/modes against the original index. It does not run provider code or tests. Original manifest paths remain verbatim in this exact-source mode. `--portable` changes only manifest path prefixes to the new output/repository locations and records each before/after hash; Rust source bytes remain exact.

## Production codegen replay

The six large generated objects (three LLVM IRs and three shipping sysroot bitcodes, about100MiB) are **not shipped**. Their authentic hashes/lengths remain in the original285-entry index and `artifact-bindings.json`. Shipping bitcode is extracted from the exact installed Rust1.98.1 `.rlib` Mach-O `__LLVM,__bitcode` sections, using the exact toolchain LLVM C API. The real extraction and counting scripts are included. This avoids publishing duplicate provider/source trees or substituting a new summary for the calculation.

The explicit opt-in production-only replay entry is:

    python3 scripts/replay.py --repo /path/to/clean-pinned-checkout \
      --output /tmp/hdfs-proof-replay --cargo-home /path/to/locked-cargo-cache \
      --target-dir /tmp/hdfs-proof-private-target --compile

Requirements: macOS Apple Silicon, exact installed Rust1.98.1, Xcode command-line tools, a clean checkout of the pinned commit and its locked dependency cache (including the unchanged SQLCipher Git source). Replay is offline, uses fresh private output/target directories and only `cargo rustc --lib`; it never requests tests/examples/all-targets or executes the provider/Reader/authentication runtime. It compiles the actual frozen concrete Host before exposing shared generic bodies with the analysis-only flag. It then reruns the **real original LLVM C API arithmetic**, not a mirror or a hardcoded success callback. It compares the fresh five-module fixed sum with8364190 and stops on mismatch. Source/cfg/features/target or toolchain differences require renewed investigation; the small margin is not a fallback policy.

Absolute source/dependency paths and metadata can change IR byte hashes when replaying elsewhere. The authentic original hashes stay as historical identities; source bytes/feature/toolchain/target/layout calculations, not relabelled regenerated hashes, establish a new replay. The clean pinned checkout ensures otherwise unmodified path dependencies are the original source cohort.

## What was actually checked while packaging

Static verification passed:40 authentic stored receipt objects, original285-entry index,239 source bindings, all11413 full function rows, fixed8364190 and complete10473545 arithmetic. Exact source materialization also passed for all239 files, including four patch reconstructions. The replay entry was syntax/help checked only. **No codegen, provider/runtime/auth/network or tests were rerun to manufacture this package.** The original shipping/diagnostic successes remain the preserved real receipts. Full opt-in portable replay is provided but was not executed in this packaging step.

`build_package.py` records the transformation from the original private frozen evidence. `PACKAGE_INDEX.json` authenticates these publishable files. This package is review material for provider v6; it does not amend the installed source inventory or any application authority.
