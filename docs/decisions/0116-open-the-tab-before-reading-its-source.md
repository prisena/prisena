# ADR-0116: Open the Tab before reading its source

- **Status:** Accepted by the owner's 2026-09-08 request; implemented behind frontend/build and Browser Mock gates. Native WKWebView lifecycle acceptance pending.
- **Supersedes:** ADR-0051's placement of source Open progress in a compact global status row.
- **Relates to:** ADR-0018, ADR-0050, ADR-0051, ADR-0075, ADR-0092.

The owner asked for the requested file's Tab to appear before loading, with
loading inside that Tab and readings tied to the source. An Open owns no
Session before publication, so it gets a distinct Session-less Opening Tab
rather than a partial Session or a fake source Revision. The Workspace reducer
places it immediately through the ordinary Pane seam. Publication replaces its
exact slot, including a move or reorder made while reading, and never steals
focus back from another Tab. Accepted cancellation keeps the Tab until drain;
a failed Open leaves a closeable error on that Tab. Closing an active Opening
Tab requests the same native cancellation as its page action.

The page uses the existing identity bar, metric band, tokens, typography and
neutral card frame. Its activity line is indeterminate. Local metadata bytes
include pending requests and are labelled accordingly; they are not disk
throughput. Remote average download is received wire bytes divided by that
same operation's elapsed time, shown only after 250 ms. Phase counts describe
that phase; local standalone Parquet capture names its Row Groups. Read-budget
limits and memory allowances never appear as file totals. The existing native
poll cadence and cancellation/publication boundary are unchanged.

Names, paths and whether the read is remote are presentation hints carried
from the surface that asked, never derived from progress. A native picker
supplies its filename only once Open resolves, so the pending Tab uses the
selected format's label until then; a table member is unnamed for the same
reason but is not waiting on a picker and does not say it is. Root picking is
discovery rather than a source Open and creates no Tab. Browser fixtures
verify the presentation and reducer lifecycle, not native parsing, I/O or
throughput.

## Revisions on the same day, from review

The Open a Tab can be asked to stop is any Open that has started, not one that
has been polled. Cancellation was gated on a progress snapshot, which is at
best 250 ms away, is seconds away for a remote Explorer activation that probes
before registering, and never arrives at all in the Browser Mock — so both
affordances were dead exactly when abandoning an Open is worth doing, while the
Tab's ✕ still announced itself as Cancel. Native answers `false` for a request
it has not registered, which a caller cannot tell from a refusal, so a
cancellation asked for before registration is held and re-asked on the first
poll. The Browser Mock now models cancellation, because two affordances that
only a native run can exercise are two affordances the required visual check
cannot see.

Moving an Opening Tab is part of this decision, so the Workspace action seam no
longer refuses Tab and Pane moves while an Open runs. Those four transitions
touch nothing native; refusing them left the strip offering a drag, drawing its
drop highlight, and discarding the gesture on release.

A failed Open states its reason on its Tab and is announced once from the
Shell. The page renders only while its Tab is active and its own copy invites
the reader to switch away, so the Tab cannot be the only place the failure
exists. Where the origin can be replayed — an Explorer entry, a latest
Revision, a generated output, a table member — the failed Tab offers Retry,
which is another Open rather than a resumed one. A picker's request is its
dialog and has nothing to replay.

Elapsed is stated against the Open deadline in force when the attempt started.
That deadline is a real bound rather than an estimate: an attempt that reaches
it fails rather than loading partially. The setting is `nextOpen`, so the value
is captured at start and a later edit never restates a running attempt's bound.
Which readings an Open has is settled by the request, so a remote read shows
its four readings from the first frame with unread values as `—`; deriving the
set from the ledger redrew the band mid-read and moved the page's one control.
A phase count that is trivially satisfied is not a reading: the page holds the
last count that meant something rather than showing `1 / 1` through validation,
admission and publishing, or letting `60 / 60` appear to fall back to `1 / 1`.

Still refused, and for the same reason as before: no phase rail, no determinate
activity line, no `role="progressbar"`. The phase set varies by format — a
local standalone Parquet capture emits two of the six — so a fixed rail would
show steps that never light and a total the renderer cannot know. Unit totals
are per phase, not per Open, so a determinate line would fill and reset up to
four times. Under reduced motion the line is removed rather than frozen at full
width, which would read as completion.
