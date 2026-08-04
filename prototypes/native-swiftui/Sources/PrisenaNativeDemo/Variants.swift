import Bonsplit
import SwiftUI

// Three deliberately different layouts in one throwaway native prototype.

// MARK: - A — Tabbed Inspector

@MainActor
struct TabbedInspectorVariant: View {
  @State private var sourceID = MockCatalog.sources[0].id
  @State private var module = "Row Groups"
  @State private var evidenceSelection: EvidenceRecord.ID? = MockCatalog.rowGroups[0].id
  @State private var fieldSelection: FieldRecord.ID? = MockCatalog.fields[1].id
  @State private var planStage: PlanStage = .metrics
  @State private var inspectorPresented = true

  private var source: InspectionSource { MockCatalog.source(id: sourceID) }
  private var selectedEvidence: EvidenceRecord? {
    MockCatalog.evidence(for: source.format).first(where: { $0.id == evidenceSelection })
  }
  private var selectedField: FieldRecord? {
    MockCatalog.fields.first(where: { $0.id == fieldSelection })
  }

  var body: some View {
    VStack(spacing: 0) {
      NativeSourceTabStrip(sources: MockCatalog.sources, selection: $sourceID)

      NavigationSplitView {
        FormatNavigator(source: source, selection: $module)
      } detail: {
        VSplitView {
          FormatContentView(
            source: source,
            module: module,
            evidenceSelection: $evidenceSelection,
            fieldSelection: $fieldSelection
          )
          .frame(minHeight: 300)

          PlanDock(source: source, stage: $planStage)
            .frame(minHeight: 130, idealHeight: 205, maxHeight: 310)
        }
      }
      .navigationSplitViewStyle(.balanced)
    }
    .inspector(isPresented: $inspectorPresented) {
      SelectionInspector(
        source: source,
        selectedEvidence: module == "Schema" ? nil : selectedEvidence,
        selectedField: module == "Schema" ? selectedField : nil
      )
    }
    .toolbar {
      ToolbarItemGroup {
        Picker("View", selection: $module) {
          Text(defaultModule(for: source.format)).tag(defaultModule(for: source.format))
          Text(source.format == .parquet ? "Schema" : secondaryModule(for: source.format))
            .tag(source.format == .parquet ? "Schema" : secondaryModule(for: source.format))
        }
        .pickerStyle(.segmented)
        .frame(width: 188)

        Button {
          inspectorPresented.toggle()
        } label: {
          Label("Inspector", systemImage: "sidebar.trailing")
        }
        .help(inspectorPresented ? "Hide Inspector" : "Show Inspector")
      }
    }
    .onChange(of: sourceID) { _, _ in
      module = defaultModule(for: source.format)
      evidenceSelection = MockCatalog.evidence(for: source.format).first?.id
    }
  }

  private func defaultModule(for format: SourceFormat) -> String {
    switch format {
    case .parquet: "Row Groups"
    case .iceberg: "Manifests"
    case .postgres: "Relation"
    }
  }

  private func secondaryModule(for format: SourceFormat) -> String {
    switch format {
    case .parquet: "Schema"
    case .iceberg: "Data Files"
    case .postgres: "Indexes"
    }
  }
}

// MARK: - B — Dual Lens Compare

enum ComparePlanMode: String, CaseIterable, Identifiable {
  case left = "Left"
  case right = "Right"
  case sideBySide = "Side by Side"

  var id: Self { self }
}

@MainActor
struct DualLensCompareVariant: View {
  @State private var controller = BonsplitController(
    configuration: .init(
      allowSplits: true,
      allowCloseTabs: true,
      allowTabReordering: true,
      allowCrossPaneTabMove: true,
      autoCloseEmptyPanes: true,
      contentViewLifecycle: .keepAllAlive
    ))
  @State private var tabSources: [TabID: String] = [:]
  @State private var didSeed = false
  @State private var planMode: ComparePlanMode = .sideBySide
  @State private var planStage: PlanStage = .metrics
  @State private var linkSelection = true

  var body: some View {
    VStack(spacing: 0) {
      CompareScopeBar(linkSelection: $linkSelection)

      VSplitView {
        BonsplitView(controller: controller) { tab, paneID in
          CompareDocumentView(
            source: source(for: tab.id),
            paneID: paneID,
            controller: controller,
            linkSelection: linkSelection
          )
          .id(tab.id)
        } emptyPane: { paneID in
          ContentUnavailableView {
            Label("Empty comparison pane", systemImage: "rectangle.split.2x1")
          } description: {
            Text("Add a format-native source view to this pane.")
          } actions: {
            Button("Add PostgreSQL mock") {
              createTab(for: MockCatalog.sources[2], in: paneID)
            }
          }
        }
        .frame(minHeight: 330)

        ComparePlanDock(mode: $planMode, stage: $planStage)
          .frame(minHeight: 140, idealHeight: 210, maxHeight: 310)
      }
    }
    .toolbar {
      ToolbarItemGroup {
        Button {
          splitFocusedPane(.horizontal)
        } label: {
          Label("Split Right", systemImage: "rectangle.split.2x1")
        }
        .help("Split the focused pane to the right")

        Button {
          splitFocusedPane(.vertical)
        } label: {
          Label("Split Down", systemImage: "rectangle.split.1x2")
        }
        .help("Split the focused pane below")

        Button {
          resetWorkspace()
        } label: {
          Label("Reset Layout", systemImage: "arrow.counterclockwise")
        }
      }
    }
    .onAppear { seedOnce() }
  }

  private func source(for tabID: TabID) -> InspectionSource {
    MockCatalog.source(id: tabSources[tabID] ?? MockCatalog.sources[0].id)
  }

  @discardableResult
  private func createTab(for source: InspectionSource, in paneID: PaneID? = nil) -> TabID? {
    let tabID: TabID?
    if let paneID {
      tabID = controller.createTab(
        title: source.title,
        icon: source.format.symbol,
        inPane: paneID
      )
    } else {
      tabID = controller.createTab(
        title: source.title,
        icon: source.format.symbol
      )
    }
    if let tabID {
      tabSources[tabID] = source.id
    }
    return tabID
  }

  private func seedOnce() {
    guard !didSeed else { return }
    didSeed = true

    for tabID in controller.allTabIds {
      _ = controller.closeTab(tabID)
    }

    createTab(for: MockCatalog.sources[0])
    guard let rightPane = controller.splitPane(orientation: .horizontal) else { return }
    let icebergTab = createTab(for: MockCatalog.sources[1], in: rightPane)
    createTab(for: MockCatalog.sources[2], in: rightPane)
    if let icebergTab {
      controller.selectTab(icebergTab)
    }
  }

  private func splitFocusedPane(_ orientation: SplitOrientation) {
    guard let newPane = controller.splitPane(orientation: orientation) else { return }
    createTab(for: MockCatalog.sources[2], in: newPane)
  }

  private func resetWorkspace() {
    for tabID in controller.allTabIds {
      _ = controller.closeTab(tabID)
    }
    tabSources.removeAll()
    didSeed = false
    seedOnce()
  }
}

struct CompareScopeBar: View {
  @Binding var linkSelection: Bool

  var body: some View {
    HStack(spacing: 18) {
      Label("FORMAT-AWARE COMPARISON", systemImage: "rectangle.split.2x1")
        .font(.caption.weight(.semibold))
        .foregroundStyle(.secondary)

      Divider().frame(height: 18)

      ComparisonFact(label: "Records", value: "128,420,916 ↔ 128,420,916", state: "Comparable")
      ComparisonFact(
        label: "Organization", value: "320 row groups ↔ 24 manifests", state: "Format-specific")

      Spacer()

      Toggle("Link selection", isOn: $linkSelection)
        .toggleStyle(.switch)
        .controlSize(.small)

      Text("Drag tabs between existing panes")
        .font(.caption)
        .foregroundStyle(.secondary)
    }
    .padding(.horizontal, 14)
    .frame(height: 46)
    .background(Color(nsColor: .controlBackgroundColor))
    .overlay(alignment: .bottom) { Divider() }
  }
}

struct ComparisonFact: View {
  let label: String
  let value: String
  let state: String

  var body: some View {
    HStack(spacing: 7) {
      VStack(alignment: .leading, spacing: 1) {
        Text(label)
          .font(.caption2)
          .foregroundStyle(.secondary)
        Text(value)
          .font(.caption.monospacedDigit())
          .lineLimit(1)
      }
      Text(state)
        .font(.caption2.weight(.medium))
        .foregroundStyle(state == "Comparable" ? .green : .secondary)
    }
  }
}

@MainActor
struct CompareDocumentView: View {
  let source: InspectionSource
  let paneID: PaneID
  let controller: BonsplitController
  let linkSelection: Bool

  @State private var evidenceSelection: EvidenceRecord.ID?

  init(
    source: InspectionSource,
    paneID: PaneID,
    controller: BonsplitController,
    linkSelection: Bool
  ) {
    self.source = source
    self.paneID = paneID
    self.controller = controller
    self.linkSelection = linkSelection
    _evidenceSelection = State(initialValue: MockCatalog.evidence(for: source.format).first?.id)
  }

  var body: some View {
    VStack(spacing: 0) {
      ContentHeader(
        source: source,
        title: moduleTitle,
        subtitle: subtitle,
        trailingLabel: linkSelection ? "Selection linked" : "Independent"
      )
      Divider()
      EvidenceTableView(
        source: source,
        records: MockCatalog.evidence(for: source.format),
        selection: $evidenceSelection
      )
    }
    .background(Color(nsColor: .textBackgroundColor))
    .contentShape(Rectangle())
    .onTapGesture { controller.focusPane(paneID) }
  }

  private var moduleTitle: String {
    switch source.format {
    case .parquet: "Row Groups"
    case .iceberg: "Manifests"
    case .postgres: "Relations"
    }
  }

  private var subtitle: String {
    switch source.format {
    case .parquet: "Native Parquet structure · revision-bound"
    case .iceberg: "Snapshot 8472 · objects are not Row Groups"
    case .postgres: "Catalog projection · estimates are not observed rows"
    }
  }
}

struct ComparePlanDock: View {
  @Binding var mode: ComparePlanMode
  @Binding var stage: PlanStage

  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Label("Plan comparison", systemImage: "point.3.connected.trianglepath.dotted")
          .font(.headline)
        Text("Only the left source has an executed run")
          .font(.caption)
          .foregroundStyle(.secondary)
        Spacer()
        Picker("Plan side", selection: $mode) {
          ForEach(ComparePlanMode.allCases) { mode in
            Text(mode.rawValue).tag(mode)
          }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .frame(width: 260)
      }
      .padding(.horizontal, 12)
      .frame(height: 38)
      .background(Color(nsColor: .controlBackgroundColor))
      Divider()

      switch mode {
      case .left:
        PlanDock(source: MockCatalog.sources[0], stage: $stage, compact: true)
      case .right:
        PlanDock(source: MockCatalog.sources[1], stage: $stage, compact: true)
      case .sideBySide:
        HSplitView {
          PlanDock(source: MockCatalog.sources[0], stage: $stage, compact: true)
          PlanDock(source: MockCatalog.sources[1], stage: $stage, compact: true)
        }
        .background(Color(nsColor: .textBackgroundColor))
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    .background(Color(nsColor: .textBackgroundColor))
  }
}

// MARK: - C — Pinned Reference

@MainActor
struct PinnedReferenceVariant: View {
  @State private var sourceID = MockCatalog.sources[0].id
  @State private var objectSelection = "pickup_at"
  @State private var planStage: PlanStage = .physical
  @State private var referencePresented = true

  private var source: InspectionSource { MockCatalog.source(id: sourceID) }

  var body: some View {
    VStack(spacing: 0) {
      VSplitView {
        HSplitView {
          SourceRail(selection: $sourceID)
            .frame(minWidth: 74, idealWidth: 82, maxWidth: 92)

          FormatObjectOutline(source: source, selection: $objectSelection)
            .frame(minWidth: 205, idealWidth: 230, maxWidth: 300)

          PrimaryObjectDetail(source: source, selection: objectSelection)
            .frame(minWidth: 410)

          if referencePresented {
            PinnedReferencePane()
              .frame(minWidth: 270, idealWidth: 310, maxWidth: 380)
          }
        }
        .frame(minHeight: 370)

        PlanDock(source: source, stage: $planStage)
          .frame(minHeight: 140, idealHeight: 205, maxHeight: 300)
      }
    }
    .toolbar {
      ToolbarItemGroup {
        Button {
        } label: {
          Label("Back", systemImage: "chevron.left")
        }
        Button {
        } label: {
          Label("Forward", systemImage: "chevron.right")
        }

        Button {
          referencePresented.toggle()
        } label: {
          Label("Pinned Reference", systemImage: referencePresented ? "pin.slash" : "pin")
        }
        .help(referencePresented ? "Hide pinned reference" : "Show pinned reference")
      }
    }
    .onChange(of: sourceID) { _, _ in
      objectSelection = defaultObject(for: source.format)
    }
  }

  private func defaultObject(for format: SourceFormat) -> String {
    switch format {
    case .parquet: "pickup_at"
    case .iceberg: "manifest-00023.avro"
    case .postgres: "orders"
    }
  }
}

struct SourceRail: View {
  @Binding var selection: String

  var body: some View {
    VStack(spacing: 6) {
      Text("SOURCES")
        .font(.caption2.weight(.semibold))
        .foregroundStyle(.secondary)
        .padding(.top, 12)

      ForEach(MockCatalog.sources) { source in
        Button {
          selection = source.id
        } label: {
          VStack(spacing: 4) {
            Image(systemName: source.format.symbol)
              .font(.title3)
              .foregroundStyle(source.format.color)
            Text(shortLabel(for: source.format))
              .font(.caption2.weight(.medium))
            if source.isProposed {
              Circle()
                .fill(Color.secondary)
                .frame(width: 4, height: 4)
            }
          }
          .frame(maxWidth: .infinity)
          .padding(.vertical, 8)
          .contentShape(Rectangle())
          .background(selection == source.id ? Color.accentColor.opacity(0.12) : Color.clear)
          .overlay(alignment: .leading) {
            Rectangle()
              .fill(selection == source.id ? Color.accentColor : Color.clear)
              .frame(width: 2)
          }
        }
        .buttonStyle(.plain)
        .help(source.title)
      }

      Spacer()

      Button {
      } label: {
        Image(systemName: "plus")
          .frame(width: 28, height: 28)
      }
      .buttonStyle(.borderless)
      .padding(.bottom, 10)
    }
    .background(Color(nsColor: .controlBackgroundColor))
  }

  private func shortLabel(for format: SourceFormat) -> String {
    switch format {
    case .parquet: "PQT"
    case .iceberg: "ICE"
    case .postgres: "PG"
    }
  }
}

struct FormatObjectOutline: View {
  let source: InspectionSource
  @Binding var selection: String

  var body: some View {
    List(selection: $selection) {
      Section {
        SourceIdentity(source: source, compact: true)
          .padding(.vertical, 4)
      }

      switch source.format {
      case .parquet:
        Section("PHYSICAL OUTLINE") {
          DisclosureGroup("File") {
            DisclosureGroup("Row Group #0") {
              Label("vendor_id", systemImage: "f.square").tag("vendor_id")
              Label("pickup_at", systemImage: "f.square").tag("pickup_at")
              Label("dropoff_at", systemImage: "f.square").tag("dropoff_at")
              Label("fare_amount", systemImage: "f.square").tag("fare_amount")
            }
            Label("Row Group #1", systemImage: "square.stack.3d.up").tag("Row Group #1")
            Label("Row Group #2", systemImage: "square.stack.3d.up").tag("Row Group #2")
          }
        }
      case .iceberg:
        Section("SNAPSHOT OUTLINE") {
          DisclosureGroup("Snapshot 8472") {
            DisclosureGroup("Manifest List") {
              Label("manifest-00023.avro", systemImage: "doc").tag("manifest-00023.avro")
              Label("manifest-00022.avro", systemImage: "doc").tag("manifest-00022.avro")
            }
            Label("6,412 data files", systemImage: "shippingbox").tag("Data Files")
          }
        }
      case .postgres:
        Section("CATALOG OUTLINE") {
          DisclosureGroup("public") {
            DisclosureGroup("orders") {
              Label("Columns", systemImage: "rectangle.split.3x1").tag("orders")
              Label("Indexes", systemImage: "list.number").tag("Indexes")
            }
            Label("order_items", systemImage: "tablecells").tag("order_items")
          }
        }
      }
    }
    .navigationTitle(source.format.rawValue)
  }
}

struct PrimaryObjectDetail: View {
  let source: InspectionSource
  let selection: String

  var body: some View {
    VStack(spacing: 0) {
      ContentHeader(
        source: source,
        title: selection,
        subtitle: detailSubtitle,
        trailingLabel: "Source-native evidence"
      )
      Divider()

      ScrollView {
        VStack(alignment: .leading, spacing: 20) {
          GroupBox("Identity") {
            DetailRows(rows: identityRows)
              .padding(.top, 4)
          }

          GroupBox("Physical evidence") {
            DetailRows(rows: physicalRows)
              .padding(.top, 4)
          }

          if source.format == .parquet {
            GroupBox("Observed range") {
              DetailRows(rows: [
                ("Min", "2025-01-01 00:00:02Z"),
                ("Max", "2025-01-01 01:08:41Z"),
                ("Null count", "0"),
                ("Distinct count", "Unavailable"),
              ])
              .padding(.top, 4)
            }
          }
        }
        .padding(16)
        .frame(maxWidth: 760, alignment: .leading)
      }
      .background(Color(nsColor: .textBackgroundColor))
    }
  }

  private var detailSubtitle: String {
    switch source.format {
    case .parquet: "Column Chunk · Row Group #0"
    case .iceberg: "Manifest · Snapshot 8472 · static mock"
    case .postgres: "Relation · public schema · static mock"
    }
  }

  private var identityRows: [(String, String)] {
    switch source.format {
    case .parquet:
      [
        ("Logical type", "Timestamp(Microsecond, UTC)"), ("Physical type", "INT64"),
        ("Repetition", "REQUIRED"), ("Field ID", "2"),
      ]
    case .iceberg:
      [
        ("Content", "Data"), ("Partition spec", "dt / region"), ("Sequence", "8,472"),
        ("Snapshot", "Current"),
      ]
    case .postgres:
      [
        ("Kind", "Partitioned table"), ("Schema", "public"), ("Owner", "analytics"),
        ("Persistence", "Permanent"),
      ]
    }
  }

  private var physicalRows: [(String, String)] {
    switch source.format {
    case .parquet:
      [
        ("Codec", "ZSTD"), ("Encodings", "RLE · PLAIN"), ("Column index", "NotLoaded"),
        ("Bloom filter", "NotPresent"),
      ]
    case .iceberg:
      [("Files", "318"), ("Added", "12"), ("Existing", "306"), ("Deleted", "0")]
    case .postgres:
      [
        ("Estimated rows", "42.8M"), ("Total size", "8.91 GiB"), ("Indexes", "4"),
        ("Access method", "heap"),
      ]
    }
  }
}

struct DetailRows: View {
  let rows: [(String, String)]

  var body: some View {
    Grid(alignment: .leading, horizontalSpacing: 20, verticalSpacing: 9) {
      ForEach(Array(rows.enumerated()), id: \.offset) { _, row in
        GridRow {
          Text(row.0)
            .foregroundStyle(.secondary)
          Text(row.1)
            .font(.body.monospaced())
            .textSelection(.enabled)
        }
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
  }
}

struct PinnedReferencePane: View {
  var body: some View {
    VStack(spacing: 0) {
      HStack {
        Label("Pinned Reference", systemImage: "pin.fill")
          .font(.headline)
        Spacer()
        MockBadge(compact: true)
      }
      .padding(.horizontal, 12)
      .frame(height: 42)
      .background(Color(nsColor: .controlBackgroundColor))

      Divider()

      List {
        Section("POSTGRESQL") {
          SourceIdentity(source: MockCatalog.sources[2], compact: true)
        }

        Section("warehouse.orders.created_at") {
          LabeledContent("Type", value: "timestamptz")
          LabeledContent("Nullable", value: "No")
          LabeledContent("Default", value: "now()")
        }

        Section("INDEX") {
          Text("orders_created_at_idx")
            .font(.body.monospaced())
          Text("btree(created_at DESC)")
            .font(.caption.monospaced())
            .foregroundStyle(.secondary)
          LabeledContent("Rows", value: "42.8M estimated")
        }

        Section("SAFE COMPARISON") {
          Label("Timestamp semantics", systemImage: "checkmark.circle")
          Label("Nullability", systemImage: "checkmark.circle")
          Label("Ordering capability", systemImage: "checkmark.circle")
          Label("Statistics are not equivalent", systemImage: "exclamationmark.triangle")
            .foregroundStyle(.orange)
        }
      }
    }
    .background(Color(nsColor: .windowBackgroundColor))
  }
}
