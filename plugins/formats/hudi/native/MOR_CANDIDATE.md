# Read-only downstream MOR P/W seam

This native source stops at ordinary Open's C→covered Session source owner chain.
It is bound here to actual assembled leaf/SDK source HEAD
`0f3b6e8aa80b13d89c3f4c7dd20b95d28f34ae76` plus the uncommitted native delta.
This is a source borrowing map; all new native/Rust execution is UNRUN.
Private fields below are existing ordinary data, NOT a new authorization getter.
No P/W owner, reader scope, parsed schema, framing recipe or row token is returned.

| Need | Actual retained location | Limit / meaning |
| --- | --- | --- |
| Session/input identity | HudiSession.source_root/source_reference/source_revision and source:FrozenTableInput | Actual ordinary Open binding. The new revision begins hudi-mor-candidate-sha256; it is not a Snapshot revision. Retain the CoveredSession, not a naked input. |
| Candidate | HudiSession.mor.as_ref() | Some only after an eligible declared v6/layout1/MOR attempt and actual native mor::capture success; cow remains MetadataOnly. The Row/Query binder explicitly refuses Some in this source. |
| Actual base/log member | candidate.held[i].member, kind | Actual opaque TableMemberId from the SAME input.observe_member, all Required. Do not rebuild a source or reopen a display path. |
| True extent/witness | candidate.held[i].observed.length and full observed witness | Equals the complete namespace/held witness checked at capture. Declared append fileSizeInBytes is NOT this FD extent. Existing source.member_size(member) observes that same held member API; no getter is added. |
| Path/source inventory | candidate.physical[held.physical_ordinal] | Actual bounded relative path/kind/witness observations, including directories/metadata. Paths are display/association data, not fresh I/O references. |
| Group base | held.base_physical_ordinal | Validated partition/fileId/base-instant association to one captured BaseWrite origin. Physical vector order is discovery order, NOT log version order or row order. |
| Base declaration origin | candidate.origins[j].physical_ordinal / metadata_member / stat_source | Original captured completed JSON member and exact write-stat range. It is a BaseWrite origin, NOT necessarily the latest global schema locator. |
| Latest positive completed T | candidate.latest_completed plus session.timeline | Captured complete v6/layout1 active namespace. Current capture accepts only delta actions and explicitly refuses unresolved/control/history gaps. Retained pending markers of a positively completed instant are not an unfinished instant. |
| Captured metadata bytes | session.source.metadata_bytes(actual metadata_member) | Existing immutable Open-C-retained bytes. This getter performs no new data read and grants no new source/row authority. Preserve original C coverage and current Required/Job fences around use. |
| Latest user schema declaration | Reparse the actual latest completed timeline payload through existing commit::mor::decode under the caller's prior quote | schema_json preserves Absent/Null/Value and exact source token spans. It is NOT retained as a schema locator in candidate. Refuse absent/null/empty/unadmitted declaration as appropriate; do not use hoodie.table.create.schema as fallback. |
| Stored record key/partition/order/deletes | NOT PRESENT | Must come from complete checked W records and exact supported payload/config/schema. Never infer identities, physical schema or row counts from paths/stats/member count. |
| Log header/content/schema spans | NOT PRESENT | Open only observes/holds log members; it reads NO log body/header/framing bytes. There is no metadata framing recipe in this Session. |

For planning, first close the same actual current Task/P/QueryTableReads and
Required/profile/schema gates. The actual leaf now contains `log_framing::ranges::{storage_quote,capture}`
and `cow_schema::{inner_storage_quote,inspect_inner}` plus the source-neutral
Delete-v3/typed-selection extensions. Their presence does not wire a native P
reader, schema admission or W producer, and these new extensions are UNRUN.
A future Metadata-only callback can retain only original prefix/header/trailer
bytes, plain content ranges, original source spans and owned header bytes under
that API's own prior quote and input-wide limits. The separate profile-identity
native packet is NOT installed or called here.
No fake sparse Frame may be passed to existing mor_parquet_declarations::Log,
which requires actual complete original bytes/Frame coverage.

A new private native MOR read scope must derive membership from THIS retained
candidate. Existing COW HeldRange/read policy intentionally checks cow-selected
members and cannot be made to authorize MOR by passing a boolean/list override.
Use the existing SDK original-P read APIs on actual held IDs/current Job; do not
add an SDK/source/funding constructor or authorization getter. Sort log name
declarations by numeric version then literal token, not physical vector order.
Native capture held every potential matching log, including ones missing from
logFiles; the metadata list is never absence/complete-set evidence.

Under actual W, read complete held log bodies and re-run whole framing, positive
completion/profile, checked embedded Parquet, full writer/latest-user/physical
schema comparison, complete record identities/deletion gates and existing finite
selection before publishing a row or Preview prefix. Keep real W through all
schema/buffer/error aliases and preserve source stop/drain/final Required and
actual account-zero. A typed-empty Query does not acquire a new whole-table Data
policy. None of these remaining steps is completed or qualified by this source.
