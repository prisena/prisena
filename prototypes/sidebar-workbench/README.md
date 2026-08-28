# Pane-local Inspection / Query Tabs Prototype

> Decision: partially graduated and then superseded. Workspace Explorer and
> Pane-local layout informed production; ADR-0018 replaced the prototype's
> Session-local Query Tab with File Tabs plus immutable successful Run Tabs.
> Retain only until the ADR-0018 native recheck, then archive or delete it.

Throwaway UI prototype for one question: **how should Prisena present
Inspection Tabs and Query Tabs as equal top-level work items while preserving
format-native depth, exact-Revision query evidence, and movable split Panes?**

It keeps the real browser-mock application chrome and replaces only the
workspace body. The three variants share the same in-memory Workspace state and
are switchable on one route:

- `?variant=A` — **Workspace Explorer**: typed discovery Roots sit beside the
  Split Tree, while each Pane projects its active Tab's hierarchy through a
  Tab-local Outline beneath the Tab Strip.
- `?variant=B` — **Column Drilldown**: Finder-like columns retain the route's
  surrounding native levels.
- `?variant=C` — **Evidence Deck**: Inspection uses native structure cards while
  Query presents Query → Run → evidence as a status-bearing flow.

Every variant deliberately keeps the same core ADR-0013 invariants:

- each Pane has its own mixed Inspection / Query Tab group and Breadcrumb;
- Tab drag or **Move active to side** changes layout only;
- an Inspection Tab owns one fixed Target Revision, and **Open Latest Revision**
  creates a new root-level Inspection Tab;
- a Query Tab owns SQL, exact-revision Table Bindings, and at most one Current
  Run, including a Failed Run;
- Run children are evidence-driven: Plans, Results, and Arrow Batches;
- Results is a leaf, while Arrow Batches can navigate to Batch N;
- Map / Profile / Raw are display modes, not Breadcrumb levels; and
- Plan Source Reveal uses an explicit mock Scan Binding, focuses the matching
  exact-Revision Inspection Tab, and keeps the return relationship outside the
  Inspection Breadcrumb.

Variant A additionally exercises the accepted-next ADR-0014 hierarchy:
Workspace Root and Explorer discovery sit above open work; the Pane-local Tab
Strip remains the lifecycle surface; and a Tab Outline appears beneath the
active Tab. Explorer activation focuses an already open exact Revision or opens
a new Inspection Tab, while **Open fresh to the other Pane**, `Shift+Enter`, or
an explicit drag to a Pane creates a fresh mock read. Variants B and C remain
comparison presentations of the earlier global navigator arrangement.

Start it with:

```bash
bun run prototype:sidebar
```

Or use an existing Vite server and open:

```text
http://127.0.0.1:1420/sidebar-workbench-prototype.html?variant=A
```

The development server binds to all local interfaces and accepts
`macm2.sgponte` as a Vite Host. With external DNS or a hosts entry in place,
the direct Vite URL is
`http://macm2.sgponte:1420/sidebar-workbench-prototype.html?variant=A`.
Using `http://macm2.sgponte/` without the port additionally requires an
external port-80 reverse proxy; this repository does not configure DNS or that
proxy.

The corner switcher and the `Alt+←` / `Alt+→` chord change variants. The
chord is ignored while a text input, textarea, select, or contenteditable
element is focused. All mutations are prototype-local and disappear on reload. No control
calls Tauri, enumerates a real directory, reads a real file, or executes
DataFusion. Workspace Roots and their entries are fixtures for visual and
interaction evaluation only; they are not a native Root registry, a production
source adapter, or a directory-backed Parquet dataset.

The current integrated prototype still implements Session-local File / Query /
Latest Run. This throwaway route demonstrates the accepted-next model only; it
must not be cited as native or runtime verification.
