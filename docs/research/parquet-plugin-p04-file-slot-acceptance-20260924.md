# P04 private File slot: focused local acceptance (2026-09-24)

This is a focused checkpoint for #455, not P04 completion. The default
Parquet plugin now owns Page Detail content in a Workbench-held, producer-bound
File-Tab slot. The generated plugin registration is the only caller that
decodes that private content. Table-owned Parquet children retain their named
development-format adapter. Preview transitions are plugin-selected, while the
Preview storage slot and Session structural windows remain P04 work.

The default macOS arm64 development application built with receipt
`88378f95c595bbefcaca4907e32fc09c64f1972fcda7973cebc1511df2d01120`;
the staged package verification passed. The same source passed the production
frontend build, generated asset/import checks, all 15 selected frontend
bundle profiles, and the full local Bun suite (1,999 passed, 0 failed). The
suite used macOS timing permission for its build-harness test. The optional
full development Worker graph check was not repeated at roughly 4.6 GiB free
disk; the default selected Worker and application did build.

In the rebuilt native WKWebView, the repository's
`test-data/prisena-demo.parquet` opened with 6,000 declared rows, 12 Row
Groups and 15 leaf columns. Row Group #0 and its `vendor_id` Column Chunk
showed five physical Pages. Page #1 Introspect rendered its decoded header,
stored-payload evidence and the Physical entries Tool (100 retained of 128
entries). Its data Preview showed 0–49 of 128 and advanced to 50–99 of 128.
This verifies the owner File-Tab projection after the private-slot change; it
does not replace the remaining multi-Session, Editor-window and release
performance gates in #455 and P09.
