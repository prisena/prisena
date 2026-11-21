/**
 * The Parquet plugin's own messages, merged into the catalog when the plugin
 * is selected (`src/i18n/plugins.generated.ts`): its Open labels, its writer
 * options, its Quick Look picture and its Query setting.
 */
export const parquetMessages = {
  "failure.parquet.generatedReadbackMismatch": "Prisena read back different Parquet data than it generated. Check the destination and regenerate into an empty folder.",
  "failure.parquet.generationOutputMismatch": "The generated Parquet output did not match the requested files. Check the output folder and try again with an empty destination.",
  "failure.parquet.invalidProjection": "The requested Parquet page, column or Row Group is unavailable. Reopen the file and select an item from the current Document.",
  "failure.parquet.invalidSource": "Prisena could not bind the selected Parquet member to the source. Select the file again.",
  "failure.parquet.parquetCaptureFailed": "The Worker could not open this Parquet file. Check that the file is complete and valid.",
  "generator.formatParquet": "Parquet",
  "generator.options.rowGroupRows": "Row Group rows",
  "generator.options.pageKiB": "Page target (KiB)",
  "generator.options.pageRows": "Page target (rows)",
  "generator.options.compression": "Compression",
  "generator.options.dictionary": "Dictionary encoding",
  "generator.options.statistics": "Statistics and Column Index",
  "generator.options.offsetIndex": "Offset Index",
  "generator.options.bloomColumns": "Bloom filter columns",
  "generator.options.bloomFpp": "Bloom false-positive probability",
  "generator.options.uncompressed": "Uncompressed",
  "generator.options.snappy": "Snappy",
  "generator.options.zstd": "Zstandard",
  "generator.options.gzip": "Gzip",
  "generator.options.off": "Off",
  "generator.options.keyColumns": "TPC-H key columns",
  "generator.options.allColumns": "All columns",
  "generator.options.chunkStatistics": "Column Chunk statistics",
  "generator.options.pageStatistics": "Page statistics + Column Index",
  "generator.options.pageRequiresOffsets": "Page statistics and Column Index require Offset Index. Enable it or choose Column Chunk statistics.",
  "generator.options.parquetNote": "Page sizes are targets. Page statistics include Column Index; Offset Index and Bloom are separate controls.",
  "app.parquetFile": "Parquet file",
  "app.parquetExtensions": ".parquet · .pq",
  "workspace.openRowGroups": "Row groups",
  "workspace.openRowGroupsDetail": "Structure captured from this file",

  // Quick Look (ADR-0087). The card knows no format: every word below is a key
  // the account names, so any format's picture is the same component printing
  // different rows of this table. Head labels are never here — a column path is
  // evidence, and evidence is not translated.
  "quickLook.title": "Structure overview",

  // The two axes, as the format's own words. Singular names one head; plural
  // names the axis and the fold strip's offer.
  "quickLook.axis.rowGroup": "Row Group",
  "quickLook.axis.column": "Column",
  "quickLook.axis.page": "Page",
  "quickLook.axis.pagePosition": "Page position",
  "quickLook.axisPlural.rowGroup": "Row Groups",
  "quickLook.axisPlural.column": "Columns",
  "quickLook.axisPlural.page": "Pages",
  "quickLook.axisPlural.pagePosition": "Page positions",

  // What one cell counts, which is not the same as what the axes are.
  "quickLook.leaf.page": "page",
  "quickLook.leafPlural.page": "pages",
  "quickLook.leaf.file": "file",
  "quickLook.leafPlural.file": "files",

  // The word each format uses for the thing it counts. A Parquet page holds
  // values, not rows, and calling both "rows" is how a repeated column's page
  // came to look oversized.
  "quickLook.record.rows": "rows",
  "quickLook.record.values": "values",

  "quickLook.flag.dictionary": "dictionary",

  // The file's layout (ADR-0156), on a target's own page only. The footer
  // fields a region is located by are the format's own names, not copy.
  "quickLook.layout.title": "File layout",
  "quickLook.layout.fileBytes": "{bytes} B",
  "quickLook.layout.notDeclared": "{bytes} not declared",
  "quickLook.layout.lengthsNotDeclared": "{count} lengths not declared",
  "quickLook.layout.lengthsNotDeclaredOne": "1 length not declared",
  "quickLook.layout.stripLabel": "The file in byte order, {bytes} bytes",
  "quickLook.layout.segmentLabel": "{title}, {bytes} ({share})",
  "quickLook.layout.pointLabel": "{title} at byte {at}, length not declared",
  "quickLook.layout.open": "Open {name}",
  "quickLook.layout.ofRowGroup": "Row Group #{rowGroup} · {kind}",
  "quickLook.layout.ofRowGroups": "Row Groups #{first}–#{last} · {kind}",
  "quickLook.layout.version": "v{version}",
  "quickLook.layout.columnChunks": "Column chunks",
  "quickLook.layout.kind.magic": "Magic",
  "quickLook.layout.kind.pages": "Pages",
  "quickLook.layout.kind.bloomFilters": "Bloom filters",
  "quickLook.layout.kind.rowGroups": "Pages and bloom filters",
  "quickLook.layout.kind.columnIndex": "Column index",
  "quickLook.layout.kind.offsetIndex": "Offset index",
  "quickLook.layout.kind.footer": "Footer",
  "quickLook.layout.kind.tail": "Tail",
  "quickLook.layout.kind.undeclared": "Not declared",
  "quickLook.layout.bytes": "Bytes",
  "quickLook.layout.span": "{start} – {end}",
  "quickLook.layout.at": "At byte",
  "quickLook.layout.length": "Length",
  "quickLook.layout.lengthUnknown": "not declared",
  "quickLook.layout.holds": "Holds",
  "quickLook.layout.holdsChunks": "{count} column chunks' pages",
  "quickLook.layout.holdsChunksOne": "1 column chunk's pages",
  "quickLook.layout.holdsFilters": "{count} filters",
  "quickLook.layout.holdsFiltersOne": "1 filter",
  "quickLook.layout.holdsEntries": "{count} entries, one per column chunk",
  "quickLook.layout.holdsEntriesOne": "1 entry, for one column chunk",
  "quickLook.layout.holdsFooter": "FileMetaData v{version}",
  "quickLook.layout.holdsTail": "Footer length {footer}, then PAR1",
  "quickLook.layout.locatedBy": "Located by",
  "quickLook.layout.locatedBy.magic": "Fixed: the first 4 bytes",
  "quickLook.layout.locatedBy.pages": "ColumnMetaData.dictionary_page_offset · data_page_offset",
  "quickLook.layout.locatedBy.bloomFilters": "ColumnMetaData.bloom_filter_offset · bloom_filter_length",
  "quickLook.layout.locatedBy.rowGroups": "Each column chunk's ColumnMetaData, folded into a range",
  "quickLook.layout.locatedBy.columnIndex": "ColumnChunk.column_index_offset · column_index_length",
  "quickLook.layout.locatedBy.offsetIndex": "ColumnChunk.offset_index_offset · offset_index_length",
  "quickLook.layout.locatedBy.footer": "The tail: footer length (4 bytes), then PAR1",
  "quickLook.layout.locatedBy.tail": "Fixed: the last 8 bytes",
  "quickLook.layout.locatedBy.undeclared": "Nothing: no declaration covers these bytes",
  "quickLook.layout.count": "Count",
  "quickLook.layout.unknownLengths": "Length not declared",
  "quickLook.layout.locates": "Locates",
  "quickLook.layout.locates.tail": "The footer",
  "quickLook.layout.locates.footer": "The Row Groups and every structure they hold",
  "quickLook.layout.locates.rowGroups": "Their column chunks",
  "quickLook.layout.locates.columnChunks": "Each chunk's pages, bloom filter, column index entry and offset index entry",
  "quickLook.layout.locates.pages": "The data, one run per column chunk",
  "quickLook.layout.locates.bloomFilters": "One filter per column chunk that declares one",
  "quickLook.layout.locates.columnIndex": "Each page's statistics, one entry per column chunk",
  "quickLook.layout.locates.offsetIndex": "Each page's location, one entry per column chunk",

  // Why a subject has no picture: a retention bound stopped one of its axes.
  "quickLook.reasonNotRetained": "{axis} stopped at {limit} of {attempted}",

  // The fold strip: the whole of the two-states rule in four sentences
  // (ADR-0087, Phase 7). The first states what the fold did, on whichever axes
  // it happened; the offer names the true member counts, because "Load all
  // 24 × 12" on an account that folded 320 Row Groups into 24 ranges is the
  // wrong number in the one sentence a reader decides with. Nothing here says
  // "hidden": a folded picture is the whole layer, and its margins and totals
  // already count every member.
  "quickLook.foldRows": "{rows} {rowKind} drawn as {rowRanges} ranges · {columns} {columnKind}",
  "quickLook.foldColumns": "{rows} {rowKind} · {columns} {columnKind} drawn as {columnRanges} ranges",
  "quickLook.foldBoth": "{rows} {rowKind} drawn as {rowRanges} ranges · {columns} {columnKind} drawn as {columnRanges} ranges",
  "quickLook.loadAll": "Load all {rows} × {columns}",
  "quickLook.foldReading": "reading…",
  "quickLook.foldDrawn": "All {rows} × {columns} drawn. This tab remembers the choice until it closes.",
  "quickLook.foldRefused": "All of it is more than one picture holds: {axis} would be {attempted}, and {limit} is the bound. The folded picture stands.",
  "quickLook.foldFailed": "The whole layer could not be read: {reason}",

  // Reading the picture: the scale it is drawn on, the ends of the ramp, and
  // the caveat that ships with this palette rather than beside it.
  "quickLook.metric.bytes": "Bytes",
  "quickLook.metric.records": "Records",
  "quickLook.metric.deleteRecords": "Delete records",
  "quickLook.metric.leaves": "Leaves",
  // Colour reads each cell against the even share — what ONE member crossing
  // would carry if the layer's load were spread evenly — in doublings, clamped
  // to the chosen span. Yellow is even; the ramp cools below it and warms above
  // it. The share is stated per crossing rather than per cell because a folded
  // range stands for many members, and a range that stands for fourteen is
  // expected to carry fourteen shares.
  "quickLook.legend": "{metric} against the even share: 1× is {even} per {row} × {column}.",
  "quickLook.legendAbsent": "{metric} against the even share: nothing at this layer declares one, so no cell is coloured.",
  "quickLook.legendLowMark": "≤ 1/{factor}×",
  "quickLook.legendHighMark": "≥ {factor}×",
  "quickLook.legendLow": "1/{factor} of the even share or less",
  "quickLook.legendHigh": "{factor}× the even share or more",
  "quickLook.legendEven": "1× = {value} per {row} × {column}",
  "quickLook.legendNoEven": "no even share",
  "quickLook.emptyCell": "no load",
  "quickLook.colourCaveat": "Not colour-blind safe: red and green collapse under deuteranopia and protanopia, so every cell states its size on hover and the table below carries the value.",

  // The ⓘ beside the card's title, and the one sentence it prints that the
  // flow no longer does (ADR-0087, Phase 11). Every other paragraph behind it
  // is a key that used to render inline; this one is new because the legend it
  // replaces was three fragments — 1×, the low end and the high end — that only
  // read as a rule once they are one sentence.
  "quickLook.infoLabel": "About this picture",
  "quickLook.infoLegend": "1× is {even} per {row} × {column} · green at 1/{factor} of it or less · red at {factor}× or more",
  "quickLook.infoLegendAbsent": "Nothing at this layer declares {metric}, so no cell is coloured.",
  // A narrowed picture that matched nothing, said where the rows would be. The
  // axis word is the account's own, so the sentence names what was filtered
  // rather than leaving a reader to guess which axis the control narrows.
  "quickLook.noMatches": "No {rows} match this filter.",
  // The target picture's row filter, drawn above the card by the plugin's
  // Quick Look block: it names a narrower subject, never a state of one.
  // Said only where it is true: a filtered picture is a part of its subject and
  // is coloured on the whole of it, so a cell keeps its colour as the list
  // beside it shortens. Without this sentence the ⓘ's 1× would read as a share
  // of the rows on screen, which is the one thing it is not.
  "quickLook.infoFilteredScale": "Colour is read against the whole target, not against the {rows} that matched: a cell keeps its colour as the list shortens. The bars beside each head are still drawn against the heaviest one drawn.",

  // What the axes are, and when one of them is a reading rather than a layer.
  "quickLook.captionAxes": "{rows} down · {columns} across · one cell is one {leaf}",
  "quickLook.captionAxesSummed": "{rows} down · {columns} across · each cell sums its {leaves}",
  // Said beside the axes because it is the other half of reading a cell: the
  // two axes say where a cell is, this says what its colour means. It carries
  // its own separator because the two axis keys above are whole clauses a
  // language may punctuate its own way, and a card that joined them with a
  // dot of its own would be assembling a sentence outside the catalog.
  "quickLook.captionColour": "· Colour reads each cell against its even share: yellow is even, green is lighter, red is heavier.",
  "quickLook.classified": "{kind} is a reading of the {leaves} in this account, not a layer the source wrote.",
  "quickLook.notesCaption": "Folded or omitted in this account",
  "quickLook.marginRow": "Row total",
  "quickLook.marginColumn": "Column total",
  "quickLook.marginAll": "All",
  // The column totals read as a list beneath the grid, in the row margin's own
  // language, so the head of its last column has to name what the ratio is a
  // ratio OF. `1×` is the even share, which the legend above already defines;
  // this is the column heading for it and not a second definition of it.
  "quickLook.marginVersusEven": "vs 1×",
  "quickLook.reading": "{row} × {column}",
  "quickLook.drill": "Open {label}",

  // A column head is compact — the name's trailing segment, ellipsized — and
  // one click spells the whole nested name out down that one head. The label
  // names the column rather than the gesture's effect on the picture, because
  // what a reader is choosing between is columns and not widths.
  "quickLook.expandColumn": "Expand {label}",
  "quickLook.collapseColumn": "Collapse {label}",
  "quickLook.expandAllColumns": "Expand all columns",
  "quickLook.collapseAllColumns": "Collapse all columns",

  // A folded head. It stands for its members and opens nothing at all: the one
  // way past a fold is the whole layer, which the strip below the picture
  // offers once.
  "quickLook.foldedStands": "Stands for {count} {kind}",
  "quickLook.foldedOpensAll": "Stands for {count} {kind} · loads all of them and goes to the first",

  // The twin. The picture is the reading; this is the same account as values,
  // for a reader the palette fails and for anyone checking a cell.

  // The same leaf and record words as a control's label rather than as a word
  // inside a sentence. Separate keys rather than a capitalisation applied in
  // code, because which words a language capitalises in a label is the
  // language's decision and not a component's.
  "quickLook.leafTitle.page": "Pages",
  "quickLook.leafTitle.file": "Files",
  "quickLook.recordTitle.rows": "Rows",
  "quickLook.recordTitle.values": "Values",

  // Which node of the retained structure a picture was drawn for, in the words
  // the subject itself carries.
  "quickLook.subject.target": "This target",
  "quickLook.subject.rowGroup": "Row Group {rowGroup}",
  "quickLook.subject.columnChunk": "Row Group {rowGroup} · column {column}",
  // A narrowed target is its own subject, so it says which rows it is of and
  // how many of the target's they are: "3 of 512" is what tells a reader
  // whether the picture in front of them is most of the table or a corner of
  // it. The text is the reader's own, quoted verbatim.
  "quickLook.filteredSubject": "{matched} of {of} {rows} matching “{text}”",

  // Where a drill goes, as the destination's own coordinates. Separate from the
  // subject words above because they answer different questions: a subject says
  // what this picture is of, a destination says what opening this node opens.
  "quickLook.identity.rowGroup": "Row Group {rowGroup}",
  "quickLook.identity.columnChunk": "Row Group {rowGroup} · column {column}",
  "quickLook.identity.page": "Page {page} · Row Group {rowGroup} · column {column}",
  // A leaf column opens the Schema field page, so it is named by the field's
  // own id — the column's dotted path — and never by the ordinal the head was
  // drawn at: the ordinal is a position on this picture, and the reader is
  // being sent to a page that knows nothing about this picture.
  "quickLook.identity.column": "Column {fieldId}",

  // The two controls above the picture, and the sentence a metric no layer
  // declares has to state: a picture of nothing but empty cells has to say
  // whose reading is missing rather than look like a table with no rows in it.
  "quickLook.colourBy": "Colour by",
  "quickLook.spanBy": "Range",
  "quickLook.spanMark": "{factor}×",
  "quickLook.spanDescribe": "Red at {factor}× the even share or more, green at 1/{factor} of it or less",
  // Whether every cell prints its number beside its colour.
  "quickLook.numbers": "Numbers",
  "quickLook.numbersOff": "Off",
  "quickLook.numbersOn": "On",
  "quickLook.metricAbsent": "No {metric} are declared at this layer, so every cell draws empty.",

  // The picture's own frame: the corner names which axis runs which way, the
  // grid names itself for a reader who never sees it, and a cell that holds
  // more leaves than it can draw dots for ends in a mark.
  "quickLook.gridLabel": "{rows} by {columns}",
  "quickLook.cornerRows": "{kind} ↓",
  "quickLook.cornerColumns": "{kind} →",
  "quickLook.listSeparator": ", ",

  // What the corner cell does, in the row axis's own word: the row heads have a
  // fixed track under virtualization, and this is the gesture that opens it out.
  "quickLook.widenRows": "Widen the {kind} column",
  "quickLook.narrowRows": "Narrow the {kind} column",

  // A cell's accessible name: its readings after its coordinate, and the
  // openable form as its own sentence, because a catalog has no way to leave a
  // placeholder out and a control that does not say it opens is a control a
  // reader has to guess at.
  "quickLook.cellLabel": "{row} × {column}: {value}",
  "quickLook.cellLabelOpen": "Open {row} × {column}: {value}",
  // A crossing the account never retained, which is a different fact from a
  // retained crossing that holds nothing.
  "quickLook.cellAbsent": "{row} × {column}: no retained crossing",
  "quickLook.flagsTerm": "Flags",
  "quickLook.foldedKind": "{kind} range",

  // A part of a whole, which is the reading a heat cell cannot give on its own.
  "quickLook.percent": "{value}%",
  "quickLook.shareOfRow": "Share of the {kind}",
  "quickLook.shareOfAll": "Share of the whole",

  // The skew a colour stands for, in words: a fill can say "heavier than even"
  // and the reader's next question is always "by how much". Stated for a head
  // and a cell alike, on whichever metric the picture is drawn by; a node that
  // declares none of it, or a layer with no even share at all, says so rather
  // than printing a ratio against a denominator nobody has.
  "quickLook.evenShareTerm": "Against the even share",
  "quickLook.evenShareRatio": "{ratio}×",
  "quickLook.evenShareAbsent": "not declared",

  // The pinned reading. Hover and focus read the same thing without pinning;
  // this is what survives the pointer moving away.
  "quickLook.selection": "Pinned reading",
  "quickLook.selectionEmpty": "Click a cell or a head to pin its reading here; hover or focus reads the same thing without pinning.",
  "quickLook.selectionClear": "Clear the pinned reading",
  "quickLook.open": "Open",

  // The Query setting the plugin declares (`querySettings` in its plugin.json).
  "settings.queryEngine.parquetPushdown": "Parquet filter pushdown",
  "settings.queryEngine.parquetPushdownDescription": "Evaluate filters while decoding Parquet pages instead of afterwards. Its pruning appears in run metrics.",
  "settings.queryEngine.parquetPushdownNote": "Applies to local Parquet sessions only; remote Parquet sources ignore it.",
} as const;
