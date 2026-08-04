import SwiftUI

struct MockBadge: View {
  var compact = false

  var body: some View {
    Text(compact ? "MOCK" : "STATIC MOCK")
      .font(.caption2.weight(.semibold))
      .foregroundStyle(.secondary)
      .padding(.horizontal, 7)
      .padding(.vertical, 3)
      .background(.quaternary, in: Capsule())
      .accessibilityLabel("Static mock evidence")
  }
}

struct SourceIdentity: View {
  let source: InspectionSource
  var compact = false

  var body: some View {
    HStack(spacing: 9) {
      Image(systemName: source.format.symbol)
        .symbolRenderingMode(.hierarchical)
        .foregroundStyle(source.format.color)
        .font(compact ? .body : .title3)
        .frame(width: compact ? 18 : 24)

      VStack(alignment: .leading, spacing: 1) {
        Text(source.title)
          .font(compact ? .callout.weight(.medium) : .headline)
          .lineLimit(1)
        Text(source.subtitle)
          .font(.caption)
          .foregroundStyle(.secondary)
          .lineLimit(1)
      }

      if source.isProposed {
        MockBadge(compact: true)
      }
    }
  }
}

struct NativeSourceTabStrip: View {
  let sources: [InspectionSource]
  @Binding var selection: String

  var body: some View {
    ScrollView(.horizontal) {
      HStack(spacing: 0) {
        ForEach(sources) { source in
          Button {
            selection = source.id
          } label: {
            HStack(spacing: 7) {
              Image(systemName: source.format.symbol)
                .foregroundStyle(source.format.color)
              Text(source.title)
                .lineLimit(1)
              if source.isProposed {
                Text("MOCK")
                  .font(.caption2.weight(.semibold))
                  .foregroundStyle(.secondary)
              }
              Image(systemName: "xmark")
                .font(.caption2)
                .foregroundStyle(.tertiary)
            }
            .padding(.horizontal, 12)
            .frame(height: 34)
            .contentShape(Rectangle())
            .background(selection == source.id ? Color.accentColor.opacity(0.09) : Color.clear)
            .overlay(alignment: .bottom) {
              Rectangle()
                .fill(selection == source.id ? Color.accentColor : Color.clear)
                .frame(height: 2)
            }
          }
          .buttonStyle(.plain)
          .accessibilityAddTraits(selection == source.id ? .isSelected : [])

          Divider()
        }

        Button {
        } label: {
          Image(systemName: "plus")
            .frame(width: 34, height: 34)
        }
        .buttonStyle(.plain)
        .help("Open another source — prototype only")
      }
    }
    .scrollIndicators(.hidden)
    .frame(height: 34)
    .background(Color(nsColor: .controlBackgroundColor))
    .overlay(alignment: .bottom) { Divider() }
  }
}

struct FormatNavigator: View {
  let source: InspectionSource
  @Binding var selection: String

  private var sections: [(String, String)] {
    switch source.format {
    case .parquet:
      [
        ("Overview", "doc.text.magnifyingglass"),
        ("Schema", "list.bullet.indent"),
        ("Row Groups", "square.stack.3d.up"),
        ("Column Chunks", "rectangle.split.3x1"),
        ("Pages & Indexes", "list.bullet.rectangle.portrait"),
      ]
    case .iceberg:
      [
        ("Snapshots", "clock.arrow.circlepath"),
        ("Manifest List", "list.bullet.rectangle"),
        ("Manifests", "doc.on.doc"),
        ("Data Files", "shippingbox"),
        ("Partitions", "square.grid.3x3"),
      ]
    case .postgres:
      [
        ("Relation", "tablecells"),
        ("Columns", "rectangle.split.3x1"),
        ("Indexes", "list.number"),
        ("Statistics", "chart.bar.xaxis"),
        ("Explain", "point.3.connected.trianglepath.dotted"),
      ]
    }
  }

  var body: some View {
    List(selection: $selection) {
      Section {
        SourceIdentity(source: source)
          .padding(.vertical, 5)
      }

      Section("FORMAT VIEWS") {
        ForEach(sections, id: \.0) { item in
          Label(item.0, systemImage: item.1)
            .tag(item.0)
        }
      }

      Section("CAPABILITIES") {
        Label("Physical structure", systemImage: "checkmark.circle")
        Label(
          source.format == .postgres ? "Catalog statistics" : "Column statistics",
          systemImage: "checkmark.circle")
        Label("Execution Plans", systemImage: "checkmark.circle")
      }
      .foregroundStyle(.secondary)
    }
    .navigationTitle(source.format.rawValue)
    .frame(minWidth: 205, idealWidth: 226)
  }
}

struct ContentHeader: View {
  let source: InspectionSource
  let title: String
  let subtitle: String
  var trailingLabel: String? = nil

  var body: some View {
    HStack(alignment: .center, spacing: 12) {
      VStack(alignment: .leading, spacing: 3) {
        HStack(spacing: 8) {
          Text(title)
            .font(.title3.weight(.semibold))
          if source.isProposed {
            MockBadge()
          }
        }
        Text(subtitle)
          .font(.caption)
          .foregroundStyle(.secondary)
      }

      Spacer()

      if let trailingLabel {
        Text(trailingLabel)
          .font(.caption.monospacedDigit())
          .foregroundStyle(.secondary)
      }
    }
    .padding(.horizontal, 16)
    .frame(height: 54)
    .background(Color(nsColor: .windowBackgroundColor))
  }
}

struct EvidenceTableView: View {
  let source: InspectionSource
  let records: [EvidenceRecord]
  @Binding var selection: EvidenceRecord.ID?

  private var firstColumn: String {
    switch source.format {
    case .parquet: "Row Group"
    case .iceberg: "Manifest"
    case .postgres: "Relation"
    }
  }

  var body: some View {
    Table(records, selection: $selection) {
      TableColumn(firstColumn) { record in
        VStack(alignment: .leading, spacing: 2) {
          Text(record.primary)
            .fontWeight(.medium)
          Text(record.secondary)
            .font(.caption)
            .foregroundStyle(.secondary)
        }
      }
      .width(min: 160, ideal: 230)

      TableColumn(source.format == .postgres ? "Rows" : "Records") { record in
        Text(record.count)
          .font(.body.monospacedDigit())
      }
      .width(min: 90, ideal: 105)

      TableColumn("Storage") { record in
        Text(record.storage)
          .font(.body.monospacedDigit())
      }
      .width(min: 90, ideal: 110)

      TableColumn("Physical detail") { record in
        Text(record.detail)
          .font(.callout.monospaced())
          .foregroundStyle(.secondary)
      }
      .width(min: 170, ideal: 220)

      TableColumn("Evidence") { record in
        Text(record.state)
          .foregroundStyle(record.state.contains("92") ? .orange : .secondary)
      }
      .width(min: 110, ideal: 130)
    }
  }
}

struct FieldTableView: View {
  @Binding var selection: FieldRecord.ID?

  var body: some View {
    Table(MockCatalog.fields, selection: $selection) {
      TableColumn("Field") { field in
        Label(
          field.name, systemImage: field.logicalType == "Struct" ? "square.stack.3d.up" : "f.square"
        )
        .fontWeight(.medium)
      }
      .width(min: 150, ideal: 220)

      TableColumn("Logical type") { field in
        Text(field.logicalType).font(.body.monospaced())
      }
      .width(min: 180, ideal: 230)

      TableColumn("Physical type") { field in
        Text(field.physicalType).font(.body.monospaced())
      }
      .width(min: 150, ideal: 200)

      TableColumn("Repetition") { field in
        Text(field.requirement)
          .font(.caption.weight(.semibold))
          .foregroundStyle(field.requirement == "OPTIONAL" ? .orange : .secondary)
      }
      .width(min: 90, ideal: 110)

      TableColumn("Evidence") { field in
        Text(field.evidence).foregroundStyle(.secondary)
      }
      .width(min: 100, ideal: 120)
    }
  }
}

struct FormatContentView: View {
  let source: InspectionSource
  let module: String
  @Binding var evidenceSelection: EvidenceRecord.ID?
  @Binding var fieldSelection: FieldRecord.ID?

  var body: some View {
    VStack(spacing: 0) {
      ContentHeader(
        source: source,
        title: module,
        subtitle: subtitle,
        trailingLabel: trailingLabel
      )
      Divider()

      if source.format == .parquet && module == "Schema" {
        FieldTableView(selection: $fieldSelection)
      } else {
        EvidenceTableView(
          source: source,
          records: MockCatalog.evidence(for: source.format),
          selection: $evidenceSelection
        )
      }
    }
    .background(Color(nsColor: .textBackgroundColor))
  }

  private var subtitle: String {
    switch source.format {
    case .parquet: "Observed from the selected file footer · page 1 of 40"
    case .iceberg: "Snapshot-bound metadata · proposed adapter surface"
    case .postgres: "Catalog projection · estimates remain engine-native"
    }
  }

  private var trailingLabel: String {
    switch source.format {
    case .parquet: "1–100 of 320"
    case .iceberg: "5 of 24 manifests"
    case .postgres: "4 relations"
    }
  }
}

struct PlanDock: View {
  let source: InspectionSource
  @Binding var stage: PlanStage
  var compact = false

  var body: some View {
    VStack(spacing: 0) {
      HStack(spacing: 12) {
        Label("Execution Plan", systemImage: "point.3.connected.trianglepath.dotted")
          .font(.headline)

        Text("run · 01JQ4Q7B")
          .font(.caption.monospaced())
          .foregroundStyle(.secondary)

        Spacer()

        if source.format != .parquet {
          MockBadge()
        }

        Picker("Plan stage", selection: $stage) {
          ForEach(PlanStage.allCases) { stage in
            Text(stage.rawValue).tag(stage)
          }
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .frame(width: 245)
      }
      .padding(.horizontal, 12)
      .frame(height: 38)
      .background(Color(nsColor: .controlBackgroundColor))

      Divider()

      if source.format != .parquet {
        ContentUnavailableView {
          Label("No executed run", systemImage: "play.slash")
        } description: {
          Text("This visual-only source has no authoritative Plan evidence.")
        }
      } else if stage == .metrics {
        ScrollView {
          LazyVStack(spacing: 0) {
            ForEach(MockCatalog.planOperators) { item in
              HStack(spacing: 12) {
                Text(item.name)
                  .font(.callout.monospaced())
                  .padding(.leading, CGFloat(item.depth) * 14)
                Spacer()
                Text(item.rows)
                  .font(.callout.monospacedDigit())
                  .foregroundStyle(.secondary)
                  .frame(width: 74, alignment: .trailing)
                Text(item.elapsed)
                  .font(.callout.monospacedDigit())
                  .frame(width: 72, alignment: .trailing)
              }
              .padding(.horizontal, 12)
              .frame(height: compact ? 26 : 29)
              Divider()
            }
          }
        }
      } else {
        ScrollView([.horizontal, .vertical]) {
          Text(MockCatalog.planText)
            .font(.system(.callout, design: .monospaced))
            .textSelection(.enabled)
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
    .background(Color(nsColor: .textBackgroundColor))
  }
}

struct SelectionInspector: View {
  let source: InspectionSource
  let selectedEvidence: EvidenceRecord?
  let selectedField: FieldRecord?

  var body: some View {
    List {
      Section("SOURCE") {
        SourceIdentity(source: source)
        LabeledContent("Scope", value: source.scope)
        LabeledContent("Format", value: source.format.rawValue)
        LabeledContent("Revision", value: source.subtitle)
      }

      if let field = selectedField {
        Section("SELECTED FIELD") {
          LabeledContent("Name", value: field.name)
          LabeledContent("Logical", value: field.logicalType)
          LabeledContent("Physical", value: field.physicalType)
          LabeledContent("Repetition", value: field.requirement)
          LabeledContent("Evidence", value: field.evidence)
        }
      } else if let record = selectedEvidence {
        Section("SELECTION") {
          LabeledContent("Object", value: record.primary)
          LabeledContent("Records", value: record.count)
          LabeledContent("Storage", value: record.storage)
          LabeledContent("Physical", value: record.detail)
          LabeledContent("State", value: record.state)
        }
      }

      Section("EVIDENCE POLICY") {
        Label("Source-native terminology", systemImage: "checkmark.seal")
        Label("Revision-bound identity", systemImage: "link")
        Label("No inferred equivalence", systemImage: "equal.circle")
      }
      .foregroundStyle(.secondary)
    }
    .inspectorColumnWidth(min: 250, ideal: 292, max: 360)
  }
}
