import AppKit
import SwiftUI

@main
struct PrisenaNativeDemoApp: App {
  var body: some Scene {
    WindowGroup("Prisena Native Demo") {
      PrototypeRoot()
        .frame(minWidth: 1080, minHeight: 700)
    }
    .defaultSize(width: 1440, height: 920)
    .commands {
      SidebarCommands()
      InspectorCommands()
    }
  }
}

enum PrototypeVariant: String, CaseIterable, Identifiable {
  case tabbedInspector = "A"
  case dualLens = "B"
  case pinnedReference = "C"

  var id: Self { self }

  var title: String {
    switch self {
    case .tabbedInspector: "Tabbed Inspector"
    case .dualLens: "Dual Lens Compare"
    case .pinnedReference: "Pinned Reference"
    }
  }

  var subtitle: String {
    switch self {
    case .tabbedInspector: "Native workbench baseline"
    case .dualLens: "Bonsplit interaction test"
    case .pinnedReference: "Format-native browser"
    }
  }

  static var initialFromArguments: PrototypeVariant {
    let arguments = ProcessInfo.processInfo.arguments
    guard let flag = arguments.firstIndex(of: "--variant"), arguments.indices.contains(flag + 1)
    else {
      return .tabbedInspector
    }
    return PrototypeVariant(rawValue: arguments[flag + 1].uppercased()) ?? .tabbedInspector
  }
}

@MainActor
struct PrototypeRoot: View {
  @State private var variant: PrototypeVariant = .initialFromArguments
  @State private var searchText = ""

  var body: some View {
    Group {
      switch variant {
      case .tabbedInspector:
        TabbedInspectorVariant()
      case .dualLens:
        DualLensCompareVariant()
      case .pinnedReference:
        PinnedReferenceVariant()
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .overlay(alignment: .bottom) {
      PrototypeSwitcher(selection: $variant)
        .padding(.bottom, 10)
    }
    .navigationTitle("Prisena")
    .searchable(text: $searchText, placement: .toolbar, prompt: "Search evidence")
    .toolbar {
      ToolbarItem(placement: .navigation) {
        HStack(spacing: 8) {
          Image(systemName: "square.stack.3d.up.fill")
            .symbolRenderingMode(.hierarchical)
            .foregroundStyle(.tint)
          VStack(alignment: .leading, spacing: 0) {
            Text("Prisena")
              .font(.headline)
            Text(variant.subtitle)
              .font(.caption2)
              .foregroundStyle(.secondary)
          }
        }
      }

      ToolbarItemGroup(placement: .primaryAction) {
        Button {
        } label: {
          Label("Open Source", systemImage: "plus")
        }
        .help("Prototype — no file access")

        Menu {
          Button("Local file") {}
          Button("Object storage") {}
          Button("Database") {}
        } label: {
          Label("Source type", systemImage: "externaldrive.connected.to.line.below")
        }
      }
    }
    .onMoveCommand { direction in
      switch direction {
      case .left:
        moveVariant(by: -1)
      case .right:
        moveVariant(by: 1)
      default:
        break
      }
    }
    .preferredColorScheme(Self.preferredColorScheme)
    .background(
      PrototypeWindowSnapshot(
        outputPath: Self.snapshotPath,
        requestedContentSize: Self.requestedContentSize
      )
    )
  }

  private static var snapshotPath: String? {
    let arguments = ProcessInfo.processInfo.arguments
    guard let flag = arguments.firstIndex(of: "--snapshot"), arguments.indices.contains(flag + 1)
    else {
      return nil
    }
    return arguments[flag + 1]
  }

  private static var requestedContentSize: NSSize? {
    let arguments = ProcessInfo.processInfo.arguments
    guard
      let flag = arguments.firstIndex(of: "--prisena-window"),
      arguments.indices.contains(flag + 1),
      arguments[flag + 1].lowercased() == "compact"
    else { return nil }
    return NSSize(width: 1080, height: 700)
  }

  private static var preferredColorScheme: ColorScheme? {
    let arguments = ProcessInfo.processInfo.arguments
    guard let flag = arguments.firstIndex(of: "--prisena-appearance"),
      arguments.indices.contains(flag + 1)
    else {
      return nil
    }
    switch arguments[flag + 1].lowercased() {
    case "dark": return .dark
    case "light": return .light
    default: return nil
    }
  }

  private func moveVariant(by offset: Int) {
    let variants = PrototypeVariant.allCases
    guard let index = variants.firstIndex(of: variant) else { return }
    variant = variants[(index + offset + variants.count) % variants.count]
  }
}

/// Debug-only capture of this process's own window. It avoids desktop capture
/// and is inactive unless `--snapshot /absolute/path.png` is supplied.
private struct PrototypeWindowSnapshot: NSViewRepresentable {
  let outputPath: String?
  let requestedContentSize: NSSize?

  func makeNSView(context: Context) -> NSView {
    let view = NSView(frame: .zero)
    if let requestedContentSize {
      DispatchQueue.main.async { [weak view] in
        view?.window?.setContentSize(requestedContentSize)
      }
    }
    guard let outputPath else { return view }

    DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak view] in
      guard
        let contentView = view?.window?.contentView
      else { return }

      contentView.layoutSubtreeIfNeeded()
      if outputPath.hasSuffix(".pdf") {
        let data = contentView.dataWithPDF(inside: contentView.bounds)
        try? data.write(to: URL(fileURLWithPath: outputPath), options: .atomic)
        return
      }

      guard let bitmap = contentView.bitmapImageRepForCachingDisplay(in: contentView.bounds) else {
        return
      }
      contentView.cacheDisplay(in: contentView.bounds, to: bitmap)
      guard let data = bitmap.representation(using: .png, properties: [:]) else { return }
      try? data.write(to: URL(fileURLWithPath: outputPath), options: .atomic)
    }
    return view
  }

  func updateNSView(_ nsView: NSView, context: Context) {}
}

struct PrototypeSwitcher: View {
  @Binding var selection: PrototypeVariant

  var body: some View {
    HStack(spacing: 8) {
      Button {
        move(by: -1)
      } label: {
        Image(systemName: "chevron.left")
          .frame(width: 22, height: 22)
      }
      .buttonStyle(.borderless)
      .help("Previous prototype")

      Divider()
        .frame(height: 20)

      Menu {
        ForEach(PrototypeVariant.allCases) { variant in
          Button {
            selection = variant
          } label: {
            if variant == selection {
              Label("\(variant.rawValue) — \(variant.title)", systemImage: "checkmark")
            } else {
              Text("\(variant.rawValue) — \(variant.title)")
            }
          }
        }
      } label: {
        HStack(spacing: 8) {
          Text(selection.rawValue)
            .font(.caption.weight(.bold).monospaced())
            .foregroundStyle(.tint)
          Text(selection.title)
            .font(.callout.weight(.medium))
          MockBadge(compact: true)
        }
        .frame(minWidth: 190)
      }
      .menuStyle(.borderlessButton)

      Divider()
        .frame(height: 20)

      Button {
        move(by: 1)
      } label: {
        Image(systemName: "chevron.right")
          .frame(width: 22, height: 22)
      }
      .buttonStyle(.borderless)
      .help("Next prototype")
    }
    .padding(.horizontal, 10)
    .padding(.vertical, 7)
    .background(.regularMaterial, in: Capsule())
    .overlay {
      Capsule().stroke(.separator.opacity(0.6), lineWidth: 0.5)
    }
    .shadow(color: .black.opacity(0.14), radius: 12, y: 4)
    .focusable()
    .accessibilityElement(children: .contain)
    .accessibilityLabel("Prototype variant switcher")
  }

  private func move(by offset: Int) {
    let variants = PrototypeVariant.allCases
    guard let index = variants.firstIndex(of: selection) else { return }
    selection = variants[(index + offset + variants.count) % variants.count]
  }
}
