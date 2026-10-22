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
