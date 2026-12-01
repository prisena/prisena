# Delta Host-path tests

The generated `plugin-delta` entry compiles these tests into the default
Worker's test target. They assemble the compiled Delta adapter and exercise
its operations through the same Host harness. New cases belong here and
operation fixtures belong in the conformance driver. [Conformance driver](conformance.rs)

## Test IDs and feature gates

The IDs below use the original `host_query_tests::delta_documents::` prefix.
For the moved tests, replace that prefix with
`plugin_host_tests::plugin_delta::`. The old root-level tests also gain the
`document::` segment. The other module paths and function names are
preserved, including `normal_rows_tests::metadata_table_tests`.

The table shows the extra gates after `plugin-delta`. Each test retains its
original `#[ignore]` annotation where listed.

| Module | Extra gate | Fixture and assertion |
| --- | --- | --- |
| `document` | — | Complete local JSON recipes, bounded retained evidence and classified Open failures. The checkpoint cancellation uses an SDK adapter observer. |
| `actions_tests` | — | Original captured actions and declared CDF inventory with retained, source-free routing. |
| `actions_tests::cdf_pilot` | — | Exact CDF and Actions page bytes, ordinary refusals, four concurrent callbacks, gRPC cancellation and encoded alias lifetime. |
| `checkpoint_tests` | — | Classic, multipart, V2 JSON/Parquet sidecars, captured bytes, replay, source authority and limits. |
| `large_version_tests` | Bun, ignored | Actual JavaScript JSON round trip to the Worker. |
| `row_source_tests` | — | Strict source probe through the actual SDK adapter with generated JSON and V2 sources. |
| `footer_host_tests` | `query` and macOS | Ordinary live reads and SDK callbacks for held physical Parquet footers. |
| `normal_rows_tests` and `metadata_table_tests` | `query` and macOS | Real writer fixtures in fresh child test processes. The exact child test name follows `module_path!()`, and the parent requires one passing child test. |

## Delta CDF pilot fixture

Export the 101 captured declarations into a new directory below the system
temporary directory. The export records the four source members in its
SHA-256 manifest.

```sh
fixture_parent="$(mktemp -d)"
PRISENA_DELTA_CDF_EXPORT_ROOT="$fixture_parent/cdf" \
  cargo test --locked -p prisena-default-worker --lib --no-default-features \
    --features plugin-parquet,plugin-delta,query,generate,developer-detail,query-test-controls,worker-memory-ceiling,test-support \
    export_delta_cdf_for_native_pilot -- --ignored --nocapture
```

Open `$fixture_parent/cdf` in the named development build.
[Native workflow](../../../../../docs/LOCAL_ACCEPTANCE.md#delta-cdf-memory-pilot)

## Delta Actions pilot fixture

Use the same locked command and feature selection with
`PRISENA_DELTA_ACTIONS_EXPORT_ROOT="$fixture_parent/actions"` and
`export_delta_actions_for_native_pilot`. The export includes 109 captured
actions across Versions 0 and 1. Version 1 action 4 spans two original byte
windows. The export manifest records the fixture member hashes.
[Native Actions workflow](../../../../../docs/LOCAL_ACCEPTANCE.md#delta-retained-actions-memory-trial)

## Delta Preview pilot fixture

Run `delta_preview_pilot_preserves_frames_local_slot_and_result_aliases`
with the same locked feature selection. On the strict source, give
`PRISENA_DELTA_PREVIEW_FRAME_EVIDENCE` a new empty directory. The test
writes the five frames and the ordered refusals there. Reuse that directory
on the candidate to compare the original bytes.
`PRISENA_DELTA_PREVIEW_ACCOUNT_EVIDENCE` saves the per-Job peak reservations.
Set `PRISENA_DELTA_CDF_FIXTURE_CEILING=1` to arm the existing test fixture
counter in the child. The paired confined test
`spawned_workers_match_delta_preview_trial_frames` uses
`PRISENA_PREVIEW_STRICT_WORKER` and `PRISENA_SMOKE_WORKER` to select the
Release binaries and reads the same saved frames.
[Native Preview workflow](../../../../../docs/LOCAL_ACCEPTANCE.md#delta-preview-memory-trial)

## Delta Query pilot fixture

Export the ordinary 601-row fixture with
`export_ordinary_delta_rows_for_native_acceptance`. Run
`delta_query_pilot_preserves_residual_rows_and_original_account` on
the strict source with `PRISENA_NORMAL_DELTA_CHILD_ROOT` set to that
exact table directory. Point `PRISENA_DELTA_QUERY_FRAME_EVIDENCE` at an
empty directory, and `PRISENA_DELTA_QUERY_ACCOUNT_EVIDENCE` at a new file.
Reuse the exact table directory for candidate comparisons so the source
Revision stays bound to its original file identities. Set
`PRISENA_DELTA_CDF_FIXTURE_CEILING=1` to arm the test counter.

`spawned_workers_match_delta_query_trial_frames` takes the same frame
directory and table export plus `PRISENA_QUERY_STRICT_WORKER` and
`PRISENA_SMOKE_WORKER`. The paired cost check for this profile is
`spawned_worker_compares_delta_query_pilot_cost`.
[Native Query workflow](../../../../../docs/LOCAL_ACCEPTANCE.md#delta-query-memory-trial)

### Document

| Normalized ID suffix | Assertion |
| --- | --- |
| `delta_host_opens_a_real_directory_recipe_and_every_retained_function` | Open publishes derived metadata and every retained function returns its expected evidence. |
| `delta_source_revision_binds_the_recipe_without_per_open_authority_or_clock_nonces` | Identical held recipe produces a stable Revision across independent Open requests. |
| `delta_retained_projections_need_no_source_io_after_the_log_changes_or_disappears` | Previously captured projections survive log mutation and removal. |
| `delta_open_refuses_checkpoint_dependent_or_incomplete_history_without_fallback` | Incomplete JSON history refuses Open without selecting an older source. |
| `delta_open_distinguishes_budgets_unsupported_actions_and_json_syntax` | The three refusals carry distinct failure codes. |
| `delta_open_preserves_native_source_failures_instead_of_calling_them_json_errors` | Source failures retain their original classification. |
| `delta_open_rejects_unadmitted_version_selection_and_nonobject_requests` | Invalid selection and request shape fail at Open. |
| `delta_checkpoint_open_honors_host_cancellation_then_retries_real_capture` | Cancel before checkpoint capture and retry on the same Host. |
| `write_disposable_delta_fixture` | Ignored writer emits the persistent disposable JSON fixture and its oracle. |
| `export_ordinary_delta_rows_for_native_acceptance` | Ignored writer exports the original 601-row fixture members and checksum manifest to a caller-selected, create-new temporary directory. |

### Actions and CDF

| Normalized ID suffix under `actions_tests` | Assertion |
| --- | --- |
| `delta_host_original_action_routes_and_declared_cdf_inventory_are_frozen_source_free` | Retained action windows, byte ranges and declaration-only CDF survive source removal. |
| `delta_host_action_requests_reject_exact_foreign_identities_then_recover` | Requests with foreign Revision or route identity fail, while exact requests still work. |
| `delta_host_checkpoint_state_never_fabricates_original_json_actions_or_cdf_history` | Checkpoint state with a JSON tail exposes original actions only for captured JSON. |

### Checkpoint

| Normalized ID suffix under `checkpoint_tests` | Assertion |
| --- | --- |
| `delta_checkpoint_host_accepts_actual_classic_multipart_and_all_v2_topologies` | Actual classic, multipart and V2 checkpoint surfaces publish replay state. |
| `delta_checkpoint_host_retains_real_member_bytes_state_and_long_value_provenance` | Captured bytes and long values reproduce their bounded windows and provenance. |
| `delta_checkpoint_retained_views_survive_member_replacement_and_complete_source_removal` | Retained replies survive replacement and source removal. |
| `delta_checkpoint_revision_is_stable_and_binds_selected_sidecars_and_fresh_latest` | Revision tracks selected sidecar bytes and newly selected log history. |
| `delta_checkpoint_revision_excludes_discovery_hint_bytes_and_unread_data_payloads` | Discovery hints and unread data leave the capture Revision stable. |
| `delta_checkpoint_host_refuses_missing_parts_sidecars_tail_gaps_and_bad_members` | Incomplete and malformed members fail at their admission boundary. |
| `delta_checkpoint_host_enforces_source_member_bounds_and_confined_sidecar_authority` | Member limits, sizes and confined sidecar path checks reject invalid sources. |
| `delta_checkpoint_host_admits_a_joint_recipe_beyond_the_old_json_member_ceiling` | A valid checkpoint and tail extend beyond the historical JSON-only member limit. |
| `delta_checkpoint_host_refuses_aggregate_captured_bytes_before_publishing_a_session` | Aggregate byte refusal precedes Session publication, followed by a valid retry. |
| `write_disposable_delta_checkpoint_fixture` | Ignored writer verifies or creates the canonical checkpoint source and emits a separate disposable source. |

The `large_version_tests::delta_large_log_versions_survive_javascript_before_actual_raw_and_byte_requests`
test retains the Bun opt-in. Raw and byte requests round-trip Worker-minted
versions above JavaScript's exact integer range.

### Strict source closure

| Normalized ID suffix under `row_source_tests` | Assertion |
| --- | --- |
| `delta_strict_source_closure_binds_only_active_adds_and_keeps_normal_factory_metadata_only` | Only active data objects have live descriptors under the strict probe. |
| `delta_strict_source_closure_accepts_real_v2_partitioned_evolved_recipe_and_stable_revision` | A V2 partitioned, evolved recipe holds exactly its live files and gives a stable Revision. |
| `delta_strict_missing_member_aborts_after_real_bound_prefix_while_metadata_open_still_succeeds` | Missing data aborts the strict bind and drains the admitted prefix. |
| `delta_strict_known_unsupported_metadata_declines_before_any_data_bind` | Unsupported metadata prevents data acquisition. |
| `delta_strict_in_place_data_change_after_prefix_is_refused_by_actual_final_capture_fence` | Final verification detects in-place data mutation. |
| `delta_strict_actual_job_cancel_after_bound_prefix_releases_sources_and_recovers` | Actual Job cancellation drains descriptors before a same-Host retry. |
| `delta_strict_joint128_member133_descriptor_profile_admits_exact_and_refuses_one_more` | The 128-member source holds 127 data descriptors. The next member refuses before any data opens. |
| `delta_strict_source_revision_changes_for_a_new_held_data_object_without_changing_metadata` | Replacing a held data object changes its source Revision. |
| `delta_strict_discovery_hint_updates_do_not_change_the_frozen_recipe_source_revision` | The discovery hint leaves the strict Revision stable. |
| `delta_strict_data_member_size_or_role_failure_never_falls_back_to_metadata` | Invalid size or role fails strict Open. |
| `delta_strict_prefix_original_failure_is_preserved_and_never_published_as_metadata` | Failure after an admitted prefix preserves its original cause. |
| `delta_strict_reserved_directory_case_alias_is_refused_before_data_binding` | A reserved directory alias is rejected before the data bind. |
| `delta_strict_log_metadata_hardlink_is_refused_after_real_data_prefix` | An alias to admitted JSON metadata aborts the strict bind. |
| `delta_strict_checkpoint_root_hardlink_is_refused_after_real_data_prefix` | An alias to the checkpoint root aborts the strict bind. |
| `delta_strict_checkpoint_sidecar_hardlink_is_refused_after_real_data_prefix` | An alias to the selected checkpoint sidecar aborts the strict bind. |
| `delta_strict_discovery_hint_hardlink_is_refused_after_real_data_prefix` | An alias to the discovery hint aborts the strict bind. |
| `delta_strict_distinct_data_paths_may_share_one_inode_without_metadata_aliases` | Two legitimate data paths may share a data inode. |
| `delta_strict_reserved_case_component_refuses_role_before_missing_member_acquisition` | A reserved case alias is classified before resolving a missing member. |

### Held footers and ordinary rows

Both suites retain the macOS and `query` gates.

| Normalized ID suffix under `footer_host_tests` | Assertion |
| --- | --- |
| `delta_generated_held_footer_physical_names_groups_statistics_metadata_only_and_source_free_last_alias` | Bounded physical fields, groups and statistics account only for metadata bytes. Settled footer bytes outlive source release. |
| `delta_generated_held_footer_refuses_unknown_foreign_revision_bad_window_and_recovers_same_host` | Foreign and invalid footer requests refuse and a valid request still succeeds. |
| `delta_generated_held_footer_cancel_drains_actual_account_then_same_session_recovers` | Job cancellation drains the actual account and the same Session reads again. |
| `delta_real_held_footer_mutation_after_actual_metadata_read_fails_final_required_then_recovers` | The final Required check sees mutation after a real metadata read. |
| `delta_held_footer_pages_keep_their_reads_within_the_page_action_bound` | All held-footer pages respect the existing action bound. |

| Normalized ID suffix under `normal_rows_tests` | Assertion |
| --- | --- |
| `delta_normal_generated_document_preview_sql_default_bounds_and_retained_run` | One ordinary fixture verifies Open, Preview defaults and bounds, SQL and retained Run ownership. |
| `delta_normal_revision_refuses_old_session_and_new_open_recovers` | Read-time Revision checks refuse the old Session and allow fresh Open. |
| `delta_normal_unsupported_and_over_add_cap_keep_metadata_without_data_authority` | Unsupported or oversized data profiles keep their bounded metadata. |
| `delta_normal_cancel_actual_live_job_drains_and_worker_recovers` | Actual live Job cancellation drains its resources and the Worker recovers. |
| `delta_normal_real_decoder_error_and_missing_active_member_never_fallback_then_recover` | Decoder and active-member failures reach the Host and a valid source recovers. |
| `metadata_table_tests::delta_metadata_tables_read_the_retained_log_beside_data_and_retire_their_payments` | Metadata SQL matches the retained log and Open's declarations, observes held-source changes and retires the original Query payments. |

## Operation conformance

The driver opens the original disposable `delta-json-v1` recipe. The shared
runner checks Recognition separately as a Control operation. The retained
cases use the same captured recipe except that the Bytes case opens the V2
JSON sidecar fixture. The live and Query cases open the existing ordinary
601-row writer fixture.

| Operation | Class and extra gate | Assertion |
| --- | --- | --- |
| `delta.open.v1` | Open | The same real local table publishes a validated Document. |
| `delta.actions.v1` | Retained projection | Eight original declarations begin with the protocol action of version 0. |
| `delta.cdf.v1` | Retained projection | Disabled CDF has an absent readable range and an empty inventory. |
| `delta.schema.v1` | Retained projection | Four schema fields include `score` with source-bound field identity. |
| `delta.history.v1` | Retained projection | Two commits preserve the declared and absent timestamp and the `MERGE` operation. |
| `delta.files.v1` | Retained projection | One active west file, three declared physical rows and retained detail and outline. |
| `delta.metadata.v1` | Retained projection | Long metadata retains a link to the original JSON. |
| `delta.raw.v1` | Retained projection | Schema, both JSON logs and the file statistics have original Code windows. |
| `delta.checkpoint.v1` | Retained projection | The complete JSON selection reports unavailable checkpoint evidence. |
| `delta.bytes.v1` | Retained projection | Window 1 matches the captured V2 JSON root bytes. |
| `delta.state.v1` | Retained projection | The east file remains a tombstone. |
| `delta.value.v1` | Retained projection | Retained metadata exposes the exact `false` value. |
| `delta.physical.v1` | Live read | Held footer reports 601 rows, 10 Row Groups and zero data bytes read. |
| `delta.preview.v1` | Live read | Three rows at offset 1 with six logical fields and unknown total. |
| `delta.query.v1` | Engine execution, `query` | Real `COUNT(*)` and `SUM(id)` return 601 and 180300 with four plan phases. |

## Shared Worker probes

These three tests keep their original IDs under
`host_query_tests::delta_documents::`.

| Normalized ID suffix | Gate | Worker dependency |
| --- | --- | --- |
| `real_delta_covered_open_cancel_after_seal_reclaims_original_admission_and_retries` | `plugin-delta` | Private compiled factory with an injected original Session admission ledger. |
| `checkpoint_tests::delta_checkpoint_spawned_worker_captures_sidecars_retains_bytes_and_releases_owner` | `plugin-delta`, ignored | Shared Supervisor and the actual confined Worker. |
| `spawned_rows::spawned_delta_ordinary_rows_sql_profile_footer_revision_and_reap` | `plugin-delta`, `query`, macOS, ignored | Shared Supervisor, source-descriptor and process retirement probes. |

The multi-plugin Browser Mock recorder still uses the original ordinary
Delta fixture. The shared Snapshot tests continue to use the same checkpoint
encoder, Open helper and DVs.
[Snapshot test inventory](../../../../../crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/README.md)
