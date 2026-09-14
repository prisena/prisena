# Format plugin startup contract schema evaluation

Date: 2026-09-14

Issue: [#248](https://github.com/prisena/prisena/issues/248), with the native
startup consumer deferred to [#249](https://github.com/prisena/prisena/issues/249)

## Verdict

Use one Rust `JsonSchema` definition as the source for the small startup
admission envelope in #249. Deterministically derive three artifacts from it:

1. a canonical JSON Schema;
2. a SHA-256 digest over those exact canonical schema bytes; and
3. TypeScript declarations generated from that schema.

The excluded [format-contract-schema spike](../../spikes/format-contract-schema/README.md)
proves this route for the small structural envelope containing Format Plugin Contract
Identity and per-function `available` / `notSelected` decisions. Two separate
processes produce byte-identical artifacts, and
changing either a Rust field or a Rust enum changes the schema, digest, and
TypeScript together.

This schema digest is one named input to ADR-0133's broader Format Plugin
Contract Identity. It is not the complete contract digest. The complete digest
must still cover the versioned manifest, semantic revisions, common control and
accounting behavior, platform/architecture, and contract SDK inputs described
in [the native interface](../FORMAT_PLUGIN_NATIVE_INTERFACE.md#exact-compatibility-and-artifact-identity).

## Evaluated boundary

The sample Rust model has four small declarations:

```rust
struct StartupAdmissionEnvelope {
    contract: ContractIdentity,
    functions: Vec<FunctionDecision>,
}

struct ContractIdentity {
    contract_version: String,
    contract_digest_sha256: String,
}

struct FunctionDecision {
    function_id: String,
    decision: FunctionDecisionKind,
}

enum FunctionDecisionKind {
    Available,
    NotSelected,
}
```

The startup snapshot contains records only for real function IDs. Its decision
is therefore either `available` or `notSelected`. `notProvided` belongs to the
frontend's projection of a requested operation for which the format has no
function ID; it is not encoded as a synthetic startup function record.

The spike does not generate Prisena's format-native DTOs, private worker
requests, TSX props, or the existing `src/types.ts`. Those contracts stay under
their format owners. It also does not define the final #249 envelope fields,
framing, compatibility manifest, or startup authority.

The generated schema deliberately has no `maxLength`, `maxItems`, digest
pattern, or exhaustive Function-ID enum. It proves deterministic derivation and
drift detection, not input-size admission. #249 must bound the enclosing frame
before JSON allocation/decoding and validate the exact digest and known
Function IDs before constructing a registry.

## Derivation

`schemars 0.8.22` serializes the Rust `JsonSchema` as Draft 7 JSON Schema. The
spike then applies one explicit Prisena canonical form:

- recursively sort object keys by UTF-8 string order;
- retain array order;
- serialize compact JSON;
- write one terminal LF to the checked schema file; and
- compute SHA-256 over the compact JSON bytes before that LF.

The TypeScript generator consumes the canonical schema value rather than
walking a second Rust reflection model. Its deliberately small supported set is
named object definitions, references, arrays, strings, booleans, and string
enums. Every `integer` or `number` schema fails generation because TypeScript
`number` cannot preserve arbitrary Rust integer width or exact-integer
semantics. A numeric field needs an explicit lossless wire representation and a
separate compatibility decision. Any other unsupported schema shape also fails
generation, so the checked TypeScript cannot silently guess at a construct the
spike does not understand.

The current generated files are:

| Artifact | Bytes | Result |
| --- | ---: | --- |
| `startup-admission.schema.json` | 827 | Draft 7 schema in the defined canonical form |
| `startup-admission.schema.sha256` | 65 | `6f76410d49b06188743364795f2c62bb981eb0eb82f5dc3328b13e0c19853f14` plus LF |
| `startup-admission.d.ts` | 493 | Four generated TypeScript declarations |

The `contractDigestSha256` field in the sample carries the already computed
complete Contract Identity. The separate checked schema digest identifies this
envelope schema and can be included as one entry in the complete contract
manifest. Keeping those roles distinct avoids claiming that structural schema
equality proves cancellation, accounting, publication, or source-authority
semantics.

## Change sensitivity

The verification binary derives two alternate Rust schemas while preserving
the baseline public schema names:

| Rust change | Schema SHA-256 | JSON Schema changed | Digest changed | TypeScript changed |
| --- | --- | --- | --- | --- |
| Baseline | `6f76410d49b06188743364795f2c62bb981eb0eb82f5dc3328b13e0c19853f14` | — | — | — |
| Add required `launchNonce: String` | `f75c16b1465a436687596bc38b0190bd47effd78fdfe893ab10a57e783501b64` | yes | yes | yes |
| Add `incompatible` decision variant | `99003011328997dcf9c302784277f21c3b756086263f12efb1f2910bef64b8a1` | yes | yes | yes |

`incompatible` is a deliberately hypothetical mutation probe, not an admitted
startup decision. A real incompatibility rejects package admission before the
frontend receives a per-function snapshot.

This catches shape drift at generation time. #249 must additionally validate
the generated TypeScript with the repository's TypeScript compiler and compare
the host, selected worker, and packaged frontend identities before admitting
any functions.

## Dependency evaluation

| Route | Evaluation | Decision for #249 |
| --- | --- | --- |
| `schemars 0.8.22` + canonical JSON + narrow schema-to-TS generator | It produces schema and TypeScript from one structural source, and the digest covers the exact schema bytes. `schemars`, `serde`, `serde_json`, `sha2`, and `hex` were already present in the root lock. | Adopt for the small startup contract, with an outer wire bound, exact value validation, a fail-closed supported-schema subset, checked generated files, and drift gates. Treat the spike implementation as evidence to refine, not a public generator API. |
| `tauri-specta 2.0.0-rc.24/25` | The reviewed candidates are release candidates, are absent from the application and spike locks, and center the shell command/type surface. The startup envelope is also shared by the native host and worker rather than owned by Tauri commands. A second schema/digest route would still be required for ADR-0133's exact contract identity. | Reject for #249. Re-evaluate only after a stable release and a separate need to generate broad Tauri command bindings. Do not add an RC dependency for this envelope. |
| `ts-rs` | It can derive TypeScript directly from Rust, but it does not make JSON Schema the artifact from which TypeScript and the schema digest are both derived. Combining `ts-rs` and `schemars` would create two generators with different attributes and compatibility behavior. It is absent from the current locks. | Defer. Reconsider if Prisena later adopts broad Rust-to-TypeScript DTO generation and adds explicit cross-generator equivalence gates. |
| Hand-maintained TypeScript plus a hand-maintained digest input | It can match initially but provides no construction that keeps Rust fields, enum variants, schema identity, and TypeScript synchronized. | Reject for the startup public contract. |

The small in-repository translator is proportionate only while the envelope
stays within its explicit subset. If #249 needs unions, tagged variants,
maps, numeric-width refinements, recursive definitions, or schema composition,
stop and select a stable schema-to-TypeScript generator instead of extending
the translator informally.

## Reproduction and observed gates

From the repository root:

```sh
cargo run --offline --locked \
  --manifest-path spikes/format-contract-schema/Cargo.toml -- verify

cargo test --offline --locked \
  --manifest-path spikes/format-contract-schema/Cargo.toml

cargo clippy --offline --locked \
  --manifest-path spikes/format-contract-schema/Cargo.toml \
  --all-targets -- -D warnings

cargo fmt --manifest-path spikes/format-contract-schema/Cargo.toml -- --check

bun x tsc -p spikes/format-contract-schema/tsconfig.json
```

Observed on 2026-09-14:

- 7 tests passed, including checked-artifact drift and numeric-schema rejection;
- Clippy passed with warnings denied;
- rustfmt check passed;
- `verify` reported byte-identical repeated generation, both change-sensitivity
  checks, and equality with all three checked artifacts;
- a separate two-process run generated the three files into two temporary
  directories and `cmp` found every file byte-identical; and
- the generated declaration passed the repository-pinned TypeScript compiler
  with strict checking; and
- the spike owns its `Cargo.lock` and ignored `target/`; all 27 third-party
  package source/version/checksum identities in that lock match the root lock,
  while the root `Cargo.lock` remained unchanged.

The experiment ran fully offline. It provides no startup loader, worker
handshake, artifact verification, native operation authority, packaging,
signing, notarization, or release acceptance.
