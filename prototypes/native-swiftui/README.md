# Prisena native SwiftUI workbench prototype

This is a throwaway, mock-backed macOS UI prototype. It asks whether a
SwiftUI-first Prisena can feel more natural than a WebView approximation while
supporting format-native inspection, multiple source tabs, comparison panes,
and exact Plan evidence.

Run it from the repository root:

```bash
./run-native-prototype.sh
```

Start on a specific comparison variant when useful:

```bash
./run-native-prototype.sh --variant B
```

Visual-QA helpers are available without changing persisted state:

```bash
./run-native-prototype.sh --variant B --prisena-window compact --prisena-appearance dark
```

The first build downloads the exact-pinned Bonsplit 1.1.1 Swift package.
Alternatively, open `Package.swift` in Xcode and run the
`PrisenaNativeDemo` scheme on My Mac.

Use the floating switcher or its arrow buttons to compare three structurally
different variants:

- **A — Tabbed Inspector:** conventional source tabs, format navigator,
  native evidence table, trailing inspector, and bottom Plan dock.
- **B — Dual Lens:** a Bonsplit-backed two-source comparison workspace. Drag
  tabs between existing panes; use the toolbar buttons to create new splits.
- **C — Pinned Reference:** Finder-style format hierarchy with a narrow pinned
  database reference.

All evidence is static mock data and is labeled as such. The prototype does
not call Tauri, Rust, DataFusion, local files, databases, or remote storage.
Layout changes live in memory only.

## Known Bonsplit 1.1.1 prototype limitations

- The package exports layout snapshots but has no public restore/import API.
- Edge-drop split creation has a reported macOS 26.6 issue, so this prototype
  exposes explicit Split Right and Split Down commands instead.
- The package uses AppKit internally for its split container. This validates a
  SwiftUI-first architecture with a focused AppKit escape hatch, not a strict
  zero-AppKit implementation.
