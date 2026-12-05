// Copyright 2026 Google LLC
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

import AVKit
import SwiftUI
import VisionKit
import WebKit

/// Every family of Aether-only SwiftUI API, written the way `docs/authoring_swiftui.md` and
/// `docs/llms-swiftui.txt` teach it, next to the stock SwiftUI, AVKit and WebKit idioms the
/// compiler also lowers. `aether_swift_dsl_build_test` compiles it against the real iOS SDK.
struct AetherApiSample: View {
  @State private var isOn = false
  @State private var selectedId = ""
  @State private var date = "2026-08-17"
  @State private var page = WebPage()
  @AppStorage("todos") private var todos: [SampleTodo] = []
  @Environment(\.aetherRouter) private var router
  @Environment(\.aetherI18n) private var l10n
  @Environment(\.aetherAuth) private var auth
  @Environment(\.aetherNotifications) private var notifications
  @Environment(\.platform) private var platform
  let player = useVideo("watch")
  @AetherQuery("rows", url: "/api/rows") private var rows
  @AetherEntity("product", id: \AetherApiSample.productId) private var product
  @AetherEntity("product", id: "item_2") private var fixedProduct
  @AetherEntitySet("catalog", fetchUrl: "/api/catalog", entityType: "product")
  private var catalog
  @AetherEntitySet("typed", fetchUrl: "/api/typed") private var typed: [SampleTodo]
  @AetherExperiment("new_header", fallback: false) private var newHeader

  var productId: String { selectedId.isEmpty ? "item_1" : selectedId }

  var body: some View {
    ScrollView {
      VStack(alignment: .leading, spacing: 12) {
        // Stock media and web content.
        AsyncImage(url: URL(string: "/hero.png")) { image in
          image.resizable().scaledToFill()
        } placeholder: {
          Color.clear
        }
        .accessibilityLabel("Hero")
        VideoPlayer(player: AVPlayer(url: URL(string: "https://example.com/a.mp4")!))
          .frame(height: 200)
        WebView(url: URL(string: "https://example.com")!)
        WebView(page)
          .onAppear { page.load(html: "<p>Hello</p>") }

        // Aether media.
        Video(
          id: "watch",
          url: "https://example.com/a.mp4",
          poster: "/poster.png",
          controls: true,
          mediaSession: MediaSession(title: "Clip", artist: "Aether"),
          background: .audio,
          pip: .auto,
          remotePlayback: true
        )
        .onNextTrack { player.enterPip() }
        Audio(url: "https://example.com/a.mp3", controls: true, preload: "metadata")
        Lottie(url: "/anim.json") { Text("Fallback") }

        // Graphics.
        Canvas { context, size in
          context.fill(Path(CGRect(x: 0, y: 0, width: 10, height: 10)), with: .color(.blue))
        }
        Svg(viewBox: "0 0 300 80", width: "100%", height: "100%") {
          SvgCircle(cx: 150, cy: 40, r: 8, fill: "#3b82f6") {
            SvgAnimate(
              attributeName: "r", values: "8;22;8", dur: "1.5s", repeatCount: "indefinite")
          }
          SvgRect(width: 40, height: 20, rx: 4, fill: "#10b981")
          SvgLine(x1: 0, y1: 40, x2: 300, y2: 40, stroke: "#e2e8f0", strokeWidth: 1)
          SvgPath(d: "M 0 0 L 10 10", stroke: "#ef4444", strokeWidth: 2)
          SvgText("Q1", x: 60, y: 75, fill: "#64748b", fontSize: 11, textAnchor: "middle")
          SvgGroup(transform: "translate(10, 0)") {
            SvgCircle(cx: 1, cy: 1, r: 1)
          }
        }
        ScriptCanvas(animate: true, targetFps: 60, onDraw: "(ctx, frame) => {}")
        ScriptCanvas(width: 300, height: 120, onDraw: "(ctx, frame) => {}")

        // Semantic table.
        DataTable {
          TableCaption("Regions")
          ColGroup {
            Col(width: "60%")
            Col(width: "40%")
          }
          Thead {
            DataTableRow {
              TableHeader("Region", scope: "col")
              TableHeader("Uptime", scope: "col")
            }
          }
          TableBody {
            DataTableRow {
              TableHeader("us-central1", scope: "row")
              TableCell("99.99%")
            }
          }
          TableFooter {
            DataTableRow {
              TableCell("Total", colSpan: 2)
            }
          }
        }

        // Layout, boundaries and components.
        FlowLayout(spacing: 8) {
          Badge("New")
          Badge("Beta", variant: .outline)
        }
        Suspense(fallback: { ProgressView() }) {
          Text("Streamed")
        }
        ErrorBoundary(fallback: { Text("Failed") }) {
          Text("Content")
        }
        LazyView(src: "/feed/content") { Color.clear }
        LazyView(lazyTargetUrl: "lazy_feed_item") { Color.clear }
        AetherTrans("legal.terms", components: ["b": .bold, "link": .link("/terms")])

        // Controls.
        Button("Primary") {}.buttonStyle(.borderedProminent)
        Button("Follow state") {}.buttonStyle(isOn ? .primary : .outline)
        Button("Ghost") {}.buttonStyle(.ghost)
        Button("Delete") {}.buttonStyle(.destructive)
        Toggle("Remember me", isOn: $isOn).toggleStyle(.checkbox)
        DatePicker("Date", selection: $date)
        Gauge(value: 32, in: 0...100, low: 50, high: 80, optimum: 20)

        // Native views.
        CameraView(facing: "back", onBarcodeScanned: { result in selectedId = result.data ?? "" }) {
          Text("Viewfinder")
        }
        NativeMapView(latitude: "37.4220", longitude: "-122.0841", zoom: "14") {
          Text("No map")
        }
        ThreeLive(autoRotate: "true", code: "scene.add(mesh);")

        // Localization, theme tokens, and actions.
        Text(String(localized: "cart.items", count: todos.count))
        Text(String(localized: "greeting", values: ["name": platform]))
        Text(
          Calendar.current.date(byAdding: .day, value: -1, to: .now)!
            .formatted(.relative(presentation: .named))
        )
        Text(product?.title ?? fixedProduct?.title ?? "")
          .foregroundStyle(AetherTheme.colors.textMuted)
          .lineSpacing(AetherTheme.leading.relaxed)
          .shadow(AetherTheme.elevation.level1)
          .animatePulse()
        Button("Save") {
          $product.update(["price": "1"], rollbackId: "save")
          Aether.dispatchAction("/api/ack")
          router.push("/next", ["transition": "slide-left"])
          l10n.changeLocale("es")
          auth.signOut()
          notifications.requestPermission()
          Aether.delayed(300) { selectedId = auth.account.id }
          haptic(.success)
          $rows.reload(force: true)
          $catalog.reload()
          Task {
            try await Aether.dispatchAction("/api/ack", rollbackOnError: true, rollbackId: "save")
          }
        }
        Text("\(catalog.count) \(typed.count) \(rows.count) \(newHeader ? 1 : 0)")
      }
      .padding(16)
      .onNotification { event in selectedId = event.id }
    }
  }
}

struct SampleTodo: Codable, Identifiable {
  let id: String
  var done: Bool
}

/// The system scanner, both ways the docs teach it: the CodeScanner package's `CodeScannerView`
/// and a VisionKit `DataScannerViewController` representable, each presented from a sheet.
struct CodeScannerSample: View {
  @State private var isShowingScanner = false
  @State private var isShowingDataScanner = false
  @State private var code = ""
  @State private var message = ""

  var body: some View {
    VStack {
      Button("Scan") { isShowingScanner = true }
      Button("Scan with VisionKit") {
        if DataScannerViewController.isSupported && DataScannerViewController.isAvailable {
          isShowingDataScanner = true
        } else {
          message = "Scanner unavailable"
        }
      }
      Text(code)
      Text(message)
      CodeScannerView(codeTypes: [.qr], scanMode: .continuous) { result in
        if case .success(let scan) = result { code = scan.string }
      }
    }
    .sheet(isPresented: $isShowingScanner) {
      CodeScannerView(codeTypes: [.qr], simulatedData: "https://example.com") { result in
        isShowingScanner = false
        switch result {
        case .success(let scan):
          code = scan.string
        case .failure(.permissionDenied):
          message = "Camera access denied"
        case .failure(let error):
          message = "Scan failed: \(error)"
        }
      }
    }
    .sheet(isPresented: $isShowingDataScanner) {
      SampleDataScanner(scannedCode: $code, isPresented: $isShowingDataScanner)
    }
  }
}

struct SampleDataScanner: UIViewControllerRepresentable {
  @Binding var scannedCode: String
  @Binding var isPresented: Bool

  func makeUIViewController(context: Context) -> DataScannerViewController {
    let scanner = DataScannerViewController(
      recognizedDataTypes: [.barcode(symbologies: [.qr])],
      qualityLevel: .balanced,
      recognizesMultipleItems: false,
      isHighFrameRateTrackingEnabled: false,
      isPinchToZoomEnabled: true,
      isGuidanceEnabled: true,
      isHighlightingEnabled: true
    )
    scanner.delegate = context.coordinator
    try? scanner.startScanning()
    return scanner
  }

  func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}

  func makeCoordinator() -> Coordinator { Coordinator(parent: self) }

  final class Coordinator: NSObject, DataScannerViewControllerDelegate {
    let parent: SampleDataScanner
    init(parent: SampleDataScanner) { self.parent = parent }

    func dataScanner(
      _ dataScanner: DataScannerViewController,
      didAdd addedItems: [RecognizedItem],
      allItems: [RecognizedItem]
    ) {
      if case .barcode(let barcode) = addedItems.first, let payload = barcode.payloadStringValue {
        parent.scannedCode = payload
        parent.isPresented = false
      }
    }
  }
}
