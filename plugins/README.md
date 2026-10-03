# Format plugin declarations

Each repository plugin is declared by exactly one closed
`prisena-format-plugin-source-v5` document, `formats/<id>/plugin.json`
([ADR-0155](../docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
The declaration is the only place that names a plugin: its identity, format,
Inspection target, capabilities, public Functions and the class each runs as,
the sources it reads, offline recognition, Open presentation, its native
adapter and its optional frontend entry points.
Declarations are build inputs, not runtime installers or source-access grants;
a plugin directory contains its `plugin.json` and its native crate
(`native/`), nothing else.

```sh
bun run format-plugins:write   # validate and regenerate the owned outputs
bun run format-plugins:check   # validate and fail on drift
```

`scripts/format-plugins.ts` validates every declaration and renders the
frontend manifest facts and registration, the build-selection constants, the
Generator registration and the Worker factory table with each plugin's trait
of its declared Functions. Never hand-edit those
outputs; the [plugin guide](../docs/PLUGINS.md#the-declaration) lists them with
the schema rules.

Adding a format is one declaration here with its native crate beside it
(`formats/<id>/native`, package `prisena-plugin-<id>`, built on
`crates/prisena-plugin-sdk`), one `plugin-<id>` feature line and optional
dependency in `crates/prisena-default-worker/Cargo.toml` and, optionally, a
frontend module. Without a frontend
module the plugin's Open returns an Inspection Document that the Workbench
presents itself ([the Inspection Document](../docs/PLUGINS.md#the-inspection-document)).
No other shared file enumerates plugins or formats.

Two plugins are declared. `parquet` (all five capabilities, with its own
frontend module) is the product: `build-configs/default.json` selects it, and
`build-configs/parquet-development.json` selects it with the Query test
controls. `csv` (Open, a Schema page, sample rows and Query, with no frontend
module) is the first document plugin; `build-configs/csv-development.json`
selects it next to `parquet`. Adding a declaration does not put a plugin into
an application; selection stays explicit in `build-configs/*.json`
([Building Prisena](../docs/BUILD.md)).
