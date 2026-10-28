# Fixed provider object census supplement — 2026-10-28

The selected synchronous provider DER, parser and preflight call-chain scope has a conservative **17,103-byte fixed Rust object-layout upper** on the compile-qualified Apple target. The deepest wire-preflight upper is **15,462 bytes**, including an intentionally excessive eighteen complete walk frames. This closes the named provider-callee portion of the previous 64 KiB placeholder with a numerical derivation. It does **not** by itself close the entire Working proof: async poll-body temporaries, Host caller/control frames and standard-library helper bodies are separate scopes described below.

No provider function, authentication, crypto operation, clock/entropy API, network operation, test, replay, fault, tamper, stress, sanitizer or generated executable was run. Only stable production `--lib` compilation, MIR/LLVM data inspection and Python text/arithmetic scripts were used. The original repository and parent's candidate were not edited. A separate temporary opaque copy of the candidate was used to append private-type size constants. Original test/testdata bytes were copied opaquely with that tree and were neither semantically inspected nor executed. The stopped SASL path was not accessed.

## How this differs from a guessed frame allowance

1. Direct rustc 1.98.1 compilation emitted actual production MIR. `selected-mir.json` contains 156 selected function blocks (154 unique names: two const functions also have const-evaluation bodies). Nothing was executed.
2. For every selected function, `function-census.json` records **every MIR argument and every declared MIR local, including `_0` return slots, Result/Option/ControlFlow temporaries, aggregate copies, array iterators, slice descriptors, format argument arrays, bool/scalar locals and closure environments**. It sums all of them, even those on mutually exclusive branches or whose lifetimes never overlap. Each identifier occurs once per function. Owned heap backing is deliberately not re-counted here; Vec/String headers are.
3. `type-const-addition.rs`, appended in a private module of the independent copy, emitted `size_of` constants for 348 actual named production/std types. `layouts.ll` contains their literal data; Python decoded the little-endian constant bytes. `std-support.rs` independently emitted four additional public std-layout constants, including the concrete `[&str;2]` array iterator. None of those sources calls the audited APIs.
4. The private `core::fmt::rt::Argument` size is obtained from actual LLVM debug type metadata: size 128 bits, align 64 bits, hence **16 bytes / align 8**. Closure environments are likewise sized using the exact compiled closure debug types where emitted. Non-emitted zero-size callbacks are identified by exact MIR `const ZeroSized` values. Two remaining capture shapes are checked against their actual MIR aggregate capture fields in `closure-capture-check.json`; both checks pass. No arbitrary per-closure padding allowance is used.
5. `chains.py` constructs the selected provider call graph from MIR calls and callback types. It adds synchronous Principal Display callbacks from formatting sites. It takes the maximum nested callee sum, not a sum of separate sequential exchanges. It overcounts helper return/argument copies at both sides of call boundaries. The only selected recursive function is `wire::walk`.
6. `census.py` reports **zero unknown local types**. `chain-census.json` records all weights, edges, peaks and external callees so exclusions remain visible.

This is an upper over source/compiler-typed Rust values, not a compiler stack-frame, spill-slot, allocator usable-size, stack-page, RSS or actual measured live-set bound. It neither charges heap buffers twice nor exempts their original payments.

## Exact layouts relevant to the previous missing proof

| Actual production/std type | Bytes |
| --- | ---: |
| `der::Fields` | 528 |
| `Result<der::Fields, DerError>` | 528 (actual niche layout, not an assumed added discriminant) |
| `der::Reader`, `checked::Cursor` | 16 each |
| `fmt::Arguments`, private `fmt::rt::Argument` | 16 each |
| `fmt::Formatter` | 24 |
| `ClientError` | 72 |
| `KdcRep`, `Reply` | 192 each |
| `KrbError` | 64 |
| `Credentials` | 224 |
| `array::IntoIter<&str,2>` | 48 |

The 348 type constants include each concrete Result/ControlFlow/array shape used by the selected functions, rather than calculating every Rust enum as an assumed C-style tag plus payload. Generic checked `fields::<N>` uses N=13, the maximum selected dimension, for its own function weight. Its smaller actual callers are therefore overcharged. The generic DER `err` helper uses the largest return shape among this scope's call sites (`Fields`); the generic `protocol` helper uses the largest included client return shape (`Credentials`). These specializations are limited to this selected call graph, not a public generic guarantee.

Three tiny supporting functions are source-computed from their explicit declared shapes: `Keytab::keys` =32 bytes (self reference8 + returned slice16 + Vec reference8), `EncType::etype` =16 (self8 + return4 + repr(i32) enum4), and the selected `Principal::new` =285. The last uses I=`[&str;2]` and S=`&str`: arguments4+32+24, returned Principal56, Vec24, mapped array iterator48, underlying iterator48, String24, a moved Into<String> value conservatively24, and bool1. The two Into<String> actual inputs are borrowed str but are conservatively charged the larger String header. The iterator48 premise is independently compile-asserted in `std-support.rs`.

## Complete per-chain sums

| Root / phase | All-local sum along the worst selected provider chain |
| --- | ---: |
| KDC outer reply, including KRB-ERROR alternative | **17,103** |
| Outgoing wire request preflight | **15,462** |
| Incoming wire reply preflight | **14,983** |
| Decrypted inner reply preflight | **14,500** |
| AS encrypted-PA verification | **12,656** |
| Inner credentials materialization | **12,284** |
| Salt selection and ETYPE-INFO parsing | **8,576** |

Largest parser chain:

`parse_reply 8951 + KrbError::parse 3313 + Fields::parse_tagged 843 + Fields::parse 2518 + Reader::next 878 + err 600 = 17103`.

The success alternative (`parse_reply -> Principal::decode_name -> Fields::parse -> Reader::next -> err`) is smaller; the graph also includes PA, EncryptionKey, EncryptedData, time, flag, integer and required-field branches. The all-local weights already include every parser array and all its MIR return/ControlFlow duplicates, not just the named Fields holders.

Largest wire chain:

`request 3942 + padata 2656 + enctype_info 816 + complete 44 + 18*walk 403 + Cursor::next 701 + its capture callback 49 = 15462`.

Valid recursive local-owning walk activations are depth0 through depth16, i.e. **17**. A depth17 attempt returns before creating the local Cursor. The calculation nevertheless charges a full eighteenth 403-byte MIR frame for that transition, which is more conservative than counting only its arguments. The count is a source proof; no depth/error case was executed.

All selected DER encoders and encoded-size preflights are included in the machine-readable graph and remain below the maxima above. In particular, mapped principal/PA/enctype iterators, Vec descriptor arrays, integer/time/flags return buffers' headers, AP-REQ's five-element inline descriptor array, body/PA construction and helper callback frames are assigned there. Their heap backing remains in the previously reviewed DER/requested-layout row.

## Included/excluded branch rationale

The all-local MIR weight of a function can contain slots for unselected branches; retaining those slots is conservative. Three outgoing callee edges are excluded by immutable entry-state facts: `encoded_size::authenticator(gss=false)` never enters `encryption_key`; `encode_authenticator` receives no subkey/sequence/authz data so it does not call `encode_key`; keytab `derive_key` never enters the password-only `Principal::default_salt` callback. Their inline argument/branch objects may remain overcounted in the function weight, but their excluded descendant functions are not a hidden selected allocation path.

Caller-held iterator and closure values are included, as are Principal Display and formatting argument objects. Standard-library helper function bodies called by Vec/String/iterator/format operations are **external callees**, not silently charged by the provider-local MIR sum. The crypto/chrono audit retains its own `key.rs`, `profile.rs`, `kdf.rs`, primitive and formatting/parse helper census; none of those function bodies was counted here. Their returned Key/Result/array values in provider callers remain included, deliberately allowing boundary overlap.

## Remaining composition obligations

Use 17,103 as the exact conservative component supplied by this supplement, rather than an invented32 KiB allowance. The parent must still compose it with:

- the separate selected crypto/chrono/dependency fixed-object bound;
- selected standard-library container/iterator helper internals if the final object-accounting scope includes those transient values;
- synchronous temporaries in `HostAcquisition::run_inner`, AS/TGS async poll bodies, constructor/control paths and output-import callers. A `size_of<Future>` gate bounds saved generator state; it does not automatically bound temporary values created during `poll` which never live across await. This supplement does not claim to cover those caller bodies;
- the independently paid owner/future, preparation, original external reply/IO, collection, issued service and later GSS-context owners under the unchanged16 MiB total.

No remaining component can be supplied merely by pointing to the proposed4 MiB quote's margin. No context/collection/service amount has been moved outside the original owner cap. This supplement does not adopt the candidate, replace its immutable inventory, qualify Linux, or grant runtime/native acceptance.

## Candidate comparison and evidence files

The initial MIR used candidate patch2ff09efe8cf73a02c89a5d2d47b7029d61c40ac1ba7c5857dc2abcaf0cb3447d. The parent later changed only the separate future-layout helper to borrow its parameter (candidate patche53b2eb86820dcda95e7d14ff56d58640eb598ca5e747828c916b0e66d328299). A second compile-only MIR export was compared against all156 selected function blocks: **zero changed function bodies**, recorded in `followup-selected-comparison.json`. Promoted static allocation IDs following functions changed numbering and are explicitly outside that body comparison. No comparison result is fabricated from merely observing matching headers.

An initial parser for the four std-support LLVM constants considered only hexadecimal escapes and missed the printable byte representing48. It failed before producing final census evidence. The corrected parser handles both escaped and printable literal bytes; the final census was rerun successfully and the final chain file regenerated after it. No provider code ran during either attempt.

Files: `compile-command.json`, `provider.mir`, `layout-compile-command.json`, `type-const-addition.rs`, `type-map.json`, `layouts.ll`, `std-support.rs/.ll`, `selected-mir.json`, `layout-values.json`, `closure-capture-check.json`, `function-census.json`, `chain-census.json`, `census.py`, `chains.py`, `followup-selected-comparison.json`. `handoff.json` pins the exact artifact hashes. The target is aarch64-apple-darwin with rustc1.98.1; do not turn its compile-observed layouts into an observed Linux result.
