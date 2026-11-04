# Storage Browser resident ring candidate — 2026-11-03

Status: the source candidate passes focused/full Core checks and meets the
predeclared 25% component CPU direction criterion in one matched OLD→NEW pair.
Finite native paging is now source-bound in the 2026-11-04 continuation below.
This record grants no D9 index go and contains no native application CPU measurement.

## Source and preserved baseline

The measured runtime candidate is `6564f52b42c0862dd11a26ba6068ddb233e7b2c4`,
whose parent is `034d7810c37a773794c9bc195292f6ea234ca651`. It changes only the
resident container algorithm plus its structural funding proof and regressions.
The result below is a later documentation-only update; its documenting commit
is not a measured executable source. The fourteen-file measurement preparation is already in that
parent and is unchanged here. The parent is preserved at
`archive/storage-index-measurements-034d7810`.

The earlier measurement executable was built from
`ce45479d02be111443dc89c75da2059d6da23e8e`, with the opt-in
`storage-browser-measurements` feature. Its 53,720,176-byte executable is
preserved independently of the shared Cargo target, with SHA-256
`7f932b7ca9cc225bc7cc983eb22a088b97c64125adcd02140920f1d0247a5a8a`.
Existing baseline raw records and their published numbers are unchanged.

## Sampled call paths

One unchanged 100k FakeBucket S3 run used the existing all-mode reach command:
initial pause 5,000 ms, page delay 0, advance cap 4,000. The exact new-mode
child was selected by parent PID and complete argv. At age 8 seconds, after
continuous CPU growth, `sample` collected one 10-second interval at 1 ms.
The parent and sampler exited successfully; the observed child family was
absent after the parent's actual wait. Sampling perturbs timing, so this run
supplies call-path evidence rather than a fresh performance score.

Five threads each supplied 6,071 stack observations. Attribution uses each
node's exclusive count, subtracting its immediate children, and assigns each
count once by its ancestor path. The disjoint total is 30,355; there were no
negative exclusive counts.

| Disjoint path | Stack observations |
| --- | ---: |
| `Projection::apply_reclaiming` | 4,378 |
| Publication/delivery, excluding apply and consumer | 1,594 |
| Test consumer, excluding apply | 196 |
| Other paths, including parked threads | 24,187 |

Within the 4,378 apply observations, the leaf counts were 2,707 for
`Vec<Resident>::remove → memmove`, 1,197 for `row_bytes`, and 474 elsewhere.
The sample identifies removal rather than insertion as the large move path.
These counts are neither CPU percentages nor attribution for the complete run.
The raw sample SHA-256 is
`797fd17767c777011c0dbe2c294e009e642f83074f3a5a4fd1f3d16471012896`;
the sampled run's raw JSONL SHA-256 is
`11e645bcf99c00e5185c394d963ddd3f7d4e2dd9555d17d185daa0840fc6ba50`.

## Single algorithm variable and payment

`Projection.rows` uses a `VecDeque<Resident>`. The existing per-entry first
eligible removal order is preserved; arbitrary middle removal remains ordered.
Near-front removal moves the shorter side, and `partition_point` operates on
the ring's two slices without `make_contiguous`. Negative witnesses retain their
existing Vec. Byte recomputation, sorting, policies, per-entry refusal order,
measurement harness, contracts and wire types are unchanged. The candidate adds no
cache, index or batch pre-eviction.

The existing 16 KiB lease/control header component is named once in policy;
its value, bounded-copy terms and 64 KiB floor are unchanged. An internal const
helper measures the complete `Lease<D>`, including its embedded Projection.
Anonymous const assertions at the five actual Engine selections require Local,
S3, SFTP, FTPS and HDFS Lease headers to fit that original 16 KiB component.
The successful non-test library check evaluates these actual production-config
assertions. Projection is not charged again, and the floor is not used as the
header allowance. Numeric test-config layouts are separate evidence.

## Focused verification

The four `resident_ring` tests pass: real core/Delivery/ACK forward consumption
of nine entries with two resident slots; pinned-front/middle reclamation,
wrapped raw-name/facet ordering, duplicate/invalid refusal and negative evidence;
metadata/recognition byte changes and original recognition-funding failure;
and the five selected Driver header census. Direct metadata test mutation
proves retained-byte growth, while the recognition case exercises the actual
Browser funding refusal before mutation.

Two initial failures are retained in local evidence: the new Fake used a File
with its directory-only locator; the final metadata subcase used a standalone
fixed capability epoch against a real Browser epoch. The fixes change only
those test premises and preserve the assertions. Production code was unchanged.
Their log hashes are `730749142c85e8f95a53b6e40f71a22b3a1205c473c18bd4814cfb861b2d9a13`
and `91c7d309b2fe5379576392c331f4197bdb4502116bd64148617c856477428682`.

| Gate | Result |
| --- | --- |
| `cargo check -p prisena-core --lib --locked` | Pass, non-test const proof |
| `cargo test -p prisena-core --locked resident_ring -- --nocapture` | 4 passed, 0 failed, 0 ignored |
| `cargo test -p prisena-core --lib --locked` at `6564f52b` | 1,425 passed, 0 failed, 55 ignored |
| `cargo clippy -p prisena-core --all-targets --locked -- -D warnings` | Pass |
| `cargo fmt --all -- --check` and `git diff --check` | Pass |

The final four-test log SHA-256 is
`78f864edd5ffcfbc1bed8e9fa236c5b460155372f1b11dfc46d838d4da8995f3`.

## Predeclared comparison criterion

A separately authorized pair must use preserved old and new release executables
with the same 100k FakeBucket command and cadence. Both new-path traversals must
reach 100,001 entries through 201 LISTs, 200 advances and 201 windows, retain
20,000 final rows, preserve ordering and use the same policy/payment caps.
The candidate must reduce child-process CPU by at least 25% before this scoped
performance concern is called resolved. The configured initial pause and the
terminal wait remain in reported elapsed time.

This criterion was fixed before release construction and pair execution. The
following result is one scoped direction signal. Component CPU does not establish
Tauri/WebView performance, native acceptance, or the trigger evidence required by
[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md).


## Matched pair result, measured source fixed at `6564f52b`

The OLD executable is the preserved `ce45479d02be111443dc89c75da2059d6da23e8e`
artifact identified above. The NEW executable was built from
`6564f52b42c0862dd11a26ba6068ddb233e7b2c4`: 53,786,640 bytes, SHA-256
`8d2ae847cde23dc022b3c7e8ac7085d4e52e653edc12ec56f6d8b2310f9a1d8c`.
Both actual Cargo artifact reports select only `storage-browser-measurements`,
with release profile opt-level 3, debuginfo 0, debug assertions false, overflow
checks false and test true. Both copies remain independent of the mutable shared
Cargo target. The new release was built only after the complete default Core
suite passed. No source or measurement-harness changes followed the measured
commit.

The coordinator ran exactly two executable commands, OLD then NEW. Each command
runs the existing `wpp_reach` once; `REACH_MODE=all` produces its legacy control
and Storage Browser child records. There was no sampler, compiler or additional
round in this pair. Both commands inherited the same environment and overrode:

```text
PRISENA_WPP_SIZES=100000
PRISENA_WPP_REACH_SOURCE=s3
PRISENA_WPP_REACH_MODE=all
PRISENA_WPP_INITIAL_PAUSE_MS=5000
PRISENA_WPP_PAGE_DELAY_MS=0
PRISENA_WPP_ADVANCE_LIMIT=4000
```

Both used `--exact workspace_browser::application::migration_tests::wpp::reach::wpp_reach --ignored --nocapture --test-threads=1`.
The harness/allocator, contract/wire, manifests/lock and toolchain sources were
byte-equal between the two runtime source commits. Production policy values and
payment caps are unchanged; the 16 KiB extraction and compile-time proof retain
the original allowance.

| Reported child path | CPU ms | Inner reach ms | Measured child seconds | Max RSS bytes |
| --- | ---: | ---: | ---: | ---: |
| OLD legacy control | 112.998 | 34.640625 | 0.170087750 | 33,292,288 |
| NEW legacy control | 112.493 | 34.182125 | 0.169355958 | 33,079,296 |
| OLD Storage Browser | 66,941.808 | 74,682.965416 | 74.688139459 | 58,654,720 |
| NEW Storage Browser | 27,193.054 | 34,897.283791 | 34.902450084 | 57,081,856 |

For both Storage Browser records, all predeclared work conditions match:
100,001 reached entries, completed traversal, 201 LISTs, 200 advances, 201
windows, 20,000 final resident rows, **16,622,004 accounted resident bytes**,
and 21,348,223 generated XML response-body bytes. Windows are sorted both within
and across boundaries, with no unsorted pair. Body counts exclude HTTP headers
and TCP overhead. The legacy controls both reach only 20,000 entries in 40
windows/LISTs, disclose truncation and generate 4,268,141 XML body bytes; their
reach/order/end fields match. They are controls rather than equivalent complete
100k traversals.

Both before-Advance samples report 5,500 observed/resident entries, 4,563,821
accounted bytes, 11 LISTs and no running operation. These separately sampled
fields are not one atomic snapshot. Both records retain the configured 5-second
initial pause and one terminal stalled wait. No timer was subtracted. The
outside command wall times, including setup and monitor wait, are 76.996153334
and 36.956032417 seconds; they are separate from the table's scopes.

The measured child CPU reduction is
`1 - 27193.054 / 66941.808 = 59.378070577%`, exceeding the predeclared 25%.
The coordinator accepted this as the scoped direction criterion. This single
sequential pair supplies no distribution or percentile claim. It makes no memory
improvement claim: lifetime maximum footprint was 38,355,544→41,681,520 bytes,
and instrumented Rust heap peak was 22,033,283→22,171,849 bytes. These counters
and RSS have different scopes; accounted row bytes are the resource quote.

Both parents exited 0 and were actually waited. Each original harness waits for
its legacy and Storage Browser children through `Command::output`/await; both
records arrived successfully. The outer monitor observed each parent and both
children, and all observed PIDs and exact artifact processes were absent after
wait. No Cargo, rustc or clippy-driver process was sampled or present at command
boundaries. Prior raw files
were copied and rehashed before each command, and all remain unchanged. The
existing local large-directory fixture path was not created by this pair.

### Native observer correction and remaining unknowns

Root stopped UI interaction and compilation for the pair. Root's preceding AX
check reported `NoFolderOpened`: all Workspace Roots were closed, while the
allowed idle App and one Worker retained only a local FTPS captured-copy File
and completed COUNT=6000 Run. Other system processes and existing fixture
services remained possible background work; global system idle was not claimed.

The initial coordinator's Native filter split the command at its first space.
The preserved App name contains spaces, so the filter emitted empty Native
arrays despite the App and Worker being alive. Those arrays, including Native
fields in the original timelines, are invalid observations, not process-absence
evidence. The original manifest is retained as executed; the canonical manifest
marks these fields unknown and attaches the correction. The benchmark artifact
paths contain no spaces. Their PID/argv matching, compiler checks, raw request/
CPU metrics and actual waits are unaffected. No benchmark command was restarted.

Two separate read-only full-command snapshots identify the same App and Worker
at +48.753212 and +140.449627 seconds from pair start. Both show 0.0% current
CPU. Across only that timestamp interval, App cumulative CPU is 6.25→6.45
seconds and Worker CPU is 0.74→0.74 seconds. The first snapshot is during OLD;
the second follows the pair. **The initial full Native CPU snapshot and
per-case Native CPU deltas remain unknown.** These observations cannot establish
Native/Tauri/WebView CPU performance or idle state throughout the interval.

The harness does not instrument Browser account-zero or an explicit FakeBucket
server-task join. **Both remain unknown.** Server Drop/abort, successful process
waits and PID absence do not replace those proofs. First-window latency was not
separately emitted by that component pair. Native paging is recorded separately
below; subjective owner 100k feedback remains open. This result does not complete
WP13-M demand evidence, an index gate or default-switch acceptance.

### Retained evidence hashes

The local evidence bundle is
`/private/tmp/prisena-resident-ring-20261103/matched-pair-20261103T101054Z/`.
It preserves the as-executed manifest, canonical corrected manifest, both raw
JSONL copies, command logs, process timelines and the observer correction.

| Evidence | SHA-256 |
| --- | --- |
| Canonical corrected `manifest.json` | `2001ca6c5c9d5a0d8fc65ed3c590b813af497b84125e02c2f9be4d756dd2b5ef` |
| `manifest-as-executed.json` | `e5d88dc476e058c8274526397600b7357355c852cc0a1bd380b19c081d6f6c0c` |
| OLD `reach-release-20261103T101211Z.jsonl` | `c178c304534709d7518919b0d466a3c9ddbc2d52c03b7e89eab757057cbd2b43` |
| NEW `reach-release-20261103T101248Z.jsonl` | `8665dd808b186ff60c0c4ca2d646c0d7a72e362c74bba63f70e3c408c188fd7a` |
| `native-corrected-snapshots.jsonl` | `a45b22b7fd6fb4222b967ed65bf30dc3f226ff2adbcf3471b5ad23c908f14b94` |
| `native-observer-correction.md` | `53d46c4038db10bf4d0b97b37f21940a2d156acbe15dc90832f0a0723e999449` |
| Source `6564f52b` full-Core/release preparation manifest | `657654e8b3063bdbc667192b9a7d7835e934b32ff1f14d9ca57accd81ea40c99` |

The two runtime source commits and artifact hashes above remain the measurement
identities after this documentation-only commit. Neither executable was rebuilt
from the documenting commit; the eight code/test blobs remain identical to
`6564f52b42c0862dd11a26ba6068ddb233e7b2c4`.


## Native functional continuation, 2026-11-04

The [manual-browsing owner continuation](hdfs-browser-owner-native-verification-20261104.md)
records actual More 1–50→51–100 and Earlier→1–50, explicit Refresh, native
reload/lifecycle and 400×270 keyboard checks on the preserved `fd93e046` /
`9665c13a` combined pairs. Their production `application.rs`, `browser.rs`,
`projection.rs` and `policy.rs` blobs equal this ring candidate. Rebase onto
main `f22c2e38` preserves all six original patches exactly (`git range-diff`);
no measured executable is relabeled as built from the rebased commits.

The owned SFTP fixture's `/data/d100k` contained exactly 100,000 files and its
native Root displayed 50 rows plus More. That establishes a finite functional
observation, not full traversal, subjective usability or T1. The feedback
question received no answer before the normal quit; silence is not a pass.
WP13-M still requires the owner's Local plus remote coverage/workflow feedback.
The scoped ring repair adds no index, SourceKeySeek, continuation capability,
search, policy increase or default change. Those independent gates remain open.


### Owner remote-directory feedback, 2026-11-04

After the normal quit, the owner answered the pending question about that
`Owner SFTP 100k` native window: “可接受，没有明显卡顿” (acceptable, no noticeable
lag). This supplies the remote subjective workflow response that was previously
unanswered. It does not add a full-traversal or latency measurement. The
separate Local100k feedback and other WP13-M/default gates remain open; no
index go or broader source qualification follows.
