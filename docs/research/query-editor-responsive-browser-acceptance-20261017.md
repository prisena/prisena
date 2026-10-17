# Query editor responsive presentation, 2026-10-17

Source: `23246d5a5503932dfe68489c81a2698e565c822b`. The Vite Browser Mock
was exercised in the in-app Chromium browser. This is frontend presentation
evidence; no native app, Worker, source read or Query execution is accepted
by this record. The Query editor is the scope, not the future Run page.

| Case | Result and observation |
| --- | --- |
| Minimum Window | **Passed.** At 400×270 with the Tool Panel closed, the Query page measured 342×147. The SQL viewport held three 16px lines, the Current Run line remained one row, and Run/Cancel and Collect metrics stayed available. The page and Window did not overflow. |
| Appearance | **Passed.** The minimum layout was checked in Light and Dark; the initial System preference was restored. |
| Own-width collapse | **Passed.** At page width 576, the changed-SQL label occupied its full 133px and secondary Run text remained visible. At 575 it became the accessible compact control. At 420 the compact row fitted without overflow. This calibrates #659 D3's adjustable first breakpoint from the prototype's 420 to 576; collapse order is unchanged. |
| Metrics boundary | **Passed.** Page width 320 retained Collect metrics and the heading; 319 used Metrics and hid the heading. The checkbox's accessible name remained Collect metrics. |
| Both Side Bars | **Passed.** At 980×680 the actual page narrowed to 278px, selected its compact labels, and fitted. |
| Short Split Pane | **Passed.** An actual horizontal split produced a 334×42.5 Query page at 400×270. Run stayed visible, while the existing outer host scrolled to the remaining controls. Returning through File/Query navigation restored scroll from 94.5 to 94 CSS pixels and retained the draft. The Window did not overflow. |
| Completion and undo | **Passed.** At the minimum size, `SELECT * FROM row_groups WHERE num` offered five completion options after Control-Space. Their hit targets were inside the popup; choosing `num_rows` edited the draft and Command-Z restored `num` as one edit. This exercised Browser Mock completion, not a native query. |
| Binding help | **Passed.** The compact help retained the full source filename and metadata table bindings. |
| Refusal | **Passed, presentation fixture.** A 342×147 editor retained three SQL lines and a one-line refusal; its tooltip and details popup retained the full reason and native diagnostic. Opening details left one accessible alert. At 600×147 the compact refusal fitted; at 600×400 the full alert fitted. |
| Lost Session | **Passed, presentation fixture.** A temporary fixture used the production server-rendered lost-Session markup and its actual direct-child layout. At 342×147 the intrinsic 211px banner preceded the 147px Query editor; the existing host scrolled to Reopen without overlap. No Worker loss or native reopen was exercised. |
| Short-page fixtures | **Passed.** At widths 220, 280 and 342 with height 110, the SQL viewport kept its three-line floor and the outer host scrolled. Cancel and the metrics checkbox remained reachable without horizontal overflow. |
| Browser console | **Passed.** No console errors were observed during the checks. |

Temporary fixture files and tabs were removed, the browser viewport override
was reset, and appearance was restored. Explicitly retained Tool Panels can
leave less page space and use the scroll fallback; the no-scroll minimum
case above has the Panel closed. Native WebKit, an Editor Window and the
complete layout matrix were **not run** for this frontend-only change.

Automated checks: **2,044 Bun tests passed**, `bun run build` passed,
`bun run frontend-selection:check` passed, and `git diff --check` passed.
The tests cover the retained accessible labels, binding help, refusal details
and restoration of Current Run controls after acceptance. These checks do
not replace the browser geometry observations above.
