# Paimon pure PK recipe verification — 2026-10-27

This verifies the neutral metadata recipe and its optional-Snapshot follow-up. It
does not qualify native sources, descriptors, original Query P/W, rows, Preview,
ordinary PK routing or the final Paimon milestone.

## Frozen inputs

- Parent: `647cdd56570cd06c9859cb4a01381cb62a33e894` (#796).
- Final Rust source freeze: `c31d69baef3640e610fe400367a4f7b8e4718fa8bc33a69c5127d36eb293f23b`.
- Root lock stays `4c7d44a2c4b3428626e30de387907e8307be2f920800ad6d175c3a879b89d38b`;
  all 718 complete external records, manifests and the existing local dependency
  edges are unchanged. The two actual neutral trees include dev edges and have
  17 unique packages; the only local crates are Paimon, JSON and OCF.
  No DataFusion, Arrow, Parquet, SDK, Worker or Host package enters this graph.
- The 229 existing fixture/provenance inputs are unchanged. New official
  empty/RowKind fixtures belong to a separate, not-yet-verified native test slice.

| Rust source | SHA-256 |
| --- | --- |
| `crates/prisena-paimon/src/lib.rs` | `40bb5cf51cb6ebe612123a708f5a36a5925338982b5376b384f731b3d6955e60` |
| `crates/prisena-paimon/src/pk.rs` | `52c49683ba6f8d8a1427382d01e2f44e2fa8a34cc7c914601e0ce7018c7f6e94` |
| `crates/prisena-paimon/src/pk_tests.rs` | `60d64c56141ff1b239cbcfef1d45aeb1aa83c83e50ac77bc1abf6a2b87049a0d` |
| `crates/prisena-paimon/src/deletion_association.rs` | `44b343493dd4ff9b2ee369ec88bf6d39c73a8bd3e9f48577d8dfc4f1b88802fb` |
| `crates/prisena-paimon/src/deletion_association_tests.rs` | `021760fd40d0d09f7ef208fe07bdff58afb8af2602d31544a082f4a956f02599` |

## Actual checks

The commands run offline and locked with one build job and incremental output
disabled, using the existing neutral target. Test summaries are unfiltered with
zero failures or ignored cases. Source, actual compiler JSON, `.d`, fingerprint
edges, ordinary artifact copies and the selected cached Zstd C chain are bound
separately for each mode.

| Gate | Actual result | Evidence SHA-256 |
| --- | --- | --- |
| No-default lib units | 163 passed, exit 0; 0.97 s harness | `aee2f8c72c66a5c2557cd7a72e40f38b9019c9f43fd514626e77a0bf706d1941` |
| No-default all-target Clippy, `-D warnings` | exit 0 | `1d1d2ca10eab122b216460286f4af8355508f2080f3a9f459376bb88aca127b9` |
| `metadata-zstd` lib units | 183 passed, exit 0; 2.02 s harness; independent C post-audit closed | `1672b649cc5823557ef451d4c60fca9eec4b853ef2a7c78d09b8a3691051cb0b` |
| `metadata-zstd` all-target Clippy, `-D warnings` | exit 0 | `12fbfc9da1f341f37673aad6657749a5088acff5e135dc00e59746c4021c1df3` |

The metadata-unit raw wrapper retains its `FAIL-TERMINAL` post-fence result.
Its independent addendum (`3cead4a2e6e8504e55994099401958866418b6a6760a6b88078203d880b7a605`)
qualifies only the actual 183-unit component execution: the default and metadata
Zstd Rust build-script aliases changed inode, while all 118 cached records kept
the same bytes, size, mode, mtime, device and link count; the other 116 records
were fully unchanged. The metadata selected lib → run → compile fingerprint
chain, original build.rs and C archive are bound in
`57ef83b8c504578b4aa9455959f50a92debb571bc3153753a5d14bdfe8dcff00`.
No replacement actor or fresh C compilation is inferred. The final strict gate
retains these exact two named alias checks and actual selected C binding
(`2db4fecb87d830df15b9609c0998ecdfb77fbc44e9fc02886dfdd1654617c23d`);
it accepts no arbitrary file, mtime, source or native-archive changes. The final
four-gate summary is `7ca00e6279fb5479d29f1001b44ffa9245f81a01776fcd61373c6e74e910f0d5`.

## Preserved first failures and repairs

A pre-build attempt stopped below its 12 GiB disk floor without starting Cargo.
A later static review found a stale test: a six-option DV input delegates to
association and pays complete reconciliation scratch, rather than the MOR
early zero-allocation refusal. The test was split and compares its allocation
calls with an independent complete reconciliation baseline. No actual Rust test
failure is claimed for that static finding.

The first actual Clippy run on the preceding source failed with two diagnostics
(`4e0c95e69ff5fb8b3fe854b0cb6d53f1167a9533a97e26defc0d2e4346558955`).
The final source uses mutable-slot enumeration with the same payment, ordinal,
lookup, original borrow and assignment order. A single enum-scoped lint
expectation keeps the finite Recipe inline under the existing requested-storage
quote and fallible allocation contract, avoiding an extra boxed constructor.
It changes no API, bound, source selection, native payment or authority. Earlier
source passes and raw guard failures remain historical; they are not relabelled.

## Review and scope

Independent Standards and Spec reviews covered the bounded composition, real
`None` versus `Some(actual_id)`, complete single reconciliation, original-input
borrows, conditional DV geometry, prior quotes and owning interruption. The
stale DV test was explicitly corrected after the Spec addendum. The final
Clippy-only increment received a separate zero-finding review
(`fb754dad9a071c4dad7ac4987dcb5181184420af57fe7527534b37917dc2a3ea`).
A low-priority suggestion to share append/PK scalar and basename classification
was retained as a judgement item: their independently admitted profiles remain
explicit, and this slice introduces no cross-profile widening.

The leaf guide owns the exact recipe and limits. Native original-Schema/physical
mapping, actual EOF and DV bodies, held-member and final fences, account/value
lifetimes, current-Job/closed Worker/native acceptance and P5/P6 remain separate.
