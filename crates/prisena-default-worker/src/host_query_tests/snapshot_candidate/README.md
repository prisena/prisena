# Shared Worker Snapshot tests

D6 retains this directory under the existing Worker test entry for
[#1007](https://github.com/prisena/prisena/issues/1007). The tree contains
pure quote and guard checks and probes that share the actual Host Job,
Session and Task, a requested-Layout tracer and original source and account
fences. The Delta-specific branches use that same setup. Keeping the tree
together preserves the source, account and last-Drop observations and their
test IDs.

## Compiled entry and feature coverage

The Worker library includes `host_query_tests` only for tests. On macOS,
`plugin-parquet,query` enables `funded_source_fences`, which includes
`local_live_read_context` and then `snapshot_clone_candidate`.
The reconciled-provider subtree under `logical_quote_candidate_tests`
also requires `plugin-delta`. Both cohorts use regular `#[test]`
registration. The positive Layout witnesses require a macOS arm64 build
and run without ignored tests in that cohort.
[Outer gate](../../host_query_tests.rs) · [Source fences](../funded_source_fence_tests.rs) · [Local context](../local_live_read_context_tests.rs)

| macOS Worker library features | Registered Snapshot tests |
| --- | --- |
| `plugin-parquet,query` | 30 shared tests |
| `plugin-parquet,plugin-delta,query` | The same 30 plus 59 Delta-specific tests |
| `plugin-delta,query` | 0 |
| `plugin-parquet` or `plugin-parquet,generate` | 0 |

Add `test-support` to the Worker test features. The full Worker matrix also
exercises both active cohorts with Generate.
The build guide gives the current commands with the existing Snapshot
filter. [Snapshot commands](../../../../../docs/BUILD.md#optional-local-context-snapshot-component)

## Supporting modules

- `allocation_trace` provides the Worker test binary's TLS
  requested-Layout tracer. The external constructor entry and exit
  helpers also require the combined Parquet, ORC, Avro, Delta and Iceberg
  Query selection. Two held-footer tests in that selection use the same
  tracer to check original model-constructor invoices and panic disarming.
  [Tracer](allocation_trace.rs) · [Footer consumers](../iceberg_footer_boundary_tests.rs)
- `snapshot_quote` implements the partial SessionState clone quote and
  registers the TableOptions census tests. [Clone quote](snapshot_quote.rs)
- `logical_quote_candidate_tests::logical_quote` supplies the finite
  whole-logical allocation diagnostic. Its historical nine requirements
  describe that experiment. Current source-account obligations follow the
  table-format guide. [Logical quote](logical_quote.rs) · [Source-account scope](../../../../../docs/TABLE_FORMAT_PLUGIN_PLAN.md#source-account-scope-clarified-2026-10-26)

The older Snapshot18, logical/origin measurements, artifact events and
native existing-caller checks stay bound to their recorded sources.
The partial quotes remain test scaffolding and ADR-0206 retains its
Proposed status.
[Snapshot execution and artifacts](../../../../../docs/research/local-live-read-context-snapshot-proof-20261024.md) · [Logical and origin evidence](../../../../../docs/research/delta-logical-origin-components-20261025.md) · [ADR-0206](../../../../../docs/decisions/0206-lend-one-actual-local-live-read-engine-context.md)

## Test inventory

Each ID starts with
`host_query_tests::funded_source_fences::local_live_read_context::snapshot_clone_candidate`.
Append the module suffix and test function listed below. D6 keeps every
listed case with its current Worker module.

### Shared cohort

#### [snapshot_clone_tests.rs](snapshot_clone_tests.rs)

Checks the actual central context and clone path, exact and one-less prior reservations, and payment through the final owning-error alias.

- `snapshot_component_actual_mutated_table_map_refuses_unproved_allocation_history`
- `snapshot_component_actual_nonempty_opaque_options_refuse_before_clone_callback`
- `snapshot_component_deleted_tombstone_capacity_is_not_a_generic_bucket_census`
- `snapshot_component_error_last_alias_keeps_original_payment_through_snapshot_and_fresh_alias_deallocation`
- `snapshot_component_exact_original_payment_covers_cold_and_warm_actual_clone_mark_and_box`
- `snapshot_component_insert_only_map_clone_matches_actual_requested_layout_and_key_utf8_lengths`
- `snapshot_component_one_less_actual_pool_refuses_before_any_clone`
- `snapshot_component_one_less_logical_p_refuses_before_any_clone`
- `snapshot_component_witness_uses_existing_actual_read_table_without_replacing_the_session_or_rules`

#### [config_census.rs](config_census.rs)

Counts TableOptions clone requests for known maps, formats and values, and exercises refusal of unknown extension allocation.

Module suffix `snapshot_quote::config_census::actual_clone_witness`.

- `rich_insert_only_public_table_options_quote_matches_actual_clone_requests`

Module suffix `snapshot_quote::config_census::tests`.

- `cleared_map_capacity_stays_part_of_the_clone_quote`
- `config_options_arc_is_shared_not_added_to_table_options_clone_bytes`
- `crypto_strings_are_quoted_without_parsing_or_creating_a_crypto_writer`
- `csv_utf8_payload_uses_clone_length_not_existing_capacity`
- `declared_json_and_inline_format_changes_add_no_dynamic_payload`
- `default_table_clone_has_three_global_payloads_and_no_map_backing`
- `nonempty_table_extensions_refuse_before_any_extension_callback`
- `parquet_value_strings_are_added_once_beside_map_backing_and_keys`

#### [logical_tests.rs](logical_tests.rs)

Checks guards and requested layouts around the fixed logical read and optimizer path, with the actual Session and SQL error ownership.

Module suffix `logical_quote_candidate_tests`.

- `logical_component_actual_check_names_requests_fit_complete_field_inventory`
- `logical_component_actual_fixed_table_name_exercises_swallowed_owning_sql_error`
- `logical_component_btree_complete_field_upper_has_one_real_split_threshold`
- `logical_component_dimension_guard_is_borrowed_and_rejects_before_materialization`
- `logical_component_hashbrown_017_neon_eight_small_item_and_no_final_rounding`
- `logical_component_real_central_session_ordinary_optimizer_max_offset_cold_warm`
- `logical_component_real_central_session_ordinary_optimizer_zero_offset_cold_warm`
- `logical_component_small_schema_merge_pays_actual_destination_qualifier_backing`
- `logical_component_source_counts_distinguish_initial_and_rebuilt_zero_skip`
- `logical_component_unknown_cohort_still_returns_err_before_any_engine_call`

#### [origin_tests.rs](origin_tests.rs)

Refuses foreign settings, foreign rules and busy state, and checks restoration of the original config and rule identities.

Module suffix `current_default_origin_tests`.

- `current_default_origin_refuses_foreign_config_and_a_busy_actual_state`
- `current_default_origin_refuses_same_named_foreign_rules_and_accepts_original_restore`

### Additional Delta cohort

#### [reconciled_provider_tests.rs](reconciled_provider_tests.rs)

Binds the strict captured NoStats seed to the real central pipeline and refuses field metadata outside the tested shape.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests`.

- `actual_nonempty_field_metadata_refuses_the_strict_source_fixture_before_seed`
- `real_reconciled_nostats_provider_uses_original_central_pipeline_shapes_and_offsets`

#### [reconciled_release_tests.rs](reconciled_release_tests.rs)

Verifies original Required reads refuse after source release while an existing owner still holds the descriptor.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::released_source_tests`.

- `released_original_source_refuses_required_reads_while_opaque_owner_retains_fd`

#### [reconciled_unwind_tests.rs](reconciled_unwind_tests.rs)

Observes the original provider schema as a panic payload through its last Drop and account retirement.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::unwind_payment_tests`.

- `actual_job_original_schema_panic_drops_before_original_payment_and_account_zero`

#### [reconciled_unwind_outcome_tests.rs](reconciled_unwind_outcome_tests.rs)

Checks the submitted Job's original payment across success, failure, cancellation, duplicate installation and late installation.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::unwind_payment_tests::outcome_tests`.

- `actual_closed_job_late_install_fences_without_resurrecting_credit`
- `actual_job_original_payment_success_failure_cancel_and_wrong_duplicate_install`

#### [reconciled_constructor_tests.rs](reconciled_constructor_tests.rs)

Exercises the direct constructor with the actual Job, exact and one-less prepayment, first failure ownership and cold/warm measurements.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::constructor_prerequisite_tests`.

- `direct_constructor_candidate_q_and_q_minus_one_use_original_actual_job`
- `direct_constructor_nested_root_first_error_keeps_original_payment_through_last_alias_and_job`
- `fixed_constructor_bootstrap_cold_then_warm_on_fresh_test_process`
- `real_borrowed_constructor_keeps_source_for_encoded_root_and_schema_8192`

#### [reconciled_constructor_maximum_tests.rs](reconciled_constructor_maximum_tests.rs)

Uses real held maximum-shape inputs and checks one-over ceilings, unsafe path spellings and original P.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::constructor_prerequisite_tests::maximum_tests`.

- `leaf_admitted_one_over_maxima_are_profile_refusals_not_constructor_positives`
- `real_percent_query_fragment_data_name_is_refused_before_strict_source_publication`
- `source_maxima_q_and_q_minus_one_use_original_actual_job`

#### [reconciled_constructor_required_tests.rs](reconciled_constructor_required_tests.rs)

Preserves the original Required failures before, inside and after constructor activity.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::constructor_prerequisite_tests::required_prefix_tests`.

- `original_required_first_errors_before_inside_and_after_direct_constructor_keep_c`

#### [held_range_tests.rs](held_range_tests.rs)

Checks held-source range delivery, canceled or changed reads, source drain before final verification, and original P/W retirement.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests`.

- `actual_held_ranges_consumer_drop_joins_before_final_fence_and_last_lease`
- `actual_held_ranges_refuse_changed_source`
- `actual_held_ranges_route_original_p_w_and_preserve_rows_and_last_lease`
- `actual_held_ranges_stop_on_current_job_cancel`

#### [joined_input_funding_tests.rs](joined_input_funding_tests.rs)

Verifies that one actual Job joins original C/P and range controls before copying.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests`.

- `joined_funding_on_the_same_actual_delta_session_job_and_source`
- `joined_original_constructor_source_and_range_controls_prepay_q_before_copies`

#### [forwarded_range_tests.rs](forwarded_range_tests.rs)

Observes original W after bare native Arrow buffer aliases leave the actual Fn4 reader.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::forwarded_range_tests`.

- `actual_same_delta_job_fn4_buffer_aliases_keep_original_w_until_last_drop`

#### [checked_delta_query_tests.rs](checked_delta_query_tests.rs)

Exercises finite physical Preview and SQL over the same held source, with original C/P/W through derived and raw buffer aliases.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests`.

- `actual_delta_dv_derived_buffer_alias_keeps_original_c_p_w_after_fence`
- `actual_delta_id_mapping_raw_buffer_keeps_original_c_p_w_through_final_fence`
- `actual_delta_mapped_partition_only_keeps_generated_offset_buffer_through_fence`
- `actual_missing_nullable_fields_keep_original_w_through_last_generated_alias`
- `actual_partition_only_derived_arrays_keep_original_w_through_last_alias`
- `actual_same_delta_session_preview_and_sql_execute_official_provider_over_funded_fn4`
- `actual_second_delta_job_after_metadata_uses_current_no_subscriber_c_on_same_session`

#### [query_preparation_tests.rs](query_preparation_tests.rs)

Retains original C/P until the last alias of an actual Query preparation error.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::query_preparation_tests`.

- `actual_query_preparation_error_keeps_original_c_p_until_last_error_alias`

#### [ordinary_query_tests.rs](ordinary_query_tests.rs)

Exercises the ordinary Query service and local rows with real result windows, empty results and recovery after failure.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests`.

- `actual_delta_ordinary_defaults_run_windows_count_zero_rows_and_recover_after_error`
- `actual_delta_ordinary_query_service_runs_windows_count_zero_rows_and_recovers_after_error`

#### [ordinary_cancel_tests.rs](ordinary_cancel_tests.rs)

Cancels submitted ordinary and DV Query Jobs after work begins and verifies drain, last value release and recovery.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_cancel_tests`.

- `actual_delta_submitted_dv_query_cancel_joins_original_mask_and_recovers`
- `actual_delta_submitted_query_cancel_joins_source_releases_value_payment_then_recovers`

#### [ordinary_input_tests.rs](ordinary_input_tests.rs)

Uses real physical rows for empty files and evolved fields, and checks Required mutation and fresh Open.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests`.

- `actual_delta_ordinary_changed_source_refuses_and_new_open_recovers`
- `actual_delta_ordinary_empty_file_ignores_false_add_stats_and_keeps_schema`
- `actual_delta_ordinary_evolved_nullable_fields_use_real_rows_and_required_fields_refuse`

#### [ordinary_empty_table_tests.rs](ordinary_empty_table_tests.rs)

Checks genuine empty input, exact constructor funding and schema and zero-result behavior without a synthetic file.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_empty_table_tests`.

- `actual_delta_empty_table_constructor_prepays_q_and_refuses_one_less_without_phantom_file`
- `actual_delta_empty_table_defaults_keep_schema_count_zero_source_fence_and_account_cleanup`

#### [ordinary_multi_add_tests.rs](ordinary_multi_add_tests.rs)

Checks multiple real Add members, partitions and refusal if one held member changes.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests`.

- `actual_delta_ordinary_multi_add_reads_real_files_and_partition_filtered_ids`
- `actual_delta_ordinary_one_changed_multi_add_refuses_and_new_open_recovers`

#### [ordinary_json_tail_tests.rs](ordinary_json_tail_tests.rs)

Checks V0 to V2 Add/Remove and Required JSON selection, including missing log members and stale reads.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests::json_tail`.

- `a_missing_middle_required_json_never_falls_back_to_an_older_readable_version`
- `actual_delta_versions_add_remove_keep_each_selected_snapshot_and_current_metadata`
- `every_required_json_log_and_final_active_file_change_refuses_until_new_open`

#### [ordinary_checkpoint_rows_tests.rs](ordinary_checkpoint_rows_tests.rs)

Uses genuine checkpoint and tail fixtures for exact rows, prepayment, Required verification and refusal when parts are missing.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests::ordinary_checkpoint_rows_tests`.

- `every_required_checkpoint_part_sidecar_tail_and_data_change_stays_stale_until_new_open`
- `genuine_checkpoint_base_and_tail_c_are_prepaid_at_exact_q_and_refuse_q_minus_one`
- `genuine_checkpoint_empty_seed_at_nonzero_version_does_not_manufacture_file_or_row`
- `genuine_classic_multipart_v2_sidecars_and_inline_seed_real_base_and_tail_rows`
- `missing_required_checkpoint_part_sidecar_or_contiguous_tail_cannot_fall_back`

#### [ordinary_dv_rows_tests.rs](ordinary_dv_rows_tests.rs)

Exercises inline and external delete vectors and their original source witnesses, including live tail and refused malformed input.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests::ordinary_dv_rows_tests`.

- `actual_delta_external_dv_source_change_old_session_refuses_new_open_recovers`
- `actual_delta_ordinary_inline_external_dv_all_container_families_and_live_tail`
- `actual_delta_original_dv_crc_high_index_and_cardinality_fail_without_results`

#### [dv_multi_file_tests.rs](dv_multi_file_tests.rs)

Compares real multi-file delete-vector IDs, ordinals and offsets against the independent physical oracle.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests::ordinary_dv_rows_tests::multi_file`.

- `actual_default_multi_file_dv_ids_ordinals_and_shared_object_offsets_do_not_mix`

#### [dv_multi_alias_test.rs](dv_multi_alias_test.rs)

Observes a raw multi-file delete-vector value alias through the original join and final Required fence.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests::ordinary_dv_rows_tests::multi_file::alias`.

- `actual_multi_file_dv_500_row_raw_alias_survives_original_join_and_final_required`

#### [ordinary_mapping_tests.rs](ordinary_mapping_tests.rs)

Checks original physical field IDs and names, partition-only reads and schema evolution, including refusals and fresh Open.

Module suffix `logical_quote_candidate_tests::reconciled_provider_tests::held_range_tests::joined_input_funding_tests::checked_delta_query_tests::ordinary_query_tests::ordinary_input_tests::ordinary_multi_add_tests::ordinary_mapping_tests`.

- `actual_id_mapping_uses_real_field_ids_with_different_names_and_order`
- `actual_id_mode_missing_physical_ids_refuses_then_new_open_recovers`
- `actual_mapping_required_source_change_and_new_open_recover`
- `actual_name_mapping_nullable_add_and_stable_identity_rename`
- `actual_name_mode_accepts_only_declared_physical_name_fallback_without_ids`
- `actual_ordinary_mapped_partition_only_and_count_without_data_fields`
