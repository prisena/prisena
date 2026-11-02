# Storage Browser layout-hint UI verification — 2026-11-02

**Status: WP14-3 frontend implemented; automated and IAB Browser Mock checks passed.**
This record covers presentation and keyboard access. Native layout matching,
protocol qualification and application acceptance remain WP14-2/4 work under the
[execution plan](storage-browser-execution-plan-20261029.md),
[ADR-0244](../decisions/0244-hint-remote-table-layouts-and-defer-catalogs.md) and
[ADR-0247](../decisions/0247-carry-passive-layout-hints-in-browser-status.md).

## Source and implemented scope

The implementation starts from main
`a8d8612d0805f2d1c0ebd7d8805c3f5959178af8`. The code and tests in this
commit match the fourteen-file source set tested below apart from removing one
extra EOF blank line in `workbenchViewPresentation.ts` during the staged
whitespace check. That cleanup changes no tokens or behavior; the Changelog and
this verification record are documentation added to the evidence. The SHA-256 of the
path-to-SHA-256 map, encoded as sorted-key compact JSON, is
`cd3752d15538278ef8d81e083c15ae6fd7d2edc6938ec64cd7d7dfa91dc9d95a`.
This source binding is not a native acceptance receipt.

- Root headers and expanded directory rows read only their own committed
  lease's optional layout hint. All native callability values remain distinct;
  ambiguous hints retain every format in the description. Collapse hides the
  hint. Local and unknown transports do not acquire hints from UI inference.
- Existing format marks and a neutral ambiguity mark preserve the 22px directory
  row geometry. Hints add no Open action, recognition candidate or request, and
  do not infer authority from callability.
- Generic reported-observation wording names the source. More distinguishes
  already observed windows from a listing that can resume when a partial
  traversal requires a restart; actions and limits retain their meanings.
- At a narrow window, Customize Layout offers an explicit move of a suppressed
  Tool to the bottom Panel through the existing pure layout intents. A View
  already in a side-docked Panel retains its order. Sidebar and Editor minimums
  remain 170px and 220px; a bottom Panel retains the existing Editor restore strip.
- Keyboard tree navigation records its new scroll anchor before the selection
  snapshot republishes rows. Later native insertions above the viewport still
  retain the reader's top-row anchor. The bounded layout popover scrolls its own
  focused control into view across Radix's Tab loop, preserving that loop and
  default behavior for Popovers without the optional callback.

The Tool recovery and scrolling changes were included after the minimum-window
Browser Mock checks exposed unreachable tools and offscreen keyboard focus.
They do not move a Tool automatically or change Workspace, Tab, source or native
ownership. Shared product/architecture status is synchronized by the subsequent
combined WP14 integration; this record qualifies only this frontend slice.

## Automated verification

| Check | Result |
| --- | --- |
| `bun run build` | Passed; `dist` contains no Browser Mock recording |
| `bun test tests` | 2794 passed, 0 failed; 43292 assertions across 241 files |
| Focused popover/Workbench suites | 25 passed, 0 failed; 154 assertions |
| Focused tree/layout-hint/recovery suites before the popover follow-up | 34 passed, 0 failed; 357 assertions |
| `git diff --check` | Passed |

The build retains the existing Vite large-chunk advisory. No Rust, generated
wire, dependency or lockfile changes are part of this slice; Cargo was not run.
The earlier independent frontend review reported no remaining P1/P2 findings and
matched all fifteen pre-documentation file hashes.

The regressions were observed failing before their fixes: an explicitly revealed
Explorer stayed suppressed at 400px; Down six selected the correct tree row but
restored `scrollTop` to zero; and Radix's last-to-first focus loop retained the
old popup scroll position. Tests cover explicit move, side-panel order,
retained editor DOM/content, no automatic move, mixed tree-row heights, an
initially unmounted final row, both focus-loop directions, and unchanged default
Popover behavior. HappyDOM measurements are injected to test the state/event
chain. Its native-button default activation is represented by Enter plus the
corresponding `detail=0` click; these tests do not establish browser geometry.

## Observed Browser Mock presentation

IAB inspection completed on 2026-11-02 at 10:59 UTC against the same source
manifest. The Vite server used the all-formats development selection and its
runner configuration loader. The fixture query was:

```text
?storageBrowser=mock&storageBrowserScenario=openCopy&openCopyProtocol=ftps&layoutHints=1
```

| Viewport and modes | Observed result |
| --- | --- |
| 1280×720, System / Light / Dark | Root and expanded-directory hints displayed; ambiguity retained full title and `aria-description`; Enter collapsed the directory and removed the hint without Open |
| 400×270, System / Light / Dark | Explicit Move Explorer to Bottom Panel retained the seeded File/Run and Editor restore strip |
| 400×270, keyboard tree navigation | Down six scrolled the focused `layout-table` row into view; Right exposed its hint within the 22px directory row |
| 400×270, Customize Layout | Fifteen Tab steps and reverse Shift+Tab wrap kept focused controls visible; Escape returned focus to the Customize trigger |

The temporary viewport override was reset and the final observed viewport was
1280×720, with the explicitly moved Explorer still in the bottom Panel.
Accessible names and descriptions were inspected in the DOM. VoiceOver audio
was not exercised. These observations are Browser Mock presentation evidence;
they do not qualify native backend production, native App behavior, protocol
requests, remote table reading or WP14-4 owner acceptance.

The source/test logs were retained locally as `prisena-layout-popover-scroll-*`,
and the bounded IAB observation as `layout-ui-visual.json`; the durable facts and
scope are recorded here without depending on those temporary files.
