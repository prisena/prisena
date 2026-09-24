# P05 plugin-qualified Run page addresses

The complete Parquet Query contribution now declares a bounded set of stable
Run page keys, names and height behavior. Successful Runs start at its first
page, `summary`. The Workbench retains only one generic address
`{root: "run", page: "plugin", providerId, key}` and admits navigation only
when the Run Tab's frozen producer matches the address and that compiled
plugin declares the key. Foreign or undeclared pages leave the Tab unchanged.
The default plugin currently offers Summary, Plans, Query Scan Account and
Arrow. Results remain in the existing Result Tool, so there is no duplicate
Results page in the new navigation list. The older fixed Run routes remain
for the seven development formats and Browser Mock Sessions without a native
producer during this migration.

The default macOS arm64 development application built and passed
`prisena:verify` with receipt
`977bc2a103ed9a4bce9e264eb05cd3a572745c7dffadf6148f2326afac940581`.
WKWebView opened the 6,000-row `prisena-demo.parquet`, completed
`SELECT COUNT(*) FROM data`, displayed `6000` in the Result Tool, began at
plugin Summary and followed its Plan-artifact action to plugin Plans. Quick
Access named both pages correctly and offered four Run destinations. A later
`SELECT COUNT(*) + 1 FROM data` returned `6001` in a second Run Tab; switching
back retained the old Plans page and the old Result Tool value `6000`. The
visible Plan metrics warning is the existing bounded capture notice, not a
failed Run. The dark 1200×768 editor showed the Plans page and Result Tool
without overlap.

The focused reducer test failed before this slice because the Run started at
the fixed Summary route. It now checks the private initial page, wrong
producer and undeclared-key refusal, and an accepted own page. A separate
test failed when Quick Access called that page Arrow; plugin-owned Quick
Access labels now distinguish Summary and Plans. The full local Bun suite
passes 2,025 tests with no failures; TypeScript, production frontend build,
generated asset/import checks and all 15 selected frontend profiles pass.

This is a static **allowed-page** list, not yet a per-result evidence list.
The complete plugin still decodes to `QueryResult` and the fixed legacy pages
remain reachable for migration. P05 next moves its decoded result and
per-Run offered pages behind the private Run slot; this report does not claim
that requirement is complete.
