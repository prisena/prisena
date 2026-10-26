# Paimon checked Bitmap32 selected-frame component

This record describes a pure protocol prerequisite, not complete P5 or native DV
adoption. `prisena-paimon::deletion_vector` validates a caller-held selected frame
and returns an allocation-free borrowed view. It selects no Snapshot/index,
associates no frame with a file, measures no physical rows, and reads no source.
PK merge, physical masking, schema evolution, Preview/Query, original P/W and
native acceptance remain separate requirements.

## Fixed source facts and scope

The Paimon facts use official commit
`3a5ffe7870697e2c2605e63413fb5ac5800aae7e`, independently rechecked against the
existing [48-file identity](../../test-data/paimon-pk-oracle-v1/source-identity.json).
These are source observations, not a rebuild/signature proof for the published
Java JARs:

- [`DeletionVector.read`](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/DeletionVector.java)
  reads a signed BE i32 body length; Bitmap32 compares it with the index's
  declared body length. Its stored frame also has a four-byte prefix and CRC.
- [`BitmapDeletionVector`](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/BitmapDeletionVector.java)
  uses BE magic1581511376 (`0x5e43f2d0`). The body is magic plus portable bitmap;
  `serializeTo` excludes prefix/CRC from its returned length. The application
  profile conservatively requires physical rows<=i32::MAX, and deleted ordinal
  strictly below actual rows; it grants no generic unsigned-position support.
- [`DeletionVectorChecksum`](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/DeletionVectorChecksum.java)
  checks CRC32 IEEE over magic and every bitmap byte, with the stored CRC BE.
- [`DeletionVectorsIndexFile`](https://github.com/apache/paimon/blob/3a5ffe7870697e2c2605e63413fb5ac5800aae7e/paimon-core/src/main/java/org/apache/paimon/deletionvectors/DeletionVectorsIndexFile.java)
  has a separate outer version1. It is a caller-supplied field, not part of the
  selected stored frame. Bitmap64's different magic/span convention is refused.

The portable format reference is
[RoaringFormatSpec at e1b736158c29d077f37bd8a969bcc78995f59377](https://github.com/RoaringBitmap/RoaringFormatSpec/blob/e1b736158c29d077f37bd8a969bcc78995f59377/README.md).
Its complete README/LICENSE bytes, Git blobs and SHA-256 identities are retained
under [format-reference](../../test-data/paimon-dv-bitmap32-v1/format-reference/identity.json).
This is format reading only, not an application dependency/source selection.
No crate dependency, Cargo manifest/lock, vendored runtime or source patch changes.
The exact upstream format README retains eight original trailing-space lines;
the narrow `.gitattributes` entry suppresses only end-of-line whitespace checks
for that one reference. The first staged diff-check failure is preserved in the
external verification packet; its bytes and source identity remain unchanged.

All portable words are LE. No-run cookie12346 has a u32 container count, including
zero. Run-capable cookie low16=12347 stores count-minus-one in high16 followed by
run flags. Every descriptor has a sorted unique u16 key and cardinality-minus-one.
Non-run cardinality<=4096 chooses a sorted array; larger chooses an8192-byte
bitset whose popcount must match. Runs have a u16 count and sorted nonoverlapping
start/length-minus-one pairs with checked endpoints and population.

The format permits adjacent nonoverlapping runs; the component accepts them.
Their public Java acceptance is independently observed with a distinctly
synthetic vector. Unused nonzero run-flag bits refuse as a documented conservative
canonical restriction. Both offset layouts are admitted: offsets for every
no-run bitmap, and for run-capable bitmaps with at least four containers. Offsets
must equal exact contiguous starts relative to the cookie. No overlap, jump,
unused payload or trailing frame/portable byte is accepted.

## Interface and finite work

The [leaf guide](../../crates/prisena-paimon/README.md#checked-bitmap32-selected-frame-prerequisite)
owns the public API and limits. `admit(SelectedFrame, Limits, checkpoint)` accepts
exact frame bytes, declared body/cardinality, version and actual physical rows.
It returns no view before complete CRC, geometry, ordering, populations and
physical-ordinal checks. The view borrows the original immutable bytes and stores
only scalar positions/counts. The caller must retain/pay the actual backing owner,
callback/error captures and every native wrapper/alias. Zero parser allocation
is not a native allocator, Last-Drop, stack, source or P/W qualification.

Hard axes are1MiB stored span,32768 containers,1Mi deleted ordinals,
i32::MAX physical rows and32Mi deterministic work steps. Callers can narrow each
axis; widening refuses. Cross-products need not fit the stored-byte ceiling.
These choices retain the signed-positive key space and finite input/work profile;
they are not derived from the two tiny original frames or a native allowance.

Admission work is three initial/header/final steps, eight steps per CRC body byte,
one per container descriptor, stored offset, array value, bitset word or run pair.
A callback precedes every charge and final publication. CRC callbacks cover at
most256 source bytes. All failures preserve the original generic `Interrupted(E)`
and no partially accepted view. The source-level byte-examination ceiling is
`2*stored_bytes + 3*containers + 32`, including repeated run counts/flags. This
is neither filesystem I/O nor CPU time/RSS accounting.

`contains(u64)` distinguishes a genuine absent physical row (`Ok(false)`) from an
ordinal outside the measured file (`OutOfRange`). It performs at most32 binary
search probes, at most64 scalar order/equality comparisons and128 source-byte
examinations, with no population iteration or allocation. For offset-free layouts
at most two preceding scalar extents are inspected. A caller still checkpoints
before processing every physical row. No unbounded iterator is public.

For the offset layout, at most16 container probes read32 bytes, followed by the
selected cardinality2, flag1, offset4, run count2 and at most16 run probes reading
64 bytes: at most105 bytes. Array/bitset lookups are smaller. Without offsets,
container count<=3; two preceding extents require at most10 additional bytes and
the total stays below128. The accepted view's inline source Layout is tested
<=128 bytes; no machine-stack ceiling is inferred from that Layout.

## Independent Java observations

The [new reference corpus](../../test-data/paimon-dv-bitmap32-v1/README.md) has
11 candidates and68 actual in-range membership probes. Ten portable forms come
from the exact published shaded `RoaringBitmap` public APIs; one adjacent-run
form is explicitly synthetic. The producer uses public `runOptimize/serialize`,
then public `BitmapDeletionVector.deserializeFromByteBuffer` and
`DeletionVector.read`. It uses no reflection or protected wrapper access.

The observer separately preserves exact original portable bytes and an
observer-framed BE length/magic/CRC candidate, public direct portable decode,
public candidate-frame read with complete input consumption, and actual Paimon
serialization/read roundtrip. Full65536-bit candidate storage is8220 bytes;
its public roundtrip normalizes to a27-byte run frame. Both retain cardinality
and membership. The raw bitset is never replaced with that normalized result.

Cases include empty, array4096, bitset4097, full bitset65536, optimized run,
three run containers without offsets, four with offsets, mixed container kinds,
signed-high values through2147483646, a physical-row edge and adjacent runs.
The Java API has no physical-count argument: its separately recorded boundary
answer is not misrepresented as the leaf's out-of-range policy.

[Provenance](../../test-data/paimon-dv-bitmap32-v1/PROVENANCE.json) binds the
observer source, actual compiled/loaded classes, Java17 runtime/executables,
nine exact existing JARs, seven loaded API class resources, frozen format files,
all48 Paimon source identities and the84 unchanged original standard/PK files.
It makes no source-to-JAR rebuild claim. Canonical and five-variable poisoned
ambient replays match the frozen golden byte-for-byte. Nineteen refusal attempts
cover12 distinct safety cases, including bounded nonblocking FIFO refusal.
The1MiB child-log/report ceilings, timeout and JVM heap are reference-tool limits,
not application resource qualification. There are no downloads or table writes.

Golden SHA-256:
`74735a9181f4d389e470578fb2fb1b7360ead22f1f0ddf34d58a287ad7c10d32`.

## Component verification

The source-bound pure target is `target/paimon-dv-leaf` in this isolated managed
worktree. The actual dependency tree excludes DataFusion, Arrow, SDK and Worker;
commands use locked/offline resolution, jobs1, incremental0, and an8GiB
precommand compilation gate. The application/primary/append targets and protected
normal/historical Worker/Host/C artifacts are not used.

```sh
cargo test -p prisena-paimon --locked --offline --no-default-features
cargo clippy -p prisena-paimon --all-targets --locked --offline --no-default-features -- -D warnings
cargo test -p prisena-paimon --locked --offline --features metadata-zstd
cargo clippy -p prisena-paimon --all-targets --locked --offline --features metadata-zstd -- -D warnings
cargo fmt --all -- --check
python3 scripts/paimon-dv-bitmap32-oracle.py --check --source-cache /tmp/exact-paimon-source
```

Both leaf test modes and warnings-denied checks pass:91/109 tests, including13
focused DV tests in each mode. These include the two unchanged original frames,
all11 independent candidates and public roundtrips, every truncated prefix,
CRC/body mutations, array/key/offset/run/bitset malformations, measured-row
bounds, arithmetic extremes, hard exact/one-less limits, every checkpoint's
original typed cause, and the shared actual allocation counter over synchronous
constructor/membership calls. Input construction/assertion formatting is outside
that observed interval. Full-size stored/cardinality/container and worst lookup
geometries are real valid vectors, not estimates or malformed stand-ins.

Initial commands, source/input hashes, failures and protection fences stay in
`/tmp/prisena-paimon-dv-validation-67tqdd9w/`. Final exact-source compiler JSON,
executables/depfiles/fingerprints and summary stay separately in
`/tmp/prisena-paimon-dv-final-rebind-df2gvjqg/`. Initial failures are retained:
a test-only integer needed an explicit type; malformed-offset/trailing-span tests
had incorrect expectations; the Java origin label assertion omitted its explicit
framing explanation. No production parser correction resulted from those runs.
The separate mechanical source review found no actionable correctness gap;
it clarified32 probes versus up to64 scalar comparisons. Independent Standards
and Spec reviews both returned zero findings at the exact15-file commit
`984d3e1abfaf5beba1ea1045db68788208c75687`. A tightly scoped component PR remains
separate publication work.

The initial passed parser source SHA-256 is
`2b1a3bd9e3dcaf93f120ca54b3fa86f0f72b0123ab94baf0a9362dbfc65ed3c0`.
A subsequent documentation-only comment clarifies32 search probes versus64 scalar
comparisons; replacing just those comment lines reproduces that passed file hash.
The final file SHA-256 is
`765b9a688e1506474ef29e05d07890782c6f5cfbb8fd9547f7cad2be556b5394`.
The initial8GiB precommand refusal and subsequent cross-chat Cargo hold remain
preserved in `010-precommand-refused.json` and
`candidate-pending-final-rebind.json`; those historical artifacts are not
relabelled as a later source cohort.

After explicit release of only the already-cached pure leaf, all four commands
ran successfully at clean committed source
`984d3e1abfaf5beba1ea1045db68788208c75687`:91/109 tests, including13 DV tests in
each mode, and both all-target warnings-denied Clippy checks. The actual compiler
is Rust1.98.1, with jobs1/offline/incremental0, no custom flags and the8GiB gate.
The new manifest records the c378-to-984 source transition and fixed review index.
Compiler JSON selects the actual executables; every local depfile input matches
that commit's exact Git blob. Both test executables, depfiles and fingerprints
are copied/readback-checked in `actual-artifacts/`, with the final parser hash
above. The executed test binary SHA-256 values are:

- No-default: `165be045f0f8a961f886422af59b1a46d3ab4d3b7c64909336d837285f8ef3af`.
- Metadata-Zstd: `5fb27c4035cc47d20061d2a30fe8377bf8ff2d5b5ee132a377e97844947c37db`.

Every selected Zstd C/native-wrapper compiler artifact reports `fresh:true`;
all118 existing cache files retain exact bytes, modes and mtimes. No new C build
or engine/SDK/Worker/Native/app build occurred. The complete
`final-source-artifact-summary.json` SHA-256 is
`eb20a3fedc8a4beb3dbaada5d67a575caaae7f0267dffc38c84258999ebdba63`.
This paragraph is a documentation-only follow-up after verification; it changes
no qualified Rust source, reference vector or dependency. The result qualifies
only this pure protocol component, with no native source/resource adoption.

The84 original standard/PK files and718 external lock records remain unchanged.
No root/native/provider/SDK/ABI selection is changed, and no successful DV-aware
row query, source association or complete P5/P6/native acceptance is claimed.

Combined pure-leaf source `b679112827940c22fce9c69a4a015d8c05a6fd6b`
retains these DV files and exact merge blobs from
`28e31bf8e55bad6822c769f9ce7255120e25ccbf`. Its `lib.rs` SHA-256 is
`92e56f49fd8ae8b650ca714355ca15398546155bef187bbd0a6b32b905ef22f3`.
The combined112 no-default/130 metadata-Zstd tests and both strict checks pass.
The separate combined-source artifact summary is
`/tmp/prisena-paimon-dv-merge-combined-1torozn6/combined-source-artifact-summary.json`,
SHA-256 `eb4ca25bc294d4626e054b77bdf97d238f2bfd892478bcdb1d5edd2f9eac327e`.
This checks shared module/allocator closure only; the standalone98491/109 history
and all native/source/P/W/row gates retain their distinct scope.
