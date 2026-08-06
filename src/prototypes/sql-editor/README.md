# SQL editor adapter prototype — graduated

> PROTOTYPE — browser Mock, throwaway, not production evidence.

Three variants compare the current fallback and two CodeMirror lifetimes:

- A — controlled textarea fallback.
- B — CodeMirror state is destroyed on Query Route exit.
- C — reducer text stays authoritative while selection, scroll, and undo state
  are retained by opaque Session ID until final Session release.

The CodeMirror module is dynamically imported. Completion uses the official SQL
extension with one fixed table, `data`, and a bounded mock Parquet field catalog.
No Worker, native API, source path, Run model, persistence, lint parser, CDN, or
network access is introduced.

The executable spike and isolated build entry were removed after graduation on
2026-08-06. Production measurement now comes from `bun run build`.

## Decision

Select **C** as the implementation contract, with A retained as the failure
fallback. Reducer-owned SQL text remains authoritative. A small adapter may
retain CodeMirror `EditorState` by opaque Session ID for selection, scroll, and
undo only; it must delete that document before the final Session release and
must never create a second SQL-draft owner. A Run captures SQL text and has no
editor document.

Use only the explicitly pinned CodeMirror/Lezer packages in `package.json`,
loaded through a deferred dynamic import and preheated after the first
Workbench paint. The production build measures a 127.15 KiB gzip CodeMirror
chunk, within the **130 KiB gzip lazy-editor
budget**, with no CodeMirror implementation in the initial Workbench chunk.

Browser evidence covered reducer synchronization, Session route leave/return,
`data` field and draft-context completion, synchronous rendering after preload,
VS Code Light+/Dark+ colors, and
1440×920 / 1080×700 layouts. Automated tests cover reducer draft ownership and
Schema leaf projection. Native final-release cleanup remains part of the native
manual gate. Browser Mock evidence does not prove native WKWebView packaging,
offline startup, CSP compatibility,
VoiceOver, macOS IME composition, or large-draft responsiveness. Those are
mandatory native adoption gates; failure keeps the textarea and rolls back the
adapter as one slice.
