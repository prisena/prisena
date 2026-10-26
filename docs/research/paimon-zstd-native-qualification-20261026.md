# Paimon static Zstandard native qualification — 2026-10-26

Scope: the existing published Zstd 1.5.7 **C codec body** on macOS/arm64,
Apple clang 21.0.0 (`clang-2100.3.34.2`), C `-O0`/debug, deployment target 27.0.
This is not native Paimon metadata/row acceptance. The accepting Worker still
must select the certified exact rlib/archive, and the original Open account must
prepay source, output, arena, Rust construction, copies/errors/aliases and their
real lifetimes. The owning boundary remains
[ADR-0215](../decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md).

## Historical fixture-legacy execution

The reproducible tool is
[`scripts/paimon-zstd-qualification.py`](../../scripts/paimon-zstd-qualification.py).
It creates an exclusive scratch directory, never replaces an old result, never
edits upstream source, and never invokes Cargo. All C compilations are sequential.
At start 55 GiB were available; this probe needs only a few MiB, not a new Rust
target. Other tasks' active targets were neither removed nor changed.

The historical full execution is
`/private/tmp/prisena-paimon-zstd-qualification-jxc2gzob/report.json`, with status
`passed-scoped-C-body-stack-and-guard-gates`. Its SHA256 is
`aea853accfbdc01362be7a8c8e0233412c23564cb14f47e0450d0b03cfa3628d`
and its exclusive scratch directory occupies 6.7 MiB. The script SHA256 at that execution was
`78304aafdeaaeee6ce1ad0f29ae4dbac258f7d3d89945e8d3f99fc258cbea6bd`.
The report records the tool, helper source/executables, ASan objects, inventory,
callgraph and stack-evidence hashes. Executed results:

- The complete actual source tree is the 122 original regular files plus
  exactly their 12 ancestor directories and the observed Cargo-generated
  `.cargo-ok` marker (`{"v":1}`, seven bytes). All original contents and modes
  match the registry archive; all actual files are single-link regular files
  and all directories have the qualified 0755 mode. No extra source, header,
  directory, symlink, hardlink or special entry is accepted. Archive SHA256 is
  the root's unchanged
  `91e19ebc2adc8f83e43039e79776e3fda8ca919132d68a1fed6a5faca2683748`.
  This cache retains the original 0644 file modes: the checker performs no
  write-bit normalization. A differently permissioned cache requires review.
  The only other permitted generated marker is `.cargo-checksum.json`, if
  present, with the exact package checksum and an empty or complete exact
  source-hash map; the actual qualified tree does not contain it. Marker
  contents/modes/hashes and the full file/directory inventories are recorded.
  Tree shape/link/mode checks precede source reads, and the complete inventory
  is checked again after the probe.
- The explicit library fingerprint selects experimental/legacy/std/zdict_builder.
  Its build-run fingerprint dependency is checked by the actual Cargo hash, not
  by choosing a recent file. That run records no C/AR/compiler/target or
  pkg-config overrides and selects this bundled static archive.
- Native archive SHA256 is
  `36fcd780594e3dcc18786e0a8ba299f032030e9dd0fa5485659171b5c956cbc7`.
  Its object members are also verified byte-for-byte inside the explicit
  `libzstd_sys-3aa0e2d7edc2fd8e.rlib`, binding the C body to that compiled Rust
  dependency rather than an unused standalone archive.
- Eleven original common/decompression translation units rebuilt with
  `-fstack-usage` are **whole-object byte-identical** to their actual Cargo
  archive members, including code, constants, relocations, debug information
  and load commands. Stack-usage instrumentation therefore changed no selected
  executable body. The initial trial's only differing byte was deployment target
  11 versus actual 27; reproducing the actual 27.0 flag closes that difference.
- Actual preprocessed CPU/debug policy is DYNAMIC_BMI2=0, x86 BMI2 assembly=0,
  DEBUGLEVEL=0, weak symbols=0 and tracing=0. The archive's x86 assembly object
  has an empty arm64 text section. Unsafe fuzzing defines, arbitrary callbacks,
  ambient libraries and other features/flags do not inherit the result.
- The selected path reaches 204 native C functions. All compiler-reported
  frames are static. Summing **every selected function frame**, not merely the
  deepest observed trace, plus the one bounded repeated FSE cycle, gives
  **34,832 bytes**. The conservative C-owned ceiling is 48 KiB.

- The actual uninstrumented archive and the separately ASan-instrumented
  rebuild both complete 6,111 native decompression calls: 2,271 successes,
  3,840 native corruption/capacity errors, and 2,770 guarded preflight/native
  refusals. There are 2,268 successful UNKNOWN-FCS calls in each run.
  Source is read-only; input/output/context are each placed against both guard
  sides, with canaries covering the unused writable page remainder. There is
  no source read or destination/context write beyond the declared extents in
  these executions. These sample observations supplement the source/body
  argument; they are not a proof for every possible malformed frame.
- The corpus includes all 87 nonempty stored frames from the 94 archived/current
  metadata OCF files. It also exercises concatenation, trailing/truncated
  bytes, 2,048 deterministic mutations, UNKNOWN-FCS expansion beyond the
  1 MiB output capacity, dictionary-ID-zero frames requiring an unavailable
  raw dictionary, and the 256/257 empty-internal-block boundary. The actual
  context requirement is **95,984 bytes**, within the 128 KiB caller arena.
- Ten separate negative gates refuse with nonzero status before C compilation:
  an extra `.c` file, extra directory, changed source mode, symlink, hardlink,
  FIFO, ambient CFLAGS, unrelated source archive, unreviewed Cargo features,
  and a library fingerprint unrelated to the supplied build-run hash. Source
  adversaries use an independent scratch copy; the actual registry tree is
  untouched. The logs are
  `/private/tmp/prisena-paimon-zstd-inventory-negative-5elp7ji8/report.json`.

Earlier trials are retained without replacement. The
`...-myaphlc9` trial passed source/whole-object/stack checks but failed the
helper compile because its SDK argument was missing (`dlfcn.h` not found).
The helper now uses the same explicit SDK as the original-object rebuild.
`...-cgqbe3fo` passed the guard suite before the final self-identity and exact
runtime-UUID gates were added. Only the final full run above qualifies the
final script. `...-t498ycqg` predates the complete actual-tree/mode/link gate
and is also superseded. Failed or superseded trials are not counted as the
final pass.

## Source-bound path and stack argument

The root calls are version/size queries, header parsing/error classification,
exact frame-size finding, static initialization and bulk decompression. The
certificate binds the exact production wrapper SHA256
`84a6455c73fbc2382518c167cbcb4d67b8de98102045e7afa093e5e02b17d925`.
Its ordinary-frame/header/dictionary/window/block and exact-extent checks run
before a fresh static context. No streaming or dynamic context constructor is
part of this state.

Machine calls are recovered from the actual arm64 instructions/relocations and
matched to the object-identical `.su` data. Path summaries have explicit reasons:
fresh static initialization sets dictionary state to none and single-DDict;
`ZSTD_freeDDict(NULL)` returns before allocator/free callbacks; ordinary frame
magic excludes legacy branches; no dictionary insertion or multi-DDict set is
reachable. These summaries are bound to the full exact published source and
wrapper hashes, not inferred from missing calls in a successful sample.

The only recursive strongly connected component is
`FSE_readNCount → FSE_readNCount_bmi2 → FSE_readNCount_body_default`.
For `hbSize < 8`, it pads to an eight-byte local buffer and re-enters exactly
once. The next call has `hbSize == 8`, so a third activation is impossible.
The bound includes a second copy of all three function frames. Any other cycle
or unknown indirect call refuses qualification. Reachable indirect tail branches
(`br`) are also forbidden; the selected exact object graph contains none.

Four Huffman function-pointer calls have finite internal targets selected by
source constants under the actual arm64 macros: the default X1/X2 fallbacks
and their C fast loops. They are not caller-provided callbacks. Compiler
`___chkstk_darwin` calls are recognized separately from arbitrary indirect calls
by their exact GOT relocation sequence and `blr x16`; they probe a statically
reported frame rather than constructing input-sized variable stack storage.

This closes the selected **library-owned** stack/body boundary. It does not
claim that all runtime/OS code was compiled from the Zstd source archive.

## Explicit platform runtime assumption and caller reservation

The only selected external leaves are standard byte-copy/fill intrinsics
(`memcpy`, `memmove`, `memset`, `bzero` and fortified variants), the compiler
stack-probe intrinsic and fatal stack-check failure. No malloc, calloc,
realloc, free, loader, dictionary allocator or external user callback is selected
after the source-bound state summaries. The tool refuses any additional edge.

For this exact macOS 27.0.1 build **26A434** cohort, use the normal trusted
compiler/libSystem runtime contract explicitly: byte primitives obey their
bounded byte-count ABI, create no task-owned buffers, and stack probes/guards
obey the compiler ABI. The tool requires this exact OS version/build. Dynamic images are resolved
and UUID-stamped by the guard executable; their image paths and UUIDs must
equal the explicit script inventory. DYLD injection/interposition and
unreviewed runtime paths refuse. This does not pretend that a malloc interposer or ASan sees/proves every
allocation in libSystem, dyld or the OS. Process-loader/allocator infrastructure
is the same trusted-runtime baseline as the rest of the application, not newly
claimed as task-owned codec storage.

The caller can reserve **64 KiB per active native call**: 48 KiB C-owned stack
ceiling from the object-bound argument, plus an explicit **16 KiB platform leaf
headroom assumption**. The 16 KiB is a stated supported-runtime policy, not a
measured-RSS factor or a source-derived maximum for all possible C libraries.
Together with at most 128 KiB caller arena, that is 192 KiB of native codec storage
allowance before caller-owned output/source and Rust allocations. Actual
runtime `sizeof(DCtx)` is queried and must fit the arena ceiling; the earlier
P1 std-only diagnostic's 95,968 bytes are not reused for this legacy-enabled
artifact. The tool records this artifact's actual context size.

If the project does not accept that narrow trusted-runtime policy, the honest
remaining blocker is the host-runtime leaf stack/loader baseline; the C object
certificate alone must not be called a full OS stack/heap proof. Other OS builds,
architectures, release optimization, compilers, features or C flags require
their own certificate. Original Open payment and actual Worker artifact binding
are required in either case.

## Finite work domain

The Rust raw prepass caps one exact frame at 256 internal blocks before native
body scanning. Source and output each stay within 1 MiB; frame windows within 8 MiB.
The C frame loop therefore cannot rebuild entropy tables an unbounded number
of times. Source constants further bound sequence header counts by
`65535 + LONGNBSEQ(0x7f00) = 98,047` per internal block; sequence FSE tables have
at most 512+512+256 cells, Huffman tables at most 4,096 cells, and an internal
literal block at most 128 KiB. All bitstream/table loops have finite source,
symbol/table-log, sequence-count or advancing output domains. The short-header
FSE recursion above is separately bounded.

These are source-derived **work classes**, not an invented machine-instruction
or wall-clock observation. Admission must account for them and for actual
metadata-member/frame counts under a capture-wide ceiling. In particular,
the native input recipe's 16 MiB aggregate decoded cap cannot be enforced only
after allocating/visiting a member; original remaining-budget checks must
precede record/normalization constructors. Empty-block/member floods also need
the capture-wide member/source/work caps, even when decoded-byte total is zero.

The native call still cannot observe cancellation mid-call. The prepass checks
every 64 internal blocks, and output is unpublished if the final checkpoint
fails. Actual stop/join, Required source verification and account-zero remain
the native owner's obligations; a bounded codec function alone supplies none.

## Explicit profiles and actual production Worker binding

The current script requires `--cohort native-minimal|fixture-legacy`; there is
no default, inferred profile, unknown option or feature-union fallback. The
final two-profile script SHA256 is
`8a79564c7429e3b5331855ed0a16e7593a897c5c4212848d09c6ce32b27c9b2b`.
The original script snapshot and all earlier certificates remain under their
recorded hashes; they were not rewritten into certificates for another profile.

| Explicit cohort | Exact zstd-sys features | Effective legacy macro | Context bytes | Selected C frame sum |
| --- | --- | --- | ---: | ---: |
| `native-minimal` | experimental, std | 0 | 95,968 | 34,752 |
| `fixture-legacy` | experimental, legacy, std, zdict_builder | 1 | 95,984 | 34,832 |

Both full executions pass the complete source/mode/link inventory, explicit
rlib-to-build-run-to-archive binding, all eleven whole-object rebuilds, closed
indirect/runtime call graph, finite recursion/stack bound and actual-archive
plus separately instrumented ASan guard suite. Each runs the same 6,111 native
calls and has the same guard/error/success counts recorded above. Both fit the
same 48 KiB C ceiling plus explicit 16 KiB platform allowance. The original
`build.rs` emits neither a legacy include/define nor a dictionary-builder
visibility define for `native-minimal`; the unchanged decompressor C source
sets its legacy macro to zero. Its effective macro is checked in
`zstd_decompress.c`, separately from the CPU/debug/tracing macros in the Huffman
translation unit. This reproduces the original flags rather than injecting a
new native define.

The formal certificates are:

- `native-minimal`: `/private/tmp/prisena-paimon-zstd-qualification-lmx_d4f4/report.json`,
  SHA256 `078c124f7c3af621b96a0490d3d03ba02883146932ea762010f9c9663ba4ecdd`.
  C archive SHA256 is
  `8f492166cd8e23475512270c4ee760ae1e6197931de4bbc63e1bfc58fcdd152e`;
  rlib SHA256 is
  `77e7b0e2fdc5c677e790858cd383bab358a22862962cc016e3562a0d5d0d3f76`.
- `fixture-legacy`: `/private/tmp/prisena-paimon-zstd-qualification-_7dxgz3v/report.json`,
  SHA256 `11137e99f160bedc88bf999ca08f9cd9486def4b3f3442491472f50678c48809`.
  A new exclusive tiny harness was built offline/locked with one Cargo job,
  dev debug=1 and a copied root lock. Every resulting external package record,
  including cc 1.4.0, is an exact name/version/source/checksum subset of that
  root lock. Its actual emitted rlib/build-run graph was requalified. The new
  archive and rlib are byte-identical to the recorded historical identities
  (`36fcd780…cbc7` and `0dd2a0b3…2678`), as measured after rebuilding.
  Source, lock comparison, actual compiler JSON and build log are preserved in
  `/private/tmp/prisena-paimon-legacy-harness-t8o8jh7g/`; the target is the
  task-local `target/paimon-codec-legacy` (34 MiB), with no global temporary
  Cargo target.

The former `/private/tmp/prisena-paimon-ocf-target` was removed. An attempted
rerun against its absent inputs failed with NoDirectory; that is not counted
as a pass. Rebuilt native and legacy certificates name their own real inputs.
Eight of the eleven selected C objects are identical across the profiles;
`zstd_ddict`, `zstd_decompress` and `zstd_decompress_block` differ. Their archive,
context and stack results therefore remain separate.

The production debug Worker is the actual successful compiler artifact from
`/private/tmp/prisena-paimon-native-worker-eb872936.jsonl`, with features
`generate,plugin-paimon,plugin-parquet,query,query-test-controls`. Its source
commit is `eb872936bcfbd3afe2e74d7549e6a62939746457`; all 124 workspace files
listed by its aggregate `.d` file match that commit's Git blobs, and the two
build-generated inputs are separately hashed. The actual Worker SHA256 is
`4b78c4364867b89ecb8d52b77478bb2c2d5a29253f22eab4e1df0f8786a356b7`.
Its fingerprint chain is checked by the real Cargo dependency hashes:
Worker → Paimon plugin → Paimon leaf → zstd-safe → zstd-sys. The selected sys
rlib is `856b21ef80c93a3c`, whose actual build-run is `dbf03b45fb1d0f3e`.
The explicit native certificate binds that same rlib, archive and source.
The Worker contains the five selected static context/header/decompression
API symbols, and `otool -L` shows no dynamic libzstd. The Worker and the 124
source identities were rechecked after qualification.

The full binding and per-file/object comparisons are in
`/private/tmp/prisena-paimon-production-zstd-tojxss1a/final-binding.json` and
`worker-binding.json` (the latter SHA256 is
`016dbc731b0d034063f8cd5e1ccc138fa16fc4b9bfb6300cd0794b288ecc0e33`).
Final-script negative evidence is
`/private/tmp/prisena-paimon-final-cohort-negative-rnsekh9x/report.json`:
fifteen cases refuse, including missing/unknown cohort, both directions of
feature/profile mixing, partial/empty features, unrelated build-run/source,
ambient CFLAGS and six source-tree adversaries. The first formal native trial
failed at the probe's wrong-translation-unit legacy macro check; that diagnostic
failure remains in `...-u5z6lbmf` and is superseded by the separate macro checks.
An earlier isolated temporary-script native pass is preserved as exploratory
evidence only, not as the formal two-profile certificate.

This closes the explicit debug Worker dependency/artifact binding. It does not
claim Native UI, original Open P/W/container/alias accounting, source lifecycle
or logical rows. Release optimization, other features, compilers or platforms
still need their own qualification and native acceptance.

## Reproduction

Run from the repository root. For the actual native compiler artifact:

```sh
python3 scripts/paimon-zstd-qualification.py --cohort native-minimal \
  --artifact target/paimon-native/debug/build/zstd-sys-dbf03b45fb1d0f3e/out/libzstd.a \
  --rust-artifact target/paimon-native/debug/deps/libzstd_sys-856b21ef80c93a3c.rlib \
  --fingerprint target/paimon-native/debug/.fingerprint/zstd-sys-856b21ef80c93a3c/lib-zstd_sys.json \
  --build-run target/paimon-native/debug/.fingerprint/zstd-sys-dbf03b45fb1d0f3e/run-build-script-build-script-build.json \
  --source-root "$HOME/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/zstd-sys-2.0.16+zstd.1.5.7" \
  --registry-archive "$HOME/.cargo/registry/cache/index.crates.io-1949cf8c6b5b557f/zstd-sys-2.0.16+zstd.1.5.7.crate"
```

For the newly emitted fixture profile, use `--cohort fixture-legacy`, base
`target/paimon-codec-legacy/debug/`, sys rlib/fingerprint
`3aa0e2d7edc2fd8e` and build-run `61f2923c3da82ca5`; the exact invocation is in
the tiny harness's `qualification-invocation.json`. Runtime version 10507,
a newer filename or a similar source profile never replaces the explicit
compiler-artifact/fingerprint dependency chain. Each run records full source,
compiler/flags/macros, actual Cargo identities, whole objects, callgraph/stack,
platform image UUIDs and separate uninstrumented/ASan evidence.

No module, native factory, shared SDK, version pin, upstream manifest, license
or published source is modified by this qualification task. Native Open still
needs original prepayment/capacity/error/alias auditing and the confined workflow;
metadata acceptance grants no data read, SQL or rows.
