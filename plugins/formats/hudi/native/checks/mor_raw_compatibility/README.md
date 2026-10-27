# Ordinary Open raw-compatibility regressions (REGISTERED / UNRUN)

ordinary_open_hosted_tests.rs contains two actual generated-factory/Host Open
unit-test bodies registered as a child module of the existing DefaultWorker
host_query_tests/hudi_host_tests.rs. It reuses that module's real Source,
HostedPlugin, open/claim/release, raw/timeline/row-refusal helpers and current
create_with_capture_observer factory. It constructs no fake SDK source, Job,
CaptureRuntime, frozen input or HudiSession. The Root integration wires them into that harness with the correct module
context. They are registered source, with Rust execution and native acceptance
still UNRUN. Do not compile it as a native-crate
unit module: those actual Host helpers belong to the Worker harness.

The first body creates real v8/layout2 and v9/layout2 MOR inputs before Host
selection, preserves opaque original active payloads and checks successful Open,
metadata revision, no MOR candidate warning/Rows/catalog, actual metadata-only
Preview/Query refusal and no DiscoveryComplete/BeforeSelected callback. A
nonempty archive is intentionally irrelevant to this old raw path.

The second body checks missing version, unsupported version, missing layout and
unsupported layout: the old Properties-only behavior and original bytes survive,
without candidate discovery/Rows. These are compatibility cases, not supported
MOR snapshot profiles. An eligible v6/layout1/MOR attempt's error still must fail
that attempt; these tests never request a fallback after an error.

The native source_capture unit draft tests only the bounded three-declaration
choice using the real Properties decoder and existing test_alloc observer. It
adds no second parser/allocator, source grant, P/W or row authority. All new Rust,
Clippy, real hosted, Worker/ABI and paired native execution remains UNRUN.

The combined MOR implementation now registers both functions as the
`mor_raw_compatibility` child module in the actual
[Worker harness](../../../../../../crates/prisena-default-worker/src/host_query_tests/hudi_host_tests.rs).
The earlier unregistered packet is retained separately as source history.
Registration and format parsing are source checks; neither test has run.
