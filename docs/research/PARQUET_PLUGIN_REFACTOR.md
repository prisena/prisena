# Parquet plugin refactor completion record

> Archived 2026-09-27 under ADR-0155; historical input, not current instructions.

The original #400/#410 runtime round is complete. It established repository-owned
complete Parquet frontend/backend pairs, distinct plugin/format identities,
one application-wide process per plugin, frozen defaults and explicit recovery.
ADR-0151 records the decisions; its exact 2026-09-23 result remains in the
[native acceptance record](parquet-plugin-native-acceptance-20260923.md).

The subsequent [interface/performance round](PARQUET_PLUGIN_INTERFACE_AND_PERFORMANCE_PLAN.md)
completed P01–P07 and P09, with P08 deferred on measured evidence. The
[SDK round](PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md) then completed typed authoring,
contract identities and stricter independent conformance.

Use these current documents for new changes:

- [Composition](../FORMAT_PLUGIN_COMPOSITION.md): ownership, capability and remaining format scope.
- [SDK](../FORMAT_PLUGIN_SDK.md): actual authoring entry points and generated facts.
- [Native interface](../FORMAT_PLUGIN_NATIVE_INTERFACE.md),
  [startup](../FORMAT_PLUGIN_STARTUP.md) and [frontend interface](../FORMAT_PLUGIN_FRONTEND_INTERFACE.md): runtime contracts.
- [Application Build Plan](APPLICATION_BUILD_PLAN.md): selected packages and exact receipts.

The [original implementation plan](parquet-plugin-refactor-plan-history-20260926.md)
is archived with its starting-state findings, phases and acceptance checklist.
Its old gaps and future-tense instructions are not current pending tasks.
Other-format migration, unknown-format extension, distribution and release
performance budgets remain explicitly separate.
