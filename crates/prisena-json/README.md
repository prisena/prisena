# prisena-json

Source-neutral, shell-free admission of one complete JSON value before a
format's semantic parser constructs its tree. No runtime or source authority,
serde Value, Arrow schema, Session, or format-specific replay lives here.

`preflight(bytes, &JsonLimits, checkpoint)` returns `JsonStats` or a typed
`JsonError<E>`. Callback interruption is retained unchanged as `Interrupted(E)`.
The caller supplies cooperative cancellation/deadline checks. Entry, exit,
key allocation/movement, and at most 1,024 scanning/comparison work steps are
checkpointed. The parser has a fixed 128-container recursion ceiling; a caller
cannot raise it. Zero limits are meaningful rather than default substitutions.

Nodes include object keys. Container items count object members and array
elements, per container and in aggregate. Per-string and aggregate string
ceilings count original bytes between quotes, including escape spellings;
these also bound decoded UTF-8 bytes, which are reported separately. Only
object keys are decoded/allocated, after the complete key's limits pass, for
exact duplicate detection; equivalent JSON escapes compare equal, while
Unicode normalization is not applied. Input UTF-8, escapes and surrogate pairs
are validated. All string values remain unallocated. Key-index capacities are
bounded by item counts; owned key bytes by the admitted encoded string total.
Allocator metadata and process RSS are not measured here.

Work steps account scanned bytes, the second key-decoding pass, duplicate-key
comparison bytes, and conservative key-slot relocation/shift allowances,
admitted before allocation/movement. The returned work count is not CPU time.
Numbers retain their grammar and spelling: representability in f64/u64 or a
later serde_json type is a separate semantic check. In particular, a bounded
`1e9999` is syntactically valid even when a later parser refuses its range.

Syntax success alone does not admit schema/default expansion, typed object
allocation, manifests, action replay, checkpoints, DVs, or row decoding. Callers
must apply their semantic limits and working reservations and parse the same
immutable bytes that passed admission. This module has no dependencies;
serde_json is a test-only differential oracle.

The Avro leaf's previous lexical/escaped-key mechanism is extracted here and
upgraded to full syntax validation. Avro keeps JSON nodes <= schema_nodes ×16,
container depth <= schema_depth ×3, and its original encoded-string ceiling.
It also bounds aggregate strings by Header bytes, container items by the node
allowance, number length by its string ceiling, and work by Header bytes ×64.
Its schema graph, defaults/attributes and Arrow expansion remain separately
admitted by the existing leaf/checked-reader policy.

Run only this crate without building the engine:

```sh
CARGO_TARGET_DIR=/private/tmp/prisena-json-admission-target \
CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
cargo test -p prisena-json --locked
```

## Optional decoded-key rejection

`preflight_with_rejected_keys(bytes, limits, rejected_keys, checkpoint)` refuses
keys equal to a member of the caller's borrowed `&[&str]`. The old `preflight`
delegates to an empty list. The neutral crate contains no format/serde-specific
key, dependency or arbitrary policy callback. Existing decoded keys are reused;
no additional decode, key copy, parsing pass or heap owner is introduced.

Every list iteration prepays one work step, including empty/duplicate entries,
then uses the existing work-metered byte/length comparison. This work belongs to
the same cumulative `max_work_steps` and checkpoint schedule. There is no
unmetered caller computation, and a huge list cannot run unbounded free work.
The empty-list path has no iteration and preserves the previous work counters
and checkpoints. The borrowed slice adds only source-level stack state; exact
compiler layouts remain a separate measured-cohort obligation.

A match returns `JsonError::KeyRejected { offset }`, independently of syntax
errors; the offset identifies the original opening quote. No key/source excerpt
is returned. This can precede a later grammar error. Existing key UTF-8/escape,
byte/node/item/work checks and original checkpoint failures retain precedence.

## Allocation-free measurement and original-range index

`measure(bytes, limits, checkpoint)` shares the existing complete grammar but
selects allocation-free duplicate-key detection by rescanning validated object
prefixes. Every source/decode/comparison step uses the common work meter;
quadratic object width may exhaust work and refuses rather than allocating an
unquoted key index. Unicode scalar equality has the same escape/normalization
policy. A duplicate reports the second key's original opening quote. Existing
`preflight` and rejected-key APIs retain their original storage, work counters,
error offsets and checkpoint schedule.

`index_storage_quote(source_bytes, limits)` validates input/depth and computes
an allocation-free prior Layout upper bound for at most
`min(source bytes, max_nodes)` actual `Node` slots. Source, caller error/control
storage, stack, allocator overhead and RSS are excluded. `index` measures fully,
prepays its second grammar pass within `max_work_steps`, reserves exactly the
measured node count once, then fills guarded slots from the same immutable bytes.
There is no growth or string allocation in this path. Returned work counts both
passes; other stats describe the one source. Limits remain caller-selected with
the fixed 128-container stack ceiling.

`Index` owns only the node vector and borrows caller bytes. Every key and value,
including unknown fields, retains kind, original start/end, subtree boundary and
decoded string length in source order. `Text` tokens can only be obtained from
validated index strings/keys. `range`, `encoded`, `decoded_len` and allocation-free
`copy_into(buffer, checkpoint)` preserve original spelling and interruption.
An insufficient caller buffer returns `OutputTooSmall { offset, required }`.
No unsafe parser or general JSON DOM is introduced. A schema-looking string
remains a string; these APIs admit no schema expansion, source or format semantics.
The Hudi declaration caller has its own fixed narrow-only profile and prior
component quote, documented in [its guide](../prisena-hudi/COMMIT.md).

The original eighteen tests remain byte-identical. A new 10,070-case regression
compares original API results, counters, original offsets and checkpoint counts
with a frozen fingerprint recorded from source SHA-256
`95fcf76481d918725060e8ba684127ca75c70888a03c0a51dd2a451151346446`, before
this integration. This is not a comparison with the current parser as its own
oracle. The corpus, pinned Git commit/source identity, canonical outcome SHA-256
and stable FNV regression digest live under `checks/index/`.
Reproduce the independent original-source result without building the engine:

```sh
python3 crates/prisena-json/checks/index/verify_original_api.py \
  --rustc "$(rustup which rustc)"
```

That script reads the exact pinned original blob from local Git into a disposable
temporary directory, checks its SHA-256 and compiles it directly. No archived
parser copy or external dependency enters production. Integrated JSON/Hudi/Paimon
leaf checks and requested-Layout evidence are recorded in the Hudi commit guide.
The integrated JSON total is 21 tests: eighteen unchanged originals, the frozen
API differential, exact borrowed Unicode/range/output-error controls, and prior
index Layout/two-pass-work controls.
