# ADR-0178: Browse a Page's complete bytes in fixed windows

> [!NOTE]
> [ADR-0193](0193-allow-retained-byte-window-projections.md) also admits a
> byte view backed by a retained projection. Its original fixed-window wire,
> bounds and provenance remain; existing live byte reads keep source checks.

> [!NOTE]
> **Schema 3 gives way to schema 4 under
> [ADR-0182](0182-read-a-runs-evidence-on-its-page-and-retire-the-run-result-tool.md).**
> The closed View set drops `runResult`, and a schema 1, 2 or 3 document is
> read as schema 4 without it. Implementation pending.

- **Status:** Accepted and implemented 2026-10-12. The Rust, Worker, Host
  and Bun gates pass, and so does a Browser Mock walk in light and dark at the
  default, wide and minimum windows. A native WKWebView walk of a Page's
  bytes and the Selected bytes Tool is the owner's acceptance step
  (`docs/LOCAL_ACCEPTANCE.md`).
- **Date:** 2026-10-12
- **Decision owners:** Repository owner, who asked for complete binary
  browsing of a physical Page in issue
  [#642](https://github.com/prisena/prisena/issues/642) and left the
  interaction, window size, sources and decoded scope to this design. On
  seeing the first version, a sixteen-row card on the Page, the owner asked
  for its shape: "Page页里是前面少部分的预览，然后点击打开之后进入完整数据流量查看，
  可以自定义转换2进制和16进制，可以看ASCII和解码后结果，通过颜色分辨不同的部分" — a
  short preview on the Page, an Open into the whole byte stream, hexadecimal
  or binary at the reader's choice, ASCII and what the bytes decode to, and
  the parts told apart by colour. On the second version, a Bytes page of one
  card with its inspector under the grid, the owner asked: "Selected byte
  这个部分可以放在bottom栏里设计一下可以好看一点对齐当前的设计语言，bytes页面可以更大一点覆盖整个页面" —
  the selected byte in the bottom Panel, drawn in the Workbench's own
  grammar, and the Bytes page covering the whole page. Of the shapes offered,
  the owner chose a Bytes page that fills its pane as the Query editor does,
  and a Tool in the bottom Panel. On the third, whose Tool read the bytes
  from one selected byte at every width, the owner asked: "现在数据只能点一个byte吗
  应该是可以选择一个区间吧 是一个数组，因为很多数据类型是占多个byte，选择的部分也应该根据选择的长度来进行展示，一个byte
  显然不可能是int64" — a span of bytes selected, and read as what its length
  holds, since one byte is never an int64. On the fourth, whose drag selected
  the bytes it swept, the owner asked: "我还是没办法点多选？然后还有就是拖动的时候会触发选中，这些byte应该只能按才对"
  — several bytes selected by clicking, and bytes selected only by pressing
  them, never by dragging over them. On the fifth, whose bytes were only
  pressed, the owner asked: "现在bytes的页面 还是不能通过拖动的方式来选择多个byte" —
  several bytes selected by dragging across them. A drag sweeps again, but
  only past a threshold a click's tremor does not reach and only while its
  button is held. On the sixth, whose page stated its subject in a line of
  words and its parts by colour squares, the owner asked:
  "现在bytes页面的设计语言没有对齐现在整体的图标，尝试重新设计一下" — the page in the
  Workbench's marks, as every other page and Tool states its subject and
  its parts. On the seventh, whose instrument sat in a bordered box of its
  own and drew each byte as a raised key, the owner asked:
  "现在bytes页面的设计语言还是没有对齐 有外部一层框，样式还是不太一样，单个byte有3D效果，尝试重新设计，使样式可以对齐现在的设计语言"
  — the page drawn as every other page is, with no frame of its own and
  flat bytes. On the eighth, whose selection was a wash little deeper than
  a part's tint, the owner asked: "选中效果有点不太明显，可以调整一下" — a selection
  that stands apart from the parts.
- **Supersedes in part:**
  - ADR-0041: "The first implementation retains at most 64 bytes for each
    hexadecimal sample" as the on-disk payload's only evidence, and its
    revisit condition's preference for "an opaque bounded detail cursor".
    Each byte view's first window replaces the 64-byte stored-payload prefix;
    the 64-byte prefixes of the codec-decoded sections stay.
  - ADR-0045: "retained 64-byte boundary, complete-Page deferral" among what
    it preserves.
  - ADR-0160: "at most 64 stored bytes" among its unchanged Page Detail
    evidence. Its detail read now also returns each view's first window and
    the Page header's fields.
  - The complete-Page rule the inspection contracts kept from archived
    ADR-0043: "a bounded byte window plus an opaque process-local
    continuation cursor", the WebView submitting "that identity and opaque
    cursor only".
  - ADR-0075: "Two surfaces are exempt on principle and close the set". A
    page's Bytes page is a third, a byte browser that fills its pane as the
    Query editor does.
  - ADR-0079's amendment, for the Bytes page only: "the byte card is
    **capped** at the pane rather than stretched to it". The Bytes page has
    no card; its grid takes the pane. The cap stands for every other byte
    viewer.
  - ADR-0045's fixed Tool set, as ADR-0158 renamed its Evidence Tool: a
    seventh Tool View, Selected bytes, follows Physical entries in the bottom
    Panel.
  - ADR-0173's and ADR-0174's Workbench State Document schemas (ADR-0173
    decision 1, ADR-0174 decision 8), and ADR-0174's default bottom Panel.
    The document is schema 3, and a schema 1 or 2 document is read and
    rewritten as schema 3 with the Selected bytes Tool beside Physical
    entries.
- **Preserves:** ADR-0041's structural-ordinal addressing, its refusal of a
  caller-selected file offset or byte range, its stream-level encoded
  provenance and its refusal of per-value byte spans; ADR-0041's 8 MiB Page
  Detail decode limit; ADR-0045's separation of Page Detail from Preview and
  Physical entries; ADR-0079's rule that the page never scrolls a byte
  viewer's extent; ADR-0034 and ADR-0035's pure Tool Dock layout interface
  and its fixed product set; ADR-0140 and ADR-0165's delegated source
  authority and descriptor reads; ADR-0142's live-read Jobs and their
  cancellation; ADR-0157's coverage stated only where it falls short;
  ADR-0158's Properties grammar, which the Selected bytes Tool speaks;
  ADR-0160's detail read on the Page's own page and its remote Read;
  ADR-0173's remembered presentation choices, its discarding of a layout
  with another View set and its refusal to overwrite a newer schema.

## Context

Since ADR-0041 a physical Page's on-disk payload has been evidence only as
its first 64 bytes, and the Page header not at all. The owner asked to see
the Page's real bytes whole: its header and its stored payload, each byte at
its file offset and its Page offset, in hexadecimal and ASCII, with any byte's
decimal and binary reading, reachable to its last byte and by offset, with the
loaded and total ranges stated and a compressed Page's on-disk and decoded
bytes kept apart. The issue left open where it is drawn, the window size and
cache, which sources it reads and whether the decoded bytes are browsable in
the first version.

Three constraints shape the reading:

- **A Page can be far larger than any response.** The Page Detail decode
  limit is 8 MiB, a Job's result allowance 2 MiB and the Document's `bytes`
  sample 1,024 bytes; parquet-rs writes Pages of about 1 MiB by default and
  nothing stops a writer from larger ones. Complete must mean reachable, not
  sent at once.
- **The WebView never names file bytes.** ADR-0041 refused a WebView-chosen
  path, file offset or byte range, and the archived ADR-0043 proposed an
  opaque continuation cursor for a future complete-Page reader. A
  continuation cursor reaches byte *n* only after every window before it,
  which defeats going to an offset in a large Page.
- **A compressed payload has two offset spaces.** Its bytes on disk are an
  opaque stream; its sections (level streams, values, dictionary) exist only
  once decoded, at offsets of the decoded payload. Mixing the two would
  project decoded boundaries onto compressed bytes, which ADR-0041 forbids.

Four more shape the presentation the owner then asked for:

- **A Page's page has many accounts.** A whole byte browser among them is
  either too small to browse or crowds out the rest; the first version's
  sixteen rows were both.
- **The decoder knows where the header's fields are.** The private Thrift
  decoder behind `page_header.rs` reads the header byte by byte and never
  reads ahead, so decoding the header bytes the detail read already holds a
  second time, while counting what each field consumes, states each field's
  bytes exactly. That is the decoder's observation, not an inference.
- **Nothing states a decoded value's bytes.** Level and value streams decode
  as streams; no decoder states which bytes one value took (ADR-0041,
  ADR-0045), so what they decode to stays a fact of the whole section.
- **The parts were not told apart.** The first version drew repetition and
  definition levels in one violet, and the header in the accent blue of the
  selection.

Two more shape where the selection is read, from the second version:

- **A card framed an instrument.** One card capped at the pane spent a
  subject bar, a card head and the card's padding on a page whose one subject
  is the grid. At the default window its inspector, a band under the grid,
  took a third of the grid's rows.
- **The Workbench already states a subject's facts.** The Properties Tool
  lists the routed subject's facts in balanced groups tinted by what they
  describe (ADR-0158). The inspector stated the same kind of facts in a
  grammar of its own, inside the page.

And one more shapes what it is read as, from the third:

- **A number is as wide as its bytes.** The third version selected one byte
  and read the bytes from it at every width: an int64 of that byte and the
  seven after it, a varint wherever one happened to end. Which bytes made a
  number was the reading's choice, not the reader's, and nothing on the grid
  showed them. Most of what a reader looks for in a Page — a little-endian
  length, a dictionary index, a float, a header varint — is several bytes the
  reader can point at.

Building it surfaced two defects the design depends on. The Worker's
random-access Page Detail did not apply the 8 MiB decode limit before loading
the payload, so a large Page asked for one range past the read's range bound;
and the Parquet reader closed a Session's later live reads after any failed
read, so a canceled, timed-out or budget-limited read made the Session report
its file as changed.

## Decision

### 1. A `bytes` block is a subject's bytes, in views read by fixed windows

The Document's `bytes` block stops being a bounded sample. It holds one to
four **byte views** of one subject, such as its bytes as stored and as a codec
decodes them, and a page holds at most one `bytes` block. Each view states its
`label`, the name of its own offsets (`offsetLabel`), its `length`, the source
position of its first byte when the view is the source's own bytes in order
(`fileOffset`, absent for derived bytes), at most 16 named `ranges` in order
and apart, and either:

- its `firstWindow`, the bytes the page's read already holds, and a `read`,
  the live read that returns any other window;
- its whole self in `firstWindow`, when it is one window or shorter; or
- an `unavailable` reason, with no bytes and no read.

A range may state up to eight **facts**: what the producer decoded the whole
range to, each a label and a scalar value or an absent value with its reason.
A view may state up to 64 **fields**: the fields of a structure the producer's
decoder read from the view, each with its name, its depth (one to eight), its
offset and length and, for a field that holds one, the scalar value read, in
order and apart, each inside one range. Facts and fields are never a share of
a stream a decoder read as a whole.

Every view is read in one fixed grid of windows of **16 KiB**
(`BYTE_WINDOW_BYTES`): window *k* holds the view's bytes from *k* × 16 KiB,
the last what remains. 16 KiB is 1,024 rows of sixteen, about 32 KiB of JSON
hexadecimal: far under every response bound, and few enough Jobs per Page that
reading on scroll stays cheap. The value `hex` keeps its 1,024-byte bound.

### 2. A window is named by the Worker's request and its place in the grid

A view's read receives `DocumentBytesRequestV1 {request, window}` and answers
`DocumentBytesWindowV1` (`prisena-document-bytes-v1`): the window, the view's
length as the read found it, and exactly that window's bytes in hexadecimal.
The `request` object is the one the Worker minted in the view; the WebView
adds only the window's ordinal. The Worker resolves the subject from its own
retained structure, refuses a window the view does not have
(`invalidByteWindow`) before reading, and reads only inside the subject. The
WebView never sends a file offset or a byte range; a reader's typed offset
becomes a window ordinal and a position inside the window it returns.

This replaces the opaque continuation cursor. A window ordinal is no more
authority than a cursor: it addresses only the producer's own grid over a
subject the producer identified, never the file; and unlike a cursor it lets
the reader go to any offset in one read. The read is stateless: there is no
cursor table, no expiry and no Worker cache, and each window is one ordinary
live-read Job with the Session's authority, Revision checks on both sides,
cancellation and the live-read budget.

### 3. A physical Page has its bytes on disk and, when compressed, decompressed

The Parquet adapter's Page detail read returns a **Bytes** block:

- **On disk**: from the Page header's first byte through the stored payload's
  last, counted in Page offsets, each byte also at its file offset. The header
  is one range; a payload stored as it decodes is tinted section by section;
  a codec-compressed payload is one opaque range under its codec, except a
  Data Page V2's level streams, which the format stores uncompressed ahead of
  the compressed values.
- **Decompressed**, only when a codec was applied: the codec-decoded payload
  the layout's sections partition, counted in payload offsets, with no file
  offset. A payload Page Detail does not decode (past the 8 MiB limit, an
  Index or unknown Page, a decoding failure) is the view's `unavailable`
  reason, stated as the decoder found it.

Each range states what Page Detail decoded it to: the header its Page kind,
length and field count; a compressed payload its codec, its stored bytes of
the decompressed and its compression ratio; a level stream its encoding and
maximum level; a value stream its encoding, physical type, declared values
and, for a Data Page V2, declared nulls; a dictionary its encoding, physical
type, entries and whether it is sorted; payload bytes no section covers that
they are in none.

Both views' first windows come with the detail read, so an opened Page draws
its first 16 KiB with no further Job; `parquet.page-bytes`, a new live-read
Function addressed by `{rowGroup, column, page, view}`, returns the rest. A
decompressed window decodes the Page's payload again within the 8 MiB limit
and keeps nothing afterward. For a Page past the decode limit, Page Detail
reads only its header and its first window, so a large Page is browsable as
stored without ever being read whole.

### 4. The Page header's fields are where the decoder read them

The On disk view states the Page header's fields. After the detail read has
checked the header, `page_header.rs` decodes the header bytes the first window
already holds a second time through a recorder that counts the bytes each
field consumes: the structure each field is in, its Thrift name or, for a
field the format does not define, `Unknown field {id} ({wire type})` as one
field however it nests; its value as the decoder read it, an enum by name and
number, a binary by its length; and each structure's stop byte. The second
decoding reads no source byte and changes nothing on the scan path.

The recorder fails closed: the fields are not stated, and the header's
`Fields` fact says why, when the header runs past the first window, when the
decoder's reads were not the ones the recorder followed, when a field's wire
type is not its definition's, or when the header has more than 64 fields.
When the bytes the window holds are not the header the read checked, the Page
changed under the read and the read fails as it does for any changed Page.

### 5. The Page previews its bytes, and its Bytes page browses them whole

**On the Page's page** the block draws as a **preview**: a line naming each
On disk part by its mark with its size and its marked facts (below), one
more line per other view, and the
On disk view's first 64 bytes under the Bytes page's head, sixteen to a row
(eight when narrow), each in its part's tone, a header's fields in two
alternate shades. It reads
nothing; its coverage is `First 64 B of n` when the view is longer. Its
chevron opens the Bytes page; a part opens it with the part selected and a
byte with that byte selected. A **Bytes** read in the Page's subject bar,
after Physical entries, opens it too.

**The Bytes page** is the page's route with one level more, `view: "bytes"`
on its File Route: `… › Page #1 · Data Page V2 › Bytes` in the breadcrumb,
`Page #1 · Bytes` in Quick Access and the Back and Forward menus, its own
history visit and scroll. It is not a second address of the Page, the
argument ADR-0160 made against a Detail page: it shares the page's id, so
Properties, Physical entries, the Preview Tool, the Outline row and the
page's detail read keep following the page, and its crumb names what it shows,
as ADR-0045's Stored payload did. A page whose detail read has not delivered
its bytes, a remote Page before its Read, is an account page that shows that
read's card in the browser's place.

Its page is an instrument that fills its pane, as the Query editor does,
with no card, and it is drawn as every page is (ADR-0156) rather than in a
frame of its own: nothing elevated, one section rule, and what it says on
the page's text edge. Its head is the page's own identity bar, as the page
draws it: the bytes mark in the page's tone, the block and the view it shows
as the eyebrow (`Bytes · On disk`), the page's name and its kind's tag; after
it, as the page's reads are drawn, a **Selected bytes** read that shows the
Tool (decision 6). Under it, one section that opens on the section rule, in
order:

- a toolbar: the view (On disk or Decompressed), how bytes are drawn (Hex or
  Binary), whose offsets (the view's or the file's), each captioned as a
  picture's readings are — the captions dropped where they would push the
  next control to a line of its own — and an offset field taking a decimal
  or a `0x` hexadecimal offset in those offsets;
- the parts: a strip of the whole view, drawn as a picture's bars are, one
  fill per part with a mark over the selection, and a legend whose every
  entry selects its part whole. An entry names its part by the part's mark,
  drawn in its tone, the entry itself unframed and unfilled until the
  pointer is on it, as a picture's references are: a header read field by
  field by `{ }`, repetition and definition
  levels by the REPEATED and OPTIONAL cardinality marks they record, values
  by a value's mark, a dictionary's entries by an enumeration's, and bytes
  no decoder tells apart (a compressed payload, unmapped bytes) by the bytes
  mark. Its label and extent follow, then the facts the producer stated
  that carry a Storage mark — a codec, an encoding, a type — as the tags
  they are on every other surface. The page's preview, its picture of its
  bytes and the Selected bytes Tool name each part by the same mark;
- the grid, in the rest of the pane, drawn as a page draws a listing: a
  head band in the page's tone, one offset column with its words on the
  page's text edge, the bytes and their printable ASCII, a hairline between
  the three and no frame, as many bytes to a row as the pane's width allows —
  sixteen, eight or four in hexadecimal, in groups of eight; eight or four in
  binary, in groups of four — each a divisor of a window, so every window is
  whole rows. A byte is flat: its part's tone on a 10% tint of it (18% for
  every other header field), the tint running unbroken across a group and
  down the rows, never a key of its own. Only the rows in sight are drawn;
  past what a browser can draw the body scrolls on a scale, so every row
  stays reachable. Hovering a byte of a header field outlines the field, one
  run of its bytes in each row and group. The offset column's rule runs on
  to the section's foot, so a short view's rows stop where its bytes stop,
  on the page's surface rather than inside a frame that claims more;
- a status strip, as a listing ends in: how the rows are laid out, the
  window being read, a failure with its Retry, or a read waiting for the
  Session's Query, and at its end the view's coverage and provenance chips,
  as an account's foot states its provenance.

The grid is the only scroller; the page itself does not scroll, unless the
pane is too short for the heading, the toolbar, the parts, the status strip
and five rows of grid, where the page scrolls rather than hide the grid.

The reader selects bytes by pressing them, as items in a list are
selected, and by sweeping across them. A press selects one byte; Shift or ⌘
with a press selects every byte from where the selection began through the
pressed one, so several bytes are one click apart; Control with a press stays
the secondary click. A press held and moved more than five pixels from where
it went down sweeps: every byte from where the selection began through the
byte the pointer reaches — the one it is over, or else the nearest in sight
in the column it was pressed in, hexadecimal or ASCII — until the button is
released. The tremor of a click, on a trackpad above all, stays inside the
five pixels and selects the pressed byte alone; a pointer moved with no
button held selects nothing, and a move that reports no button held ends a
sweep whose release the window never heard. Held past the rows' top or
bottom, a sweep scrolls the grid, from a crawl just past the edge to faster
the farther past, and stops when the pointer comes back among the rows or
the button is released; a byte the pointer pressed or swept is in sight
already, so selecting it never scrolls the rows from under the pointer. The
sweep follows the pointer on the window, as a sash drag does, since an
embedded browser does not reliably keep pointer capture once the pointer
leaves the grid. A selection is always one span: a number is
read from bytes that follow one another. The arrow keys, Page Up and Down,
Home and End move the byte the reader is at, and with Shift carry the
selection with it; with the platform's modifier Home and End reach the view's
ends; Escape keeps only that byte, and the platform's modifier with A selects
the whole view. The selection is drawn as
a selected table row is, a wash with an accent edge: the editor's selection
wash in place of each byte's part tint, the region it covers outlined in
accent wherever a byte beside it is outside (in the hexadecimal closed at
each group, as the group's gap is), and the byte the reader is at in solid
accent. The grid states it to assistive technology as a multi-selectable
grid's selected cells.

The block reads one window at a time: the window of the byte the reader is
at, then those of a short selection's first and last bytes, then the others
in sight, once scrolling rests. These reads are the reader's own browsing of the
block, like paging a table, and follow every live-read rule: none while the
Session's Query holds its lane, none once the Session is lost, and a refusal
or failure stated in place with a Retry. A byte not read is drawn as dots,
never as a value. The block holds at most 32 windows (512 KiB) and lets go of
the least recently read windows not in sight. A remote Session reads its
Page detail only on the page's Read, as before; browsing the bytes that read
delivered reads further windows.

The heading states coverage only where it falls short: `n of m loaded` while
part of the view is held, nothing once all of it is, and the reason for a view
that cannot be read.

How bytes are drawn and whose offsets are remembered presentation choices
(`workbench.bytes.base`, `workbench.bytes.offsets`, ADR-0173). Where the
reader was — the view, the selection and the top row — is kept for the 64
most recent pages over every Tab, by Tab, Session and page, so Back, Forward
and the preview return to it; it holds no bytes, and the windows in sight are
read again on return.

### 6. The selection is read in the Selected bytes Tool

The Tool Dock's fixed set gains a seventh Tool View, **Selected bytes**,
which the default layout puts in the bottom Panel after Physical entries. It
is offered only on a page's Bytes page whose page holds its bytes, and
entering such a page reveals it wherever the reader docked it, as the results
route reveals Run Result. It states the selection in the Properties Tool's
grammar (ADR-0158): an identity line naming the view, the selection's offsets
and the page, then balanced groups:

- **Selection**, tinted in the hue of the part that holds it, and plain
  across parts: its first and last offsets in the view's offsets and the
  file's, its length and the parts it is in. One byte is stated in
  hexadecimal, decimal, binary and octal and as a character; a span as its
  first eight bytes in hexadecimal and, up to 64 bytes all read, as UTF-8
  text, quoted, or that it is not UTF-8 text;
- **Read as, little-endian**, in no part's hue, because a reading is the
  reader's and never the bytes' structure: the numbers exactly the
  selection's length holds — one byte an int8 or uint8, two an int16, uint16
  or float16, four an int32, uint32 or float32, eight an int64, uint64 or
  float64 — and, when the selection is exactly one unsigned LEB128 varint of
  at most ten bytes, that varint and its zigzag. Any other length is one line
  naming the lengths that read as numbers. A reading of bytes not all read
  yet is a dash; its reason is the row's tooltip and its words for assistive
  technology;
- what a decoder says the bytes are: when one header field holds the
  selection, the **Header field** — its path, value and bytes; when the
  selection reaches the header, the **Header fields**, every field of the
  header indented by depth with the one holding the selection marked, each a
  button that selects the field's bytes whole; then the facts of every part
  the selection is in, or that no decoder states what its bytes are.

For a selection in levels or values, **Show decoded entries** reveals the
Physical entries Tool, which holds what they decode to.

The page and the Tool share one presentation-only channel per Tab. The page
publishes its view, the selection's first and last bytes and its first 64
bytes (`MAX_SELECTION_BYTES`), `null` for a byte not read yet — and no bytes
for a view the producer cannot read, whose reason the Tool states — and
clears only its own selection when it goes. The Tool's one request is to
select a span, which the page clamps to its view and carries out as the
reader's own selection, so the page stays the selection's one owner. The
channel holds no window, performs no read and is never persisted, and the
Tool states only the selection of the page the Tab shows: another page's or
Session's is no selection.

### 7. The Workbench State Document is schema 3

The remembered layout names Views from a closed set, and ADR-0173 discards a
layout of another set whole, presentation choices with it. So the document
becomes schema 3, whose set includes `selectedBytes`. A schema 1 or 2
document is read as schema 3 with the Selected bytes Tool inserted right
after Physical entries in whichever Region holds it, keeping every placement,
size, collapsed View and presentation choice; the next write replaces it as
schema 3. A schema 2 document that already names the Tool is damaged and
discarded, as any malformed document is. The build before this decision reads a schema 3
document as newer and leaves it untouched (ADR-0173).

### 8. A failed read closes live reads only when the source is gone

The Parquet reader marks a Session's live reads closed only on
`sourceChanged` or `objectUnavailable`. A canceled Job, a spent budget, a
timeout or an I/O failure fails that read alone.

## Consequences

The `bytes` block's wire shape changes for every producer; the Parquet Page
was its only one. The Inspection Document gains one request and one result
type, a view's fields and a range's facts, the model's `BYTE_WINDOW_BYTES`,
`MAX_BYTE_VIEWS`, `MAX_BYTE_FIELDS`, `MAX_BYTE_FIELD_DEPTH` and
`MAX_BYTE_FACTS`, the one-`bytes`-block-per-page rule, a `header` byte tone,
and Parquet one Function. The Workbench gains the `loaded` and `prefix`
coverage kinds, a File Route `view`, a third surface exempt from the account
grid, one hue per byte part (`--byte-header`, `--byte-repetition`,
`--byte-definition`, `--byte-values`, `--byte-opaque`), recorded with its near
neighbours in `docs/SEMANTIC_MARK_SYSTEM.md`, one mark per part (three Shell
marks admitted, and the byte grid `structure.stored-payload` bound as `bytes`,
recorded there too), and a seventh Tool View: the
wire's `WorkbenchViewId` and the remembered layout gain `selectedBytes`, and
the Properties Tool's balanced list serves both Tools that speak its grammar.
A remembered layout survives the upgrade with the Tool beside Physical
entries. The Browser Mock replays each view's first
window, fields and facts inside its recorded detail page and states that it
recorded no other window; the demo fixture's Pages are each one window, so
their Bytes pages are whole.

Reading stays bounded by construction: one window at a time per block, 16 KiB
per response, 512 KiB held per block, and a decompressed window at most one
8 MiB read and decode. Scrolling a remote decompressed view refetches the
stored payload for each window it reads; that is the price of keeping the
Worker free of a byte cache.

## Rejected alternatives

- **An opaque continuation cursor.** Reaching an offset would read every
  window before it, and a cursor table would add lifetime, expiry and
  ownership without adding authority.
- **Caller-chosen offsets and lengths within the Page.** Equally confined,
  but a byte range in the request is what ADR-0041 refused, and an arbitrary
  length gives up the fixed grid that makes windows cacheable and bounded.
- **A larger `bytes` sample.** No sample bound reaches a large Page, and the
  page response would grow with it.
- **The whole browser on the Page's page.** The first version: sixteen rows
  were too few to browse and too many beside the Page's other accounts.
- **One card capped at the pane, its inspector inside it.** The second
  version: the subject bar and the card's frame spent the page on chrome; the
  inspector, under the grid at the default window and beside it only past
  1,000 pixels, took the grid's rows or width, and stated a subject's facts in
  a grammar of its own beside the Properties Tool's.
- **A strip of readings under the grid.** One line holds an offset and a few
  readings, not the header's fields or a part's facts, and the window's foot
  is the Status Bar's.
- **The selection in the Properties Tool.** Properties follows the routed
  subject, the page, and keeps it while the reader moves through its bytes;
  a selection's readings among the page's facts would change the page's
  facts with every arrow key.
- **Reading from one selected byte at every width.** The third version: an
  int64 of the byte and the seven after it, a varint wherever one ended,
  each reading choosing its own bytes. A number the reader did not select is
  not one the reader pointed at, and nothing on the grid showed its bytes.
- **A sweep from the press's first pixel.** The fourth version: a drag
  selected the bytes it swept and scrolled the grid past its edge. Pressing a
  byte and moving off it, as a hand does on a trackpad, selected bytes the
  reader never pressed; a sweep now begins five pixels from the press.
- **Pressing only.** The fifth version's answer to the fourth: a span one
  click away with Shift or ⌘, and a drag selecting nothing. A span the
  reader can see is one gesture, and the owner asked for it back.
- **Bytes selected one by one, apart.** A ⌘-click that adds one byte, as a
  list adds an item, makes a selection with gaps, which no number is read
  from; ⌘ with a press extends the one span instead.
- **A side bar for the Tool by default.** Its readings are a short list in
  several groups, which balance over the Panel's width; the Panel is also
  where Preview and Physical entries, the page's other evidence below its
  accounts, already are. The reader may dock it anywhere.
- **Spans for each decoded value or level.** No decoder states them
  (ADR-0041); a value's bytes would be a guess drawn as evidence. The page's
  Physical entries already hold what they decode to.
- **Reading the header's fields from the source.** A second read could meet a
  changed file; the bytes the detail read holds are the ones it checked.
- **A heading of words and colour squares.** The fifth version's: a line
  naming the block and the page over the instrument, and a square of each
  part's colour in its legend, where every other page states its subject by
  a mark and every other surface names a codec, an encoding or a type by
  its tag; the owner asked for the page in the Workbench's marks.
- **An instrument framed as the SQL editor is.** The sixth version: the
  toolbar, the parts, the grid and its status line in one bordered box on
  the code surface, the toolbar on a band of its own, each legend entry an
  outlined pill and each byte a rounded tint with a darker line under it,
  apart from its neighbours; the view's chips sat in the subject bar. Every
  other page draws its evidence as a spec sheet, with nothing elevated, so
  the box was a second frame inside the page and each byte a key rather
  than a stretch of evidence; the owner asked for the page's own grammar.
- **A selection that is only a wash.** The eighth version: the accent's
  soft wash in place of a byte's part tint, a selected table row's fill
  without its outline. Among parts tinted 10% and 18% a span read as one
  more part, its extent unclear past the byte the reader is at; the region
  is outlined in accent as well, on the editor's deeper selection wash.
- **A Worker-side decoded payload cache.** It would avoid re-decoding per
  window but holds up to 8 MiB outside every Session's Retained Account; the
  first window comes with the detail read, and local re-reads are cheap.
- **Leaving the decoded payload out of the first version.** For the common
  compressed Page the on-disk bytes are opaque; the decoded payload is where
  its level and value streams are.

## Revisit conditions

Revisit the window size or the held-window bound when measured browsing of
large Pages shows read latency or memory the reader notices. Revisit the
Worker cache when remote decoded browsing is measured to refetch too much.
Revisit a second producer of byte views (another format, or the Column Chunk
as one extent) only with that consumer, keeping the Worker-minted request and
the fixed grid. Copying the selection, big-endian readings, numbers of
other lengths, a chosen row width and an interactive parts strip wait for a
reader who needs them. Revisit the Selected bytes Tool's place in the fixed
set if a second Tool
needs a page's selection; the channel then becomes the page's, not the
Tool's.

## References

- [Issue #642](https://github.com/prisena/prisena/issues/642)
- [ADR-0041: Add bounded Parquet Page Detail evidence](0041-add-bounded-parquet-page-detail-evidence.md)
- [ADR-0034: Adopt a presentation-only Tool Dock layout](0034-adopt-a-presentation-only-tool-dock-layout.md)
- [ADR-0045: Keep Page Detail inline and restore Physical entries](0045-keep-page-detail-inline-and-restore-physical-entries.md)
- [ADR-0075: Compose middle pages as an Account Grid](0075-account-grid-middle-page-grammar.md)
- [ADR-0079: The deepest account renders its window whole](0079-the-deepest-account-renders-its-window-whole.md)
- [ADR-0158: State the routed subject's properties in a balanced list](0158-state-the-routed-subjects-properties-in-a-balanced-list.md)
- [ADR-0160: Read a page's detail when it opens](0160-read-a-pages-detail-when-it-opens.md)
- [ADR-0173: Remember the Workbench layout and presentation choices](0173-remember-the-workbench-layout-and-presentation-choices.md)
- [ADR-0174: Let every Workbench boundary follow the pointer](0174-let-every-workbench-boundary-follow-the-pointer.md)
- [Plugin guide](../PLUGINS.md), [Inspection contracts](../agents/inspection-contracts.md),
  [Semantic marks](../SEMANTIC_MARK_SYSTEM.md)
