# Storage Browser resident ring candidate — 2026-11-03

Status: source candidate with passing focused checks. Release construction and
matched-work performance comparison remain pending. This record grants no D9
index go and contains no native application CPU measurement.

## Source and preserved baseline

The candidate starts at `034d7810c37a773794c9bc195292f6ea234ca651` and changes
only the resident container algorithm plus its structural funding proof and
regressions. The fourteen-file measurement preparation is already in that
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

One pair is a scoped direction signal. Release and pair execution have not yet
occurred for this candidate. Component CPU does not establish Tauri/WebView
performance, native acceptance, or the trigger evidence required by
[ADR-0243](../decisions/0243-keep-storage-browser-directories-window-only-until-measured-demand.md).
