# ORC and Avro physical-scale measurement

Measured on 2026-08-24 with the production `prisena-orc` and
`prisena-avro` leaf modules composed by the `measure_physical_scale` example.
The writer was Apache Spark 3.5.3 arm64 image
`sha256:d0f5d63bfbbffdbec08debb4911554ba671a2fa7398374db8db314d80328f576`
with `paimon-spark-3.5-1.3.1.jar` SHA-256
`ae563a00a0746bd42c9c1fdabdb55e402f25f03efaf0b19a47a0a8b819deae4b`.
Generated trees are disposable external test inputs and are not repository or
release artifacts.

## Avro exact population candidates

The fixed layout uses one Spark range partition, ZSTD, a 64 KiB Paimon file
block size, and a 1 MiB target file size. Open retains OCF Header, writer
Schema, metadata, and Block framing. The 64-byte stored payload sample is a
separate explicit Live Introspect read and is not multiplied into the Open
arena.

| Population | Input rows | Files | Blocks | Retained bytes | Tree digest |
| ---: | ---: | ---: | ---: | ---: | --- |
| 1,000 | 2,360,300 | 11 | 1,000 | 349,438 | `6d777e220f2367b0f76ab0888ba9d67a29e34bb5039a57162fd42a9afb3bda44` |
| 10,000 | 23,242,650 | 101 | 10,000 | 3,491,950 | `cb7ea2eb2ae2494721a56cfa7349dd198ade315dc701b9181207783be75920fd` |
| 100,000 | 228,617,000 | 980 | 100,000 | 35,048,204 | `e8b017a382411b94397f049bca4f7435198543fd379559a90f86e0e1c9127fd7` |

All three Spark row-count and `sum(id)` oracles passed. The largest candidate
is below both the 64 MiB retained-family limit and the 2,048-member contained
remote closure limit. These measurements do not by themselves satisfy the
complete ADR-0066 local/remote, adversarial, exact-boundary, timing, and native
presentation matrix.

## ORC population semantics and candidate status

`orcPopulation` counts one File/Header owner, logical type nodes, Stripes,
Stream descriptors, Column Encodings, statistic records, and one declared
coverage record per Row Index or Bloom Stream. It does not count individual
Row Index postings or Bloom payload entries. Those payloads are read only by
explicit Stream Introspect. Correcting this boundary removed Open-time reads of
Index/Bloom payload streams.

The exact 1,000-record candidate uses five logical fields, ZSTD, one Spark
range partition, `write.batch-size=1000`, `orc.stripe.row.count=10000`, a
4 MiB file block size, and a 250 KiB target file size:

| Population | Input rows | Files | Stripes | Retained bytes | Tree digest |
| ---: | ---: | ---: | ---: | ---: | --- |
| 1,000 | 300,001 | 3 | 31 | 208,441 | `d3dc665f85c3746f4e3c9552db4f3732867f58d49273d9a867bbe7471232311b` |

The same reference writer does not expose file-count layout as a direct
contract: compressed-size thresholds can make adjacent target sizes jump over
an otherwise valid file-count residue. Exact 10,000 and 100,000 production
ORC layouts therefore remain unaccepted. The closest measured candidates are
not substitutes for those two gates, and ADR-0066 remains pending for ORC.

