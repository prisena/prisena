# Format plugin source declarations

Repository-owned complete Parquet plugins use the closed
`prisena-format-plugin-source-v2` declaration in `formats/<id>/plugin.json`.
Each owns its native/frontend contribution and a canonical `wire-contract.json`.
The seven development formats retain their named V1 declarations/adapters.
These are build inputs, not runtime installers or source-access grants.

The [SDK authoring guide](../docs/FORMAT_PLUGIN_SDK.md) explains the minimum
Open/File definition, typed state and Run contributions, identity generation,
checks and cleanup. Generated facts supply Plugin/Format/Function identity;
frontend authors do not repeat a descriptor or Function roster.

```sh
bun run format-plugins:write
bun run format-plugins:check
```

The writer owns the public declaration snapshot under `plugins/contracts/`,
derived manifest frontend-profile bindings, frontend startup/build-selection/
module/generator registrations, native factory assembly and compiled plugin
inventory. Do not hand-edit those derived values. Source wire schemas and their
semantic revisions are authored by their plugin; exact build receipts still
bind all implementation bytes independently of contract fingerprints.

`build-configs/default.json` selects full `parquet`. `parquet-basic` is Open-only;
`parquet-verifier` has Open/Query/Generate; `parquet-auditor` additionally exercises
Metadata/Data Preview. The latter three are local-file development plugins and
are excluded from the default product. Their plugin-owned conformance drivers
were removed on 2026-09-26 with the other integration tests.

Normal builds check generated output and reject drift. Selection remains
explicit in `build-configs/*.json`; adding a declaration does not expose a plugin
in an application. Current execution/acceptance status is tracked in the
[SDK plan](../docs/PARQUET_PLUGIN_SDK_EXECUTION_PLAN.md) and
[composition contract](../docs/FORMAT_PLUGIN_COMPOSITION.md).
