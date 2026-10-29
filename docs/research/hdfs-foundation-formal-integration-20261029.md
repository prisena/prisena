# HDFS foundation formal integration — 2026-10-29

All ten completed source increments below are merged into main at
`ce4297de42ffbf6fd393b94be0e50d519b28d71d`. The owner explicitly requested their formal
integration on 2026-10-29. This later direction supersedes their prior Draft-only
publication status; historical verification and ADR bodies remain unchanged.
Native HDFS form display and the existing local Parquet/SQL regression passed.
Positive native keytab/vault acceptance remains unrun, and application HDFS
Check, browsing, Open, Preview and SQL remain unavailable. No credential,
protection, source, budget or supported-cohort policy changes in this record.

## Inspected heads and main commits

Every PR was merged against main using its inspected head and a squash commit.
Final verification confirmed all ten GitHub PRs are MERGED, based on main, with
heads and squash commits matching this matrix.

| PR | Source increment | Inspected head | Main squash commit |
| --- | --- | --- | --- |
| [#891](https://github.com/prisena/prisena/pull/891) | Reader startup and bounded range foundations | `44d8959f8c8663edc2fb8b12d7feddbcf394131a` | `00eed9954cf1ab26f32412c25746c0bc1ed3581f` |
| [#892](https://github.com/prisena/prisena/pull/892) | Service-only Reader capsule and provider refreeze | `3df4f39b0ef4ab1c1cc32a195c82b0a4b89897dd` | `b5975885024b958231e184717b48e7ff73b80361` |
| [#893](https://github.com/prisena/prisena/pull/893) | Original-Job range grant and descriptor ownership | `de9dd69755164a349d211e5734ae84062e909e1b` | `fa49b921d835736aef9fb79dae73be9ac8720f86` |
| [#894](https://github.com/prisena/prisena/pull/894) | Kerberos classification of NN crypto owners | `5b8a822fa11fe57a3b77adf9262f563c38b5ae2c` | `d71ec7b74727f8b90da3ff886a2ba1bdb07a6fff` |
| [#895](https://github.com/prisena/prisena/pull/895) | Original owner of one Parquet range | `2683ce56afff15f2306a0b8de434c7ddadecf0db` | `5310ec0eb0148403263d888bbad88b222ea0f732` |
| [#877](https://github.com/prisena/prisena/pull/877) | Native keytab input and Connection/Mount editing | `7fe80cc24dfc90bc6670b88bdcd672e32bccc616` | `829dee688f21028c789523640ec73bd0cc5d23fa` |
| [#900](https://github.com/prisena/prisena/pull/900) | Original Host/vault acquisition ownership | `0da97115bf03ba2a8e51cd92c9df7bd04531e6a9` | `6f735ae2b4291f1f0d4ba5f5547981b768a9102b` |
| [#902](https://github.com/prisena/prisena/pull/902) | Original reading deadline and five-domain prepayment | `6526ce6205ef29625691d0055ca756f181365d6e` | `74870a9c974d345d45d2adbd9aaf8d7d8c845e16` |
| [#904](https://github.com/prisena/prisena/pull/904) | Range storage through final Bytes alias | `f24be412edad2fcd0872bf8dd76a6bce3b16899f` | `510a53c801cf8f482dabfcdd9e89583b3ecd045f` |
| [#906](https://github.com/prisena/prisena/pull/906) | Matching reading transport assignments | `0b5fc7b6f319f50cc02b8ab9f7a785504e71a1a5` | `ce4297de42ffbf6fd393b94be0e50d519b28d71d` |

Final main's complete tree is `3bbd58bfcd39bf419140d2ade51c337a29bad6eb`,
identical to integration source `41c3f7992a4abad1be1e4fe5327a801c101b5698`.
The complete-tree `git diff --exit-code` passed; this comparison preserves all
concurrent main changes, rather than claiming a new native execution.
The publication journal SHA-256 is
`7113c01264c31946e012810e082c16428fe6e2168a979ad366ed1d1cb7c130fb`.

## Executed checks and source binding

The 15 structured command receipts below all record actual exit 0, with no
application or HDFS authentication runtime executed by those commands. Rust
checks used their recorded locked/offline selections, and strict Clippy denied
warnings. The full Bun suite belongs to integration source `f8255898`; it was
not rerun as a full suite after the concurrent Hudi/Delta changes. The selected
Hudi follow-up and subsequent Delta follow-ups cover their changed recordings.
The native App/Worker build and native regression bind separately to
`413afdc4b7a5f2021509a1cf8339447b31d04859` below. Earlier component records retain
their original source bindings; no row claims whole-workspace or HDFS runtime
acceptance.

| Executed check | Exit | Command-output SHA-256 |
| --- | --- | --- |
| Frontend build and no-recordings check | 0 | `076d6a57e3ed40e3c2d82d2d927f329302b8ef717268db9364174efc6040d2a3` |
| Full Bun suite: 2,481 pass, 0 fail; 40,667 assertions, 217 files | 0 | `4b91cd2d372631ae768f3b0c6d5cbf787171427a8f7fdf26e664a4bf43e4d857` |
| Core/macOS Tauri production check | 0 | `0674b29b50c3dec56646820dd880f72135797e8fbae612e62ca8370ee4ddce1c` |
| Original HDFS ledger: 7 normal tests | 0 | `47e240d628323167b09d1818a193c6d024177694e1f5590ff87831251e1465d1` |
| Tauri file/safe-error boundary: 4 nonsecret tests | 0 | `4a11655e13d81b107fb672df045b046468a369b4b46f4ff2a0bd37054b9c4731` |
| Core HDFS settings/migration: 7 tests | 0 | `c4a278198322fd6385e295f299d5a53e9e07a2c21024d0b467e7d706907b9205` |
| SDK allocation/Bytes helpers: 2 tests | 0 | `506f3a841e4af9808a6ab534ab892639df96618e80845c12acd4f05a90f8bfa3` |
| Core/macOS Tauri production strict Clippy | 0 | `4d205d767d283e0e06b6555dff72cb18a622ee3e1be800f97ea02210231c260a` |
| Core test-target strict Clippy | 0 | `722cdcf7f4da5765a4d58f65058df5d7003a281fe1f2000e3baad382566dd382` |
| Default Parquet/Query/Generate Worker strict Clippy | 0 | `9bde00737d459bef179dd359d9f890dd8e89ce93b6c719b409d3288edf839464` |
| Canonical wire verification | 0 | `e1c8409db409ef2a42c7c242d95ce95d9f8f0fb837d6f04856ebd583fd0adb22` |
| Engine-free Host/schema graph gate | 0 | `a2c989b2684807916ba9db606709af7003c33602e12733d5eb4804c2fdde7b94` |
| Parquet random-access: 6 tests; 100,000-page stress case excluded | 0 | `a53dc34f2eae245b3dd2d0b3d370f20b5a7f855e661e6a4d027209efe9b512b6` |
| Hudi recording and shared page-composition follow-up | 0 | `f19d3c91cf1a7db34b2d9e6bd9c50bd69b3e0e07af1e0424a8bc937c5bb4bd71` |
| Unsigned isolated debug App/Worker build | 0 | `4d02dc26cf2a60dba17a85a3c0e946a1f2fb0f09fd952d25bf2f688267aa3e9f` |

After concurrent Delta changes were incorporated, both focused Bun invocations
also exited 0: `tests/delta-recorded-document.test.ts` with
`tests/account-page-composition.test.ts`, and
`tests/table-landing-columns.test.ts` with `tests/document-icons.test.tsx`.
No new raw-output hash is asserted here for those two follow-ups.

The later integration `41c3f799` adds only the concurrent Delta development
plugin's three production files, its Rust tests, 52 Delta Browser Mock recording
files, one recording test and documentation to native-smoked `413afdc4`.
The default `plugin-parquet,query,generate` Worker excludes that plugin; the
changed Worker test module is test-only. Selected Parquet, Tauri/Core/HDFS,
shared SDK/contract, frontend production source, build scripts/configuration,
manifests and locks are unchanged. Production frontend recordings remain
excluded. This establishes selected-source equivalence, not newly built binary
identity or Delta/HDFS native acceptance. Contract BUILD_ID remains
`17f5e6d929bd085b`.

## Native local regression actually observed

The isolated debug bundle `app.prisena.hdfs-integration-20261029` was built
from `413afdc4` with distribution signing disabled. The frozen local copy was
ad-hoc signed for launch; this is not release signing or notarization. Its actual
executable bindings are:

| Executable | Bytes | SHA-256 |
| --- | --- | --- |
| prisena-default-worker | 418286544 | `c1cc19a71b54dc10b30d39ba8e3cd85abbcb97ba18df8b321f9688fcc206f139` |
| prisena | 103439152 | `d656f69a480be13756e8789afd9ecda5a787f5dbd15130689e438fce401e33dd` |

The disposable fixture matched the canonical fixture; its SHA-256 is
`78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`. Actual native Open showed 6,000 rows
and 12 row groups; Preview covered 0–49 and 50–99. SQL returned count 6,000 and
trip sum 60,017,997,000. A multi-statement Run failed, then a recovery count
returned 6,000. The completed Run remained readable after its File Tab closed.
The native HDFS configuration form was displayed. System, dark and light modes
were observed and restored to system. Native minimum-window testing was not
performed in this run. Normal quit was verified with both owned Host and Worker
processes absent afterward.

No vault setup, native keytab import/replacement, authentication or HDFS read
was performed. Form display is not credential transaction acceptance. The
sanitized native regression receipt SHA-256 is
`b879f875e89192865fd15e8b6fd10bc19550b4a64c7a46aacd9058d7149611bb`.

## Activation work still open

- Positive native keytab import/replacement, vault read and restart acceptance
  remain unrun after the deferred test-vault setup.
- Host acquisition needs its qualified TaskCell/runtime/panic/caller ownership,
  bounded resolution and real registry/Root integration. Its opaque process
  qualification still has no constructor; application Check/discovery is closed.
- Authentic original Host-to-Reader/Format partitions, complete startup and
  physical ownership, and whole-operation accounting remain incomplete. KDC
  exchanges and NN-RPC/DN-segment attempts have distinct units; no combined
  remaining allowance or admitted native import is constructed.
- The actual Reader producer, post-confinement private credential delivery,
  retained witness/current authority, per-range/final fences, Host exit/reap
  receipt, Arrow/multi-range ownership and source/Job retirement need their
  implementation or qualification. Runtime range-source installation refuses;
  the opaque imported Format partition has no constructor.
- Native HDFS Connection/Mount checks, directory browsing, Parquet inspection,
  Preview and read-only SQL require the coherent macOS/source/server cohort.
  Signing, distribution and broader compatibility remain separate.

[HDFS Connections](../HDFS_CONNECTIONS.md), [the implementation plan](../HDFS_IMPLEMENTATION_PLAN.md),
[HDFS Reader](../HDFS_READER.md) and [HDFS Accounting](../HDFS_ACCOUNTING.md)
remain the owning contracts. Their linked historical verification records retain
all original failures, unrun gates and source limits.
