# ADR-0093: Use a bundled native ORC Generator writer

> [!WARNING]
> **Writer selection superseded by
> [ADR-0147](0147-retire-non-rust-orc-and-hudi-generation.md).**
> ORC generation is removed from the supported application. The C++ helper,
> its preparation and the dated gates below are historical; ORC inspection
> and Query remain supported by the Rust reader.

> [!WARNING]
> **Helper ownership superseded by
> [ADR-0146](0146-own-generation-publication-and-helpers-in-the-worker.md).**
> The ORC writer remains one exact bundled one-shot native helper, but the
> Format Worker verifies, launches, cancels, drains and reaps it directly.
> Tauri supplies only the admitted resource location and owns no helper client
> or port. Protocol, physical controls and dated test evidence remain.

- **Status:** Helper ownership superseded by ADR-0146 on 2026-09-16.
  Historical status: implemented 2026-09-05; automated, independent
  physical-output, copied debug-bundle resource and focused native ORC
  generation/Open/Query gates pass
- **Supersedes:** ADR-0091's Java ORC writer selection only
- **Relates to:** ADR-0089, ADR-0091, ADR-0092; [Rust ORC gaps #228](https://github.com/prisena/prisena/issues/228), [Hudi Java removal #229](https://github.com/prisena/prisena/issues/229)
- **Worker migration:** ADR-0138 preserves the helper protocol, provenance and
  drain requirements while selecting this resource only with `orc:generate`.

## Context

The owner requested recording the remaining native Rust writer gaps and
replacing the ORC Java dependency. Published `orc-rust` 0.9.0 still lacks the
Decimal, statistics, Row Index and Bloom writers needed by the current
Generator. It also moves to Arrow 59, outside the accepted inspection cohort.
Apache ORC's C++ writer provides the required types and physical controls.
[The source investigation](../research/java-free-generator-writers.md) records
these findings and the separate unresolved Hudi work.

## Decision

Use Apache ORC 2.3.1 through one private bundled native executable, owned by
`tools/orc-generator`. Its C/C++ source/dependency archives are checksum-locked;
the JSON header implementation is nlohmann/json 3.12.0. The build disables Java,
HDFS, upstream tests and tools, supplies verified local dependency sources to
CMake, and statically links the selected third-party libraries. Only macOS
libc++ and libSystem are admitted dynamic dependencies. The existing Rust
ORC reader pin, Arrow 58.4 and DataFusion 54.1.0 are unchanged.

`prisena-generator` owns a separate `OrcRuntime` and retains `JavaRuntime` for
Hudi. ORC admission checks only the native helper, so an ORC-only generation
works with no Java runtime configured. Tauri locates the fixed application
resource; only an unbundled debug executable may use its fixed build-resource
path. Neither adapter searches PATH for an executable.

The two adapters reuse the bounded child-process implementation: exact private
protocol 2, an owned temporary directory, cleared environment, bounded retained
diagnostics, writer-acknowledged progress, and kill/reap plus stream drain before
cleanup. ORC supplies native date and exact `decimal(15,2)` values and preserves
the current codecs, Stripe/buffer targets, Row Index, selected Bloom/FPP and
statistics. The helper additionally uses exclusive no-follow output creation.
The retained Rust staging/publication authority stays the lifecycle owner.

Native dev/build prepares separate ORC and Hudi resources; standalone bundling
verifies both complete inventories. Ordinary Rust checks continue to permit
empty resource directories and do not prepare external tools. The prepared
ORC resource has its own binary/source/notice manifest. Build inputs remain
outside the packaged resource inventory.

## Verification and consequences

The replacement must pass independent Apache ORC Java readback of exact typed
rows and physical controls, the normal default/advanced Open/Query matrix, an
eight-table ORC matrix with no Java runtime configured, and real ORC plus Hudi
cancellation/drain. Resource tamper/placeholder checks, frontend/native build
gates and the actual copied bundle resources remain part of acceptance.
Current results belong in [DATA_GENERATOR.md](../DATA_GENERATOR.md).

This removes Java from ORC generation. Hudi still uses the bundled JVM, and the
application therefore still carries that resource. Native builds add CMake
3.25+ to the existing Python/Xcode prerequisites. A future full Rust ORC writer
remains tracked separately. This decision creates no write interface for an
opened Session or SQL, and does not establish signing/notarization or release
acceptance for the local macOS prototype.
