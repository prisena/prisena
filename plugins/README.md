# Format plugin source declarations

Each directory below `formats/` contains one `plugin.json` using the closed
`prisena-format-plugin-source-v1` schema. These declarations are repository
build inputs: they do not install code, grant source access, or load JavaScript
at runtime.

The declaration currently supplies the managed format and target identities,
the exact frontend module export, Cargo capability features, Open presentation
metadata, and the complete Function ownership list. The Rust contract catalog
and referenced frontend source are cross-checked before generation.

After changing a declaration, run:

```bash
bun run format-plugins:write
bun run format-plugins:check
```

The generator owns these tracked files:

- `src-tauri/resources/format-plugins/formatPluginStartup.generated.ts`;
- `src/buildSelection.ts`;
- `src/formats/frontend/bundled.generated.ts`.

Normal application builds check generated output and fail on drift. Do not
hand-edit generated files. Build selection remains explicit in
`build-configs/*.json`; merely adding a source declaration does not expose a
format in an application.

The complete destination and migration gates are in
[`docs/FORMAT_PLUGIN_COMPOSITION.md`](../docs/FORMAT_PLUGIN_COMPOSITION.md).
The present implementation covers declaration validation and generated
selection/registration; complete plugin-owned pages, state, loading, Tools and
generator controls are still being migrated.
