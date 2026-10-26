# DuckDB metadata fixture

`duckdb-metadata-small.duckdb` is a closed, checkpointed local input for the
generic plugin's in-process Host/Worker tests. Tests copy its bytes into a
disposable directory before accepting a real standalone-file source. They do
not open the tracked file for writing. It is separate from the canonical
Parquet fixture and is not a Browser Mock recording.

- Size: 1,847,296 bytes.
- SHA-256: `fa436acea69ca0a03b0e7ad535c2b08d7310da719ec9086d511a8b7a03209980`.
- Exact published binding: `libduckdb-sys =1.20000.0`, defaults disabled,
  `bundled,capi-v1`; actual native label `v2.0.0-dev88614`, source ID
  `d54cbbe3df` (the artifact-label anomaly is documented in the native guide).
- The private writer runs only under `#[cfg(test)]` in the
  [plugin test module](../plugins/formats/duckdb/native/src/tests.rs).
  `HOSTED_METADATA_DDL` owns the complete fixed creation statements.

The logical contents are two schemas and four relation declarations:

| Schema | Relation | Contents |
| --- | --- | --- |
| `main` | `parent` | Three rows; BIGINT `a,b`, VARCHAR `label` with a default; composite primary key `(a,b)` |
| `main` | `子"δ` | Three rows; BIGINT `id,a,b`, VARCHAR `note` with a default; UNIQUE `id`, grouped FK `(a,b)` to `main.parent(a,b)`, CHECK `id > 0` |
| `模式"catalog` | `data` | Three rows; BIGINT `id`, DOUBLE `value`, including a negative value and NULL |
| `main` | `parent_view` | Stored view over `main.parent`; the metadata reader never binds it |

The three rows are fixture inputs, not a measured count reported by Open.
Inspection row counts remain unknown. The native engine refuses cross-schema
foreign keys, so the fixture's FK deliberately stays within `main`.

Reproduce the logical fixture at a fresh disposable absolute path, using the
repository's locked toolchain and native-build environment:

```bash
fixture_dir="$(mktemp -d /tmp/prisena-duckdb-fixture.XXXXXX)"
PRISENA_DUCKDB_FIXTURE_OUTPUT="$fixture_dir/duckdb-metadata-small.duckdb" \
  cargo test -p prisena-plugin-duckdb --locked --offline \
  tests::record_hosted_metadata_fixture -- \
  --ignored --exact --nocapture --test-threads=1
shasum -a 256 "$fixture_dir/duckdb-metadata-small.duckdb"
```

The writer refuses an existing output, runs CHECKPOINT, closes its connection
and database, and checks actual ENOENT for all three required WAL siblings.
The artifact hash above pins the checked-in input; regeneration is logically
reproducible, not byte-identical. Two actual runs had equal sizes and differed
only in 48 bytes across the duplicated main headers. The pinned native source
uses random database identifiers and serializes them in those headers;
checksums change with them. See
[GenerateDBIdentifier and MainHeader::Write](https://github.com/duckdb/duckdb/blob/d54cbbe3df17e8e5ce68312f483b4155836112aa/src/storage/single_file_block_manager.cpp#L95).
No header bytes are patched to force a hash. Updating the fixture requires
intentional regeneration, logical inspection and a new recorded artifact hash.
