# SecurityRonin `lzo` as the ORC LZO decoder replacement

- **Status:** Research and implementation record, non-normative; the follow-up
  in section 10 is integrated only on the `orc-lzo` feature branch
- **Researched:** 2026-08-24
- **Question:** Can [`SecurityRonin/lzo`](https://github.com/SecurityRonin/lzo)
  replace Prisena's caller-destination fork of `lzokay-native-rs` in the
  checked `orc-rust` decoder?
- **Source policy:** Primary sources only: the exact `lzo` release and Git
  history, crates.io metadata, Apache ORC specification and reference source,
  the exact Prisena `orc-rust` and `lzokay-native-rs` forks, and locally run
  builds from those sources

## Verdict

**Use the Prisena fork of `SecurityRonin/lzo` as the maintained decoder base.**
The `orc-lzo` feature branch implements and pins the missing member-progress
interface plus an ORC-owned concatenation adapter. This resolves the identified
codec-compatibility gap, but it does not by itself grant release acceptance:
formal performance evidence, the native gate, and the complete external matrix
remain separately classified. The base is materially easier to own than
`lzokay-native-rs`: it is pure safe Rust, `no_std`, zero-dependency,
Apache-2.0, fuzz-oriented, and decoder-only.

A live throwaway `orc-rust` substitution strengthens that conclusion: the
published 0.1.3 crate required only four changed lines across three files,
passed all 147 async library tests and strict Clippy, decoded Apache's official
10,000-row LZO ORC fixture exactly, and matched the current decoder across a
bounded corpus plus 20,000 deterministic mutations. That is enough to classify
it as a **direct replacement candidate behind a small adapter**, but not enough
to change the production pin: concatenated-member compatibility, a committed
ORC-LZO regression fixture, formal performance evidence, and the full Prisena
gates remain open.

It is **not yet a dependency-only direct replacement**:

1. `orc-rust` must change the crate name, error source, and one call site.
2. More importantly, Apache ORC's C++ reference decoder deliberately accepts
   multiple concatenated raw LZO members inside one compressed input, while
   `lzo::decompress_into` deliberately rejects every byte after the first
   canonical end marker as `InputNotConsumed`. The ORC specification does not
   explicitly describe this inner LZO-member behavior, but Apache's reference
   reader makes it part of the interoperability surface that Prisena should not
   silently narrow.
3. `lzo` declares Rust 1.85. Prisena's ORC leaf already declares Rust 1.94, so
   this is harmless locally, but published `orc-rust` 0.8 declares Rust 1.73.
   A future upstream `orc-rust` PR therefore needs an explicit MSRV decision.

| Classification | Result |
| --- | --- |
| Dependency-only direct replacement | **No** |
| Small `orc-rust` adapter for one standard LZO1X member | **Yes, prototyped successfully** |
| Feature-branch ORC-compatible replacement | **Yes**, concatenated-member adapter and official fixture verified |
| Release-accepted Prisena replacement | **No**, remaining performance/native/external gates are still open |
| Fundamentally unsuitable | **No** |

The implemented route adds a bounded one-member interface that reports named
input/output progress and keeps sequence policy inside `orc-rust`. Do not scan
for `0x11 0x00 0x00` in an ORC adapter: those bytes can occur inside literal
data, so only the decoder can identify the member boundary.

## Frozen subjects

| Subject | Exact revision and date | Role |
| --- | --- | --- |
| Prisena | `cfe892a1e69c43f2581598fc7719bbedb072ff85`, 2026-08-24 | Application dependency graph under review |
| Prisena `orc-rust` fork | [`78b735f292490e999164deda48afdcdeb129a92c`](https://github.com/hhhizzz/orc-rust/commit/78b735f292490e999164deda48afdcdeb129a92c), 2026-08-24 | Checked metadata/codec implementation using the LZO fork |
| Prisena `lzokay-native-rs` fork | [`c8d5ba03a8babbf782dcb27c24c6f9032069c0b9`](https://github.com/prisena/lzokay-native-rs/commit/c8d5ba03a8babbf782dcb27c24c6f9032069c0b9), 2026-08-23 | Private caller-destination patch |
| Original `lzokay-native-rs` | [`65d5ec9fc6ca38ef6e61dc8c10a013ebb6935a09`](https://github.com/arma-tools/lzokay-native-rs/commit/65d5ec9fc6ca38ef6e61dc8c10a013ebb6935a09), 2023-08-11 | Last upstream commit inherited by the Prisena fork |
| `lzo` crates.io 0.1.3 | release commit [`bcdd843a9ec211245a2a071edbdb2df7ccd33737`](https://github.com/SecurityRonin/lzo/commit/bcdd843a9ec211245a2a071edbdb2df7ccd33737), published 2026-08-06 | Candidate immutable release |
| `lzo` current `main` | [`531ff556defe8b2e83f5602237e3acb3d2287002`](https://github.com/SecurityRonin/lzo/commit/531ff556defe8b2e83f5602237e3acb3d2287002), 2026-08-20 | Maintenance and CI status |
| Apache ORC reference source | [`7f1dd1821bac79ccd017ca73d082bcaba1055b86`](https://github.com/apache/orc/commit/7f1dd1821bac79ccd017ca73d082bcaba1055b86), 2026-08-13 | ORC codec interoperability reference |

The decoder source, tests, manifest, and validation note at `lzo` `main` are
byte-for-byte unchanged from the 0.1.3 release; commits after 0.1.3 are CI and
repository-maintenance changes. Adoption should use the published release,
not an unversioned `main` pin.

## 1. The current Prisena contract

Prisena pins the checked `orc-rust` fork from its workspace
([root dependency](../../Cargo.toml)). That fork pins the private LZO revision
with default features disabled and only `decompress` enabled
([manifest](https://github.com/hhhizzz/orc-rust/blob/78b735f292490e999164deda48afdcdeb129a92c/Cargo.toml#L35-L49)). Its LZO path:

1. resizes the already resource-admitted scratch buffer to the checked ORC
   maximum decompressed block size;
2. calls `lzokay_native::decompress_all_into(compressed_bytes, scratch)`; and
3. truncates scratch to the exact returned byte count
   ([implementation](https://github.com/hhhizzz/orc-rust/blob/78b735f292490e999164deda48afdcdeb129a92c/src/compression.rs#L330-L342)).

The required leaf interface is consequently small:

```text
decode(compressed input, caller-owned bounded destination)
  -> exact initialized byte count or a typed error
```

The decoder must never choose an output allocation, grow the destination, or
write beyond it. It does **not** need an encoder: Prisena consumes LZO ORC, and
the current dependency already disables `lzokay-native-rs`'s `compress`
feature.

The private `lzokay-native-rs` patch meets the destination bound, checking the
complete instruction extent before each literal or match write
([bounded implementation](https://github.com/prisena/lzokay-native-rs/blob/c8d5ba03a8babbf782dcb27c24c6f9032069c0b9/src/decompress_into.rs#L10-L64)).
It has two relevant liabilities:

- it is a Git-only private patch over an upstream whose last commit was on
  2023-08-11; and
- it stops at the first end marker and returns without checking the cursor
  against input length
  ([termination path](https://github.com/prisena/lzokay-native-rs/blob/c8d5ba03a8babbf782dcb27c24c6f9032069c0b9/src/decompress_into.rs#L117-L172)).

That second behavior neither decodes a valid concatenated sequence nor rejects
trailing garbage. Replacing it with `lzo` would make the single-member path
strictly fail closed, while also making the existing concatenation gap visible.

## 2. Algorithm compatibility with ORC

### What ORC requires

ORC stores generic-compressed streams as independently decompressible chunks.
Each has a three-byte little-endian `(stored_length * 2 + is_original)` header,
and the Postscript's `compressionBlockSize` is an upper bound on the expanded
size. The normal default is 256 KiB. An original chunk bypasses the codec; only
a compressed chunk reaches LZO
([ORC v1 compression specification](https://orc.apache.org/specification/ORCv1/#compression)).

The file enum calls codec 3 `LZO`, without naming a sub-variant. Two Apache
reference implementations resolve the ambiguity:

- current ORC Java constructs Airlift's `LzoCompressor` and `LzoDecompressor`
  for `CompressionKind.LZO`
  ([Java codec selection](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/java/core/src/java/org/apache/orc/impl/WriterImpl.java#L292-L307)); and
- ORC C++ carries a raw LZO command decoder with the familiar LZO1X M1-M4
  state machine and canonical `0x11 0x00 0x00` end marker
  ([decoder](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/c%2B%2B/src/LzoDecompressor.cc#L65-L377)).

`SecurityRonin/lzo` explicitly decodes raw standard LZO1X output from
`lzo1x_1`, `lzo1x_1_15`, and `lzo1x_999`, with no container or embedded output
length
([crate contract](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L1-L20)).
The instruction implementation is the same LZO1X family: literal extensions,
M1-M4 matches, overlapping back-references, and the canonical end marker
([decoder implementation](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L128-L219)).

**Inference:** the primitive algorithm is compatible with ORC LZO. The live
spike in section 6 confirmed that inference for Apache's official LZO fixture;
it does not yet establish every writer or concatenated-member case.

The crate intentionally excludes the Linux kernel bitstream-version/RLE
extension. Apache ORC's Java and C++ paths use standard LZO1X and expose no such
extension, so this is not an identified ORC gap. The negative case should still
be locked by a test so a kernel stream is rejected instead of misdecoded.

### The concatenated-member gap

Apache ORC C++ says that LZO can concatenate blocks and therefore loops until
the complete compressed input is consumed. After each member it verifies the
two zero trailer bytes, advances, resets member state, and continues
([reference behavior](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/c%2B%2B/src/LzoDecompressor.cc#L69-L78),
[member completion](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/c%2B%2B/src/LzoDecompressor.cc#L365-L377)).

`lzo::decompress_into` instead returns `Error::InputNotConsumed` if any byte
remains after the first canonical member
([strict termination](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L193-L212)).
That is a good default for a one-member primitive, but the public API does not
return the consumed input offset, so `orc-rust` cannot safely loop over members.

This is the one likely upstream change. Acceptable shapes include:

- a low-level `decompress_member_into` returning `(written, consumed)`, while
  keeping `decompress_into` strict; or
- a dedicated `decompress_concatenated_into` that consumes all members and
  returns the total initialized output.

Either API must retain the same caller-owned destination, reject trailing
garbage, account the total output across members, and never discover boundaries
by searching for marker bytes.

## 3. API, resource, safety, and dependency comparison

| Concern | `SecurityRonin/lzo` 0.1.3 | Prisena `lzokay-native-rs` fork | Effect |
| --- | --- | --- | --- |
| Algorithm | Standard raw LZO1X (`_1`, `_1_15`, `_999`) | Pure-Rust lzokay LZO decoder | Official ORC fixture passed; broader corpus pending |
| Caller-owned output | `decompress_into(&[u8], &mut [u8]) -> Result<usize, Error>` | `decompress_all_into(&[u8], &mut [u8]) -> Result<usize, Error>` | Same deep interface |
| Decoder allocation | None with `default-features = false` | None in the private call | Same runtime ownership |
| Output enforcement | Literal and match capacity checked before that copy | Complete instruction range checked before that copy | Both bounded; `lzo` is simpler to audit |
| Malformed input | Five precise errors, including trailing input | I/O errors plus broad `Unknown`; trailing input is not checked | `lzo` is stronger |
| Unsafe | Entire crate `#![forbid(unsafe_code)]` | Decompress-only path is safe, but the same crate's disabled compressor contains unsafe code | `lzo` prevents feature-drift exposure |
| Runtime platform | `#![no_std]`; optional allocating wrapper | `std`/`Cursor`/`Read` | `lzo` is narrower |
| Normal dependencies | Zero | `thiserror`; `byteorder` for decompress | `lzo` has less audit surface |
| License | Apache-2.0 | MIT | Both compatible; Apache-2.0 aligns with ORC |
| Declared MSRV | 1.85 | None declared | Fine for Prisena 1.94; upstream `orc-rust` 1.73 decision needed |
| Encoder | None | Present behind disabled feature | No loss for Prisena's reader path |

The relevant `lzo` properties are fixed in the 0.1.3 manifest: Rust 1.85,
Apache-2.0, one optional `alloc` feature, and `unsafe_code = "forbid"`
([manifest](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/Cargo.toml#L1-L34)).
The crate itself reinforces both `no_std` and `forbid(unsafe_code)` at the
source root
([crate attributes](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L19-L25)).

Capacity control is structural:

- length extension arithmetic saturates rather than wraps;
- literals check both destination and input capacity before copying;
- matches reject zero/before-start distances and check destination capacity
  before writing; and
- the optional allocating convenience allocates exactly the caller's
  `max_len`, never a stream-declared length
  ([bounds implementation](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L70-L125),
  [allocating wrapper](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L221-L229)).

An error is not transactional: earlier valid instructions may already have
written into the caller's scratch before a later instruction fails. That is
safe for `orc-rust`, because scratch is unpublished and discarded on error.

The crates.io 0.1.3 record is non-yanked, gives checksum
`3f0f2b6cc4315b56c9feb218f1a26675e64c60b9a2d46c1cca40479ee6bdb3d6`,
and declares no dependencies
([release metadata](https://crates.io/api/v1/crates/lzo/0.1.3),
[dependency metadata](https://crates.io/api/v1/crates/lzo/0.1.3/dependencies)).
Use the non-allocating feature set:

```toml
lzo = { version = "=0.1.3", default-features = false }
```

Do not call the allocating `decompress` convenience from `orc-rust`.

## 4. Error semantics

`lzo::Error` has five stable, copyable variants:

- `InputOverrun`
- `OutputOverrun`
- `LookbehindOverrun`
- `InputNotConsumed`
- `Malformed`

([error definition](https://github.com/SecurityRonin/lzo/blob/bcdd843a9ec211245a2a071edbdb2df7ccd33737/src/lib.rs#L27-L54)).

These map cleanly into `orc-rust`'s existing `BuildLzoDecoder` Snafu boundary;
the source type changes from `lzokay_native::Error` to `lzo::Error`, but the
public ORC error taxonomy need not change
([current error adapter](https://github.com/hhhizzz/orc-rust/blob/78b735f292490e999164deda48afdcdeb129a92c/src/error.rs#L154-L159)).

The ORC adapter should preserve the specific source error for diagnostics while
continuing to classify it as malformed/unsupported input at the format seam.
It must not retry `OutputOverrun` with a larger destination: the Postscript
block size is the admitted upper bound, so overrun means the file violates the
checked ORC contract.

## 5. Maintenance and supply-chain posture

The project is active, but very young:

- GitHub records the repository as created 2026-06-07, unarchived, with its
  latest push on 2026-08-20; current `main` is the successful CI maintenance
  commit `531ff556...`
  ([repository](https://github.com/SecurityRonin/lzo),
  [latest commit](https://github.com/SecurityRonin/lzo/commit/531ff556defe8b2e83f5602237e3acb3d2287002)).
- crates.io has four releases, with 0.1.3 published 2026-08-06 and current as of
  this research
  ([crate history](https://crates.io/api/v1/crates/lzo)).
- Git history has 32 commits under one author identity, crates.io lists one
  owner, and the three current reverse dependencies are other
  SecurityRonin/Albert Hui crates rather than independent adoption
  ([owners](https://crates.io/api/v1/crates/lzo/owners),
  [reverse dependencies](https://crates.io/api/v1/crates/lzo/reverse_dependencies?page=1&per_page=100)).

Thus it is **maintained, not mature**. The bus factor and independent ecosystem
evidence are both one. Keeping a recoverable Prisena fork as contingency is
reasonable, but there is no reason to make that fork the first adoption path.

### Tests, fuzzing, and CI

The committed evidence is stronger than `lzokay-native-rs`'s current surface:

- eight liblzo2-produced round-trip vectors cover `lzo1x_1` opcode probes and
  real `lzo1x_999` content
  ([round-trip suite](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/tests/roundtrip.rs));
- the error suite covers precise malformed cases and runs 20,000 deterministic
  arbitrary inputs through the public API
  ([error suite](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/tests/errors.rs));
- a libFuzzer target calls the bounded API over arbitrary bytes
  ([fuzz target](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/fuzz/fuzz_targets/decompress.rs)); and
- CI gates default/no-default features, Clippy, MSRV, dependency policy, 100%
  public-API line coverage, and a fuzz-target build
  ([workflow](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/.github/workflows/ci.yml)).

Evidence boundaries remain important. CI **builds** the fuzz target; it does not
run a long fuzz campaign on every change. The documented 32.4 MiB real corpus
and three-million-input differential run are one-time observations. The harness
and method are retained, but the non-redistributable corpus and run artifact are
not in CI
([validation scope](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/docs/validation.md#L11-L23),
[one-time corpus](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/docs/validation.md#L43-L112)).
There is also no upstream performance benchmark.

The 0.1.3 package and license file are Apache-2.0. Two comments still say
"MIT-licensed" after the project relicensed; the project's own ADR records
those as stale wording rather than a license ambiguity
([license decision](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/docs/decisions/0008-packaging-license-and-name.md#L9-L18)).
They should be cleaned up upstream but do not block use of 0.1.3.

## 6. Minimal replacement shape

For the one-member case, the `orc-rust` delta is deliberately narrow:

1. replace the Git `lzokay-native` dependency with exact published
   `lzo = { version = "=0.1.3", default-features = false }`;
2. replace `lzokay_native::decompress_all_into` with
   `lzo::decompress_into`; and
3. change the Snafu source type to `lzo::Error`.

The surrounding checked scratch reservation, ORC block-size admission, and
truncate-to-written logic stay unchanged. No universal codec abstraction and
no new allocation interface are warranted.

### Live replacement spike

A throwaway checkout applied exactly that substitution. The diff was three
files and four changed lines: one manifest dependency, one function call, and
the Snafu source type. It produced the following observed results:

- `cargo test --features async --lib --offline` passed all **147** library
  tests;
- after formatting, `cargo clippy --features async --lib --offline -- -D warnings`
  passed;
- the Apache fixture
  [`examples/TestVectorOrcFile.testLzo.orc`](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/examples/TestVectorOrcFile.testLzo.orc)
  was fixed at SHA-256
  `17b537324121b9fab8848a2f3e6918f15c89ada3975d6f3fd675d1e47a6f1f5b`
  and 121,311 bytes. The patched CLI reported LZO, a 1,000-byte compression
  block, 10,000 rows, and two Stripes. Its full 10,000-line JSON export was
  semantically identical after `jq` normalization to Apache's checked-in
  [expected JSON](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/examples/expected/TestVectorOrcFile.testLzo.jsn.gz);
- a cross-decoder harness covered four non-empty corpus cases plus the
  canonical empty marker, totaling **786,446 decoded bytes**. Candidate and
  current decoder outputs were exact; exact destinations succeeded, while
  one-byte-smaller destinations and truncated inputs failed closed; and
- 20,000 deterministic mutations produced `both_ok_equal = 13,916`,
  `both_error = 6,084`, `old_only = 0`, `candidate_only = 0`, and
  `output_mismatch = 0`.

A four-pair performance screen found no stable candidate regression: for a
256 KiB zero-filled payload the candidate/current elapsed ratio ranged from
0.761 to 1.072, and for deterministic pseudorandom input from 0.957 to 1.007.
Four pairs are smoke evidence only, not a benchmark result; the formal paired
gate below remains required.

This spike proves that the published API is a genuinely small adapter and that
it reads one official ORC-LZO family correctly. It does not exercise the
concatenated-member behavior, commit an ORC fixture into the Rust test suite,
or satisfy Prisena's full local/Paimon/remote/native gates.

### Concatenated-member API prototype

A second disposable spike exercised the missing boundary directly. Two valid
raw LZO1X members whose combined logical output was 39 bytes were concatenated
into one input, matching the member sequence accepted by Apache ORC C++.
Observed behavior was:

- the current Prisena `lzokay-native-rs` fork returned `Ok(19)`, silently
  publishing only the first member;
- published `lzo` 0.1.3 returned `Err(InputNotConsumed)`, correctly refusing
  the trailing member but providing no cursor with which the ORC adapter could
  continue; and
- a local `decompress_partial_into` prototype returning consumed and written
  byte counts, combined with a small `orc-rust` loop, returned `Ok(39)` and the
  exact combined output.

The prototype retained the existing strict `decompress_into` API as a wrapper,
so ordinary callers still reject trailing bytes. Its all-feature suite passed
12 error tests, eight round-trip tests, and the doctest; its no-default-feature
suite passed 11 error tests, eight round-trip tests, and the doctest; and
all-target/all-feature Clippy passed with warnings denied. The patched
`orc-rust` again passed all 147 async library tests and strict Clippy.

This proves the proposed seam is sufficient and small; it does not turn the
unpublished prototype into an adoptable dependency. The API, tests, and
documentation still need review and release by `SecurityRonin/lzo` (or a
deliberate Prisena fork) before the production pin can move.

Before adoption, resolve the concatenated-member contract through
`SecurityRonin/lzo` itself. If its maintainers prefer to keep member iteration
at a container layer, a consumed-input API is the smallest reusable seam. Only
if upstream declines that seam should Prisena consider a narrow fork of `lzo`;
that would still be a smaller and safer maintenance surface than keeping the
full `lzokay-native-rs` compressor/decompressor crate.

### Upstream PR boundary

There are potentially two upstream changes:

1. **SecurityRonin/lzo:** expose bounded member consumption or concatenated
   decoding, with tests based on Apache ORC's behavior.
2. **datafusion-contrib/orc-rust:** adopt the published decoder and its error
   adapter after compatibility/performance gates pass.

The second PR must call out that `lzo` 0.1.3 declares Rust 1.85 while
`orc-rust` 0.8 declares Rust 1.73
([orc-rust manifest](https://github.com/datafusion-contrib/orc-rust/blob/3c5d447473186858478f6eb84a17898b667952ed/Cargo.toml#L18-L28)).
Prisena's local Rust 1.94 floor is not evidence that this MSRV change is
acceptable upstream.

## 7. Recommended experiment and acceptance matrix

All correctness rows are hard gates. Performance and upstream-policy rows need
an explicit recorded decision rather than silent acceptance.

| Gate | Experiment | Acceptance |
| --- | --- | --- |
| Immutable dependency | Use crates.io `lzo =0.1.3`, default features off; inspect `Cargo.lock`, checksum, and `cargo tree -e normal` | Exact 0.1.3 checksum; no normal dependencies; `alloc` disabled |
| Declared MSRV | Build/test `lzo` on 1.85 and the patched `orc-rust` at its declared floor | `lzo` passes 1.85; upstream `orc-rust` either preserves its accepted floor or records/accepts a bump |
| Destination bound | Decode known blocks into exact, one-byte-smaller, zero-length, and maximum ORC-block destinations | Exact succeeds; one-byte-smaller is `OutputOverrun`; no retry or growth; canaries outside the slice unchanged |
| Standard LZO1X variants | Generate independent blocks with liblzo2 `lzo1x_1`, `_1_15`, and `_999` across literal-heavy, repetitive, high-entropy, and long-distance inputs | Byte-exact output equal to liblzo2 for every block |
| Official ORC fixture | Read Apache [`TestVectorOrcFile.testLzo.orc`](https://github.com/apache/orc/blob/7f1dd1821bac79ccd017ca73d082bcaba1055b86/examples/TestVectorOrcFile.testLzo.orc) through patched `orc-rust` | Schema, row count, and every decoded value match Apache's expected output |
| Independent writers | Produce LZO ORC with current Apache ORC Java/Airlift and Apache ORC C++; include small/custom block sizes and multiple Stripes/Streams | Apache Java, Apache C++, current decoder, and candidate decoder agree byte-for-byte |
| Concatenated member | Put two independently encoded canonical LZO1X members in one ORC compressed input, using Apache C++ as oracle | Candidate consumes both, returns the combined output, and never treats marker-like literal bytes as boundaries |
| Trailing garbage | Append non-member bytes after a valid member | Deterministic typed rejection; no partial output is published |
| Malformed matrix | Truncated opcode/trailer, missing EOS, invalid EOS, length-extension exhaustion, lookbehind underflow, output overrun | No panic/hang; stable typed error; no allocation beyond admitted scratch |
| Kernel extension negative | Supply the unsupported kernel bitstream-version/RLE form | Explicit rejection, never silent standard-LZO decoding |
| Differential corpus | Extract every compressed chunk from the accepted ORC-LZO corpus and decode with Apache reference, current lzokay fork, and candidate | Candidate equals Apache on all valid chunks; disagreements are retained as fixtures; lzokay is not an oracle for concatenation |
| Decoder fuzz | Fuzz arbitrary raw members plus mutation-fuzz real ORC LZO chunks for at least 30 minutes per target under exact and undersized destinations | Zero panic, timeout, or out-of-bounds symptom; all failures typed |
| Micro performance | Alternating Criterion arms over 4 KiB, 64 KiB, and 256 KiB decoded blocks for text, repeated values, and high entropy, reusing identical scratch | Investigate any >10% median throughput regression; no retained/allocation regression |
| End-to-end performance | Alternate complete ORC scans on representative multi-Stripe files, minimum five paired runs per arm on macOS arm64 | No >5% median elapsed-time regression without an explicit product decision |
| Prisena local path | Open, navigate, Preview, Introspect, and Query a standalone LZO ORC file | Exact structure and logical rows; typed malformed failures; no new UI behavior |
| Paimon path | Reference the same LZO ORC file as an active Paimon data child and exercise table Query plus native child routes | Same bytes/rows as standalone; containment and File Reference gates unchanged |
| Remote path | Exercise the same Revision through the guarded range reader | No extra object reads or wider ranges; endpoint-stop retained-structure behavior unchanged |
| Full downstream gates | `cargo test --workspace --all-targets`, ignored external gates as separately classified, rustfmt, Clippy `-D warnings`, frontend tests/build, native smoke | All currently required gates remain green; Browser Mock is not native codec evidence |

### Admission states

- **Spike accepted:** manifest/call/error adapter compiles and the official
  single-member ORC fixture passes. **Achieved by the throwaway spike above.**
  This does not replace the production pin.
- **Decoder accepted:** all algorithm, concatenation, malformed, differential,
  fuzz, and performance gates pass.
- **Prisena accepted:** standalone, Paimon, remote, full workspace, and native
  gates pass against the exact lockfile.
- **Upstream-ready:** the datafusion-contrib MSRV decision is explicit and the
  patch depends only on the published crate, not a Prisena Git fork.

## 8. Local verification performed for this research

The exact `SecurityRonin/lzo` `main` checkout at `531ff556...` was tested on
macOS arm64. Its decoder sources are unchanged from 0.1.3.

| Command | Result |
| --- | --- |
| `cargo test --locked --all-features` on Rust 1.96.0 | 11 error tests, 8 round-trip tests, and 1 doctest passed |
| `cargo test --locked --no-default-features` on Rust 1.96.0 | 10 error tests, 8 round-trip tests, and 1 doctest passed |
| The same two test commands on Rust 1.85.0 | Same suites passed |
| `cargo clippy --locked --all-targets --all-features -- -D warnings` | Passed |
| `cargo fmt --all -- --check` | Passed |
| `cargo tree --locked -e normal --no-default-features` | Only `lzo`; no dependencies |

The original live `orc-rust` research work was isolated and disposable; at that
stage no Prisena or maintained-fork dependency was changed. Together with the
official Apache fixture, it confirmed **candidate quality and one-member spike
acceptance**, not complete ORC decoder or Prisena admission. Section 10 records
the later feature-branch implementation.

## 9. Maintenance-base comparison

If Prisena intends to own the decoder instead of merely consuming an upstream
release, **fork `SecurityRonin/lzo`, not `lzokay-native-rs`, as the maintained
base for the current read-only ORC requirement**. Owning the fork removes much
of the upstream-availability difference, so the deciding factors become the
amount of code Prisena must understand, the strength of its invariants, and the
size of every future correctness patch.

Both projects are pure Rust. Despite the word `native` and its origin as a
port of the C++ `lzokay` project, `lzokay-native-rs` is **not an FFI wrapper**
and does not link C or C++ in Prisena's runtime path
([crate description](https://github.com/arma-tools/lzokay-native-rs/blob/65d5ec9fc6ca38ef6e61dc8c10a013ebb6935a09/src/lib.rs#L1-L4),
[manifest](https://github.com/arma-tools/lzokay-native-rs/blob/65d5ec9fc6ca38ef6e61dc8c10a013ebb6935a09/Cargo.toml)).
Its `minilzo-rs` dependency is development-only test/oracle infrastructure.

| Ownership concern | `SecurityRonin/lzo` 0.1.3 base | Prisena `lzokay-native-rs` base | Maintenance consequence |
| --- | --- | --- | --- |
| Rust source size at the frozen revisions | One 229-line decoder source file | 1,268 lines upstream; 1,466 after Prisena's 194-line caller-destination decoder was added | The `lzo` base is about 6.4 times smaller than the current fork by physical Rust source lines. The count is not a complexity metric, but the ownership difference is large. |
| Product scope | Decompression only; one bounded core plus an optional allocating wrapper | Compression and decompression are default features; the compressor alone is 740 lines | Decoder-only scope matches Prisena. `lzokay-native-rs` is preferable only if Prisena deliberately wants to own an LZO encoder too. |
| Decoder implementation | One state machine backs both public APIs | The original allocating/`Read` decoder and Prisena's caller-destination decoder are separate state machines | A parser or malformed-input fix has one implementation site in `lzo`, but can diverge across two in the current fork. |
| ORC-facing API | Caller-owned destination is the primary API; trailing bytes have a precise `InputNotConsumed` error | Caller-owned destination is a Prisena-only patch; the shared error type is mostly `Unknown`, `OutputOverrun`, or I/O | `lzo` already exposes the deeper interface and stronger failure taxonomy Prisena needs. |
| Standard algorithm range | Explicitly standard raw LZO1X from `_1`, `_1_15`, and `_999`; kernel RLE extension explicitly out of scope | Ported from `lzokay`: compressor is `_999`-like and decoder is intended to accept other LZO1X implementations ([upstream contract](https://github.com/AxioDL/lzokay#objective)) | Both cover the standard ORC primitive; `lzo` states its boundary more precisely. |
| Concatenated ORC members | Strictly rejects member two today; the proven partial API change exposes `(consumed, written)` and preserves the strict wrapper | Silently returns after member one today; a fix must add consumed-input accounting, strict trailing-byte behavior, and decide how both decoder implementations behave | Neither is correct as-is. The `lzo` patch is smaller and already passed a prototype; its current failure is also safer than silently publishing a prefix. |
| Unsafe code | Whole crate is `#![forbid(unsafe_code)]` | Both decoder implementations are safe Rust, but the default-enabled compressor contains extensive raw-pointer `unsafe` and the crate does not forbid unsafe globally | Prisena's current decoder-only feature excludes that compressor, but choosing the whole fork as a base still makes the unsafe encoder part of the project unless it is removed. |
| Runtime dependencies and platform | Zero dependencies; `no_std`; default `alloc` can be disabled | `std`; normal `thiserror`, plus `byteorder` for decompression; default features enable both directions | `lzo` has the smaller supply-chain and feature-interaction surface. |
| Committed tests | Eight liblzo2-produced vectors, eleven all-feature error/robustness tests, a 20,000-input deterministic arbitrary-byte test, and a libFuzzer target | Thirteen comparatively large paired fixtures and round-trip/minilzo compatibility tests; Prisena adds one exact/undersized-destination test; no fuzz target or malformed-input matrix | `lzokay-native-rs` has the larger historical fixture corpus; `lzo` has materially stronger hostile-input and failure-contract coverage. Retain the useful lzokay fixtures as migration inputs rather than retaining its implementation. |
| CI evidence | Current green runs gate all/default-free builds, tests, Clippy, declared MSRV, 100% public-API line coverage, fuzz-target build, dependency policy, and the effective unsafe lint ([workflow](https://github.com/SecurityRonin/lzo/blob/531ff556defe8b2e83f5602237e3acb3d2287002/.github/workflows/ci.yml), [green run](https://github.com/SecurityRonin/lzo/actions/runs/32323217388)) | A committed older workflow runs all-feature check/fmt/Clippy/tests, but GitHub's API currently returns no retained workflow runs; it does not separately gate the decoder-only feature ([workflow](https://github.com/arma-tools/lzokay-native-rs/blob/65d5ec9fc6ca38ef6e61dc8c10a013ebb6935a09/.github/workflows/CI.yml), [runs](https://api.github.com/repos/arma-tools/lzokay-native-rs/actions/runs)) | `lzo` starts from the stronger demonstrated gate. Its workflow calls a SHA-pinned SecurityRonin reusable workflow; a self-maintained Prisena fork should copy equivalent gates into Prisena-owned CI rather than depend on that external repository indefinitely. |
| Maintenance and bus factor | Created 2026-06-07; 32 commits from one contributor; last push 2026-08-20 | Original created 2022-09-29; 34 commits across two contributors; last push 2023-08-11. The Prisena fork adds one in-house commit | `lzo` is active but young and single-maintainer; lzokay has more age but is dormant. Once Prisena owns either fork, both effectively acquire Prisena's bus factor, so smaller audit surface matters more than repository age. ([`lzo` metadata](https://api.github.com/repos/SecurityRonin/lzo), [`lzo` contributors](https://api.github.com/repos/SecurityRonin/lzo/contributors), [lzokay metadata](https://api.github.com/repos/arma-tools/lzokay-native-rs), [lzokay contributors](https://api.github.com/repos/arma-tools/lzokay-native-rs/contributors)) |
| License | Apache-2.0 | MIT | Both are permissive and usable; preserve the selected base's notices and license. License is not the deciding factor here. |
| MSRV | Explicit Rust 1.85 and exercised in CI | No declared or separately tested MSRV | Prisena's Rust 1.94 floor accepts either. `lzo` is more predictable for an owned crate, while an eventual `orc-rust` upstream change still needs the separate 1.73-to-1.85 decision. |

The raw source counts above are reproducible at the frozen commits: `lzo`
contains 229 lines under `src/`; original `lzokay-native-rs` contains 740
compressor, 228 decompressor, 220 crate-root, and 80 utility lines; the Prisena
fork adds a 194-line second decoder and four other lines. They intentionally do
not count fixtures, documentation, CI, or generated files.

### Base-selection decision

Choose the `lzo` base for Prisena and carry only a narrow ORC-oriented delta:

1. expose one-member consumption as `(consumed, written)` while retaining
   strict `decompress_into` behavior;
2. add concatenated-member, marker-in-literal, trailing-garbage, and official
   Apache ORC fixtures;
3. preserve `no_std`, zero normal dependencies, caller-owned destination, and
   `forbid(unsafe_code)` as non-negotiable invariants; and
4. replace the external reusable workflow with equivalent Prisena-owned CI,
   including no-default, MSRV, coverage, fuzz-build, and dependency gates.

Keep `prisena/lzokay-native-rs` pinned and recoverable until the new fork passes
the complete decoder and Prisena acceptance matrix, but treat it as rollback,
not the place for new feature work. The exception is a future product decision
to write LZO: `lzo` has no encoder, so that decision would require either a
separate encoder or a fresh comparison in which lzokay's 740-line compressor
is relevant rather than dead ownership weight.

## 10. Implementation follow-up

The approved maintenance route was implemented on 2026-08-24 without opening
an upstream pull request:

- [`prisena/lzo`](https://github.com/prisena/lzo) was created as a GitHub fork,
  with local checkout `/Users/qiwei.huang/Source/prisena-forks/lzo`, upstream
  remote `SecurityRonin/lzo`, and maintenance branch
  `prisena/orc-member-consumption`.
- Immutable commit
  [`066436897b8932dfa57b744a9ab4e8046b315d74`](https://github.com/prisena/lzo/commit/066436897b8932dfa57b744a9ab4e8046b315d74)
  adds `MemberDecode { input_consumed, output_written }` and
  `decompress_member_into`. The strict `decompress_into` wrapper still rejects
  trailing bytes. Literal marker bytes, concatenated members, empty-member
  progress, exact/undersized destinations, and both public entries are covered.
- That decoder commit passed all-feature and no-default-feature tests, strict
  all-target Clippy, rustfmt, and its declared Rust 1.85 test suite locally.
- Maintenance commit
  [`5fb72f6deecff6869524c03da7baf4efe32da7cd`](https://github.com/prisena/lzo/commit/5fb72f6deecff6869524c03da7baf4efe32da7cd)
  replaces the SecurityRonin reusable workflow with Prisena-owned format,
  feature-matrix, MSRV, documentation, dependency, fuzz-build, coverage, and
  aggregate gates; it also makes release automation manual-only. The complete
  [GitHub CI run](https://github.com/prisena/lzo/actions/runs/32703390263)
  passed.
- The existing `hhhizzz/orc-rust` fork received branch
  `prisena/lzo-member-decoder`. Immutable commit
  [`72e0363b74e1cba85d0368163ff72827d0c0cf7b`](https://github.com/hhhizzz/orc-rust/commit/72e0363b74e1cba85d0368163ff72827d0c0cf7b)
  pins the decoder commit, raises the fork's declared Rust floor to 1.85, and
  keeps concatenation policy inside its private LZO adapter. It rejects empty
  compressed payloads, truncated later members, and aggregate output overrun
  without publishing a successful prefix.
- The final `orc-rust` state passed 151 library tests and strict Clippy. Apache
  fixture `TestVectorOrcFile.testLzo.orc` retained SHA-256
  `17b537324121b9fab8848a2f3e6918f15c89ada3975d6f3fd675d1e47a6f1f5b`;
  the patched CLI reported LZO, a 1,000-byte block, 10,000 rows, and two
  Stripes, and its 10,000 JSON records were semantically identical to Apache's
  expected output.
- Prisena branch `orc-lzo` pins the new `orc-rust` commit and updates the root
  lockfile. A registry `lzokay-native` entry deliberately remains through the
  separate published `orc-rust` dependency used by Paimon; the migrated Git
  ORC path now uses only `prisena/lzo`.
- Prisena rustfmt and workspace all-target Clippy with warnings denied passed.
  The `prisena-orc` leaf passed all eight tests; four standalone ORC lifecycle
  tests and the Paimon ORC child/query test passed; and all 104 all-target tests
  outside the socket-owning `prisena-core` and Tauri shell crates passed. The
  attempted complete workspace run reached only pre-existing isolated HTTP/
  Bucket-Discovery fixtures that require binding loopback sockets: 20 core and
  six shell tests were rejected by the managed sandbox with `Operation not
  permitted`. That is an environment-blocked remainder, not a passing full
  workspace gate and not an observed LZO failure.

The maintained lzokay fork remains the rollback until the complete Prisena
acceptance matrix passes. This implementation record does not claim an upstream
`orc-rust` MSRV decision, a formal performance result, or release admission.

## Recommendation

1. Freeze the current Prisena `lzokay-native-rs` revision as the rollback, but
   stop expanding it as the preferred maintenance path.
2. Keep the `orc-lzo` dependency pins immutable and finish the formal
   performance, independent-writer, native, and external Prisena gates before
   merging or making a release claim.
3. If those gates pass, merge the feature branch and keep the lzokay fork
   recoverable for one release cycle before deprecation.
4. Offer the generic member-progress interface back to `SecurityRonin/lzo`
   only as a separable upstream contribution; Prisena adoption no longer
   depends on that external timeline.
5. Prepare any datafusion-contrib `orc-rust` PR only after its Rust 1.73 to
   1.85 MSRV choice is explicitly accepted upstream.

On current evidence, this route is more maintainable and safer than owning the
existing lzokay fork, while preserving an honest boundary around the remaining
cross-writer, performance, native, and release evidence.
