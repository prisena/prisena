# Ordinary Open raw-compatibility regressions

`ordinary_open_hosted_tests.rs` contains two actual generated-factory/Host
Open checks registered as `mor_raw_compatibility` by the Hudi Worker test
entry. It reuses the real Source, HostedPlugin, open/claim/release,
raw/timeline/row-refusal helpers and current `create_with_capture_observer`
factory. Compile it through the Worker test target for the actual Host
harness. [Hudi Worker test entry](../../host_tests/mod.rs)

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

The original native source_capture unit draft tested the bounded three-declaration
choice using the real Properties decoder and existing test_alloc observer. It
added no second parser/allocator, source grant, P/W or row authority. Its
registration checkpoint recorded source and format checks. The current
migration records the executed Worker test cohort separately.
[B3f verification](../../../../../../docs/DIAGNOSABILITY_AND_PLUGIN_AUTONOMY_PLAN.md#b3f-hudi)
