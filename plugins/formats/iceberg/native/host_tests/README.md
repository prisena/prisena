# Iceberg Host-path tests

The generated `plugin-iceberg` entry compiles the plugin's Host-path tests
and operation fixtures into the default Worker's test target. Put new
ordinary cases in this directory. The shared conformance runner matches the
compiled catalog to the generated drivers. [Conformance driver](conformance.rs)

## Test ID mapping

The original prefix is `host_query_tests::iceberg_documents::`. The
relative modules below retain their original names. For a moved test,
replace the prefix with `plugin_host_tests::plugin_iceberg::document::`.
Within the moved cases, replace `complete_capture::ready_reads::` with
`complete_capture::ordinary_rows::`. The retained Worker probes keep their
original full IDs. Every case requires `plugin-iceberg`. The extra gates
and original ignored cases appear with their IDs.

## Plugin-owned tests

### Selected JSON Open

Original document root.

A root with one chosen metadata file and a malformed latest-looking companion
checks explicit selection, the original covered admission and the last lease.
Source mutation, invalid selection, the JSON byte ceiling and inert external
declarations retain their original assertions.

- `exact_explicit_selected_bytes_survive_source_mutation_and_lookup_release`
- `last_actual_covered_lease_keeps_metadata_descriptor_and_original_admission_after_lookup_release`
- `mutation_after_real_covered_prepare_refuses_original_source_and_drops_unpublished_bill`
- `root_only_or_invalid_selected_json_publishes_no_fallback_session`
- `source_ceiling_is_checked_before_parsing_and_no_external_declarations_are_followed`

### Complete capture and row closure

Original module `complete_capture`.

Writer fixtures expose the original capture, typed roles and descriptor
inventory. Cancellation, changes at Required, insufficient original funding,
last Drop, manifest parent occurrences and live versus historical paths each
have their own assertion.

- `complete_capture_cancel_after_real_work_drain_drops_uncallable_retained_payload_before_seal_refusal`
- `complete_capture_early_carrier_one_less_drops_payload_before_returning_independent_error`
- `complete_capture_mid_retained_refusal_preserves_original_work_and_payload_until_error_drop`
- `complete_capture_postseal_cancel_drops_whole_uncallable_publication_before_inline_error`
- `complete_capture_source_mutation_after_actual_covered_prepare_retains_original_bill_until_drop`
- `complete_capture_success_keeps_same_physical_member_distinct_parents_and_original_alias_bill`
- `current_row_capture_does_not_open_missing_historical_lists_or_data`
- `row_capture_binds_position_and_equality_delete_roles_without_reading_delete_bodies`
- `row_capture_final_required_fence_checks_the_real_held_data_member`
- `row_capture_freezes_real_live_data_members_without_reading_bodies_or_opening_deleted_paths`
- `row_capture_refuses_a_shared_member_with_conflicting_delete_roles_and_a_wrong_extent`
- `row_closure_preserves_both_real_parents_of_one_manifest_and_reuses_two_data_descriptors`
- `row_retained_transition_refusal_holds_the_original_reference_vec_and_work_until_last_drop`

### Captured Document and result payment

Original module `complete_capture::captured_document`.

The real Open builds or refuses the captured Document using its original
working context. The tests observe cancellation before reservation, the
encoded Vec's last Drop and transfer to the already-paid receiver before seal
and Host framing.

- `actual_capture_document_preserves_cancel_before_reservation_and_never_publishes`
- `actual_capture_document_refuses_foreign_account_and_one_less_then_same_open_recovers`
- `actual_capture_open_document_uses_original_work_until_encoded_last_drop_then_seals`
- `actual_open_document_rebinds_to_prior_receiver_then_unchanged_seal_and_host_framing_succeed`
- `actual_open_prior_receiver_drops_on_unchanged_publication_cancel_without_session`

### Ordinary Complete and legacy metadata

Original module `complete_capture::normal_metadata`.

The generated factory opens the selected metadata and checks its retained
pages after source removal. Required member corruption and the separate 64 KiB
JSON and 1 MiB OCF bounds keep their original oracles.

- `generated_factory_keeps_selected_json_64k_and_referenced_ocf_one_mib_limits_distinct`
- `generated_normal_complete_selection_never_falls_back_after_missing_or_corrupt_referenced_member`
- `generated_normal_metadata_factory_opens_and_walks_complete_and_legacy_pages_after_source_removal`

### Ordinary Null and raw Deflate

Original module `complete_capture::normal_metadata::raw_deflate`.

The original parent-written OCF members exercise compressed and Null capture,
refusals, process Session capacity and cancellation under the real factory.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `both_normal_codecs_respect_real_process_session_cap_and_preserve_first_owner` | — |
| `cold_normal_open_child` | ignored |
| `compiled_snappy_and_deflate_decoded_or_stored_limits_refuse_without_json_fallback` | — |
| `malformed_truncated_and_trailing_raw_deflate_refuse_in_cold_normal_open` | — |
| `normal_body_real_host_cancel_and_each_changed_source_drain_under_both_codecs` | — |
| `parent_generated_null_and_raw_deflate_pairs_use_cold_normal_factory_and_all_retained_pages` | — |

The ignored entry is launched in a fresh child of the same test binary. The
parent derives the exact libtest selector from `module_path!()` and requires
one passing child test.

### Ordinary V1 metadata

Original module `complete_capture::normal_metadata::v1_metadata`.

Parent-generated V1 layouts preserve explicit or default metadata fields,
legacy direct manifest declarations and original resolver and source refusals.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `cold_v1_normal_child` | ignored |
| `original_v1_default_and_declared_forms_use_normal_complete_null_and_deflate_retained_pages` | — |
| `v1_legacy_direct_manifest_array_stays_json_before_any_referenced_io` | — |
| `v1_noncanonical_resolver_family_and_bad_references_refuse_without_complete_fallback` | — |

The ignored V1 entry uses the same exact child selector and the parent's
original one-passing-test assertion.

### Ordinary writer export

Original module `complete_capture::ready_reads`.

The original two 257-row files, captured JSON and OCF members export to a
create-new temporary directory with a byte inventory and row oracles.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `export_ordinary_iceberg_rows_for_native_acceptance` | ignored |

### Ordinary Open, Preview and SQL

Original module `complete_capture::ready_reads::ordinary_generated`.

The generated factory binds a real Complete closure. Preview and SQL observe
held file failures, actual account retirement and the difference between
explicit empty and undeclared rows.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `generated_explicit_none_uses_true_empty_plan_and_undeclared_stays_metadata_without_row_descriptor_io` | query |
| `generated_ordinary_missing_live_member_preserves_source_failure_without_json_fallback_and_recovers` | query |
| `generated_ordinary_open_document_preview_and_registered_sql_share_one_captured_closure_and_retire_real_accounts` | query |
| `generated_ordinary_required_source_change_refuses_preview_and_sql_then_same_host_recovers` | query |

### Held physical footer

Original module `complete_capture::ready_reads::ordinary_generated::physical_footer`.

Physical pages preserve data and delete member roles, distinct parent
occurrences and bounded windows. The source counters measure metadata
reads. Requests with stale Revision or invalid routing refuse before a
valid retry.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `ordinary_footer_canceled_actual_callback_has_no_result_and_same_host_recovers` | query |
| `ordinary_footer_changed_required_member_refuses_and_new_open_restores` | query |
| `ordinary_footer_position_and_equality_members_preserve_actual_manifest_role` | query |
| `ordinary_footer_repeated_parent_occurrences_and_real_thirty_two_item_windows_have_distinct_echoes` | query |
| `ordinary_footer_unknown_stale_role_and_window_refuse_then_same_host_recovers` | query |
| `ordinary_footer_uses_real_held_data_schema_groups_columns_and_only_metadata_p` | query |

### Ordinary footer payment boundaries

Original module `complete_capture::ready_reads::ordinary_generated::physical_footer::boundaries`.

Public SDK callback observation checks the original Task, pool, P and
receiver. It covers exact and one-less payment, final Required, cancel,
observer isolation and cleanup before recovery.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `actual_final_required_rejects_after_encoding_without_mint_then_new_open_recovers` | query |
| `actual_first_footer_range_cancel_drains_and_does_not_publish_partial_metadata` | query |
| `model_q_and_q_minus_one_hold_only_original_p_credit_before_the_real_constructor` | query |
| `native_p_q_and_q_minus_one_use_the_same_actual_pool_then_clear_and_recover` | query |
| `observer_unwind_clears_scoped_borrows_and_original_account_before_recovery` | query |
| `retired_receipt_is_from_a_real_finished_callback_and_cannot_bind_the_next_task` | query |
| `scoped_observer_does_not_intercept_another_actual_job_and_clears_before_pure_results_survive` | query |

## Shared Worker probes

The private ReadyRead setup assembles a Worker directly with its fixture
manifest and original local Query context. Its tests keep that assembly and
the existing bounded fixture writers. The allocator probes still use the
shared Snapshot tracer and serialize with the ordinary footer observers.
The confined tests still use the shared Supervisor and actual Worker.
[Snapshot test inventory](../../../../../crates/prisena-default-worker/src/host_query_tests/snapshot_candidate/README.md)

### ReadyRead Jobs and funded readers

Original module `complete_capture::ready_reads`.

The exact private catalog supplies actual bound tasks. The cases cover
original Fn4 decoding, SQL and result aliases, cancel, source stop or prior
failure, pending reads and exact or refused row authority.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `actual_funded_fn4_reader_and_registered_count_decode_held_physical_rows_and_finalize_original_source` | — |
| `explicit_none_canonical_empty_plan_emits_no_synthetic_rows_and_undeclared_never_admits_rows` | — |
| `ordinary_projected_null_empty_values_and_raw_alias_survive_final_source_fence_then_release_inside_original_job` | query |
| `ordinary_query_real_job_witness_binds_current_file_session_and_rejects_missing_foreign_task_window_and_source` | query |
| `ordinary_sql_uses_original_datasource_fn4_count_and_result_schema_owner_through_framing` | query |
| `real_fn4_unexpected_pending_returns_typed_prepaid_error_and_drops_stream_before_source_drain` | — |
| `same_source_closed_member_forwards_original_stop_and_finishes_uncanceled_source` | — |
| `same_source_closed_member_keeps_prior_original_source_failure_at_final_fence` | — |
| `submitted_cancel_after_first_real_native_batch_drains_producer_and_keeps_alias_payment_to_last_drop` | — |

### ReadyRead position errors

Original module `complete_capture::ready_reads::native_position_errors`.

Actual nullable position-delete records preserve the original source error,
physical schema and W to the last alias.

- `actual_native_position_null_and_negative_errors_keep_physical_schema_p_and_original_w_until_last_alias_then_same_host_recovers`

### ReadyRead equality deletes

Original module `complete_capture::ready_reads::equality_read_tests`.

Native field IDs, sequence rules and tuple matching exercise funded equality
deletes, including the original wrong-ID failure and recovery.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `actual_equality_native_field_ids_sequences_null_duplicates_projection_count_and_last_alias` | query |
| `actual_equality_wrong_physical_id_keeps_original_error_schema_and_w_to_last_alias_then_same_host_recovers` | — |

### ReadyRead mixed deletes

Original module `complete_capture::ready_reads::equality_read_tests::mixed_read_tests`.

Real manifest orders exercise position and equality deletes with nulls,
duplicates and an empty result. Failed readers preserve their source error and
payment.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `actual_mixed_bad_position_and_eq_preserve_first_cause_schema_and_w_then_same_host_recovers` | — |
| `actual_mixed_native_manifest_orders_sequence_rules_null_duplicates_empty_count_and_last_alias` | query |

### ReadyRead flat evolution

Original module `complete_capture::ready_reads::flat_evolution_read_tests`.

Old physical field IDs and nullable additions use the original current schema.
The same cohorts carry the final source fence, alias and reverse-cast or
foreign-field refusals.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `actual_added_null_validity_last_alias_outlives_native_source_final_fence_inside_original_job` | query |
| `actual_missing_required_reverse_cast_and_foreign_field_id_fail_with_run_evidence_then_same_host_recovers` | query |
| `ordinary_missing_nullable_and_lossless_int_promotion_use_actual_old_file_ids_current_schema_and_complete_rows` | query |

### ReadyRead identity partition

Original module `complete_capture::ready_reads::identity_partition_read_tests`.

The typed manifest values, physical identities and required source are paid
and checked through the actual Task, including null, empty and Unicode
oracles.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `actual_identity_constant_values_and_offsets_last_alias_keep_original_w_after_final_required_inside_job` | query |
| `identity_final_required_detects_actual_selected_source_mutation_and_same_host_recovers` | query |
| `ordinary_identity_uses_typed_manifest_fallback_only_when_physical_id_absent_with_null_empty_unicode_and_default_batch` | query |
| `required_null_and_foreign_physical_id_refuse_without_filling_present_null_then_same_host_recovers` | query |

### ReadyRead evolution and delete combinations

Original module `complete_capture::ready_reads::evolution_delete_combination_tests`.

The finite physical int and logical long keys, identity constants, sequence
rules and original aliases remain on the existing ReadyRead paths.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `absent_identity_eq_key_uses_actual_typed_nonnull_empty_null_and_required_constants_in_same_host` | query |
| `actual_mixed_evolution_promoted_values_and_missing_eq_key_null_last_alias_keep_same_w_after_final_required_inside_job` | query |
| `ordinary_evolution_position_eq_mixed_and_real_identity_scope_follow_original_ordinals_null_keys_sets_and_sequence` | query |
| `ordinary_logical_long_eq_keys_bind_in_original_physical_int_domain_above_and_below_limits` | query |

### Confined metadata and Raw bytes

Original document root.

The repository-paired Worker accepts the explicit metadata source, refuses the
original invalid selections and recovers. Raw windows reconstruct DEL and C1
bytes from the held source.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `iceberg_spawned_worker_binds_only_explicit_metadata_and_recovers_after_refusal` | ignored |
| `iceberg_spawned_worker_preserves_literal_del_and_c1_bytes_across_raw_windows` | ignored |

### Confined ordinary Rows

Original module `complete_capture::ready_reads::spawned_rows`.

The selected artifact's SHA-256 and observed process bind ordinary SQL,
Profile, footer, Revision failure and clean reap to the actual Worker.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `spawned_iceberg_ordinary_rows_sql_profile_footer_revision_and_reap` | query, macOS, ignored |

### Shared allocator observations

Original module `complete_capture::ready_reads::ordinary_generated::physical_footer::boundaries`.

The five-format allocator gate requires Parquet, ORC, Avro, Delta, Iceberg and
Query on macOS. The tests keep actual per-constructor allocation and panic
cleanup observations on the Worker tracer.

| Normalized ID suffix | Extra gate |
| --- | --- |
| `all_five_actual_model_constructors_fit_their_own_original_paid_request_families` | five-format allocator gate |
| `constructor_observation_panic_disarms_allocator_and_preserves_actual_job_failure` | five-format allocator gate |

## Operation conformance

The shared runner opens the original `iceberg-json-v2` root with explicit
metadata `metadata/00001.metadata.json`. The original two 257-row fixture
files drive the live and SQL cases. Recognition is checked as a Control
operation.

| Operation | Class and extra gate | Assertion |
| --- | --- | --- |
| `iceberg.open.v1` | Open | Explicit selected metadata opens a validated Document. |
| `iceberg.schema.v1` | Retained projection | One schema appears in the retained table. |
| `iceberg.snapshots.v1` | Retained projection | One snapshot appears in the retained table. |
| `iceberg.history.v1` | Retained projection | Both snapshot log rows and the original unopened metadata declaration are visible. |
| `iceberg.metadata.v1` | Retained projection | Two properties appear in the retained table. |
| `iceberg.raw.v1` | Retained projection | The retained Code window equals the selected metadata's original bytes. |
| `iceberg.preview.v1` | Live read | The ordinary fixture yields the expected ordered window, row values and null/empty/Unicode distinctions. |
| `iceberg.physical.v1` | Live read | The held data member returns the original Parquet footer oracle. |
| `iceberg.query.v1` | Engine execution, `query` | Actual count, sum and count of non-null region return 514, 65792 and 384 with four plan phases. |
