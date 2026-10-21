> Source-policy update: [ADR-0186](0186-adopt-an-inventoried-checked-orc-reader.md)
> replaces the registry-only source choice with an inventoried checked
> snapshot. The original decision body below is preserved.

# ADR-0185: Use published ORC declarations behind bounded capture

- **Status:** Accepted on 2026-10-21 under the owner's instruction to finish
  the staged ORC/Avro reintroduction of [ADR-0184](0184-reintroduce-orc-and-avro-through-generic-plugins.md).
- **Date:** 2026-10-21

The metadata-only ORC plugin adopts published `orc-rust =0.9.0`, with default
features disabled, for its public ORC protobuf declarations. Its registry
checksum is fixed in the application lockfile; its published source records
upstream commit `d21a6e4d2f8b5f4465fa5c0cad046c7ec2284307`. The declarations use
Prost 0.13, which remains separate from the Host protocol's Prost 0.14.4.
DataFusion 55.1.0 and Arrow/Parquet 59.3.0 remain unchanged. The dependency is
native-only and never enters the engine-free Host or schema-export graph.

`prisena-orc` owns checked file extents, bounded metadata reads and codec
output, protobuf preflight, schema validation and retained evidence. Only
preflighted, bounded bytes reach the dependency's protobuf messages. The
production metadata path does not invoke the dependency's reader constructors,
schema converter or decompressor: the [P1 audit](../../spikes/orc-reintroduction/README.md)
found missing arithmetic, allocation and cancellation protections there.
This choice reuses the format declarations without reviving the old V1
integration or adopting an unbounded reader for user input.

The dependency's Rust writer may generate fixed test fixtures; this grants no
application Generate capability. Preview and Query require a separate checked
row-decoder implementation and its own dependency/source review. An ordinary
roundtrip and Arrow type compatibility are insufficient admission evidence.
Unsupported encryption, codecs and malformed structure receive explicit
outcomes; the plugin publishes no partial capture as a complete Session.
