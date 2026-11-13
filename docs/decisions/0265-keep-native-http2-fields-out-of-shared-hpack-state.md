> **Native dynamic-reference profile refined by [ADR-0281](0281-confine-native-hpack-to-static-indices-and-never-indexed-fields.md), 2026-11-07:** The selected private decoder now accepts only static indices and literal names, and rejects dynamic field/name references before payload access. The accepted original body remains verbatim below; ordinary compression and full source/native qualification remain separate.

# Keep native HTTP/2 fields out of shared HPACK state

**Status:** Accepted implementation direction, 2026-11-06, by the coordinator
under the owner's standing HDFS delegation. This chooses the private native
transport contract; it does not qualify a source, select another dependency,
enable a Some profile or record native acceptance. Earlier accepted bodies stay
unchanged.

HTTP/2 compression state belongs to an existing shared connection. Retaining a
native field in its dynamic table would keep that field's original current
obligation alive until eviction or connection teardown, even after the RPC and
all application values finish. Releasing the current at response completion
would return debt while an actual alias remains. Preserve ordinary Session
coexistence without storing native aliases in that persistent state.

For the explicitly selected private native path, both Host and Worker encoders
emit native fields as never-indexed literals. This is a legal HPACK representation
and creates no new stream, RPC, lane, connection, task or allowance. The ordinary
encoder and its compression behavior remain unchanged. Native decoder selection
comes from the actual connection and reserved stream before HPACK allocation,
following ADR-0262; it cannot use a last-pending current or a header value as the
payer selector.

The selected native decoder rejects incrementally indexed literal fields before
field construction or dynamic-table mutation. It may read static table entries
and demonstrably ordinary existing dynamic entries, but copies their fields into
separately paid native backing. It exports no native-owned alias into the shared
table. Literal name/value, Huffman scratch, private HTTP controls and all frame,
codec, queue, future and error owners still require the same original's exact
payment and physical retirement. This decision grants no connection-table,
framework, allocator or native-shell exemption. Unknown table origin refuses.

Both directions must implement and independently verify this contract in the
same selected source/artifact cohort. Gates include actual encoder bytes,
rejection before mutation and allocation, ordinary indexed-entry copies, two
concurrent originals on one connection, unaffected ordinary indexing, continuation
identity, cancellation and real alias/control destruction. Behavioral mutants
must compile and fail when indexing or early credit is reintroduced. The
ADR-0259 Open/control stream remains a separate ownership gate. Full source,
caller and paired native Reader acceptance is required before enabling a profile.
