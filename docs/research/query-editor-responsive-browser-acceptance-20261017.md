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

## Addendum, 2026-10-17: what the review of #669 found

The record above is kept as written; this addendum states where it
overstated. The review of [#669](https://github.com/prisena/prisena/pull/669)
measured the merged change (`31d4912b`) and found:

- **Own-width collapse, Both Side Bars, Minimum Window.** These passed only
  for a Session whose Current Run was numbered 1–9. The run line kept the
  Run's name and duration whole and shrank its state: at a 576–640px page,
  "Run 12" left "Succeeded" 47 of 59px, "Run 123" 18 and "Run 1,234" none,
  with the duration clipped; at 320px "Run 123" left 39px, and a 218px
  Editor group cut even "Run 1" to 33px. Below 576px, with the Current Run's
  Tab closed, the line and its live region no longer named the Run.
- **Idle line.** "No Run yet · Run opens each Run on its own page" needs
  260px and was clipped with both Side Bars open at 980×680 and in a 218px
  Editor group.
- **Refusal.** A wide page 240 to about 325px tall kept the full alert and
  scrolled, hiding the run line: at 700×260 the alert took 127px and the
  run line sat below the page. "One accessible alert" held only because the
  page's own alert was hidden while details were open; the details' copy was
  a second, newly announced alert, and widening with details open left the
  visible full alert hidden from assistive technology. Crossing 576px with
  focus on either details control dropped focus to the document.
- **Short Split Pane.** A restored scroll offset could hide Run and Cancel.
- **Popovers.** At 400×270 the SQL-changed popover flipped above the run
  line and started 20px above the Window, and Runs menu rows cut "Metrics
  collected" and left their SQL 0px wide.

The follow-up on branch `query-redesign/fix-editor-give-way` fixed these.
Its real-browser regression, `tests/browser/query-editor-give-way.html`,
reported 17 PASS lines at 1280×900 and at 400×270 in light and dark,
including 960 run lines (Runs 1, 12, 123 and 1,234; succeeded and running;
Tab open and closed; SQL changed or not; 3 or 100 Runs; 15 widths from 218
to 900px) with every part drawn whole. In the Browser Mock, 400×270 still
measured a 342×147 page without scrolling; 980×680 with both Side Bars a
278px page; the narrowest Editor group with both Side Bars a 218px page
reading "Succeeded", Go to Run 1's mark and the Runs count; a File Tab split
down, pages 227.5 to 327.5px tall showing "Run 13 Failed 363 ms" whole
without scrolling; and a 42.5px split page kept its header and Run at the
top after leaving and returning at offset 80. The Browser Mock accepts every
statement, so refusals were measured on the fixture page only. Native
WebKit and an Editor Window were not run.
