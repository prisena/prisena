# Full inventoried v6 COW member fixtures

These are complete byte-exact copies of all 23 Parquet members in the seven
inventoried official Hudi-rs v6 COW ZIPs at
cc5365b59a4fc84051718fbb40abe2dd444ce0ba. The empty table has no member;
gold comparison and __MACOSX files are excluded. The existing exact archive
inventory and Apache LICENSE/NOTICE are in ../gzip/. This record binds full
member hashes and byte lengths to that immutable inventory, not just id Pages.

The bounded verifier reuses the existing archive/central-directory/member caps,
requires exact23 coverage/unique names and a 32 MiB aggregate copy cap, and uses
one checksum-verified archive snapshot before member materialization. It has no
Parquet parser and constructs no rows. Reproduction is exact opaque copying:

```sh
python3 -B crates/prisena-parquet-admission/checks/hudi_v6/verify_fixtures.py --upstream-root /path/to/exact/hudi-rs
python3 -B crates/prisena-parquet-admission/checks/hudi_v6/verify_fixtures.py --upstream-root /path/to/exact/hudi-rs --write
```

The pending Rust test decodes every complete member through the explicit
hudi_v6_cow helper option and compares physical batches with the locked stock
reader using only these trusted original bytes and no Arrow metadata hints.
This does not select a semantic snapshot, resolve evolution/partitions, authorize
native C/P/W, or qualify native Preview/Query. No Rust execution is claimed by
this source-only packet.

`FOOTER_INVENTORY.json` records the original PAR1 footer lengths and exact KV
length diagnostic. Twenty original members need the separate Hudi512KiB footer/
single-value/aggregate binary profile; default256KiB/64KiB/256KiB is unchanged.
The largest value is opaque `org.apache.hudi.bloomfilter` text, not an admitted
bloom index. The diagnostic used an existing DuckDB CLI and adds no production
parser/dependency. Pending Rust tests exercise the one existing checked walker
and materializer under the named profile, never a second decoder.
