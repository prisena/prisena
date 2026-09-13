# ADR-0132: Filter a picture's rows as a subject, on the target's scale

- **Status:** Accepted and implemented in the working tree on 2026-09-12
  (Phase 13, Package D of `docs/QUICK_LOOK_LANDING_PLAN.md`), on the owner's
  decision of the same day: "D 用整表的色标，进线协议，启动吧".
- **Amends:** ADR-0087's subject list (the target subject may carry a row
  filter) and Phase 12's Q5 (the partition filter existed only in the `all`
  state, as a view over the drawn account); ADR-0131's count of injection
  points (four became three).
- **Preserves:** The two states of detail per subject, the even-share colour
  rule, the retained zero-I/O projection, typed identities, ADR-0129's scope
  strip and ADR-0131's grid.

The review of 2026-09-12 found that a table of more than 2,048 partitions had
no way from the matrix to one partition: the filter lived in the `all` state,
and `all` is refused above 2,048 rows, so the reader was left with twenty-four
folded ranges and no way in. The two-state rule forbids a third state that is
both elided and partially filtered. What it does not forbid is a different
subject.

## Decision

**The filter is a subject, never a state.** `QuickLookSubject::Target` carries
an optional `rowFilter` — trimmed, at most 128 bytes, refused when empty or
over the bound — and a filtered target is a subject of its own with its own
folded and `all` accounts, its own remembered expansion and its own bounds. The
wire is byte-identical to before when no filter is set. Typing a filter changes
which subject is drawn; it never changes the state of one.

**The shared projection applies it, so no format can ignore it.**
`Projection::finish` takes the request and, before folding and bounds, keeps
the rows whose label contains the filter case-insensitively together with
their cells, and keeps every column head with or without surviving cells, so
the column set is stable across filters. Coverage and bounds are computed on
the filtered set: that is the exit for a table whose whole `all` was refused.
The wire is format-neutral; only Paimon's card offers the control today.

**Colour reads the whole target.** A filtered account publishes `rowFilter`
(`text`, `matched`, `of`, as member counts before folding) and `scale`: the
null-preserving sum of every source cell's load and the count of occupied
member crossings of the whole target. `evenShare` reads `scale` when it is
present, so a filtered picture's cell colours, its legend's 1× and its column
lines' ratios are the same numbers the unfiltered picture shows; only bar
lengths follow the drawn account. `scale.crossings` counts occupied crossings
rather than the rows × columns rectangle, because only that definition keeps a
narrowed sparse picture's colours identical to the whole one's. The column
totals' footer names the subset ("1 of 2 partitions matching “east”"), and the
revision map's scope strip keeps the revision's own Active files and Stored
bytes from `scale` (ADR-0129).

**The filter lives on the Tab.** `InspectorUiState.quickLookRowFilter` holds
the text per target, set by `setQuickLookRowFilter`; the host draws the input
from it at once, asks for the filtered subject after a 150 ms rest, and keeps
drawing the previously drawn account until the filtered one lands, so a
keystroke never blanks the picture. The Session keeps at most eight filtered
target accounts, evicting the oldest; unfiltered subjects are never evicted.
The Outline ring resolves the filtered subject.

**The control is always there.** The input renders in both states, and a
filtered account with no rows still draws the picture — the controls row with
the input in its usual place, the head row with every column head, the
account's own no-match sentence (`quickLook.noMatches`, composed from its axis
word) where the rows would be, and the column totals, which are then empty
sums — so the DOM shape and the input element are identical across the match,
no-match and cleared transitions and a reader never loses focus mid-word. A
filtered account's heads obey the margins rule: each is the null-preserving
sum of the cells the account draws for it, so a column no surviving row
crossed reads zero, and the decoder refuses a filtered account whose heads
disagree with its cells. A card whose account is `notRetained` still draws the
lineage it carries above the stated reason, and asks the absent question.
Paimon's bucket heads are labelled `Bucket {id}` on the wire, with the id as
the short form, so the shared wording names them in full.

## Consequences

- ADR-0131's `rows` injection point is gone: nothing narrows rows on the
  client any more. The shared picture offers `layout`, `cellReadings` and
  `controls`.
- The Session's picture cache can now hold accounts a reader typed into
  existence; the eight-entry cap bounds it.
- Every format's target answers a filtered request the same way; a format
  whose card wants the control needs only to draw the input and ask.

## Validation

Frontend build, 1,721 tests and `git diff --check`; rustfmt, 826 Rust tests
and workspace Clippy with warnings denied. Browser Mock on the illustrative
table: typing "east" leaves one row whose cell keeps the exact fill it had
before, the legend still reads "1× is 40.2 KiB per Partition × Bucket", the
footer reads "1 of 2 partitions matching “east”", the scope strip keeps
"Active files 2 · Stored bytes 80.3 KiB", and the input keeps its focus and
text; the bucket heads read "Expand Bucket 0". Typing "west" lists Bucket 0 at
0 B and 0.0× beside a 0 B footer (the first landing listed the whole table's
80.3 KiB there; the Mock fixture had not re-summed its heads, the native
projection always had). Typing "zzz" keeps the same input element focused,
draws the head row, "No partitions match this filter." inside the box and
zero column totals under "0 of 2 partitions matching “zzz”"; clearing returns
both rows with focus still in the input. Not verified: the
native app and WKWebView, `Load all` on a filtered subject of a table large
enough to fold (the fixture has two partitions), the eight-entry eviction under
real typing, and a `notRetained` account in the Mock (its fixture cannot cut
the layout; the native half is the Rust test and the frontend half a static
render).
