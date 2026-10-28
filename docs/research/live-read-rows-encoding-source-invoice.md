# Shared closed Rows encoding — source request ledger, not runtime qualification

V2 leaves all six existing FundingError variants unchanged. Closed encoding profile/shape refusal uses existing ControlStorage; the funded adapter boundary maps it to unsupported. V1 is preserved and unadopted: its new variant would break the native six-way funding inventory.

Base `54bcfbec8e821e1c837459c14e1e0307c7e2063f`. This packet adds no account, runtime, task, source permission, decoder, physical plan, wire type, dependency, or capability. It depends on the separate fixed direct-sink receiver packet `b9bb39bc0ff9aada5475403eb50b3e1c9a03e05b5e46b1b2a19e51ae4e53bdca`. All new Rust/tests are **UNCOMPILED_UNRUN**. Requested-size observations are supplemental tests; the sum below is derived from locked source and still needs actual source/artifact/ABI/closed-Worker qualification.

## Domains and exact entry

`QueryEncodingScope::bind(originalP, actualArcTask, derivedWorkingBytes)` is allocation-free and binds only after a native ordinary/Local witness has authenticated the real Job/Task/source. It validates P's existing resource identity, records the exact Task Weak allocation and exact original P. This is a NEW scope-local identity check; old P's resource-only contract is unchanged. One `enter(sameP,sameTask)` attempts actual `QueryWorkingOwner::admit_with_driver(...,0)`, using the same real DataFusion pool/account. No producer/activity/driver/task is spawned; no account is reconstructed from a Buffer. Even a refused attempt consumes the token.

`flat_rows_frame_quote(&Schema,&RowsWindow)` borrows everything and returns source `scratch_bytes` plus existing SDK `working_control_bytes(0)`. Native callers use `quote.working_bytes()` for real W admission, then `encode_rows_frame_with_source_funding` reserves the whole scratch sum BEFORE invoking iterator.next. The fee stays on the caller's stack until the original direct encoder, retainer, temporary arrays/models/headers and iterator drop on return/error/unwind. The direct sink's separately paid final Vec does not carry source W/P. Input native buffers must already carry their real source owners. Iterator source errors retain the original AdapterFailure, without formatting; new source/model error temporaries die before this fee. Framework error DTOs retain their existing independent ownership.

The first closed encoder family is <=16 flat Boolean, Int32, Int64, Float64, Utf8 or Binary columns, <=100 window rows, whole source (empty breadcrumbs and annotations, no unavailable record), model-bounded names/notes/warnings. This is only the encoder profile; it grants no new native field type or source/row permission. Actual schema/field metadata key/value counts and UTF8 lengths are unrestricted except checked address arithmetic and charged by their real borrowed values. Actual offered arrays must downcast to the named Arrow concrete arrays and match the expected schema. No unsafe fallback or unbounded renderer is used.

Final writer contract is the actual fixed `LiveReadResultWriter` (or nonallocating test sink), not arbitrary writers with dynamic error payloads. It returns bounded ErrorKind Other/BrokenPipe/WriteZero, has no buffer growth, and is independently paid by its receiver. Native input construction, arbitrary iterator allocations, physical decoder/filter/transform, provider/Plan/guard/schema, and source stop/drain/final Required are separate existing invoices and responsibilities. Work done before entering the funded iterator needs its own prior lease; the wrapper cannot retroactively fund precollection.

## Selected source and finite counts

- `crates/prisena-plugin-sdk/src/document_support.rs::{prepare_rows_frame,encode_rows_frame_from_iter_to_writer}`: existing Rows retention/header model/byte allowance/shortfall semantics; no whole final IPC/frame Vec in this new call path.
- `crates/prisena-query/src/retention.rs::{RowRetainer,truncate_cells,truncate_column,largest_fitting_prefix,RetainedRows::trim_to,write_ipc_stream}`: original algorithms, unchanged by this packet.
- Arrow 59.3.0 registry `arrow-ipc/src/{writer.rs,convert.rs,compression.rs}`; `arrow-array/src/array/{byte_array,boolean_array,primitive_array}.rs`; `arrow-buffer/src/{buffer,mutable,builder}`; `arrow-schema/src/schema.rs`.
- flatbuffers 25.12.19 `src/builder.rs`; selected Rust 1.98.1 std Vec growth and ArcInner source. No buffer-pool feature. IPC default V5/alignment64/no compression, no dictionaries, no nested types. Compiled cfg is not proof of this cohort.

Let r be the actual requested limit (1..100), n actual columns, s=bit_length(r). At most r nonempty candidates occur: every non-final fitting candidate is kept in full, and the first byte-limited one closes the retainer. Empty offered batches return before allocating. Each candidate measures once and can binary-search at most s prefixes. trim_to pops at most r batches and can search at most s per popped batch. The final writer writes <=r batches. Therefore `batch_messages=r*(2*s+2)` (1600 at r=100) covers all batch IPC writes; `schema_messages=batch_messages+2` covers all fresh schema writers plus initial/final. This deliberately prices all final batch schemas too even though final writer emits its schema once. Slices have `r*(2*s+3)` calls: original boundary slices and both searches are covered. r/n are real source bounds, not measured peak/allocation allowance.

## Named request families

1. **Schema conversion for each fresh writer.** Borrowed UTF8 raw metadata/name bytes plus unshared FlatBuffer tables: global Schema(4 slots)+Message(5)+root/vector alignment <=256B; each flat Field(7)+primitive type(2)+name/empty children/vector offset <=256B plus name bytes; each KeyValue(2)+two strings/vector offset <=96B plus key/value bytes. Generic table upper `15+17*slots` counts full 8-byte values/alignment/vtable. Dedup cannot exceed the all-unshared bound. Schema/field metadata each has keys.collect `Vec<&String>`, stable-sort scratch <=a FULL metadata-count ref vector, and KeyValue-offset vector. Fields have their own offset vector. No metadata count is assumed to be one.
2. **FlatBuffer builder for each message.** Locked DefaultAllocator grows powers of two from Vec0/min8; all requested backing sum <=4*wireUpper. `finished_data().to_vec()` requests separate wireUpper. Private FieldLoc has only public u32/u16 fields; round each to maximum alignment (8B upper), with <=16 live slots (actual largest table has seven). Actual written_vtable_revpos Vec<u32> prices every table, including unshared ones; string_pool remains empty because converter calls create_string, not create_shared_string. No private getter/mirror/transmute/new dependency.
3. **RecordBatch IPC message.** Message+RecordBatch+nodes/buffers wire <=256+128*n. Per call: flattened_fields outer ref Vec AND each flat Field::fields exact single-reference vec![self] request (n*Layout<&Field>.size); empty dictionary output `Vec<EncodedData>::with_capacity(n)`; encoded buffers capacity<=3n; FieldNode Vec<=n; IPC Buffer Vec<=3n; each array.to_data creates its actual 1/2 Buffer Vec. EncodedBuffer's private Raw(Buffer)|Compressed(Vec) is bounded using both public payload Layouts plus a full word tag/padding, without a discriminant/niche assumption. No compression scratch/body copy, dictionary map or nested variadic family executes.
4. **Arrow bit/offset alignment during IPC.** Each field independently pays potential null-buffer realignment, Boolean bit slice, and UTF8/Binary offset rebase: two ceil(r/8) byte bit buffers rounded64, one (r+1)*4 offset buffer rounded64, three actual no-pool Bytes Arc controls. Impossible branches are conservative source envelopes of the same per-field stage, not credits borrowed from unrelated families.
5. **RecordBatch slice/clone and retention.** Every priced slice has its actual Vec<ArrayRef> plus each concrete scalar array Arc Layout. Retained RecordBatch and measured-byte Vec histories bound r items. Each nonempty offer has distinct truncate columns Vec, marks Vec, candidate clone and unchanged-result clone. Marks across candidates bound total r indices per string/binary column, including Vec minimum growth.
6. **Actual truncation construction.** Original GenericByteArray FromIterator starts GenericByteBuilder with exact lower row hint and1024 values bytes. Per Utf8 column total prefix values <=r*4096*FOUR UTF8 bytes, Binary <=r*4096 BYTES (never interpreted as text). All builder growth requests <=4*(prefix bytes+1024 per rebuilt array), including64-byte rounding; offsets/null initial backing and final three Bytes Arc controls plus actual StringArray/BinaryArray Arc are separate named terms. Every rebuilt GenericByteBuilder::finish separately pays its fresh ArrayDataBuilder.buffers Vec via two add_buffer pushes: r*vector(2, Layout<Buffer>) per Utf8/Binary column, independent of the IPC to_data vector. Per-array count<=r. For c rebuilt arrays with sum(m_i)<=r and c<=r, initial offset Vec requests are 4*sum(m_i+1), and each finish reset push into the now-empty Vec requests 4*i32=16B. Their sum<=4r+20c<=24r; the existing offset family r*round(4*(r+1),64)>=64r already covers both histories within that same family, so it is not charged a second time. The original 4096-character setting and byte-shortfall trimming are unchanged.
7. **Headers.** Original column model Vec plus two cloned header column Vecs, three name clones, datatype Display growth and two exact datatype clones; two schema-version Strings; two actual notes/warnings Vec/String clones. JSON uses actual key lengths,20 decimal digits per scalar, braces/array delimiters and at most6 encoded bytes per input string byte; each column's real three keys/type family/string syntax and notes separators are explicit. Two independently live serde_json Vec histories begin at128 and grow geometrically. Empty scope/annotations allocate no BTreeSet nodes; no fabricated annotation price covers a nonempty annotation.
8. **Typed failures.** Actual fixed writer ErrorKind display's longest source string is `broken pipe` (core::io::error1.98.1). Arrow's `From<io::Error>` allocates that bounded String; original retention adds a bounded `Could not encode an Arrow record batch: ` + `Io error: ` prefix, paid with String-growth upper. A contradictory total's temporary DocumentError has the actual static `rows window` subject allocation. Original source causes are not reformatted or credited as free. Returned framework AdapterFailure DTOs are not a deep Arrow/source payload and keep the existing framework owner.

`vector(k,T)` charges the SUM of insert-only Vec requested backings, with selected std minimum capacity8 for u8 /4 for small elements /1 for large and factor4 growth envelope. Every checked add/multiply is capped at isize::MAX. Layout composition rounds every actual public payload field to the maximum alignment; no assumed Rust field order.

## Written tests and remaining evidence

Five scope tests: zero-allocation bind and unchanged old resource identity; same-resource foreign Task/exact foreign P/repeat refusals; overflow/control rejection; real pool-capacity refusal; original P/W held through actual paid Vec/Arc last alias after token/context drops.

Six renderer tests: actual600-key schema AND field metadata quote zeroalloc; exact originalW q/q-1 and iterator-not-called refusal; original UTF8 four-byte character truncation/NULL/empty, legacy-byte equality and byte trim, measured requests as supplemental bound; Binary invalid-UTF8 byte truncation; preserved original source error, bounded writer error and true unwind release; bounded profile negative requests. All are UNCOMPILED_UNRUN. The positive request test is not an independent proof and does not qualify the shared Worker cohort. Actual Cargo SDK/unit/strict, both compiled Tokio profiles, integrated ordinary Preview/SQL/stop-drain/final Required/result last-use/native gates still remain.


## Shared parent extraction status

This ledger is imported as source evidence for the separate shared S2 companion
on fixed main ca2114 plus the frozen S0/S1 source tree. It qualifies no current
artifact by itself. Cargo.lock/root patches/manifests remain main's718 source-
bearing identities; source Root's774 cohort is not silently substituted. All new
Rust tests here remain UNCOMPILED_UNRUN. Production local profiles stay None,
no table rows/provider/source authority is imported, and original input aliases
retain their separate P/W. The fixed writer's final result permit is separate
from this original-W scratch invoice. Actual source/feature/Layout/artifact and
closed Worker/native regressions remain required before a consumer opt-in.

The selected parent path is RetainedRows::encode_to and canonical7393's private
write_ipc_stream. Rootbf9 calls that same private implementation
write_owned_ipc_stream because it adds a separate public free compatibility
wrapper. The two selected private function bodies are byte-identical after
normalizing only that function name (bound in the packet). This parent imports
neither that extra public wrapper nor a second IPC algorithm; the historical
ledger's writer-family label does not require it.


## Source-family corrections (2026-10-27, S2 v3)

Independent source audit identified two missing named families, not an observed whole-invoice budget overflow. The nine-field flat schema has outer collect requests (4+8+16)*8=224B plus nine exact 8B inner vec![self] requests=72B: 296B exceeds the old outer-only 288B price. The added inner-only term is exact 72B in that case; no other schema family supplies credit. Each real byte-array finish's two add_buffer pushes also starts its own Vec<Buffer> (std minimum capacity4), now charged separately per rebuilt Utf8/Binary array using the existing vector growth function. Counts, supported types, operational limits, scope/payment API, and source authority are unchanged. The offset-reset request is explicitly proved covered by the original offset family above; no duplicate offset charge is added.

Three new tests isolate the real nine-field flattening and two-push Buffer vector request histories, execute real repeated Utf8/Binary finishes, and check zero/finite/overflow and the offset-history inequality. They are UNCOMPILED_UNRUN source regressions. The previous iterator-lifetime repair remains intact. Actual execution and independent artifact/source qualification remain required.

## Follow-up 2026-10-28: scope and annotations (S6d)

Item 7's empty-scope rule no longer holds. The quote now admits a window's
scope and annotations within the model's caps, priced by the shared
`rows_annotation_funding` module that the nested invoice uses too. Its
families are listed in the
[nested guide](../../crates/prisena-plugin-sdk/NESTED_ROWS_FUNDING.md)'s
Scope/annotations row. The header rebuilds each kept target's request rather
than cloning it, so no spare map capacity is copied. An unavailable record
still refuses.
