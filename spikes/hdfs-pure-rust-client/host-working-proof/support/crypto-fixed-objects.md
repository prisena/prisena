# Fixed Rust value census for the selected primitive call chains

This is a source-only follow-up to the immutable parent audit, not a machine-stack measurement. The original `README.md` and `handoff.json` are unchanged. No API, constructor, authentication, crypto operation, clock, entropy function, test or generated program was executed. The extra compilation only emits layout constants.

## Correction to the original clock paragraph

The original README's statement that the *selected Host provider* uses `client::now()` is incorrect. Under `prisena-host-acquisition`, client.rs obtains time from `net.client_time()` at the AS/TGS call sites (the reviewed view's lines1549/1829/1839), which leads through `HostNet::check` to caller-supplied `HostIo::checkpoint`. `client::now()`/SystemTime is the `cfg(not(feature="prisena-host-acquisition"))` branch. The caller may independently use SystemTime, but the SystemTime inspection is not evidence for the selected provider callback. This correction does not alter the chrono formatting/parsing or primitive conclusions. The callback's concrete layout and implementation remain caller-owned evidence.

## Model and boundary

The counted quantity is the sum of fixed Rust value layouts simultaneously owned by a synchronous call tree rooted at the selected `Key::{encrypt,decrypt,checksum,verify_checksum}`/`derive_key` or `der::{time,Reader::time}` boundary. Byte-buffer backing has its separate previous formulas. Caller request/reply owners, private AS/TGS future state, parent DER construction, HostIo callbacks, task boxes and permits are outside this root and must be added by the owner ledger.

The census deliberately counts named bindings even after their last use and charges overlapping callee results/caller destinations separately, including Copy arrays and closure fields. It adds mutually exclusive initialization/finalization/error branches in several rows. A loop does not multiply a live value by its iteration count: one iteration returns before the next; the exceptional source `repeat80!` shadowed indices are nevertheless all charged below. No selected dependency call is recursively re-entered. Normal borrowing does not duplicate the referred-to schedule, block buffer, key, source or state.

Terminal operations are primitive integer/SIMD operations, bounds/index/slice references, and the separately audited standard allocation/copy/drop operations. Their ABI spills, compiler-generated machine stack locations, allocator metadata/native internals, panic/abort machinery, guard pages, register copies and process RSS are not requested Rust object layouts and are not claimed here. In particular, this is not permission to replace a concrete boxed-future size gate with a stack estimate.

## Audited size classes and new const checks

The inherited exact Apple compile checks cover Aes256≤1024, Hmac<Sha384>≤512, SHA384≤256, Parsed≤256 and DelayedFormat≤128. New `followup/layout.rs` const checks also passed:

| Concrete type | Apple size / align | Conservatively used slot |
| --- | ---: | ---: |
| core::fmt::Formatter |24 /8|64|
| core::fmt::Arguments |16 /8|64|
| chrono::format::Item |24 /8|64|
| Option<(&str,Item)> |40 /8|96|
| cipher InOut<Block> |16 /8|64|
| cipher InOutBuf<Block> |24 /8|64|
| Array<Block,U8> |128 /1|128|
| Enumerate<Cloned<Take<slice::Iter<u8>>>> |32 /8|64|
| str::Chars |16 /8|64|

These are Apple compilation facts. The aarch64 GNU bound uses the same source field shapes, 64-bit pointers, u64/u128/SIMD field extents and conservative slots, not an asserted Linux compile result. Private `profile::Aes` is the enum with an Aes128/Aes256 payload; its same-shape Apple census was976 B. The4096-byte provider-wrapper row below also accommodates two1040-byte enum slots; it does not depend on claiming the private enum was directly const-tested.

## Crypto call trees and live rows

Selected paths are:

- `Key::derived → derive_key → kdf_hmac_sha2 → Hmac::new_from_slice / update / finalize`.
- `Key::encrypt → profile::encrypt → encrypt_parts → encrypt_parts_with_confounder → Aes::new → AES public KeyInit → {soft::Aes256::new → key_schedule → one helper; ARM Aes<15>::new → expand_key / inv_expanded_keys}`.
- Once the schedule exists, `cts_encrypt_in_place / cts_decrypt → profile::Aes block wrapper → cipher::{BlockCtx,BlocksCtx} → public dispatch → {soft block/batch backend → AES256 rounds → one helper; ARM scalar/batch backend → encdec → one intrinsic round}`.
- `profile::{hmac,checksum} → Mac/Update/FixedOutput wrapper → HmacCore → CtOutWrapper<Sha512VarCore> → block-buffer padding/update closure → SHA512 dispatch → {soft::compress → compress_block; ARM SHA3 compress}`. The AES schedule remains in the provider wrapper while the encrypt/decrypt HMAC child runs.

The backend alternatives and round helpers do not nest each other. S-box, inverse S-box, mix-columns, bitslicing, and key expansion are sequential callees. Encryption and decryption batches are fixed4×16 B in the64-bit soft backend or8×16 B in the ARM backend, regardless of caller message length.

| Row | Counted fixed objects and return/copy overlap | Row ceiling B |
| --- | --- | ---: |
| W: provider wrapper chain | Two1040-byte profile-AES/caller-result slots; eight24-byte Vec/Zeroizing-Vec headers (`ke,ki,kc,msg,out,tag,expect,p1` over-counted together); twelve16-byte borrowed key/message/parts/tail slices; eight16-byte blocks (`conf,prev,last,z,p_nm1` plus copied argument/result blocks); twelve16-byte scalar/option/error controls; four48-byte Result/control slots; four48-byte iterator/zip slots. The sum is3168. This includes the outer Key wrapper plus the profile and CTS headers, not backing buffers. |4096|
| C: public AES construction bridge | Eleven1024-byte slots cover the local backend and union, public Self construction/return, `Result::map(Self::new)` closure output and Result, `map_err` input/output, `new_from_slice` Result return, and `expect` input/returned Aes256. Another512 covers borrowed key conversions, function-pointer/closure controls and scalar refs. Sum11776. The two profile enum/Result destinations are separately W. No map/expect move-elision is assumed; all branches use the larger soft extent. |12288|
| S: soft schedule constructor | `soft::new`'s local keys and returned Self, plus `key_schedule`'s120-u64 local and returned array:4×960=3840. Key reference, `rk_off,rcon`, active loop/step/range handles and scalar expression intermediates fit the remaining256. |4096|
| A: ARM key expansion alternative | Expand's240-byte local/result; inversion's240-byte partially initialized array/result and returned240-byte schedule; retained enc/dec240-byte locals and480-byte Self. Even counting these all together gives2160 before scalar/closure fields. The selected core::array::from_fn/try_from_fn/Guard chain adds a borrowed-slice guard, one index and bounded closure copies; no per-round collection exists. |3072|
| F: one soft round helper subtree | Largest S-box has135 u64 `let` bindings=1080 B (forward121=968); state fat reference16, at most four u64 expression/argument slots32 and scalar controls remain below1280. Inverse mix-columns instead has40 u64 bindings=320 plus at most one64-byte tuple-expression copy and its rotation helpers. Bitslice/inverse has at most four64-byte state/output/return copies, eight borrowed-word pointers64, three masks24 and delta-swap scalar fields. `pack_rows→double_bits`, rotations and swaps have at most four nested small scalar functions; they do not nest S-box or one another recursively. Each complete alternative is below1536. |1536|
| B: cipher/parallel block drive | Twelve64-byte slots cover input InOut, Block/BlocksCtx move copies through public dispatch, ARM forwarding, tail/chunk handles and current iteration. Six128-byte slots cover maximum ARM input/load/batch/return/from_fn copies (or the smaller soft batch/state/result copies). Another256 covers scalar rounds/current block metadata. Sum1792. The schedule is borrowed, already W. |2048|
| H0: provider HMAC invocation | Hmac288, CtOutput48, digest Array48, three16-byte key/parts slices and two32-byte iterator/return controls=496. |512|
| H1: HMAC creation | Six512-byte Hmac/Result/map/expect input-output slots; two160-byte cores; three128-byte derived-key/default-block/return slots;256 metadata/closure bytes. Sum4032. This counts the generated `new_from_slice → HmacCore::new_from_slice → Result::map → expect` chain without move-elision and over-counts `get_der_key`'s returned block with later ipad/opad compression. Selected keys≤32 B never enter the long-key hashing branch. |4096|
| H2: consuming HMAC finalization | Four512-byte self/result/move slots across provider, Mac::finalize, FixedOutput::finalize_fixed and generated finalize_into; five64-byte outputs cover CtOutput, returned Array, HmacCore's inner hash and CtOutWrapper's full64-byte SHA512 result; three128-byte padding/default/copy blocks include SHA512's `[b.0]` closure argument;256 metadata/closure bytes. Sum3008. Most moves are not distinct live owners, so this over-counts them. |3072|
| H3: digest and buffer control | Eight128-byte slots cover generated Update destructuring closure, HmacCore::update, CtOutWrapper::update, Sha512VarCore::update, BlockBuffer::digest_blocks, len128_padding_be, digest_pad and its ResetGuard/callback. These nodes borrow the existing core/buffer; the only owned data beyond refs/scalars is the16-byte suffix, and copied128-byte blocks are already H2. |1024|
| Q: SHA compression alternative | Soft: all80 expanded index bindings640,16-u64 rolling words128,8-word state64, three128-byte conversion/input/return allowances384, one round's12 scalar words96, plus256 pointer/iteration/rk controls=1568. Each repeat80 body is a separate block, so its w/s/ch/maj/t locals do not accumulate. ARM:19 named16-byte vectors304, six16-byte nested-intrinsic operand/result slots96, iteration/borrow controls≤256, no dynamic arrays. Both fit2048. |2048|
| X: small standard array/key/copy bridges | Twelve240-byte array-sized slots cover caller destination, from_fn return, try_from_fn result, partially initialized local, array_assume_init input/result, transparent NeverShortCircuit construction/return/extraction, and array-wrapper construction/return copies; the largest selected array is the ARM15×16B inversion. Add24-byte guard, twelve16-byte closure/control moves and512 other scalar/Result fields:3608 B. Hybrid-array::from_fn has the analogous try_from_fn/Guard/assume_init chain over at most128 B; it is included rather than assumed to delegate to core. The soft64/key32 variants are smaller. No array-sized object is created by slice::copy_from_slice itself. This intentionally duplicates A/B/H objects. |4096|
| D: CPU-dispatch normal Rust values | One cache result/token, scalar hwcap or Apple sysctl value/size, pointer arguments and return fields. The cache is a shared static AtomicU8; no per-owner cached collection. |256|
| R: selected OsRng scalar support | Sixteen64-byte groups cover OsRng::try_fill_bytes, getrandom/getrandom_uninit, selected getentropy or Linux availability/cache + sys_fill_exact, optional file get_rng_fd/wait/open helpers, syscall/errno wrappers, Error conversion and Box/drop controls. They own borrowed slices, fd/error/scalar Results, one8-byte pollfd and scalar capture DropGuards; LazyBool, FD and pthread_mutex are shared statics, not copied per request. The16-byte confounder is already W. Boxed getrandom::Error backing is separately4 B, never silently treated as fixed-inline. |1024|
| E: one error-format subtree | The selected T4 numeric-format/allocation-sink tree, including its existing Formatter/Arguments/Display/padding groups, plus one24-byte outer String header and a ≤64-byte fixed crypto error enum. The latter88 B fits T4's224 B rounding headroom; the format groups are not added a second time. Backing is separately charged. |4096|

The resulting conservative fixed-value sums are:

| Rooted call chain | Sum (mutually exclusive subtrees deliberately added) | B |
| --- | --- | ---: |
| AES construction including one error formatter | W+C+max(S,A)+F+X+D+R+E |31488|
| CTS scalar/parallel transform including one error formatter | W+B+F+X+D+R+E |17152|
| HMAC initialization/update/finalization including held AES and error formatting | W+H0+H1+H2+H3+Q+X+D+R+E |24320|

Thus **31488 B** is a source-census upper for these selected crypto-rooted chains under the stated Rust-value model. A32 KiB row is sufficient for this subpart;64 KiB is unnecessary as an unexplained margin. This does not select the overall acquisition Work quote.

## Chrono fixed-format/parse call trees

The format string is exactly `%Y%m%d%H%M%SZ`. Only Numeric Year/Month/Day/Hour/Minute/Second and the final literal Z are selected. There is no locale expansion, named timezone, recursive format switch, RFC parser, dynamically supplied formatting implementation or owned Item collection. The parsed input first passes Host wire's15-byte digit/Z preflight. `Parsed::timestamp` stays None; the fallback that clones Parsed and reconstructs from timestamp is not selected.

Formatter path:

`der::time → DateTime::from_timestamp` (date/time arithmetic), then `DateTime::format → format_with_items → DelayedFormat::new_with_offset`, then generic `ToString → DelayedFormat::fmt → write_to → StrftimeItems::{clone,next,parse_next_item}` and one `format_numeric → {write_year/write_n; write_two/write_one}`. The rare non-four-digit year takes integer Display, `core::fmt::write` and `pad_integral`; it remains a bounded numeric branch. Normal four-digit years use short decimal writes. The final formatted String then supplies the separate TLV.

Parse path:

`Reader::time → NaiveDateTime::parse_from_str → Parsed::new + parse → parse_internal → StrftimeItems next + scan::number → one Parsed setter → set_if_consistent`, then `to_naive_datetime_with_offset → to_naive_date / to_naive_time`. Date conversion uses the concrete Y/M/D branch and its iso-week/ordinal consistency checks; time conversion uses the H/M/S branch. An error returns before the wrapper invokes the fixed ASCII Debug-string/ParseError Display formatter.

| Row | Fixed objects / nonrecursive supporting nodes | B |
| --- | --- | ---: |
| T0: conversion/construction/root wrappers | Four128-byte DelayedFormat argument/result/caller slots512; four64-byte StrftimeItems/result slots256; eight16-byte DateTime/NaiveDateTime/date/time/Option copies128; four24-byte String/Vec headers96; four64-byte Formatter/Arguments/return slots256;32 scalar/ref fields of8 bytes256. Sum1504. |1536|
| T1: DelayedFormat display/write loop | Internal+outer String headers48; formatter64; cloned items64; current Item64 and iterator/return96; borrowed date/time/offset/input fields≤128; numerical dispatch scalar/ref fields≤128. Sum592. |768|
| T2: Strftime item iterator | Count next and parse_next_item together: four64-byte Item/result/copy slots256; two96-byte optional(item,remainder) slots192; four64-byte char/search iterator/callback slots256; twelve16-byte original/remainder/spec/pad/alternate/index/borrow controls192. Sum896. There is no recursive queue expansion for this format. |1024|
| T3: one numeric writer subtree | Date/time/spec/pad references; copied date/time values and their field accessors; one write_year/write_two and write_n/write_one invocation; two64-byte format argument/padding groups; up to24 scalar/ref slots of16 bytes. Sum≤512. |512|
| T4: standard format/number/pad subtree | Four64-byte Formatter/Arguments/format-option/argument-array groups256; concrete fmt::write's template/arg/index/n/options controls16×16=256; signed/unsigned decimal buffer at most20 bytes plus returned slice, offset/remain/quad/pair intermediates16×16=256; pad_integral/padding/PostPadding groups≤256; Debug str's ASCII range/char iterator/quote group≤256; sixteen128-byte concrete std sink layers2048, plus512 for shared Layout/Result/primitive UTF-8 buffers. Those layers are Write::write_str/write_fmt, String::push_str/push, Vec::extend_from_slice, SpecExtend, append_elements, Vec::reserve, RawVec::reserve, RawVecInner::reserve, grow_amortized, finish_grow, Global::grow, grow_impl, grow_impl_runtime, alloc::realloc and the selected system-allocator ABI adapter (shorter variants over-counted). Sum3872. Each grow/control layer owns only pointers/lengths, <=16B Layout and small Result fields; no input-sized local buffer is created. The UTF-8 char buffer is4 B. This is the selected fixed string/numeric Display path, not arbitrary Display or allocator internals. |4096|
| T5: chrono date arithmetic leaf chain | At most eight simultaneously nested concrete date/time helper layers (from_timestamp/from_num_days/year-ordinal or from_ymd/YearFlags/Mdf; field access/iso_week/weeks_from; from_hms_nano; and_utc/timestamp). Each owns only small date/flag/day/time wrappers, integer/Option/Result scalars and references, bounded by16 scalar-sized slots of8 bytes per layer; no array, Vec, String or format callback is created here. |1024|
| P0: parse owner/default/return slots | Four256-byte Parsed/default/caller/return allowances1024 (actual Parsed176; no clone branch selected); four64-byte Strftime/NaiveDateTime/error result wrappers256; sixteen16-byte borrowed input and wrapper locals256. |1536|
| P1: parse/parse_internal numeric driver | parse and parse_internal each get512: incoming iterator, current Item, width/signed/set-function tuple, borrowed remaining slice, number/Result/try_consume values, and loop/return slots. No nonnumeric Fixed branch or recursive RFC parse is selected. |1024|
| P2: scan::number and setter subtree | scan's incoming/remaining/bytes slices48, Enumerate/Cloned/Take iterator64, two48-byte numeric results, integer/error/closure controls≤128, and concrete Parsed setter + set_if_consistent frames≤128. Sum≤464. |512|
| P3: final date/time consistency driver | `to_naive_datetime_with_offset` values≤256; `to_naive_date` year/options/date/result and three borrowed-self closures≤512; the selected resolve_year and iso-week/ordinal verifier groups≤256; `to_naive_time`/HMS-nano fields≤256; copied return tuples and Result wrappers≤256. Sum1536; T5 counts the deeper arithmetic. |1536|

Format over-sum: T0+T1+T2+T3+T4+T5 = **8960 B**.

Parse/error over-sum: P0+P1+T2+P2+P3+T4+T5 = **10752 B**. This counts the parse tree and subsequent error formatter together despite their retirement ordering. It also charges four Parsed-sized slots where the selected code owns only one Parsed and initialization/return intermediates.

The additional standard-source branches are pinned by the source-index file: array::from_fn/try_from_fn/Guard, fmt::write, integral Display and pad_integral. The selected fundamental arithmetic/copy/drop and fixed primitive array operations are leaves in this object census. None of these numbers claims machine frame extent or compiler-generated copies/spills.

## Date-helper depth and provider-MIR combination

The T5 arithmetic branch check is concrete, not a generic chrono recursion limit. Its longest selected examples are `from_timestamp → from_num_days_from_ce_opt → from_ordinal_and_flags → YearFlags::from_year → from_year_mod_400` (with the final scalar from_yof/NonZero constructor); `from_ymd_opt → from_mdf → Mdf::ordinal_and_flags`; `Datelike::month/day → NaiveDate::mdf → Mdf::from_ol`; `iso_week → IsoWeek::from_yof → YearFlags::from_year → from_year_mod_400`; and `overflowing_naive_local → NaiveDateTime::overflowing_add_offset → NaiveTime::overflowing_add_offset → FixedOffset::local_minus_utc`. UTC offset is zero, so the predecessor/successor-day branch is not selected. All fit the eight-layer allowance. `cycle_to_yo` owns four u32 scalars and returns a two-u32 tuple. YEAR_TO_FLAGS, YEAR_DELTAS, MDL_TO_OL and OL_TO_MDL are borrowed constant table references, not per-call copied arrays. Each arithmetic node has fewer than16 live scalar-sized fields after including its input/output and intermediate Option/Result wrappers.

The separate provider reviewer confirmed its MIR census stops at `Key` calls and does not include the bodies of key.rs/profile.rs/kdf.rs. Therefore W/H0 remain in this subpart; they are not the provider's separate8 KiB row or its future limit. The combination intentionally counts both caller Result/return locals and callee output slots. Vec/String **byte backing** is absent from all fixed rows. `Reader::time` and `der::time` outer header copies in T0/P0 overlap that review slightly and are retained as an over-count. The provider reviewer independently obtained hidden `core::fmt::rt::Argument` from compile-only LLVM debug type metadata:16 B, align8. This audit still uses conservative64-byte argument groups.

## Entropy boundary and audit-scope correction

`profile::encrypt_parts` calls OsRng for a16-byte confounder. Its source-only chain is explicitly included in R. macOS uses getentropy with chunks of at most256 B; the source only borrows the already-owned16-byte buffer. The selected aarch64 Linux default feature set permits the existing syscall/file fallback branch; no fallback was invoked here. Its FD/mutex/cache are statics and its local readiness poll is an8-byte pollfd plus a capture-only DropGuard. This census does not grant new endpoint, FD or cancellation authority to that existing entropy path.

With rand_core's selected std feature, `From<getrandom::Error>` allocates `Box::new(error)`. getrandom::Error is a single NonZeroU32, hence a4-byte backing request, plus the16-byte boxed trait-object header already covered by R. This is an additional concrete **error-path heap request** for the owner ledger; it is not a dynamic error-string allocation and cannot be erased by the no-primitive-heap statement. `profile` maps the error to its fixed EntropyUnavailable enum and drops that box. No entropy function or error path was executed.

An initial follow-up source scan of rand_core/os.rs used the earlier extractor that blanked cfg(test) items but did not blank standalone #[test] functions. It returned two lines from those test functions. They were not used as evidence or executed. The followup extractor now removes both attributes, and every followup view was regenerated before the final source census. No krb5 tests/testdata or stopped SASL source was accessed. This record must not be represented as zero test-text contact.

## Integration into the owner's proof

The largest enumerated subpart is **31488 B**, below32 KiB. It can replace an unexplained crypto/chrono fixed-object allowance only if the owner ledger keeps the stated boundary: retained caller/AS/TGS/future objects and callback implementation must be charged separately, and this enum/type/feature/toolchain cohort must remain selected. It cannot validate the proposed4 MiB Work quote by itself. If a reviewer requires all compiler-lowered machine temporaries or native allocator/OS stacks, this source-value census does not provide that different metric; those are explicit exclusions, not hidden headroom.
