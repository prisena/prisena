# Exact official GZIP Page test copies

These 23 GZIP streams are the `id` Column Page payloads of all 23 Parquet members
in the seven inventoried Apache Hudi-rs v6 COW ZIPs at
cc5365b59a4fc84051718fbb40abe2dd444ce0ba.
There are 23 table members and no data member in v6_empty. Gold comparison files
and __MACOSX records are excluded. Original ZIP/member hashes, exact Page-body
file offsets, source Page kind, and compressed/decoded hashes are in
FIXTURE_PROVENANCE.json. Apache LICENSE and NOTICE are copied from that source.
The decoded copies retain the complete Parquet Page payload, including levels;
they do not represent trusted row results or admit full-file schemas.

The initial offsets came from locked published Parquet 59.3 metadata plus the
existing bounded Page-header decoder over checksum-verified immutable fixtures.
The tracked Python script reconstructs those exact copies directly from bound
ZIP/member/offsets. It caps the provenance at 64 KiB, archives at 16 MiB,
member output at 8 MiB, compressed/decoded Page copies at 2 MiB each and total
fixture copies at 32 MiB. Every file read has its prior byte cap (plus one
sentinel byte). Before ZipFile materializes entries, bounded EOCD and central-
directory checks exclude Zip64/multidisk and cap the inventory at 4096 entries.
Each checksum-verified archive snapshot supplies both inventory and member reads;
there is no reopen after hashing. Member size admission precedes bounded member
reading, and recorded decoded lengths have their own absolute cap before zlib.
The script requires seven unique archive/table identities, known archive
references and exact per-archive member counts before reading copies. Both local
and upstream modes require all 23 records to be processed and exactly 46 distinct
copies to be verified before success. Upstream mode additionally verifies all
seven complete member-name sets. It never invokes a table reader or extracts
arbitrary ZIP paths.

```sh
python3 -B crates/prisena-parquet-admission/checks/gzip/test_verify_fixtures.py
python3 -B crates/prisena-parquet-admission/checks/gzip/verify_fixtures.py --upstream-root /path/to/exact/hudi-rs
# Reproduce the tracked copies, only from those verified original sources:
python3 crates/prisena-parquet-admission/checks/gzip/verify_fixtures.py --upstream-root /path/to/exact/hudi-rs --write
```

All 23 inventoried v6 COW files also require FLOAT/DOUBLE, fixed5 DECIMAL(10,5), DATE,
TIMESTAMP_MICROS, legacy two-level List<Struct> and Map<String,Struct>. Thus codec
compatibility alone does not qualify an official table for the helper or native
rows. Those remaining physical/schema stages stay explicit. Tests do not project
around full-footer admission. The helper's original APIs still refuse GZIP;
only PhysicalOptions::gzip_pages() in the additive constructors enables it.

Native raw Open has separate v8/v9 fixtures; these GZIP/type results are only the
v6 COW row prerequisite and do not expand that evidence boundary.
