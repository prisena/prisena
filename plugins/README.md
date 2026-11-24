# Format plugin declarations

Each repository plugin is declared by exactly one closed
`prisena-format-plugin-source-v13` document, `formats/<id>/plugin.json`
([ADR-0155](../docs/decisions/0155-simplify-to-one-format-generic-plugin-path.md)).
The declaration is the only place that names a plugin: its identity, format,
Inspection target, capabilities, public Functions and the class each runs as,
the sources it reads, offline recognition, Open presentation, its native
adapter, its optional frontend entry points, the Query switches it adds and
its documents' structural levels.
Declarations are build inputs, not runtime installers or source-access grants.
A plugin directory contains its `plugin.json`, its native crate (`native/`)
and, when it has them, the Rust types of its payloads (`wire/`), its frontend
module (`frontend/`, with its components and stylesheets), Generator options
(`generator/`) and message catalog (`i18n/`), nothing else:

```text
formats/<id>/plugin.json     the declaration
formats/<id>/native/         the native crate (`prisena-plugin-<id>`)
formats/<id>/wire/           the optional engine-free crate of its payload types (`prisena-plugin-<id>-wire`)
formats/<id>/frontend/       the optional frontend module, its components and styles
formats/<id>/generator/      Generator options, exactly when it declares Generate
formats/<id>/i18n/en.ts      the optional catalog of its own messages
```

The Parquet plugin's Quick Look picture is its own: the account contract and
the rules that assemble one are in `parquet/wire/`, its components and
stylesheet under `parquet/frontend/quicklook/` and its words in
`parquet/i18n/en.ts`, so a build without the plugin carries none of them. The
wire crate is separate from the native crate because the schema export
(`crates/prisena-schemas`) compiles it, and that export compiles no engine or
format.

`bun run plugin-imports:check` holds a plugin's frontend sources to its own
directory and the public contract, and shared code to the generated
registration when it reaches a plugin.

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
dependency in `crates/prisena-default-worker/Cargo.toml` and, optionally, its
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
