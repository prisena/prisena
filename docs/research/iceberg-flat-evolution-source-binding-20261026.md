# Iceberg flat evolution — source binding, 2026-10-26

Source-only work; all new Rust remains UNCOMPILED/UNRUN. Five current scalar
outputs: Boolean, Int32, Int64, Float64, Utf8. No Arrow pool cohort. It grants
no ordinary Rows, source, decoder, broader cast/default or complete P6 authority.

The same official `ArrowReader::get_arrow_projection_mask` validates physical
field IDs/promotions and keeps all physical columns as a row carrier if every
requested ID is added/missing. `RecordBatchTransformer::generate_transform_operations`
selects its original `Add { value: None }` for absent optional fields, and its
original `Promote` for physical Int32/current Long. `transform_columns` invokes
`create_column`/`create_primitive_array_repeated`/`new_null_array` or `cast`.
Native adds no alternative value kernel. Logical names/type/nullable constraints
remain the selected schema's facts; physical names/type/ID stay descriptor-bound.

| Named request | Locked source | Prior W term |
| --- | --- | --- |
| All-NULL typed Array Arc | arrow-array59.3 make_array | actual public typed Array Layout + Arc control |
| ArrayData buffers Vec | arrow-data59.3 data.rs new_null | exact1 Buffer element,2 for Utf8; no child Data for this family |
| Scalar values | new_null -> from_len_zeroed | Boolean ceil(rows/8), Int32 rows*4, Int64/Float64 rows*8 |
| Utf8 offsets/empty values | same new_null branch | (rows+1)*4 and0 payload, each its own Bytes Arc |
| NULL validity | NullBuffer::new_null -> BooleanBuffer::new_unset | ceil(rows/8) zeroed + Bytes Arc |
| Promotion values | cast default safe -> PrimitiveArray::unary_opt -> BufferBuilder<i64> | round64(rows*8) + Bytes Arc |
| Promotion validity | same unary_opt -> BooleanBufferBuilder | round64(ceil(rows/8)) + Bytes Arc, even lossless/nonNULL |
| Promotion typed Array | cast_numeric_arrays | actual Int64Array Arc |

`from_len_zeroed` uses EXACT payload length/alignment64. MutableBuffer::new /
with_capacity instead rounds capacity to64; these are separate real routes.
Every into_buffer owns a fresh Arc<Bytes>, including empty payloads. The existing
transform_quote::buffer_control_bytes provides the same source NO-pool upper
for that private Bytes representation; no guessed private mirror/getter is added.
Primitive/UTF8 DataType clones are inline; ArrayData builder is stack; empty
child Vecs allocate nothing. Existing task schema/mask/cache/operation requests,
input column Vec clone, output column Vec, native receipts/error shells and
forwarding controls keep their own payments; their conservatism is not reused
to pay these new families. The real before_batch takes the actual row count;
position-filtered subsets would be bounded but evolution×deletes remains
explicitly unqualified until its predicate/parser/kernel composition is closed.

C/P reuse the same original raw selected JSON and official metadata schemas,
bootstrap/expected-schema invoices and registered result escrow. Fixtures write
old schema0 into the original Manifest Header, retain old real Parquet types/IDs,
and explicitly add schema1/current Snapshot selection in original JSON. They
never serialize normalized metadata to pretend old/new declarations existed.

Tests use real original SDK W q/q-1 and public Arrow kernel allocation-family
corroboration. Three ordinary Host functions use original planner/transformer,
actual Fn4 and current Job/account plus real physical2RG files, exact value/type
oracle and result bounds. Original id cycle=[i32MIN,i32MAX,NULL,-1,0],257rows per
file,2files gives COUNT514,SUM-206,COUNT(id)412,positive104; the region NULL/empty/
east/west cycle gives COUNT(region)384. New fields are all NULL. Retained rows
stay500; no quota or fixture is shrunk/increased to satisfy the test. Native
last-null-buffer observation occurs after inner actual finalRequired while Job
is live, and drops before terminal/account retirement. Bad schema/ID family
queries claim their real failed Run evidence and recover on the same Host.

Every numeric allocation observation, actual compiled ABI/features/backtrace/
backend, first cause, aliases, Source close/drain, ordinary/full/native gate is
still pending. Host32MiB P/64MiB W are finite mechanism subdivisions, not source
prices or production bounds. Partitions, literal defaults, broader promotions,
evolution×deletes and final Rows activation remain required migration work.
