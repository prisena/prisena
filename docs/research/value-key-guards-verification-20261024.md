# Caller-local Value-key verification — 2026-10-24

Scoped automated and native verification is complete for PR #723 source
`2cd0093c5627d80d50a2da157a27274286298c31`, based on main `b52258ec896e724bf51beb4b66fc891022131e58`.
This record does not mark the Delta/Iceberg read-only migration complete.
Only final documentation is prepared after these runs; all six Rust inputs below,
root manifests/locks/toolchain and the actual new app pair remain unchanged.

## Input restriction and funding

Iceberg selected JSON and shared OCF writer schemas locally reject decoded
`$serde_json::private::RawValue` and `$serde_json::private::Number` before actual
Value construction and semantic/schema funding. Escaped/later/nested keys are
included. These are new restrictions on legal JSON; string values/suffixed names
stay admitted and neutral defaults remain unrestricted. Existing work accounts
pay comparisons. Limits, original causes/prior owners, source/Raw authority,
features/dependencies, production None profiles and Complete's raw/AP exclusion stay unchanged.

The named Header.errors allowance covers the policy error before Schema payment.
The message source bound is 68 bytes, with at most 204 requested bytes overlapping
during String growth under matching Rust 1.98.1 source. It uses no extra Schema
allowance. The preserved source explanation is
`/tmp/prisena-value-guards-main722/requested-key-error-candidate.md`, SHA-256
`48c52f8efef62353dd8d54a1b2c09b2621af1232d20883bd32fcfbabf0fa04a9`. That preparation's
UNAPPLIED/UNRUN status is historical: its original 31-line call-site addition was
applied/formatted to 22 lines in the existing consumer example at this source.
Whole-call requested-Layout probes reuse the original public Null/native routes,
allocator, original P, named costs and final last-Drop assertions. They are not
an isolated error-String allocation trace, and this failed capture acquires no
Schema payment. A native policy selection that fails before datum decoding does
not establish successful Deflate decoding for the key-error specimen.

## Source and actual artifact identities

| Rust input | SHA-256 |
| --- | --- |
| `crates/prisena-iceberg/src/lib.rs` | `9eea017e9a483725c0a3ba512d6284d9810027908bb1f32b52eeb4332d23f6c0` |
| `crates/prisena-iceberg/src/tests.rs` | `31f04ed4fcd0d14a5b088dcc42b339242a6643b9498729e7bf44f801619a9c74` |
| `crates/prisena-ocf/src/schema.rs` | `85a0baf6d6240d555099e55e1e7a6124291d08a0c9b4a0f9537e9feb974d8866` |
| `crates/prisena-ocf/src/complete/tests.rs` | `f620c3870a7709a23692783816be4e5f157f68679993c8433803c8e49181141f` |
| `crates/prisena-ocf/src/complete/mod.rs` | `06bad18add2f746584467177edf7a34e6f2a4a0c7407c8eb5a551626bc27ed12` |
| `spikes/ocf-complete-consumer/examples/requested_layout.rs` | `338ba7f8e8ff35f04f0d45235257dfad0e10ad8268713b0c10624ce772d68dea` |

Root source `41a0814f` supplied three actual Complete builds; its five leaf inputs
are byte-identical here. Two fresh independent consumer builds at `2cd0093c`
include the new example in their stamps. Each round uses its explicit compiler
artifact/fingerprint, an ordinary stamped rebuild and the unchanged checker;
no newest-artifact selection or unsupported raw/AP cohort is substituted.

| Actual round | Policy | Source-stamp SHA-256 | Cohort-proof SHA-256 |
| --- | --- | --- | --- |
| `complete-actual/root-null` | `null` | `2a526d6c2700378afb355cf7f7e36ef672f992896f925205de18bad2dabc1752` | `c7930a96cd63042778d02bd52c2acd65a2acf8310b41e403e88d9c9f7e4981f7` |
| `complete-actual/root-native` | `native-deflate` | `e58d17baa8b9aade3fb862fc2f420901cb15107740b9e753ab8d1cdb70988aff` | `7150e73808261c563515c5472409e6a2287ad0be3d559f55f2615490215a4c2d` |
| `complete-actual/root-all` | `native-deflate` | `5828cd07bfcec1035b5cd00bebdd93de584aace947cd175326c63227376be4b0` | `3c9f25e09372df3fdb95cda8a9f0f94ae206d10d1f59b9372ba9881ad7869062` |
| `complete-consumer-actual/consumer-null` | `null` | `cc51f981fe78eb186b578eee9cb2865de003d7c703d89ef4770ee775caa8c849` | `e9a1362f76e1663991c17893a62c3a57ce98e499387b5ddba44a010eef207850` |
| `complete-consumer-actual/consumer-native` | `native-deflate` | `258ce9a24d29a2c6324738b395d01c58c60014b3a1f4c90b8f88f5ae3472d6dc` | `2f8b17b411e31bc0f4466267e089acb47c00c3a938b5b695d0d143d18596a31d` |

The fresh five-format app uses ordinary `bun run app:build --debug --bundles app`
and finishes in 151.255 seconds. It selects Parquet, ORC, Avro, Delta and Iceberg,
Query, existing Parquet Generate and development controls. These selections do
not promote development formats into the default product.

| New native binary | Bytes | SHA-256 |
| --- | ---: | --- |
| `prisena` | 101510632 | `41d6b95189af0f240ca9de0aad05a313ea9a7761c06968d956dd6cacec411032` |
| `prisena-default-worker` | 167437376 | `87d3126f862987f66e573370f62ba3ba3973179dd6489864d3016b683d569ac5` |

The new app is under the WT5 `target/debug/bundle/macos/Prisena.app` at build time.
The old89 original app path was legitimately rebuilt; historical89/721 use their
complete preserved backups. A separate ten-file guard verifies five own pairs:
new #723, historical89 backup, #721 backup, original374 and305 backup. Their manifests
and exact current locations are in `docs-final-five-pair-guard.json`; old records
are not rebound to the rebuilt path or new binary hashes.

## Executed checks

- Vertical Iceberg RED: two genuine semantic failures and seven passing controls.
  GREEN: six actual serde cohorts, 23 tests each plus strict Clippy (12 commands).
  Vertical OCF RED: four genuine semantic failures and seven passing controls.
  GREEN: 15 test/strict configurations (12 legacy × nine tests; Complete null 38,
  native 41/all-features 41), 30 commands, zero ignored. A failing RED loop stops at its first
  case; complete later-case coverage comes from GREEN, not an inferred RED trace.
- Actual serde library compiler-artifacts and reference branch output identify
  base/ordered/raw/ordered+raw/AP/ordered+raw+AP test modes. Legacy feature
  references never widen Complete's unchanged accepting cohort.
- Three actual root and two consumer source/artifact/cohort gates pass. Consumer
  null 5/native 6 tests, two strict runs and two requested-Layout executables pass.
  The two reserved-key cases produce six actual output lines across both builds:
  offsets 1 and 200050, rows 0 and violations 0. Existing original-payment, cause
  and last-returned-owner Drop assertions finish at ledger 0/ADMITTED 0/baseline.
  The six-digit failing specimen is not a successful large schema-family member.
- Nine source/reader gates pass: Avro/ORC inventories, synthetic refusal controls,
  independent ArrowAvro 26 tests, library/all-target strict, format, Avro 20 tests
  and strict. Source inventories and actual accepting artifacts remain distinct gates.
- All 13 standard gates pass at `2cd0093c`: workspace 1568 passed/0 failed/24 existing
  ignored across 65 summaries; strict Clippy; complete 26-selection Worker matrix;
  Host, registration, wire, plugin imports, frontend selection, Bun 2398/0 failed,
  frontend build, marks, format and diff. Matrix 298.109 seconds, no interruption.
- Three confined filters using the exact new Worker pair pass Parquet 7, Delta 1
  and Iceberg 2, zero ignored. Separate in-process operation conformance passes 1
  test. Every standard/paired step preserves its source and all five protected pairs.
- Base ordinary Iceberg work 278→318, checkpoints 56, lexical/semantic quotes
  39424/45764 unchanged; OCF work 62→70, checkpoints 12, `before_schema=1` unchanged.
  No ordered-RED trace comparison or full consumer Read/Seek trace equality is inferred.

## Fresh native observations

Persisted CUA AX observations verify both Avro reserved-key files fail with
`avroReadFailed (metadata)` and the caller-policy error at byte 1098. Host 21561
and Avro Worker 21684 retain zero sampled source descriptors during both error
Tabs, then the same Worker recovers: Preview 0–2 of 3 with 15 columns and nested
values -1/-2/-3; aggregate `(n,id_sum,nested_sum)=(3,6,-6)`, four Plan phases,
Profile 223 observations/seven operators.

Both Iceberg key files fail with `icebergInvalidMetadata (iceberg-metadata)` and
`KeyRejected { offset: 1208 }`. The same Host/Iceberg Worker 22876 have zero sampled
source descriptors, then recover on explicit `metadata/00003.controls.metadata.json`:
Snapshot 9007199254740993, Raw 0–8192 labelled UTF-8 and 8192–16384 labelled captured
hex. These are bounded AX observations/labels and an excerpt; no whole-hex
reconstruction or whole-window content comparison is claimed.

Parquet Preview 0–49 of 6000 and COUNT 6000 pass with four Plan phases/Profile 255
observations/six operators. ORC Preview IDs 1–4 and count 4/sum 10 pass with four Plan
phases/Profile 214 observations/six operators. Delta Overview shows selected v9,
checkpoint v8 and two members; no new Delta Bytes acceptance is inferred.

In order Host 21561/Avro 21684/Iceberg 22876/Parquet 24485/ORC 24521/Delta 24548, sampled
source descriptors change `0/1/2/1/1/4` before closure to `0/1/0/1/1/0` after all
five Files close with three Runs retained. Each retained Avro/Parquet/ORC Run
is selected after File closure with its actual Results and Profile visible.
Closing all three Runs leaves all six processes alive with zero sampled source
descriptors; normal Cmd+Q reports app quit and the next process snapshot has
none of those PIDs. All 17 inputs, new binaries and 7476 source-inventory entries
remain unchanged. Descriptor counts are sampled source evidence, not total OS
FD counts or a permanent absence guarantee.

No new theme/minimum-window, source-mutation/revision-race, SQL-write-refusal,
Complete provenance, production Some-profile, table-provider/rows or full
Delta/Iceberg Preview/SQL acceptance is claimed. Historical305/374/721/89 native
results keep their original source, binary, input and scope identities.

## Retained raw records

Local records live under `/tmp/prisena-value-guards-main722/`. The original
`native-raw-record-inventory.json` binds 42 unchanged build/AX/process/source
records, SHA-256 `a1aa38fd25f78dabdf2f08c45303127cadd9932ba12be5544afd38a90bd4c35f`.
The original `native-inputs.json` binds 17 immutable input files, SHA-256
`3c56047e700b21a39018e2e3952cc0acae5e1bcd52c69d63c4ca249e292d4c1e`. Their preparation/build-time pending
status is preserved as history; later native records supply the observations.
`native/acceptance-facts-2cd.json` carries exact AX line references and per-file
checks, SHA-256 `54fb0343188144efe6ac03db557a2e87d40effe7b4a33f80c5baf1d6e82a8b05`.

| Retained result/identity record | SHA-256 |
| --- | --- |
| `iceberg-red-01/RESULTS.json` | `e0b8225b85e4b83331d382b0a6474f0f8983c1d072c710efa58f83fcb4825ed3` |
| `iceberg-green-01/RESULTS.json` | `f27bd459b6f99a2838beff56fb2b19ef658e9de3c71ac55084fe963dd7d68422` |
| `ocf-red-01/RESULTS.json` | `a13996733b0ff83360ad6ca2c06fd7b65fe924d646d817075e1254417b4b50eb` |
| `ocf-green-01/RESULTS.json` | `f5a4b519f04563db344801734a9703951e4ff7b7042dcf987f019297fcae6b1c` |
| `complete-actual/ROOT-RESULTS.json` | `77a43f4d365c950b2297ff73f4b71663b9e9a26d8abbcb839297845a2d1dafb7` |
| `complete-consumer-actual/CONSUMER-RESULTS.json` | `d57d48f839593140cb67a1ec0aecfdb59cc81ee048504967f23f219e165736bf` |
| `consumer-gates-01/RESULTS.json` | `7de6d4cab1de166c3a8333afabb7a2454fc8b326253842c4d5ed219cc6d9bc93` |
| `source-reader-01/RESULTS.json` | `2887baf5b0d8f5f7a6287f08c7b4c0cae2ec1e2e338698f0068d2e71d631f0f5` |
| `standard-01/RESULTS.json` | `4ba928b0138388b89a86a7e927e0aa799943e20abe0d8f3ee2a9f13e063d2948` |
| `paired-01/RESULTS.json` | `80d4897175721dcd3261c801dd48bb92a939dc06c7ba3c98bf16ed03c234fad0` |
| `native/build.json` | `addd7ceab0174f0e502ebc309832d9de3b0cb6481b65a121f3d2d0d514058688` |
| `native-inputs.json` | `3c56047e700b21a39018e2e3952cc0acae5e1bcd52c69d63c4ca249e292d4c1e` |
| `native-raw-record-inventory.json` | `a1aa38fd25f78dabdf2f08c45303127cadd9932ba12be5544afd38a90bd4c35f` |
| `frozen-consumer-source.json` | `b216f76e111c8b3e343a4df5f0ab19c7bb77ef2d611c2624e9057cb6bab0fec1` |
| `requested-key-error-candidate.md` | `48c52f8efef62353dd8d54a1b2c09b2621af1232d20883bd32fcfbabf0fa04a9` |
| `docs-final-five-pair-guard.json` | `d6686994584c5acdd3947167522da1f526f192fd014a44a6d4be0b4795c3b2a9` |
| `native/acceptance-facts-2cd.json` | `54fb0343188144efe6ac03db557a2e87d40effe7b4a33f80c5baf1d6e82a8b05` |

The records preserve real failures, earlier preparation states, fresh rebuilds,
actual feature artifacts and later acceptance separately. Final documentation
and PR review do not create a new native binary or widen this scoped result.

## Plugin guide compatibility checkpoint

Source/Raw authority, ceilings, capabilities
and the then-accepted None profiles were unchanged by those caller-local key
guards; Complete still excludes raw/AP. Hudi's later source-only Some candidate
has separate pending qualification and does not change that recorded scope.
Leaf/source/cohort, consumer/requested-Layout, full standard/Worker and fresh
five-format native checks pass at their recorded sources; the new Avro/Iceberg
reserved-key refusals recover in the same Workers. File closure retains three
Runs; closing the Runs drains sampled source descriptors before normal Quit.
The verification record binds
these facts and their limits. Earlier native records retain their original sources.
