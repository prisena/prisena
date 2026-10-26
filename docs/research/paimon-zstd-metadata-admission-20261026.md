# Paimon Zstandard metadata admission — 2026-10-26

Status: source research and a narrow leaf implementation awaiting its exact
accepting native cohort, resource/work/stack proof and native/source gates.
No existing package version or third-party source changes. The new leaf adds
one root lock record and selects the existing optional experimental binding.
The Rust
module is codec validation, not Complete OCF, complete Paimon records, source
authority or application acceptance.

## The ordinary writer requires unknown content sizes

All 50 archived OCF metadata files and all 44 files from the independent Java
2.1.0 writer declare `avro.codec=zstandard`. Four and three files respectively
have no stored data block. A small C diagnostic extracted payloads using the
ordinary OCF block framing and checked the native frame headers:

| Corpus | OCF files | Stored blocks | Unknown frame-content sizes |
| --- | ---: | ---: | ---: |
| Four unchanged archived tables | 50 | 46 | 46 |
| Java 2.1.0 run `prisena-paimon-java-writer-py94sroq` | 44 | 41 | 41 |

Every observed frame has dictionary ID zero and a 524,288-byte window. Bulk
decoding all 87 blocks into a caller-supplied 1 MiB destination succeeded; the
largest actual output was 988 bytes. Rejecting unknown frame-content size
would reject this entire ordinary-writer corpus. It can be a deliberately
restricted negative profile, but cannot complete default Paimon metadata
support. Unknown size must instead mean *decode one exact frame under the
already paid output capacity*, without growing or trusting a declared size.
These fixture measurements do not define universal production limits.

The diagnostic links an existing P1 static library; it does not rebuild zstd
or qualify the application's constructor cohort. It reports ZSTD version
10507 and `ZSTD_estimateDCtxSize()=95,968`. A 128 KiB eight-byte-aligned arena
sufficed. Concatenated, trailing-byte and truncated examples refused at the
exact-frame extent check. This is executed compatibility evidence, not a heap,
stack, work or cancellation-latency proof.

Diagnostic source/report:
`/var/folders/m1/3pjmjzbx1dx3dlfk83fn2qyc0000gn/T/prisena-paimon-zstd-static-diagnostic-fh0h0yg0/`.
`probe.c` SHA256 is
`6d5c75ad29d59c71759f6d8fd7a5b5a8d5f17a63197dfaaf424d83543e4dc40b`;
the linked existing `libzstd.a` SHA256 is
`8c98d42ae7f0970e4cdcbe986698d720bbfb8f5fbe865f219a19eddedfa572ea`.
It uses `cc -std=c11 -O2`, the exact selected package's `zstd/lib` header and
`/tmp/prisena-paimon-ocf-target/debug/build/zstd-sys-57096ef498eb0523/out/libzstd.a`.
The diagnostic's global buffers are test storage, not the proposed application
working-account implementation.

## Exact existing source and feature boundary

The root lock selects these published registry archives; each cached archive
hash matched the root checksum, and every regular archived file matched the
local source used in this review (35, 15 and 122 files respectively):

| Package | Registry archive SHA256 |
| --- | --- |
| `zstd 0.13.3` | `e91ee311a569c327171651566e07972200e76fcfe2242a4fa446149a3881c08a` |
| `zstd-safe 7.2.4` | `8f49c4d5f0abb602a93fb8736af2a4f4dd9512e36f7f570d66e65ff867ed3b9d` |
| `zstd-sys 2.0.16+zstd.1.5.7` | `91e19ebc2adc8f83e43039e79776e3fda8ca919132d68a1fed6a5faca2683748` |

The `zstd-sys` published VCS identity is zstd-rs commit
`434ca4cb364e8a81846a2d99d430977e07b15a52` at
`zstd-safe/zstd-sys`. The corresponding official Zstandard release tag
`v1.5.7` resolves to commit `f8745da6ff1ad1e7bab384bd1f9d742439278e99`.
Runtime version alone is insufficient to prove the archive, C flags or artifact.
[Published sys source](https://docs.rs/crate/zstd-sys/2.0.16+zstd.1.5.7/source/),
[official tag](https://github.com/facebook/zstd/tree/f8745da6ff1ad1e7bab384bd1f9d742439278e99).

Actual locked/offline Darwin metadata at the start of this research succeeded.
Its original `zstd-safe` features were arrays/legacy/std/zdict_builder, and
`zstd-sys` had legacy/std/zdict_builder; neither had `experimental`.
`ZSTD_estimateDCtxSize`, `ZSTD_initStaticDCtx` and `ZSTD_getFrameHeader` are in
the package's experimental Rust bindings. The underlying existing P1 static
archive already exports those symbols, confirmed with `nm`; that does not make
the original Rust binding surface or application artifact qualified.
[Sys feature/binding selection](https://github.com/gyscos/zstd-rs/blob/434ca4cb364e8a81846a2d99d430977e07b15a52/zstd-safe/zstd-sys/src/lib.rs),
[safe package](https://docs.rs/crate/zstd-safe/7.2.4/source/Cargo.toml.orig).

The leaf `metadata-zstd` feature adds exact `zstd-safe=7.2.4` with
defaults disabled and `experimental`, using its `zstd_sys` re-export in one
small unsafe module. The safe `DCtx` wrapper has no static-arena constructor;
its creation calls `ZSTD_createDCtx` and its Drop calls `ZSTD_freeDCtx`, so it
must not wrap a static context.
[Safe DCtx implementation](https://github.com/gyscos/zstd-rs/blob/229054099aa73f7e861762f687d7e07cac1d9b3b/zstd-safe/src/lib.rs#L894-L945).

No version/source pin change is necessary for that feature selection. The new
feature graph and native-call policy still need an exact accepting artifact
gate; they cannot borrow the legacy reader's earlier results. Require bundled
static C, no `pkg-config` feature and **absence** of `ZSTD_SYS_USE_PKG_CONFIG`
(even a value of `0` selects that route). Reject unreviewed bindgen, debug,
thin, threading, alternate-backend and C-flag variations. macOS defaults disable
weak-symbol tracing in 1.5.7; an override must not silently introduce callbacks
outside the paid call graph.
[Exact sys build script](https://github.com/gyscos/zstd-rs/blob/434ca4cb364e8a81846a2d99d430977e07b15a52/zstd-safe/zstd-sys/build.rs),
[trace policy](https://github.com/facebook/zstd/blob/f8745da6ff1ad1e7bab384bd1f9d742439278e99/lib/common/zstd_trace.h).

## Small static-context path

The implemented neutral module is
[`crates/prisena-paimon/src/zstd.rs`](../../crates/prisena-paimon/src/zstd.rs).
Its interface is:

```rust
pub fn workspace_bytes() -> Result<usize, Error>;
pub fn decode<E>(
    stored: &[u8],
    output: &mut [u8],
    workspace: &mut [u64],
    checkpoint: impl FnMut() -> Result<(), E>,
) -> Result<usize, ZstdError<E>>;
```

The caller reserves before allocating and supplies all storage. Source and
output each have a 1 MiB ceiling; aligned context storage has a 128 KiB ceiling;
the declared frame window is capped at 8 MiB, and at most 256 internal blocks
are admitted. The workspace query validates
runtime 10507 and a nonzero estimate within the ceiling. The actual supplied
workspace, rather than only the native estimate, needs original working
payment. Source/output/context must be disjoint and remain live through the
call. The function itself does not allocate, grow a Vec, create a stream,
load a dictionary, construct an owning native context, or fetch native error
strings. Its fixed errors preserve the original typed interruption `E`.

The order is: checkpoint; validate supplied ceilings; read a complete ordinary
header; refuse dictionary IDs and excessive windows; refuse a known FCS larger
than the output; scan internal three-byte little-endian block headers under
the 256-block ceiling, checking raw/compressed stored sizes, RLE's one-byte
payload, reserved types, checked extents and exact checksum-tail placement;
find the first frame's exact compressed extent and require it
to equal the OCF payload slice; checkpoint; initialize the caller arena with
`ZSTD_initStaticDCtx`; call `ZSTD_decompressDCtx` with the actual destination
capacity; validate returned length; checkpoint before returning that length.
Legacy magic, magicless input and skippable frames are excluded. Concatenation
is explicitly excluded because `decompressDCtx` itself accepts multiple frames.
The caller cannot consume partial output after any error, including final
interruption. Zero dictionary ID does not prove an external dictionary was
never used by a writer; the decoder supplies none, so a required hidden
dictionary must fail or the frame must decode independently.
[Exact frame/bulk implementation](https://github.com/facebook/zstd/blob/f8745da6ff1ad1e7bab384bd1f9d742439278e99/lib/decompress/zstd_decompress.c).

The C header documents that a static object never resizes or mallocs; inadequate
space errors. It requires eight-byte alignment and external lifetime, and has
no corresponding free. In 1.5.7 the estimate is `sizeof(ZSTD_DCtx)`. Internal
entropy tables, work tables and literal scratch are inside that context or the
supplied output. The selected bulk/no-dictionary path avoids streaming window
buffers, dictionary construction and multi-dictionary hash sets. Calling
`ZSTD_freeDCtx` on a static object is prohibited. An 8 MiB window cap is a
format-policy ceiling, not an 8 MiB native allocation on this path.
[Static API contract](https://github.com/facebook/zstd/blob/f8745da6ff1ad1e7bab384bd1f9d742439278e99/lib/zstd.h#L1823-L1847),
[DCtx storage](https://github.com/facebook/zstd/blob/f8745da6ff1ad1e7bab384bd1f9d742439278e99/lib/decompress/zstd_decompress_internal.h),
[literal-buffer selection](https://github.com/facebook/zstd/blob/f8745da6ff1ad1e7bab384bd1f9d742439278e99/lib/decompress/zstd_decompress_block.c#L79-L127).

A custom allocator via `ZSTD_createDCtx_advanced` is a possible alternative:
callbacks could allocate only from a prepaid arena and reject every further
request. It adds callback lifetime, alignment, free and no-unwind obligations
and still requires the experimental API. The static constructor is smaller
for this finite bulk/no-dictionary profile. Neither alternative authorizes
unbounded upstream `read_to_end` with an outer compressed-size check.

## Work, stack, interruption and existing codec policies

`estimateDCtxSize` is **not** a total working estimate. Original payment must
also cover source, output, wrapper/header/error storage, allocator overhead,
retained decoded records and the exact native stack allowance. The C decoder
uses fixed-size automatic locals as well as context tables. Native stack needs
an exact target/compiler/flags call-graph and stack-usage assessment; it was not
measured by the tiny diagnostic. No multiplier of observed RSS qualifies it.

The allocation-free Rust prepass now caps internal blocks at 256 before either
native body scan or context construction. It checks interruption every 64
blocks. Raw/compressed blocks consume their declared stored size; RLE consumes
one stored byte, independently of its regenerated size; reserved block types
refuse. The last-block boundary plus an optional four-byte checksum must end
exactly at the payload slice. An empty-block flood of 257 blocks refuses before
context construction, while 256 valid empty blocks decode successfully.

This caps entropy-table reconstruction opportunities, but is not a quantified
instruction/work proof or a wall-clock guarantee. Admission still must charge
a source-derived upper bound for up to 256 block iterations/table operations
and bounded output work before entry. The module exposes no fabricated decoded-
byte work observation. Aggregate OCF blocks/files/work also need caller caps;
multiplying a finite per-block function by an unbounded file set is not bounded
table admission.

Neither extent scanning nor bulk decompression can call the Rust checkpoint
mid-call. Interruption is checked around native calls, and the final check
prevents publication after cancellation. The blocking owner must wait for the
actual call to return and join before claiming source quiescence/account-zero.
A 1 MiB ceiling bounds the supplied call's work domain; acceptable cancellation
latency still needs hostile-input testing under the selected cohort.

The existing ORC leaf, checked ORC and legacy ArrowAvro implementations use
streaming Zstd with an output ceiling and `window_log_max(23)`. No type named
`ZstdResourceLimiter` exists in the reviewed tree. Those policies are real
existing protections, but do not establish this stronger pre-constructor
native-arena proof. This change must preserve their current behavior and gates.
[ORC codec owner](../../crates/prisena-orc/src/compression.rs),
[checked ORC codec](../../third_party/orc-rust/src/bounded/compression.rs),
[checked ArrowAvro codec](../../third_party/arrow-avro/src/compression.rs).

## Record-path choice and remaining gates

The smaller Paimon route is shared neutral OCF framing/schema capture, exact
source slices, this static codec, then a closed Paimon Avro record scanner with
explicit schema/record/value/container/depth/work budgets. It can return
borrowed bytes/strings without constructing Arrow metadata. Framing capture
still does not validate compressed payloads or complete records; parsed schema
and materialized containers require their own prior payments. Every declared
record, branch, collection block and decoded trailing byte must be checked.
An unknown/unsupported writer field cannot silently disappear.

Extending generic Complete OCF is substantially broader: a new per-source codec
policy and native gate, prepass bounds, final reader's separate decompression
allocation, all-column Arrow constructors/layouts, temporary overlap and all
raw aliases/errors must be covered. A static prepass does not magically make
the existing final streaming Arrow reader allocate through this static arena.
Keeping legacy Complete null/Deflate profiles unchanged avoids importing that
additional proof into the initial Paimon metadata leaf.
[Shared OCF guide](../../crates/prisena-ocf/README.md).

The [bounded-reader decision](../decisions/0215-use-bounded-paimon-metadata-protocols-and-static-zstd.md)
records this static constructor/codec and source selection, while preserving
the native work/stack/cancellation, original funding and accepting-artifact
gates. No source pin replacement is selected. These research/module tests alone
grant no production profile. [Paimon scope](../decisions/0214-reintroduce-local-read-only-paimon-plugin.md),
[decision policy](../agents/domain.md#when-to-write-a-decision-record).

The implemented unit tests use ordinary OCF `inspect` payload offsets for all
50 archived files, preserve unknown-FCS behavior, and test exact/one-smaller
output, known/unknown sizes, caller ceilings, workspace shortage, dictionary,
window, skippable/concatenated/trailing/truncated frames, checksum corruption,
and typed interruption at three surrounding boundaries plus every 64 internal
blocks. Additional cases cover the exact/one-over 256-block ceiling, a required
raw dictionary with ID zero, and unknown-FCS expansion beyond the output cap.
A second ordinary test consumes the44 metadata files in the preserved current
Java corpus under `test-data/paimon-standard-v1`; no machine-specific cache or
ignored test is required. Rust results must bind the final module revision in the parent verification
record; no Rust/compiler pass is inferred from the C diagnostic. The test owners are
[`zstd_tests.rs`](../../crates/prisena-paimon/src/zstd_tests.rs).

Before admission, additionally require the real linked source/feature/flags
artifact cohort (including experimental binding layout), native no-hidden-heap
and stack/body proof, allocation-failure/one-smaller funding refusals, hostile
empty/many-block/malformed tables, actual typed cancellation and owner last-drop
tests, independent writer/scanner semantic comparisons, and the later confined
native plugin/Query workflow. No table Query or application acceptance follows
from a codec-only pass.
