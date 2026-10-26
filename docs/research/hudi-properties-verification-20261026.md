# Hudi properties prerequisite qualification

Observed 2026-10-26. This records H2a of the
[Hudi plan](../HUDI_PLUGIN_PLAN.md), following the reviewed scope/plan
[PR #741](https://github.com/prisena/prisena/pull/741), source `7c265d80`.
The new leaf is parser preparation, not application Hudi support, a native
result, a complete Open C bill or row/source authority.

## Source and behavior

`crates/prisena-hudi` has no dependencies. It accepts caller-owned bytes and a
checkpoint, returns immutable ordered occurrences and original source spans,
and performs effective lookup with last decoded key winning. Original bytes
remain caller-owned. Its grammar follows Java `Properties.load(InputStream)`
Latin-1 decoding, separators, comments, continuations and escapes. Unpaired
UTF-16 surrogate code units are an explicit refusal, never replacement text.
See the [leaf guide](../../crates/prisena-hudi/README.md) and its cited Java
specification for exact bounds and the optional differential oracle.

The pure prior quote uses actual private `size_of` values for one reusable
source-offset scratch Vec, the single reserved output Vec, bounded measured
UTF-8 String requests and the inspection shell. No buffer grows after its one
reservation. The decoded request bound is `min(decoded limit, 2 × source
length)`: a Latin-1 source byte emits at most two UTF-8 bytes, while escape and
continuation syntax cannot increase that ratio. The quote is checked and
allocation-free; surviving container capacities are audited separately.
Caller source/checkpoint/error storage and allocator overhead are excluded.
This component does not create a native account, Session, publication token or
Complete/RSS guarantee.

## Focused automated results

The integrated workspace source passed:

```sh
CARGO_TARGET_DIR=/private/tmp/prisena-hudi-target cargo test -p prisena-hudi --locked --offline
CARGO_TARGET_DIR=/private/tmp/prisena-hudi-target cargo clippy -p prisena-hudi --all-targets --locked --offline -- -D warnings
cargo fmt --all -- --check
cargo tree -p prisena-hudi --locked --offline
git diff --check
```

The final integrated run passed 21 units. Meaningful coverage includes exact
and one-more input/occurrence/key/value/aggregate/work limits; zero/narrowed
policy; source offsets across continuations; escaped duplicate keys; invalid
Unicode; caller interruption without replacing its owning error; and
deterministic malformed-source mutations. A thread-local requested-Layout
observer covers real parse/error prefixes, confirms zero reallocations and
checks peak requests against the prior quote. It creates no production
allocator or measurement authority. The final source includes a mixed
malformed-Unicode/surrogate precedence regression.

The optional tracked oracle compiled the actual leaf with Rust 1.98.1 and used
OpenJDK 21.0.10 `Properties.load(InputStream)` over 14,394 deterministic cases:
zero differences and 151 matching explicit surrogate refusals. Java observes
every decoded `put`, so a later duplicate cannot hide an unpaired occurrence;
no Rust refusal is ignored by the comparison. This is grammar evidence, not an
application Java dependency or Hudi/native integration result.

Independent source review checked the parser's metered line/syntax/Unicode
passes, duplicate lookup, original ranges, private immutable retained storage,
the quote families and failure prefixes. The integrated focused tests, strict
Clippy and whole-workspace format check passed after the final source change.

Root lock comparison found all 751 old package records exactly unchanged;
only the new local `prisena-hudi 0.1.0` record was added. The crate's tree has
one node and no external edges. The root manifest adds only workspace
membership. Application dependencies, engine pins, runtime features and
generated plugin/wire outputs do not change.

## Remaining gates

There is no active plugin, filesystem read, timeline, selected instant,
file-slice recipe, Preview or Query in H2a. No application or native smoke is
claimed for this uncalled pure leaf. H2b must adapt real source capture and
covered publication, account its model/response construction, verify the
confined Worker and ordinary native Open, and advertise only its actual
metadata capability. Full H2/H3/H4 snapshot and row gates remain required.
