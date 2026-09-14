# Format contract schema spike

This excluded Cargo project answers one question for the future native startup
admission work in issue #249: can one Rust `JsonSchema` source deterministically
produce a JSON Schema, its SHA-256 identity, and the matching TypeScript types
without adding an RC code-generation dependency to the application workspace?

The sample deliberately covers only the startup envelope's contract identity
and per-function admission decisions. It is evidence for a generation route,
not the application protocol or a compatibility promise.

Only real function IDs appear in that startup list, with `available` or
`notSelected`. The frontend may project `notProvided` for a requested operation
that has no function ID; it does not synthesize a startup function record.

## Reproduce

From the repository root:

```sh
cargo run --offline --locked \
  --manifest-path spikes/format-contract-schema/Cargo.toml -- verify

cargo run --offline --locked \
  --manifest-path spikes/format-contract-schema/Cargo.toml -- generate

bun x tsc -p spikes/format-contract-schema/tsconfig.json
```

`generate` rewrites the three checked artifacts under `generated/`. `verify`
regenerates them in memory, compares them byte for byte with the checked copies,
and proves that either a Rust field change or a Rust enum change changes all
three derived artifacts.

The schema file uses the spike's explicit canonical form: object keys are
sorted recursively by UTF-8 string order, array order is retained, JSON is
compact, and the file ends with one LF. The digest covers the compact JSON bytes
before that terminal LF.

## Supported schema subset

The spike generates TypeScript only for named objects, references, arrays,
strings, booleans, and string enums. It rejects every JSON Schema `integer` or
`number`: mapping an arbitrary Rust numeric type to JavaScript `number` would
discard width and possibly exact-integer semantics. A later numeric field needs
an explicit lossless wire representation and its own compatibility decision.
