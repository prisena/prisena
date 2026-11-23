# S3 Parquet Query throughput on 2026-11-23

The Host Range Channel reached **174.9%** of the archived Worker-direct median
throughput on the fixed S3 oracle. The owner accepted a threshold of 90%.
S3 stays on the Host path in the remote development selection. Current Workers
read from a per-Job Range Channel under their network-free sandbox profile.
[Qualification issue](https://github.com/prisena/prisena/issues/1237) ·
[ADR-0298](../decisions/0298-read-remote-sources-through-a-host-storage-access-layer.md) ·
[Native parity and process check](../LOCAL_ACCEPTANCE.md#native-s3-parquet-through-host-range-reads)

## Source and measurement

Both paired debug bundles ran on the same Apple M2 Max with 96 GiB, macOS
27.0.1 (26A434) arm64, Rust 1.98.1 and Bun 1.4.2. Each used its own locked
graph with dev debuginfo and incremental compilation disabled. The Host
bundle used `build-configs/loopback-development.json` at
`ebe72b4e244541700c7c7b9896d653b7ef9452fb`. The archive bundle used
`build-configs/parquet-development.json` at
`71f2d41a173ad21a4ddeb5007a9e8af71e400bbb`.

| Native UI bundle | Host SHA-256 | Worker SHA-256 |
| --- | --- | --- |
| Host range | `0eead83d574420e151160704758d813dcc54113a0daf8d1888e2e29dd0577e8a` | `0c66a2cb8f1a213a2c2fb87c6009e8dca7474ab9c88b2c3e27ed5c1cc87bcc39` |
| Archive direct | `2b40d0c0487dbb9286ae3bd710f06a8599a5b4811d6a4eaaa76e5e9271aaa081` | `04c907cc613ff50f9455595f8c0996eb9b9f65b282ae4ef70c7548a594264191` |

One immutable fixture served `s3://owner/oracle/prisena-demo.parquet` on a
loopback HTTP endpoint with anonymous path-style access. Its 346,300 bytes
had SHA-256 `78c2011293a76f214462d5b1e8d91b0dbcf8af772ce19921f5d8aadcf5c21588`.
Both bundles opened it through Computer Use. The archive ran the full
aggregate in its Workbench before the Mac locked. The timed comparison used
temporary command-line Workbench runners with the bundles' confined Workers.
[Fixed fixture](../../spikes/storage-browser-s3-fixture/README.md#fixed-parquet-read-oracle)

The archive runner used its saved anonymous Connection, Mount and ordinary
Worker credential handshake. The current runner admitted the same file with
an anonymous resolver scoped to one fixture Binding. It selected the same
opened-source preparation and range fence as the native path. Only fixture
admission was added to the temporary Host source snapshot. The Workbench
runners had SHA-256
`c5a353adccce6a6909dcd78e864685aa603cc232b3432ea3adda5541d0d26f56` (Host) and
`77ec03a2413ccc46848fb4d49c5acf68507009734231dfa2a90cfb5fc60045cc` (archive).
The packaged Workers were verified against their bundle digests before launch.

Each route kept one opened File Session and one Worker. Both ran five warm-up
Queries with runtime metrics set to `collect`, then 21 measured Queries in
seven-query blocks. The order was Host, archive, archive, Host, Host, archive.
Each sample timed native Query submission through the Host's successful Job
snapshot. The runner then checked the Arrow IPC continuation marker and the
expected aggregate bytes in the body, and released that Job's result.
P95 uses the nearest rank. Throughput divides the fixed object size in MiB
by median seconds. The request totals come from the fixture's measured
intervals. Byte totals count GET response bodies.

## Query and parity

The aggregate reads all 15 physical column leaves. The nested expressions
consume both Payment fields, both Pickup Location fields and the list values.

```sql
SELECT concat_ws('|',
    CAST(count(*) AS VARCHAR),
    CAST(sum(vendor_id) AS VARCHAR),
    CAST(min(pickup_at) AS VARCHAR),
    CAST(max(dropoff_at) AS VARCHAR),
    CAST(sum(passenger_count) AS VARCHAR),
    CAST(sum(CAST(round(trip_distance * 100.0) AS BIGINT)) AS VARCHAR),
    CAST(sum(CAST(round(fare_amount * 100.0) AS BIGINT)) AS VARCHAR),
    CAST(sum(fare_decimal) AS VARCHAR),
    CAST(sum(length(payment['type'])) AS VARCHAR),
    CAST(sum(payment['tip_amount']) AS VARCHAR),
    CAST(sum(pickup_location['zone_id']) AS VARCHAR),
    CAST(sum(length(pickup_location['borough'])) AS VARCHAR),
    CAST(sum(length(array_to_string(route_segments, '|'))) AS VARCHAR),
    CAST(sum(trip_id) AS VARCHAR),
    CAST(sum(CASE WHEN is_airport THEN 1 ELSE 0 END) AS VARCHAR),
    CAST(sum(length(note)) AS VARCHAR)
) AS checksum
FROM data
```

All 42 timed Query bodies contained the expected aggregate bytes.

```text
6000|12000|2025-01-01T00:00:00Z|2025-01-05T04:29:00Z|17054|27174000|61964711|599591.88|33001|80053.41|791463|49209|99241|60017997000|546|70968
```

## Results

| Reading route | Median ms | P95 ms | Max ms | Median MiB/s | HEAD 200 | GET 206 | GET body bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Host range | 91.734 | 103.057 | 133.103 | 3.600 | 42 | 252 | 4,267,956 |
| Archived Worker direct | 160.483 | 173.571 | 178.734 | 2.058 | 21 | 3,780 | 4,267,956 |

Each Host GET carried `Range` and `If-Match`. For this aggregate, it issued
12 GETs per Run and the archive issued 180. Both transferred 203,236 body
bytes per Run. The Parquet reader in the current Worker coalesced adjacent
reads within each Row Group. The Host served those conditional requests and
performed its two source witness checks.

| Route in measured order | Samples in ms |
| --- | --- |
| Host | 96.594, 100.166, 96.259, 103.057, 96.925, 88.352, 91.734 |
| Archive | 164.609, 167.422, 161.143, 178.734, 173.571, 152.239, 149.653 |
| Archive | 156.338, 164.296, 164.303, 172.746, 145.063, 142.947, 146.852 |
| Host | 92.630, 133.103, 88.328, 86.510, 86.284, 86.312, 86.211 |
| Host | 86.988, 97.786, 102.117, 94.665, 91.216, 90.077, 85.820 |
| Archive | 157.938, 151.801, 152.459, 155.526, 160.483, 165.530, 167.226 |
