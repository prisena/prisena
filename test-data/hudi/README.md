# Apache Hudi fixtures

The eight `*.zip.fixture` files in this directory are byte-for-byte archives of
the official `apache/hudi-rs` PR #698 fixture corpus at revision
`c3e4009136443057be564b717c41c99420ae821c`.

| Archive | Official fixture identity | SHA-256 |
| --- | --- | --- |
| `v6_nonpartitioned.zip.fixture` | V6 non-partitioned COW | `afba6847732ebe946cd95e6358bdfff14be4ff139f330a38d2ac4960f8ddcd79` |
| `v6_trips_8i1u.zip.fixture` | `V6Trips8I1U`, Avro update | `97ab55fe7cf23dd3640221a0e40258cf9dd846429ee06944ef3b9d8ad7d97a44` |
| `v6_trips_8i3d.zip.fixture` | `V6Trips8I3D`, Avro delete | `f0db33e7368f9a1ab07ae0cdd73dfd54ff7810fb9883418e5991969979148708` |
| `v6_nonpartitioned_rollback.zip.fixture` | `V6NonpartitionedRollback` | `1c8b1cc895c07bb8b0ec76c28ae101eac065e5ca19769558694d815c39bf5eb6` |
| `table_log_only.zip.fixture` | `MorLayoutLogOnly` | `736b27ca764d2a36878d56e24e67bd95ef7753ae9e45c589c5e5f8331f637097` |
| `table_log_compaction.zip.fixture` | `MorLayoutLogCompaction` | `ea335828a8249e0fb86adddcf30c707f241a288cb6d153ddb83faef4038d7f69` |
| `v8_nonpartitioned.zip.fixture` | `V8Nonpartitioned` | `f9f8d082fa41f0ad7b2b3e1a9e882320f123d79b863ad014d861368d033edcf6` |
| `v9_txns_nonpart_nometa.zip.fixture` | `V9TxnsNonpartNometa` | `d63f548ddef4d61099949ec217dbd115b3952cb774a200165a859cee5fdedf8a` |

Primary upstream sources are the [fixture catalog](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/test/src/lib.rs),
the [MOR reader-v2 harness](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/core/src/file_group/reader_v2/harness_tests.rs),
and the official [Avro update](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i1u.sql)
and [delete](https://github.com/apache/hudi-rs/blob/c3e4009136443057be564b717c41c99420ae821c/crates/test/data/quickstart_trips_table/mor/avro/v6_trips_8i3d.sql)
truth SQL.

Materialize directories that can be selected in the native Hudi picker:

```text
test-data/materialize-table-fixtures.sh hudi
```

Open tables such as `test-data/hudi/materialized/v6_nonpartitioned`. Tests read
the canonical archives and perform mutations only after copying them into a
temporary directory.
