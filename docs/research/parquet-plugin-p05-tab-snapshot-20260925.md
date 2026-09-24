# P05 Run Tab snapshot projection

Run page and Result Tool presentation now take their immutable `runSnapshot`
from the selected Run Tab binding. The Workbench projects the already retained
`tab.run` object by reference; it creates no second result owner or copy.
`projectActiveRunContext` requires that snapshot's Run ID to match the Tab
and fails closed otherwise. A File Tab has no Run snapshot even when its
Session has a Latest successful Run.

The regression test first failed when the active Tab named an older Run but
the shared Session data projected a newer result. It now proves that the
Result Tool uses the older Tab snapshot. Run pages use the same binding, so
their content cannot be replaced by a later Session projection. The full
local Bun suite passes 2,022 tests with no failures; TypeScript, production
frontend build, generated plugin assets, import gate and all 15 selected
frontend profiles pass.

The transitional Session projector still carries `QueryResult` for existing
development-format consumers. P05 next replaces the complete Parquet
plugin's fixed result and page requirement with a validated private result
and Run page list; this checkpoint does not claim that model is implemented.
