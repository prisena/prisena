# P05 per-Run offered pages

The previous P05 checkpoint declared which private Run page keys a plugin
could ever render. This checkpoint freezes which of those pages one exact
successful Run actually offers. The Parquet Query contribution computes an
ordered subset from its decoded evidence: Summary always, Plans only with
retained Plan artifacts, Query Scan Account only when available, and Arrow
only with retained batch summaries. The decode boundary validates uniqueness,
membership and the 16-page cap before acknowledging a successful result;
its decision is cached by that delivered result object. The owner Run Tab
retains a frozen copy of the offered keys beside its frozen producer and
result. Outline/Quick Access show only those keys, and the Reducer refuses
foreign, undeclared, absent and fixed legacy pages for a complete Run. The
fixed routes remain for legacy development Runs and Browser Mock Sessions
without a native producer.

The Summary still displays bounded counts and coverage facts for absent
evidence, but has no action that opens an absent Plan, Arrow or Query Scan
page. A test first failed because a no-Plan/no-Arrow Run had no owned page
list. It now proves Summary-only publication and refusal of both a private
Plans address and the old fixed Plans bypass. Other tests validate an
immutable admitted subset, reject an out-of-declaration key, show only the
offered Outline rows, and keep missing-evidence claims readable without
empty-page actions.

The complete Parquet plugin still decodes to `QueryResult`. P05's remaining
work replaces that common result requirement with an opaque, validated
plugin-private result and a small shared Run envelope; this checkpoint does
not claim that model is implemented.

The default macOS arm64 development application built and passed
`prisena:verify` with receipt
`c2a7274f1d5b081939899ad513ec7a5e44c8cd5a206588e05ee24b17c65b1003`.
WKWebView opened `prisena-demo.parquet` and completed
`SELECT COUNT(*) FROM data`: Result Tool showed `6000`, and the Run offered
Summary, Plans and Arrow but no unavailable Query Scan Account action.
`SELECT * FROM data WHERE 1 = 0` then completed with zero output rows,
zero retained batches and four Plan artifacts. Its Summary kept the
`0 of 0 batches` claim without an Arrow action, and Quick Access offered
only Summary and Plans. Returning to the older Run restored its three-page
list, Arrow action and `6000` Result Tool value. No cross-Run page list or
result was rewritten.

The full local Bun suite passes 2,028 tests with no failures; TypeScript,
production frontend build, generated asset/import checks and all 15 selected
frontend profiles pass. Worker source and native RPC contracts are unchanged.
