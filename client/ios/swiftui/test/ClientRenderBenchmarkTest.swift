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

import AetherProtocol
import Foundation
import SwiftUI
import UIKit
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Cross-platform Client Render benchmark suite for the iOS SwiftUI SDK on the iOS Simulator.
///
/// Measures the mobile equivalent of Web's **Client Render** metric: the time from having a
/// serialized `.pb` layout payload in memory to having the SwiftUI hierarchy materialized, laid
/// out and committed inside a `360x640` `UIHostingController` window.
/// - **parse** (`parseUs`): `applySerializedLayout` (UPB arena parse, initial `StateStore` seed,
///   CEL/binding evaluation, `render_tree` publication across the C ABI) plus
///   `registerViewportGeneration`.
/// - **render** (`composeUs`): assigning the route as the hosting controller's root view and
///   `GoldenRouteHost.renderUntilStable()`: forced `layoutIfNeeded()` (SwiftUI graph update, view
///   materialization, UIKit representables, layout), `CATransaction.flush()` (the app-side Core
///   Animation commit), one non-blocking run-loop turn, and repeat until the hosting view no
///   longer needs layout (at least two passes). Render-server rasterization and GPU work are not
///   included: the simulator renders them in another process.
/// - **render minus baseline** (`composeMinusBaselineUs`): render p50 minus the p50 of an
///   empty-mount baseline (a `Color.clear` root through the same assignment and render boundary),
///   sampled interleaved with the route so both see the same drift.
/// - **total** (`totalUs`): parse + render of the same iteration.
/// - **update** (`updateUs`): on a mounted route, one state write that a few nodes depend on,
///   delivered the way `UiViewportCanvas.handleDrainedChanges` delivers it, until the view has
///   re-rendered to a stable, committed state (see `testClientRenderBenchmarkAcrossGoldenRoutes`).
///
/// No probe or per-node instrumentation is installed for timed runs: nothing here adds work to a
/// node's body. Structural counts (arena nodes, CALayers/UIViews, node types, pure-layout STACKs,
/// mounted-node counts) come from a separate untimed pass.
///
/// Scenarios:
/// - **Cold mount + update** (`testClientRenderBenchmarkAcrossGoldenRoutes`): the Phase 0
///   baseline. Writes `ios_render_benchmark.json` to `TEST_UNDECLARED_OUTPUTS_DIR`.
/// - **Warm route swap** (`testWarmRouteSwapBenchmark`): one viewport, store and hosting
///   controller for the whole run; each route is applied in place over the previous one and
///   SwiftUI diffs the new tree against the mounted one, as `UiViewportCanvas` navigation does.
/// - **Full-tree invalidation** (`testFullTreeInvalidationBenchmark`): every mounted node is
///   invalidated through `NodeInvalidationTracker`, the path engine patches and state writes
///   take, and the resulting re-render is timed against a no-op layout pass.
/// - **Perf flag A/B** (`testPerfFlagAB`, skipped unless `AETHER_BENCH_AB=<flag>` is set): the
///   cold-mount and update measurements with one `PerfFlags` flag off and on, interleaved
///   ABBA in one process. Writes `ios_ab_<flag>_off.json` / `ios_ab_<flag>_on.json`. Use this,
///   not two separate runs, to judge an optimisation: separate runs land on different Macs and
///   differ by ~17-20%.
///
/// Every table is labelled with the build mode. `fastbuild` compiles Swift at `-Onone`, where
/// generics, existentials and `AnyView` cost several times what they do in a release build, so
/// compare optimized numbers (`bazel test -c opt`) when judging a change to the render path.
@MainActor
final class ClientRenderBenchmarkTest: XCTestCase {

  /// Iterations of the Phase 0 cold-mount/update benchmark.
  private static let warmupIterations = 5
  private static let measuredIterations = 40
  /// Iterations of the secondary scenarios (warm swap, full-tree invalidation).
  private static let secondaryWarmupIterations = 2
  private static let secondaryMeasuredIterations = 5
  /// A key with up to this many dependents counts as "a few nodes" for the update scenario.
  private static let maxUpdateDependents = 8

  /// Label for the build mode the numbers were measured under.
  private static var buildMode: String {
    #if DEBUG
      return "DEBUG (-Onone)"
    #else
      return "OPTIMIZED"
    #endif
  }

  private func cstr(_ s: String) -> UnsafePointer<CChar> {
    return (s as NSString).utf8String!
  }

  private static func nowNs() -> UInt64 { DispatchTime.now().uptimeNanoseconds }

  private static func us(_ start: UInt64, _ end: UInt64) -> Int64 {
    return Int64((end - start) / 1_000)
  }

  /// Median of `values` (mean of the middle two for an even count); 0 when empty.
  private static func median(_ values: [Int64]) -> Int64 {
    guard !values.isEmpty else { return 0 }
    let sorted = values.sorted()
    let mid = sorted.count / 2
    return sorted.count % 2 == 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2
  }

  private static func p50p90(_ samples: [Int64]) -> (p50: Int64, p90: Int64) {
    let sorted = samples.sorted()
    return (GoldenRoutes.percentile(sorted, 0.5), GoldenRoutes.percentile(sorted, 0.9))
  }

  /// Ids `tracker` holds mounted, minus `LazyScrollContent`'s `<scroll>:lazy-scroll` dependency
  /// scope: a bookkeeping id, not a node, that exists only with `lazyScrollByDefault` on.
  private static func mountedCount(_ tracker: NodeInvalidationTracker) -> Int {
    return tracker.mountedNodeIds.lazy.filter { !$0.hasSuffix(":lazy-scroll") }.count
  }

  /// Runs `body` with `PerfFlags.lazyScrollMinItems` overridden by
  /// `AETHER_BENCH_LAZY_MIN_ITEMS` and `PerfFlags.repeaterWindow` by
  /// `AETHER_BENCH_REPEATER_WINDOW` when set (as Android's benchmark does; a window of 0 mounts
  /// every repeater item up front, the behaviour before windowing), restoring them after. `body`
  /// gets a sentence for the JSON note, empty when neither is overridden.
  private func withLazyMinItemsOverride(_ body: (String) throws -> Void) rethrows {
    let original = PerfFlags.lazyScrollMinItems
    let originalWindow = PerfFlags.repeaterWindow
    defer {
      PerfFlags.lazyScrollMinItems = original
      PerfFlags.repeaterWindow = originalWindow
    }
    var note = ""
    if let raw = ProcessInfo.processInfo.environment["AETHER_BENCH_LAZY_MIN_ITEMS"],
      let value = Int(raw)
    {
      PerfFlags.lazyScrollMinItems = value
      note = " lazyScrollMinItems=\(value) (AETHER_BENCH_LAZY_MIN_ITEMS)."
      print("lazyScrollMinItems=\(value) from AETHER_BENCH_LAZY_MIN_ITEMS")
    }
    if let raw = ProcessInfo.processInfo.environment["AETHER_BENCH_REPEATER_WINDOW"],
      let value = Int(raw)
    {
      PerfFlags.repeaterWindow = value
      note += " repeaterWindow=\(value) (AETHER_BENCH_REPEATER_WINDOW)."
      print("repeaterWindow=\(value) from AETHER_BENCH_REPEATER_WINDOW")
    }
    try body(note)
  }

  // MARK: - Structural pass (untimed)

  /// Flags that disqualify a STACK from being a pure-layout wrapper: any decoration segment
  /// (which already covers a11y, semantics, taps, gestures and logging), and anything that makes
  /// the node reactive or addressable at render time (bindings, class selectors, dependency or
  /// local scopes, local-store reads, animations, lifecycle hooks, actions).
  private static let notPureLayoutFlags: UInt64 =
    RENDER_FLAG_ANY_DECORATION_MASK | RENDER_FLAG_HAS_REACTIVE_BINDINGS
    | RENDER_FLAG_HAS_CLASS_SELECTORS | RENDER_FLAG_NEEDS_DEPENDENCY_SCOPE
    | RENDER_FLAG_HAS_LOCAL_SCOPE_OR_VISIBILITY | RENDER_FLAG_MAY_READ_LOCAL_STORE
    | RENDER_FLAG_HAS_ANIMATION | RENDER_FLAG_HAS_INTERNAL_LIFECYCLE | RENDER_FLAG_HAS_ACTIONS
    | RENDER_FLAG_HAS_A11Y_PROPS | RENDER_FLAG_HAS_SEMANTICS_EXTRAS

  private struct RouteStructure {
    let arenaNodes: Int
    /// CALayers / UIViews in the hosting hierarchy after mount and a settle.
    let layers: Int
    let views: Int
    /// CALayers and mounted ids right at the render boundary, before any settle: equal to the
    /// settled counts when the timed region captured the whole mount. Mounted ids are what
    /// `NodeInvalidationTracker` holds (node ids and dependency-scope ids) minus
    /// `LazyScrollContent`'s own `<scroll>:lazy-scroll` scope, which exists only with
    /// `lazyScrollByDefault` on (see `mountedCount`).
    let layersAtBoundary: Int
    let mountedAtBoundary: Int
    let mountedAfterSettle: Int
    let renderPasses: Int
    let histogram: [String: Int]
    let pureLayoutStacks: Int
    let pureLayoutStacksSoleChild: Int
    /// The state key the update scenario writes, and how many arena nodes declare it.
    let updateKey: String?
    let updateDependents: Int
  }

  /// Parses and mounts `data` once, untimed, and counts everything the timed runs must not.
  private func measureStructure(data: Data, routeName: String, host: GoldenRouteHost) throws
    -> RouteStructure
  {
    let viewport = UiViewportState()
    let stateStore = StateStore()
    let tracker = NodeInvalidationTracker()
    defer { withExtendedLifetime(viewport) {} }
    viewport.syncRepeaterWindow()
    try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let root = upbRoot(vp: vp)
    XCTAssertTrue(root.resolves(vp: vp), "Root must resolve for \(routeName)")

    // Arena walk, keeping each node's parent.
    var nodes: [(node: UpbNode, parent: UpbNode?)] = []
    func walk(_ node: UpbNode, _ parent: UpbNode?) {
      guard node.resolves(vp: vp) else { return }
      nodes.append((node, parent))
      node.forEachChild(vp: vp) { walk($0, node) }
    }
    walk(root, nil)

    var histogram: [String: Int] = [:]
    var dependents: [String: Int] = [:]
    var keyComponents = Set<String>()
    for (node, _) in nodes {
      histogram[GoldenRoutes.componentKey(of: node, vp: vp), default: 0] += 1
      for key in node.declaredStateDependencies(vp: vp) {
        keyComponents.formUnion(key.split(separator: ".").map(String.init))
        guard !key.isEmpty, key != UpbNode.wildcardStateDependency, !key.hasPrefix("sys.")
        else { continue }
        dependents[key, default: 0] += 1
      }
    }

    // Pure-layout STACKs. A node whose id appears as a component of some state key
    // (`class.<id>.x`, `dialog.<id>.open`, ...) is id-targeted and does not count.
    var pureStacks = 0
    var soleChild = 0
    for (node, parent) in nodes {
      guard ClientNodeType.fromProtoType(node.type(vp: vp)) == .stack,
        (node.renderFlags(vp: vp) & Self.notPureLayoutFlags) == 0
      else { continue }
      let id = node.id(vp: vp)
      if !id.isEmpty && keyComponents.contains(id) { continue }
      pureStacks += 1
      if let parent = parent, parent.childCount(vp: vp) == 1 {
        let parentType = ClientNodeType.fromProtoType(parent.type(vp: vp))
        if parentType == .box || parentType == .scrollView { soleChild += 1 }
      }
    }

    // Update key: the most-depended-on key with at most `maxUpdateDependents` dependents, else
    // the least-depended-on key; ties go to the alphabetically first key. Only leaf keys count:
    // an expression over `card.title` declares both `card.title` and its root `card`, and
    // writing the bare root would exercise nothing a real update does.
    let leaves = dependents.filter { entry in
      entry.key != "sys" && !dependents.keys.contains { $0.hasPrefix(entry.key + ".") }
    }
    let few = leaves.filter { $0.value <= Self.maxUpdateDependents }
    let chosen: (key: String, value: Int)? =
      few.isEmpty
      ? leaves.min { ($0.value, $0.key) < ($1.value, $1.key) }
      : few.min { (-$0.value, $0.key) < (-$1.value, $1.key) }

    host.unmount()
    let passes = host.mount(
      root: root, viewport: viewport, stateStore: stateStore, tracker: tracker)
    let layersAtBoundary = host.layerCount()
    let mountedAtBoundary = Self.mountedCount(tracker)
    GoldenRoutes.settle(0.1)
    let structure = RouteStructure(
      arenaNodes: nodes.count,
      layers: host.layerCount(),
      views: host.viewCount(),
      layersAtBoundary: layersAtBoundary,
      mountedAtBoundary: mountedAtBoundary,
      mountedAfterSettle: Self.mountedCount(tracker),
      renderPasses: passes,
      histogram: histogram,
      pureLayoutStacks: pureStacks,
      pureLayoutStacksSoleChild: soleChild,
      updateKey: chosen?.key,
      updateDependents: chosen?.value ?? 0)
    host.unmount()
    return structure
  }

  /// A value different from `current` that stays in the same shape (bool, number, string).
  private static func alternateValue(for current: String?) -> String {
    let value = current ?? ""
    switch value {
    case "true": return "false"
    case "false": return "true"
    case "": return "1"
    default:
      if let int = Int(value) { return String(int + 1) }
      if let double = Double(value) { return String(double + 1) }
      return value + " (updated)"
    }
  }

  // MARK: - Update scenario

  private struct UpdateSample {
    let updateUs: [Int64]
    let noopUs: [Int64]
    /// Iterations where no mounted node subscribed to a dependent (the canvas would redraw).
    let fallbacks: Int
  }

  /// Mounts the route, then times `measuredIterations` writes of `key`, alternating between a
  /// new value and the original. Each write is delivered as `UiViewportCanvas.handleDrainedChanges`
  /// delivers a drained batch -- the changed key is reconciled into the viewport, and one
  /// `invalidate(stateKeys:nodeIds:)` re-renders the changed handles it returned plus the readers
  /// of the key, synchronously -- and the timed region ends on `renderUntilStable()`. Not
  /// included: the canvas's state derivation (`runStateDerivation`) and the asynchronous drain hop
  /// that precedes the handler.
  private func measureUpdate(
    data: Data, routeName: String, key: String, host: GoldenRouteHost,
    warmup: Int = ClientRenderBenchmarkTest.warmupIterations,
    measured: Int = ClientRenderBenchmarkTest.measuredIterations
  ) throws -> UpdateSample {
    let viewport = UiViewportState()
    let stateStore = StateStore()
    let tracker = NodeInvalidationTracker()
    defer { withExtendedLifetime(viewport) {} }
    viewport.syncRepeaterWindow()
    try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    host.mount(root: upbRoot(vp: vp), viewport: viewport, stateStore: stateStore, tracker: tracker)
    GoldenRoutes.settle(0.1)

    let original = stateStore.getState(key: key) ?? ""
    let values = [Self.alternateValue(for: original), original]
    var updateUs: [Int64] = []
    var noopUs: [Int64] = []
    var fallbacks = 0
    for iter in 0..<(warmup + measured) {
      let noopStart = Self.nowNs()
      host.renderUntilStable()
      let noopEnd = Self.nowNs()

      let value = values[iter % 2]
      let start = Self.nowNs()
      stateStore.setState(key: key, value: value)
      // Both arms reconcile a key that is already in the store, as the canvas drain does; the
      // off arm is the UniFFI `applyChangedKeysHandles` path the fast C ABI replaces.
      let changed = viewport.applyChangedKeysFast([key])
      let delivered = tracker.invalidate(
        stateKeys: [key],
        nodeIds: viewport.nodeIds(forHandles: changed, isMounted: { tracker.isMounted($0) }))
      host.renderUntilStable()
      let end = Self.nowNs()

      if iter >= warmup {
        updateUs.append(Self.us(start, end))
        noopUs.append(Self.us(noopStart, noopEnd))
        if !delivered { fallbacks += 1 }
      }
      GoldenRoutes.settle(0.01)
    }
    host.unmount()
    return UpdateSample(updateUs: updateUs, noopUs: noopUs, fallbacks: fallbacks)
  }

  // MARK: - Cold mount + update (Phase 0 baseline)

  /// The Phase 0 baseline: per route, parse, render, render minus the empty-mount baseline,
  /// total and update, p50/p90 over `measuredIterations` after `warmupIterations`.
  ///
  /// Cold mounts run round-robin (every route once per iteration) rather than all iterations of
  /// one route back to back, so slow drift over the run lands evenly on every route instead of
  /// on whichever routes come first. Each cold iteration is: empty-mount baseline, unmount,
  /// parse into a fresh viewport and store, render, unmount, a 5 ms settle. The update scenario
  /// then runs per route on a fresh mount; routes whose nodes declare no state dependency (other
  /// than `sys.*`) report `updateUs: null`. `AETHER_BENCH_LAZY_MIN_ITEMS` overrides
  /// `PerfFlags.lazyScrollMinItems` for the run.
  func testClientRenderBenchmarkAcrossGoldenRoutes() throws {
    try withLazyMinItemsOverride { try runClientRenderBenchmark(extraNote: $0) }
  }

  private func runClientRenderBenchmark(extraNote: String) throws {
    let routes = try GoldenRoutes.suffixes.map { try GoldenRoutes.load(suffix: $0) }
    let host = GoldenRouteHost()

    // Untimed structural pass; it also warms every code path the timed runs take.
    let structures = try routes.map {
      try measureStructure(data: $0.data, routeName: $0.name, host: host)
    }

    var parseUs = [[Int64]](repeating: [], count: routes.count)
    var renderUs = [[Int64]](repeating: [], count: routes.count)
    var baselineUs = [[Int64]](repeating: [], count: routes.count)
    var totalUs = [[Int64]](repeating: [], count: routes.count)
    for iter in 0..<(Self.warmupIterations + Self.measuredIterations) {
      for (index, route) in routes.enumerated() {
        let baselineStart = Self.nowNs()
        host.mountEmptyBaseline()
        let baselineEnd = Self.nowNs()
        host.unmount()

        let viewport = UiViewportState()
        let stateStore = StateStore()
        let tracker = NodeInvalidationTracker()
        viewport.syncRepeaterWindow()
        let parseStart = Self.nowNs()
        try applySerializedLayout(
          bytes: route.data, viewportState: viewport, stateStore: stateStore)
        let vp = viewport.getRawPointerOrZero()
        registerViewportGeneration(vp: vp)
        let parseEnd = Self.nowNs()
        let root = upbRoot(vp: vp)

        let renderStart = Self.nowNs()
        host.mount(root: root, viewport: viewport, stateStore: stateStore, tracker: tracker)
        let renderEnd = Self.nowNs()

        host.unmount()
        withExtendedLifetime(viewport) {}
        GoldenRoutes.settle(0.005)

        if iter >= Self.warmupIterations {
          let parse = Self.us(parseStart, parseEnd)
          let render = Self.us(renderStart, renderEnd)
          parseUs[index].append(parse)
          renderUs[index].append(render)
          baselineUs[index].append(Self.us(baselineStart, baselineEnd))
          totalUs[index].append(parse + render)
        }
      }
    }

    var updates: [UpdateSample?] = []
    for (index, route) in routes.enumerated() {
      guard let key = structures[index].updateKey else {
        updates.append(nil)
        continue
      }
      updates.append(
        try measureUpdate(data: route.data, routeName: route.name, key: key, host: host))
    }

    // Aggregate.
    var routeJson: [[String: Any]] = []
    var composeP50s: [Int64] = []
    var totalP50s: [Int64] = []
    var updateP50s: [Int64] = []
    var minusBaselineP50s: [Int64] = []
    var table: [String] = []
    var structureTable: [String] = []
    for (index, route) in routes.enumerated() {
      let s = structures[index]
      XCTAssertGreaterThan(s.arenaNodes, 0, "Arena node count must be > 0 for \(route.name)")
      let parse = Self.p50p90(parseUs[index])
      let render = Self.p50p90(renderUs[index])
      let baseline = Self.p50p90(baselineUs[index])
      let total = Self.p50p90(totalUs[index])
      let minusBaseline = render.p50 - baseline.p50
      let update = updates[index].map { Self.p50p90($0.updateUs) }
      let noop = updates[index].map { Self.p50p90($0.noopUs) }
      composeP50s.append(render.p50)
      totalP50s.append(total.p50)
      minusBaselineP50s.append(minusBaseline)
      if let update = update { updateP50s.append(update.p50) }

      routeJson.append([
        "route": route.name,
        "nodes": s.arenaNodes,
        "layoutNodes": s.layers,
        "parseUs": ["p50": parse.p50, "p90": parse.p90],
        "composeUs": ["p50": render.p50, "p90": render.p90],
        "composeMinusBaselineUs": ["p50": minusBaseline],
        "totalUs": ["p50": total.p50, "p90": total.p90],
        "updateUs": update.map { ["p50": $0.p50, "p90": $0.p90] as [String: Any] } ?? NSNull(),
      ])

      table.append(
        String(
          format: "%-28s | %5d | %6d | %8lld | %8lld | %8lld | %8lld | %8lld | %8lld | %8s | %8s",
          cstr(route.name), s.arenaNodes, s.layers, parse.p50, render.p50, render.p90,
          baseline.p50, minusBaseline, total.p50,
          cstr(update.map { String($0.p50) } ?? "-"), cstr(update.map { String($0.p90) } ?? "-")))
      let histogram = s.histogram.sorted { ($0.value, $1.key) > ($1.value, $0.key) }
        .map { "\($0.key)=\($0.value)" }.joined(separator: " ")
      structureTable.append(
        String(
          format:
            "%-28s | %5d | %6d/%-6d | %5d | %4d/%-4d | %d | %5d | %4d | %@ "
            + "(deps=%d, noop p50=%@us, fallbacks=%@)",
          cstr(route.name), s.arenaNodes, s.layersAtBoundary, s.layers, s.views,
          s.mountedAtBoundary, s.mountedAfterSettle, s.renderPasses, s.pureLayoutStacks,
          s.pureLayoutStacksSoleChild, (s.updateKey ?? "-") as NSString, s.updateDependents,
          (noop.map { String($0.p50) } ?? "-") as NSString,
          (updates[index].map { String($0.fallbacks) } ?? "-") as NSString))
      structureTable.append("    types: \(histogram)")
    }

    func mean(_ values: [Int64]) -> Int64 {
      values.isEmpty ? 0 : Int64((Double(values.reduce(0, +)) / Double(values.count)).rounded())
    }
    let suite: [String: Any] = [
      "composeP50Median": Self.median(composeP50s),
      "composeP50Mean": mean(composeP50s),
      "composeP50Sum": composeP50s.reduce(0, +),
      "totalP50Median": Self.median(totalP50s),
      "totalP50Mean": mean(totalP50s),
      "totalP50Sum": totalP50s.reduce(0, +),
      "updateP50Median": Self.median(updateP50s),
    ]
    let note =
      "iOS Simulator, \(Self.buildMode), 360x640 UIHostingController. parse = "
      + "applySerializedLayout + registerViewportGeneration. compose = rootView assignment + "
      + "renderUntilStable (forced layoutIfNeeded + CATransaction.flush + one run-loop turn, "
      + ">=2 passes, until the hosting view no longer needs layout); excludes render-server/GPU. "
      + "composeMinusBaseline = compose p50 - empty-mount (Color.clear) p50, interleaved. "
      + "update = one state write to a key with <= \(Self.maxUpdateDependents) declared "
      + "dependents (applyChangedKeysFast + invalidate(stateKeys:nodeIds:) of the returned "
      + "changed handles + renderUntilStable), no state "
      + "derivation. layoutNodes = CALayers in the hosting layer tree after mount. No per-node "
      + "probes during timed runs. \(Self.warmupIterations) warmup + \(Self.measuredIterations) "
      + "measured iterations, cold mounts round-robin across routes. All times in microseconds."
      + extraNote
    let json: [String: Any] = [
      "platform": "ios",
      "note": note,
      "iterations": Self.measuredIterations,
      "routes": routeJson,
      "suite": suite,
    ]
    let jsonData = try JSONSerialization.data(
      withJSONObject: json, options: [.prettyPrinted, .sortedKeys])
    let outputsDir = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] ?? "/tmp"
    let outputURL = URL(fileURLWithPath: outputsDir)
      .appendingPathComponent("ios_render_benchmark.json")
    try jsonData.write(to: outputURL)

    var lines: [String] = []
    lines.append("")
    lines.append(
      "=== IOS (SIMULATOR SWIFTUI) CLIENT RENDER BENCHMARK: COLD MOUNT + UPDATE [\(Self.buildMode)]"
        + " (\(Self.measuredIterations) iterations, us) ===")
    lines.append(
      String(
        format: "%-28s | %5s | %6s | %8s | %8s | %8s | %8s | %8s | %8s | %8s | %8s",
        cstr("Route"), cstr("Nodes"), cstr("Layers"), cstr("Parse50"), cstr("Rend50"),
        cstr("Rend90"), cstr("Base50"), cstr("R-Base50"), cstr("Total50"), cstr("Upd50"),
        cstr("Upd90")))
    lines.append(String(repeating: "-", count: 132))
    lines.append(contentsOf: table)
    lines.append(String(repeating: "-", count: 132))
    lines.append(
      "SUITE render p50: median=\(Self.median(composeP50s)) mean=\(mean(composeP50s)) "
        + "sum=\(composeP50s.reduce(0, +)) | render-baseline p50: "
        + "median=\(Self.median(minusBaselineP50s)) sum=\(minusBaselineP50s.reduce(0, +)) | "
        + "total p50: median=\(Self.median(totalP50s)) mean=\(mean(totalP50s)) "
        + "sum=\(totalP50s.reduce(0, +)) | update p50: median=\(Self.median(updateP50s)) "
        + "(\(updateP50s.count) routes)")
    lines.append("")
    lines.append(
      "=== IOS STRUCTURE (untimed): route | nodes | layers boundary/settled | views | "
        + "mounted ids boundary/settled | render passes | pure-layout STACKs | sole child of "
        + "BOX/SCROLL_VIEW | update key ===")
    lines.append(contentsOf: structureTable)
    lines.append("JSON: \(outputURL.path)")
    lines.append("=======================================================")
    print(lines.joined(separator: "\n"))
  }

  // MARK: - Perf flag A/B

  /// Cold-mount rounds of the A/B; each measures every route four times, `off on on off`.
  private static let abWarmupIterations = 3
  private static let abMeasuredIterations = 20
  /// Update blocks: `abUpdateRounds` rounds of `off on on off`, each block one fresh mount with
  /// `abUpdateBlockIterations` measured writes.
  private static let abUpdateRounds = 2
  private static let abUpdateBlockWarmup = 2
  private static let abUpdateBlockIterations = 10

  /// Samples one variant of the A/B collects per route.
  private struct ABSamples {
    var parseUs: [[Int64]]
    var renderUs: [[Int64]]
    var baselineUs: [[Int64]]
    var totalUs: [[Int64]]
    var updateUs: [[Int64]]

    init(routes: Int) {
      parseUs = Array(repeating: [], count: routes)
      renderUs = parseUs
      baselineUs = parseUs
      totalUs = parseUs
      updateUs = parseUs
    }
  }

  /// A/B of one or more `PerfFlags` in one process, for comparisons that the ~17-20%
  /// run-to-run noise between separate runs (different Forge Macs) would swamp.
  ///
  /// Runs only when asked: `--test_env=AETHER_BENCH_AB=<flag>[,<flag>...]` (names from
  /// `PerfFlags.names`; Bazel forwards it into the simulator as `SIMCTL_CHILD_*`), and is
  /// skipped otherwise so an ordinary run of the target does not pay for it.
  /// `AETHER_BENCH_LAZY_MIN_ITEMS` overrides `PerfFlags.lazyScrollMinItems` for the run.
  /// For each flag, every route is measured with the flag off and on, interleaved in ABBA order
  /// (`off on on off`) so drift lands on both sides equally: cold mounts round-robin across
  /// routes, then the update scenario in alternating blocks. Writes `ios_ab_<flag>_off.json` and
  /// `ios_ab_<flag>_on.json` to `TEST_UNDECLARED_OUTPUTS_DIR`, in the Phase 0 schema, for
  /// `tools/bench_compare.py`.
  func testPerfFlagAB() throws {
    let flags = (ProcessInfo.processInfo.environment["AETHER_BENCH_AB"] ?? "")
      .split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }
      .filter { !$0.isEmpty }
    guard !flags.isEmpty else {
      throw XCTSkip("Set --test_env=AETHER_BENCH_AB=<flag>[,<flag>...] to run the A/B")
    }
    print("A/B flags \(flags) from AETHER_BENCH_AB")
    try withLazyMinItemsOverride { extraNote in
      for flag in flags {
        guard let original = PerfFlags.get(flag) else {
          XCTFail("Unknown PerfFlags flag \(flag); known: \(PerfFlags.names)")
          continue
        }
        defer { PerfFlags.set(flag, original) }
        try runPerfFlagAB(flag: flag, extraNote: extraNote)
      }
    }
  }

  private func runPerfFlagAB(flag: String, extraNote: String) throws {
    let routes = try GoldenRoutes.suffixes.map { try GoldenRoutes.load(suffix: $0) }
    let host = GoldenRouteHost()
    let variants = [false, true]

    // Untimed structure per variant (layers and mounted ids differ once content is lazy).
    var structures: [[RouteStructure]] = []
    for value in variants {
      PerfFlags.set(flag, value)
      var sideStructures: [RouteStructure] = []
      for route in routes {
        sideStructures.append(
          try measureStructure(data: route.data, routeName: route.name, host: host))
      }
      structures.append(sideStructures)
    }

    var samples = [ABSamples(routes: routes.count), ABSamples(routes: routes.count)]
    let abba = [false, true, true, false]
    for iter in 0..<(Self.abWarmupIterations + Self.abMeasuredIterations) {
      for (index, route) in routes.enumerated() {
        for value in abba {
          PerfFlags.set(flag, value)
          let baselineStart = Self.nowNs()
          host.mountEmptyBaseline()
          let baselineEnd = Self.nowNs()
          host.unmount()

          let viewport = UiViewportState()
          let stateStore = StateStore()
          let tracker = NodeInvalidationTracker()
          viewport.syncRepeaterWindow()
          let parseStart = Self.nowNs()
          try applySerializedLayout(
            bytes: route.data, viewportState: viewport, stateStore: stateStore)
          let vp = viewport.getRawPointerOrZero()
          registerViewportGeneration(vp: vp)
          let parseEnd = Self.nowNs()
          let root = upbRoot(vp: vp)
          let renderStart = Self.nowNs()
          host.mount(root: root, viewport: viewport, stateStore: stateStore, tracker: tracker)
          let renderEnd = Self.nowNs()
          host.unmount()
          withExtendedLifetime(viewport) {}
          GoldenRoutes.settle(0.005)

          if iter >= Self.abWarmupIterations {
            let side = value ? 1 : 0
            let parse = Self.us(parseStart, parseEnd)
            let render = Self.us(renderStart, renderEnd)
            samples[side].parseUs[index].append(parse)
            samples[side].renderUs[index].append(render)
            samples[side].baselineUs[index].append(Self.us(baselineStart, baselineEnd))
            samples[side].totalUs[index].append(parse + render)
          }
        }
      }
    }

    // The update key is chosen from the arena, which the flag does not change.
    for (index, route) in routes.enumerated() {
      guard let key = structures[0][index].updateKey else { continue }
      for _ in 0..<Self.abUpdateRounds {
        for value in abba {
          PerfFlags.set(flag, value)
          let sample = try measureUpdate(
            data: route.data, routeName: route.name, key: key, host: host,
            warmup: Self.abUpdateBlockWarmup, measured: Self.abUpdateBlockIterations)
          samples[value ? 1 : 0].updateUs[index].append(contentsOf: sample.updateUs)
        }
      }
    }

    let outputsDir = ProcessInfo.processInfo.environment["TEST_UNDECLARED_OUTPUTS_DIR"] ?? "/tmp"
    var summaries: [[String: Int64]] = []
    for (side, value) in variants.enumerated() {
      let (json, summary) = abJSON(
        flag: flag, value: value, routes: routes.map(\.name), structures: structures[side],
        samples: samples[side], extraNote: extraNote)
      summaries.append(summary)
      let url = URL(fileURLWithPath: outputsDir)
        .appendingPathComponent("ios_ab_\(flag)_\(value ? "on" : "off").json")
      try JSONSerialization.data(withJSONObject: json, options: [.prettyPrinted, .sortedKeys])
        .write(to: url)
      print("JSON: \(url.path)")
    }

    var lines: [String] = []
    lines.append("")
    lines.append(
      "=== IOS A/B \(flag) [\(Self.buildMode)] (ABBA, \(Self.abMeasuredIterations) rounds, us;"
        + " off -> on) ===")
    lines.append(
      String(
        format: "%-28s | %15s | %15s | %15s | %11s | %11s", cstr("Route"),
        cstr("Render50"), cstr("Total50"), cstr("Update50"), cstr("Layers"), cstr("Mounted*")))
    var worstRoute = (name: "", ratio: 0.0)
    for (index, route) in routes.enumerated() {
      func pair(_ metric: KeyPath<ABSamples, [[Int64]]>) -> String {
        let off = Self.p50p90(samples[0][keyPath: metric][index]).p50
        let on = Self.p50p90(samples[1][keyPath: metric][index]).p50
        return samples[0][keyPath: metric][index].isEmpty ? "-" : "\(off)->\(on)"
      }
      for metric in [\ABSamples.renderUs, \ABSamples.updateUs]
      where !samples[0][keyPath: metric][index].isEmpty {
        let off = Self.p50p90(samples[0][keyPath: metric][index]).p50
        let on = Self.p50p90(samples[1][keyPath: metric][index]).p50
        let ratio = Double(on) / Double(max(off, 1))
        if ratio > worstRoute.ratio { worstRoute = (route.name, ratio) }
      }
      lines.append(
        String(
          format: "%-28s | %15s | %15s | %15s | %11s | %11s", cstr(route.name),
          cstr(pair(\.renderUs)), cstr(pair(\.totalUs)), cstr(pair(\.updateUs)),
          cstr("\(structures[0][index].layers)->\(structures[1][index].layers)"),
          cstr(
            "\(structures[0][index].mountedAfterSettle)->\(structures[1][index].mountedAfterSettle)"
          )))
    }
    lines.append(
      "SUITE render p50 median \(summaries[0]["compose"] ?? 0) -> \(summaries[1]["compose"] ?? 0)"
        + " | total p50 median \(summaries[0]["total"] ?? 0) -> \(summaries[1]["total"] ?? 0)"
        + " | update p50 median \(summaries[0]["update"] ?? 0) -> \(summaries[1]["update"] ?? 0)")
    lines.append(
      Self.gateLine(
        render: (summaries[0]["compose"] ?? 0, summaries[1]["compose"] ?? 0),
        update: (summaries[0]["update"] ?? 0, summaries[1]["update"] ?? 0),
        worstRoute: worstRoute))
    lines.append(
      "* mounted ids after settle: node ids and dependency scopes held by NodeInvalidationTracker,"
        + " excluding LazyScrollContent's <scroll>:lazy-scroll scope")
    lines.append("=======================================================")
    print(lines.joined(separator: "\n"))
  }

  /// The plan's Phase 6 exit criteria, informational only (the flag may flip before parity):
  /// suite render and update p50 medians within 1.10x, and no route's render or update p50
  /// above 1.25x. Simulator numbers; OmniLab device runs still confirm.
  static func gateLine(
    render: (Int64, Int64), update: (Int64, Int64), worstRoute: (name: String, ratio: Double)
  ) -> String {
    func ratio(_ pair: (Int64, Int64)) -> Double { Double(pair.1) / Double(max(pair.0, 1)) }
    let pass = ratio(render) <= 1.10 && ratio(update) <= 1.10 && worstRoute.ratio <= 1.25
    return "GATE \(pass ? "PASS" : "FAIL") (informational): suite render "
      + String(format: "%.2fx, update %.2fx (<= 1.10x); worst route ", ratio(render), ratio(update))
      + worstRoute.name + String(format: " %.2fx (<= 1.25x); confirm on OmniLab", worstRoute.ratio)
  }

  /// One side of the A/B in the Phase 0 JSON schema, plus the suite medians for the summary.
  /// `suite` carries both the Phase 0 flat keys and the nested
  /// `{metric: {median, mean, sum}}` form `tools/bench_compare.py` reads.
  private func abJSON(
    flag: String, value: Bool, routes: [String], structures: [RouteStructure],
    samples: ABSamples, extraNote: String
  ) -> (json: [String: Any], summary: [String: Int64]) {
    func mean(_ values: [Int64]) -> Int64 {
      values.isEmpty ? 0 : Int64((Double(values.reduce(0, +)) / Double(values.count)).rounded())
    }
    func aggregate(_ values: [Int64]) -> [String: Int64] {
      ["median": Self.median(values), "mean": mean(values), "sum": values.reduce(0, +)]
    }
    var routeJson: [[String: Any]] = []
    var parseP50s: [Int64] = []
    var composeP50s: [Int64] = []
    var minusBaselineP50s: [Int64] = []
    var totalP50s: [Int64] = []
    var updateP50s: [Int64] = []
    for (index, name) in routes.enumerated() {
      let s = structures[index]
      let parse = Self.p50p90(samples.parseUs[index])
      let render = Self.p50p90(samples.renderUs[index])
      let baseline = Self.p50p90(samples.baselineUs[index])
      let total = Self.p50p90(samples.totalUs[index])
      let update =
        samples.updateUs[index].isEmpty ? nil : Self.p50p90(samples.updateUs[index])
      parseP50s.append(parse.p50)
      composeP50s.append(render.p50)
      minusBaselineP50s.append(render.p50 - baseline.p50)
      totalP50s.append(total.p50)
      if let update = update { updateP50s.append(update.p50) }
      routeJson.append([
        "route": name,
        "nodes": s.arenaNodes,
        "layoutNodes": s.layers,
        "layersAtBoundary": s.layersAtBoundary,
        "mountedAfterSettle": s.mountedAfterSettle,
        "parseUs": ["p50": parse.p50, "p90": parse.p90],
        "composeUs": ["p50": render.p50, "p90": render.p90],
        "composeMinusBaselineUs": ["p50": render.p50 - baseline.p50],
        "totalUs": ["p50": total.p50, "p90": total.p90],
        "updateUs": update.map { ["p50": $0.p50, "p90": $0.p90] as [String: Any] } ?? NSNull(),
      ])
    }
    let suite: [String: Any] = [
      "composeP50Median": Self.median(composeP50s),
      "composeP50Mean": mean(composeP50s),
      "composeP50Sum": composeP50s.reduce(0, +),
      "totalP50Median": Self.median(totalP50s),
      "totalP50Mean": mean(totalP50s),
      "totalP50Sum": totalP50s.reduce(0, +),
      "updateP50Median": Self.median(updateP50s),
      "parseUs": aggregate(parseP50s),
      "composeUs": aggregate(composeP50s),
      "composeMinusBaselineUs": aggregate(minusBaselineP50s),
      "totalUs": aggregate(totalP50s),
      "updateUs": aggregate(updateP50s),
    ]
    let note =
      "iOS Simulator, \(Self.buildMode), 360x640 UIHostingController. A/B of PerfFlags."
      + "\(flag) = \(value), measured in one process interleaved with the other side in ABBA "
      + "order: \(Self.abMeasuredIterations) cold-mount rounds (+\(Self.abWarmupIterations) "
      + "warmup) of off/on/on/off per route, round-robin across routes; update in "
      + "\(Self.abUpdateRounds) rounds of off/on/on/off blocks of \(Self.abUpdateBlockIterations) "
      + "writes. Metrics as in ios_render_benchmark.json. mountedAfterSettle excludes the "
      + "<scroll>:lazy-scroll scope id. All times in microseconds." + extraNote
    let json: [String: Any] = [
      "platform": "ios",
      "note": note,
      "iterations": Self.abMeasuredIterations * 2,
      "abFlag": flag,
      "abValue": value,
      "routes": routeJson,
      "suite": suite,
    ]
    return (
      json,
      [
        "compose": Self.median(composeP50s), "total": Self.median(totalP50s),
        "update": Self.median(updateP50s),
      ]
    )
  }

  // MARK: - Warm route swap

  /// Applies every route in turn into one long-lived viewport and hosting controller and times
  /// the in-place swap from the previous route (the last route precedes the first).
  func testWarmRouteSwapBenchmark() throws {
    let routes = try GoldenRoutes.suffixes.map { try GoldenRoutes.load(suffix: $0) }
    let host = GoldenRouteHost()
    let viewport = UiViewportState()
    let stateStore = StateStore()
    let tracker = NodeInvalidationTracker()
    defer { withExtendedLifetime(viewport) {} }

    /// Applies `data` in place and remounts; returns (parseUs, renderUs), where render ends on
    /// `GoldenRouteHost.renderUntilStable()` (layout + Core Animation commit).
    func swapRoute(to data: Data, routeName: String) throws -> (Int64, Int64) {
      let parseStartNs = DispatchTime.now().uptimeNanoseconds
      try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
      let vp = viewport.getRawPointerOrZero()
      registerViewportGeneration(vp: vp)
      let parseEndNs = DispatchTime.now().uptimeNanoseconds
      let root = upbRoot(vp: vp)
      XCTAssertTrue(root.resolves(vp: vp), "Root must resolve for \(routeName)")
      let renderStartNs = DispatchTime.now().uptimeNanoseconds
      host.mount(root: root, viewport: viewport, stateStore: stateStore, tracker: tracker)
      let renderEndNs = DispatchTime.now().uptimeNanoseconds
      return (
        Int64((parseEndNs - parseStartNs) / 1_000), Int64((renderEndNs - renderStartNs) / 1_000)
      )
    }

    // Start from the last route so the first measured swap has a predecessor.
    let last = try XCTUnwrap(routes.last)
    _ = try swapRoute(to: last.data, routeName: last.name)
    GoldenRoutes.settle()

    var parseUs = [[Int64]](repeating: [], count: routes.count)
    var renderUs = [[Int64]](repeating: [], count: routes.count)
    for cycle in 0..<(Self.secondaryWarmupIterations + Self.secondaryMeasuredIterations) {
      for (index, route) in routes.enumerated() {
        let (p, r) = try swapRoute(to: route.data, routeName: route.name)
        if cycle >= Self.secondaryWarmupIterations {
          parseUs[index].append(p)
          renderUs[index].append(r)
        }
        // Let `onAppear`/`onDisappear` and mount-time actions land outside the timed region, as
        // they would between two navigations in the app.
        GoldenRoutes.settle(0.02)
      }
    }

    var lines: [String] = []
    lines.append("")
    lines.append(
      "=== IOS (SIMULATOR SWIFTUI) CLIENT RENDER BENCHMARK: WARM ROUTE SWAP [\(Self.buildMode)] ==="
    )
    lines.append(
      String(
        format: "%-28s | %10s | %11s | %13s | %13s",
        cstr("Route (swapped to)"), cstr("Parse(us)"), cstr("Render(us)"),
        cstr("Total p50(ms)"), cstr("Total p95(ms)")))
    lines.append(String(repeating: "-", count: 88))
    for (index, route) in routes.enumerated() {
      let parse = parseUs[index].sorted()
      let render = renderUs[index].sorted()
      let total = zip(parseUs[index], renderUs[index]).map { $0 + $1 }.sorted()
      lines.append(
        String(
          format: "%-28s | %10lld | %11lld | %13.2f | %13.2f",
          cstr(route.name), GoldenRoutes.percentile(parse, 0.5),
          GoldenRoutes.percentile(render, 0.5),
          Double(GoldenRoutes.percentile(total, 0.5)) / 1_000.0,
          Double(GoldenRoutes.percentile(total, 0.95)) / 1_000.0))
    }
    lines.append("=======================================================")
    print(lines.joined(separator: "\n"))
  }

  // MARK: - Full-tree invalidation (update path)

  /// Mounts each route, then invalidates every mounted node through the tracker -- what an
  /// engine patch or state write does to its dependents -- and times the re-render. A no-op
  /// layout pass is timed alongside as the floor, and the ratio proves the invalidation actually
  /// re-rendered something. Both are timed to the end of a bare `layoutIfNeeded()` (no Core
  /// Animation commit), so the ratio isolates SwiftUI's own work; the Phase 0 update scenario in
  /// `testClientRenderBenchmarkAcrossGoldenRoutes` is the committed, few-node measurement.
  func testFullTreeInvalidationBenchmark() throws {
    let host = GoldenRouteHost()
    var lines: [String] = []
    lines.append("")
    lines.append(
      "=== IOS (SIMULATOR SWIFTUI) CLIENT RENDER BENCHMARK: FULL-TREE INVALIDATION "
        + "[\(Self.buildMode)] ==="
    )
    lines.append(
      String(
        format: "%-28s | %7s | %13s | %13s | %13s",
        cstr("Route"), cstr("Mounted"), cstr("No-op(us)"), cstr("Update p50(us)"),
        cstr("Update p95(us)")))
    lines.append(String(repeating: "-", count: 86))

    var updateFloorRatios: [Double] = []
    for suffix in GoldenRoutes.suffixes {
      let (routeName, data) = try GoldenRoutes.load(suffix: suffix)
      let viewport = UiViewportState()
      let stateStore = StateStore()
      let tracker = NodeInvalidationTracker()
      try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
      let vp = viewport.getRawPointerOrZero()
      registerViewportGeneration(vp: vp)
      host.mount(
        root: upbRoot(vp: vp), viewport: viewport, stateStore: stateStore, tracker: tracker)
      GoldenRoutes.settle(0.1)

      let mounted = tracker.mountedNodeIds
      XCTAssertFalse(mounted.isEmpty, "No node of \(routeName) registered as mounted")

      var noopUs: [Int64] = []
      var updateUs: [Int64] = []
      for iter in 0..<(Self.secondaryWarmupIterations + Self.secondaryMeasuredIterations) {
        let noopStartNs = DispatchTime.now().uptimeNanoseconds
        host.layout()
        let noopEndNs = DispatchTime.now().uptimeNanoseconds

        let updateStartNs = DispatchTime.now().uptimeNanoseconds
        _ = tracker.invalidate(nodeIds: mounted)
        host.layout()
        let updateEndNs = DispatchTime.now().uptimeNanoseconds

        if iter >= Self.secondaryWarmupIterations {
          noopUs.append(Int64((noopEndNs - noopStartNs) / 1_000))
          updateUs.append(Int64((updateEndNs - updateStartNs) / 1_000))
        }
        GoldenRoutes.settle(0.02)
      }
      noopUs.sort()
      updateUs.sort()
      let noop = GoldenRoutes.percentile(noopUs, 0.5)
      let update = GoldenRoutes.percentile(updateUs, 0.5)
      updateFloorRatios.append(Double(update) / Double(max(noop, 1)))
      lines.append(
        String(
          format: "%-28s | %7d | %13lld | %13lld | %13lld",
          cstr(routeName), mounted.count, noop, update, GoldenRoutes.percentile(updateUs, 0.95)))

      host.unmount()
      withExtendedLifetime(viewport) {}
    }
    lines.append("=======================================================")
    print(lines.joined(separator: "\n"))

    // If `layoutIfNeeded` stopped flushing the invalidation, update time would collapse onto the
    // no-op floor and every number above would be meaningless.
    let medianRatio = updateFloorRatios.sorted()[updateFloorRatios.count / 2]
    XCTAssertGreaterThan(
      medianRatio, 2.0,
      "Invalidation did not re-render measurably more than a no-op layout (median ratio "
        + "\(medianRatio)); the benchmark is not exercising the update path")
  }

  // MARK: - Component histogram

  /// Counts nodes per component (`ClientNodeType`, or `custom:<type>`) for every route, both in
  /// the arena and among the nodes actually mounted, so render-path work can target the
  /// components that dominate real trees. Not a timing test.
  func testComponentHistogramAcrossGoldenRoutes() throws {
    let host = GoldenRouteHost()
    var arenaTotals: [String: Int] = [:]
    var mountedTotals: [String: Int] = [:]
    var lines: [String] = []
    lines.append("")
    lines.append("=== IOS COMPONENT HISTOGRAM PER GOLDEN ROUTE (arena / mounted) ===")

    for suffix in GoldenRoutes.suffixes {
      let (routeName, data) = try GoldenRoutes.load(suffix: suffix)
      let viewport = UiViewportState()
      let stateStore = StateStore()
      let tracker = NodeInvalidationTracker()
      try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
      let vp = viewport.getRawPointerOrZero()
      registerViewportGeneration(vp: vp)
      let root = upbRoot(vp: vp)

      var arena: [String: Int] = [:]
      GoldenRoutes.forEachArenaNode(vp: vp, from: root) { node in
        arena[GoldenRoutes.componentKey(of: node, vp: vp), default: 0] += 1
      }

      host.mount(root: root, viewport: viewport, stateStore: stateStore, tracker: tracker)
      GoldenRoutes.settle(0.1)
      var mounted: [String: Int] = [:]
      for nodeId in tracker.mountedNodeIds {
        // Sub-views with a body of their own register derived scope ids with no arena node.
        let key =
          viewport.findNodeById(nodeId).map { GoldenRoutes.componentKey(of: $0, vp: vp) }
          ?? "(sub-view scope)"
        mounted[key, default: 0] += 1
      }
      host.unmount()
      withExtendedLifetime(viewport) {}

      arena.forEach { arenaTotals[$0.key, default: 0] += $0.value }
      mounted.forEach { mountedTotals[$0.key, default: 0] += $0.value }
      let keys = Set(arena.keys).union(mounted.keys).sorted()
      let row = keys.map { "\($0)=\(arena[$0] ?? 0)/\(mounted[$0] ?? 0)" }.joined(separator: " ")
      lines.append("\(routeName): \(row)")
      XCTAssertFalse(arena.isEmpty, "Empty arena for \(routeName)")
    }

    let arenaSum = max(arenaTotals.values.reduce(0, +), 1)
    let mountedSum = max(mountedTotals.values.reduce(0, +), 1)
    lines.append("")
    lines.append(
      String(
        format: "%-28s | %7s | %7s | %9s | %9s", cstr("Component (all routes)"), cstr("Arena"),
        cstr("Arena%"), cstr("Mounted"), cstr("Mounted%")))
    lines.append(String(repeating: "-", count: 72))
    let allKeys = Set(arenaTotals.keys).union(mountedTotals.keys).sorted {
      (mountedTotals[$0] ?? 0, arenaTotals[$0] ?? 0) > (
        mountedTotals[$1] ?? 0, arenaTotals[$1] ?? 0
      )
    }
    for key in allKeys {
      let a = arenaTotals[key] ?? 0
      let m = mountedTotals[key] ?? 0
      lines.append(
        String(
          format: "%-28s | %7d | %6.1f%% | %9d | %8.1f%%", cstr(key), a,
          100.0 * Double(a) / Double(arenaSum), m, 100.0 * Double(m) / Double(mountedSum)))
    }
    lines.append("=======================================================")
    print(lines.joined(separator: "\n"))
  }

  // MARK: - Telemetry

  func testRenderTelemetryCapturesMonotonicClientRenderLatency() throws {
    final class RecordingTelemetryAdapter: TelemetryAdapter {
      var startedSurface: String?
      var completedSurface: String?
      var completedDurationMs: Int64 = -1
      var completedSuccess = false

      func onElementImpression(elementId: String, metadata: [String: String]) {}
      func onElementClick(elementId: String, metadata: [String: String]) {}
      func onRenderStart(surfaceId: String) {
        startedSurface = surfaceId
      }
      func onRenderComplete(surfaceId: String, durationMs: Int64, success: Bool) {
        completedSurface = surfaceId
        completedDurationMs = durationMs
        completedSuccess = success
      }
    }

    RenderTelemetry.shared.reset()
    let adapter = RecordingTelemetryAdapter()
    Telemetry.shared.activeAdapter = adapter
    defer { Telemetry.shared.activeAdapter = nil }

    let (_, data) = try GoldenRoutes.load(suffix: "core/test/search_dashboard.pb")
    let viewport = UiViewportState()
    let stateStore = StateStore()
    defer { withExtendedLifetime(viewport) {} }

    let startNs = DispatchTime.now().uptimeNanoseconds
    try applySerializedLayout(bytes: data, viewportState: viewport, stateStore: stateStore)
    let vp = viewport.getRawPointerOrZero()
    registerViewportGeneration(vp: vp)
    let rootId = try XCTUnwrap(viewport.getRootNodeId())
    RenderTelemetry.shared.begin(surfaceId: rootId, startUptimeNs: startNs, overwrite: true)

    // Subsequent onViewAppear with overwrite: false must preserve the earlier start timestamp.
    RenderTelemetry.shared.begin(surfaceId: rootId, overwrite: false)
    let durationUs = RenderTelemetry.shared.complete(surfaceId: rootId, success: true)

    XCTAssertEqual(adapter.startedSurface, "dashboard_root")
    XCTAssertEqual(adapter.completedSurface, "dashboard_root")
    XCTAssertTrue(adapter.completedSuccess)
    XCTAssertGreaterThanOrEqual(adapter.completedDurationMs, 1)
    XCTAssertNotNil(durationUs)
    XCTAssertGreaterThan(durationUs ?? 0, 0)
    XCTAssertEqual(
      RenderTelemetry.shared.lastDurationUs(forSurfaceId: "dashboard_root"), durationUs)
  }

  // MARK: - TableBench FlatScreenView + KeyedEntityListSync Benchmark

  private struct BenchRow: Equatable, Sendable {
    var id: Int
    var label: String
  }

  private func buildTableBenchPayload(lazy: Bool) -> Data {
    var idBind = Aetherux_Protocol_StateBinding()
    idBind.key = "value"
    var idExpr = Google_Api_Expr_V1alpha1_Expr()
    idExpr.identExpr.name = "row.id"
    idBind.ast = idExpr

    var labelBind = Aetherux_Protocol_StateBinding()
    labelBind.key = "value"
    var labelExpr = Google_Api_Expr_V1alpha1_Expr()
    labelExpr.identExpr.name = "row.label"
    labelBind.ast = labelExpr

    var idText = Aetherux_Protocol_UINode()
    idText.type = .text
    idText.stateBindings = [idBind]
    idText.layoutStyle.textStyle.fontSize.dp = 13
    idText.layoutStyle.textStyle.color.argb = 0xFF64_748B

    var idBox = Aetherux_Protocol_UINode()
    idBox.type = .box
    idBox.layoutStyle.width.dp = 48
    idBox.layoutStyle.height.dp = 28
    idBox.children = [idText]

    var labelText = Aetherux_Protocol_UINode()
    labelText.type = .text
    labelText.stateBindings = [labelBind]
    labelText.layoutStyle.textStyle.fontSize.dp = 13
    labelText.layoutStyle.textStyle.color.argb = 0xFF0F_172A

    var labelBox = Aetherux_Protocol_UINode()
    labelBox.type = .box
    labelBox.layoutStyle.flexGrow = 1
    labelBox.layoutStyle.flexShrink = 1
    labelBox.layoutStyle.height.dp = 28
    labelBox.children = [labelText]

    var eqExpr = Google_Api_Expr_V1alpha1_Expr()
    eqExpr.callExpr.function = "_==_"
    var selExpr = Google_Api_Expr_V1alpha1_Expr()
    selExpr.identExpr.name = "selected_id"
    eqExpr.callExpr.args = [idExpr, selExpr]

    var condExpr = Google_Api_Expr_V1alpha1_Expr()
    condExpr.callExpr.function = "_?_:_"
    var selColor = Google_Api_Expr_V1alpha1_Expr()
    selColor.constExpr.stringValue = "#FEE2E2"
    var clearColor = Google_Api_Expr_V1alpha1_Expr()
    clearColor.constExpr.stringValue = "#00000000"
    condExpr.callExpr.args = [eqExpr, selColor, clearColor]

    var bgOverride = Aetherux_Protocol_StyleOverride()
    bgOverride.field = .background
    bgOverride.value = condExpr

    var rowTpl = Aetherux_Protocol_UINode()
    rowTpl.id = "node_0"
    rowTpl.type = .stack
    rowTpl.layoutStyle.direction = .horizontal
    rowTpl.layoutStyle.width.dp = 288
    rowTpl.layoutStyle.height.dp = 28
    rowTpl.styleOverrides = [bgOverride]
    rowTpl.children = [idBox, labelBox]

    var each = Aetherux_Protocol_UINode()
    each.id = "tb_each"
    each.type = .each
    each.layoutStyle.direction = .vertical
    each.repeater.itemsStateKey = "set:rows"
    each.repeater.itemVariableName = "row"
    each.repeater.key = idExpr
    each.children = [rowTpl]

    var scroll = Aetherux_Protocol_UINode()
    scroll.id = "tb_scroll"
    scroll.type = .scrollView
    scroll.layoutStyle.direction = .vertical
    scroll.layoutStyle.width.dp = 288
    scroll.layoutStyle.height.dp = 224
    scroll.scrollVirtualized = lazy
    scroll.children = [each]

    var headerBind = Aetherux_Protocol_StateBinding()
    headerBind.key = "value"
    var headerExpr = Google_Api_Expr_V1alpha1_Expr()
    headerExpr.identExpr.name = "header_text"
    headerBind.ast = headerExpr

    var headerText = Aetherux_Protocol_UINode()
    headerText.id = "tb_header_text"
    headerText.type = .text
    headerText.stateBindings = [headerBind]
    headerText.layoutStyle.textStyle.fontSize.dp = 14
    headerText.layoutStyle.textStyle.color.argb = 0xFFF8_FAFC

    var headerBox = Aetherux_Protocol_UINode()
    headerBox.id = "tb_header"
    headerBox.type = .box
    headerBox.layoutStyle.width.dp = 288
    headerBox.layoutStyle.height.dp = 28
    headerBox.layoutStyle.backgroundColor.argb = 0xFF1E_293B
    headerBox.children = [headerText]

    var root = Aetherux_Protocol_UINode()
    root.id = "tb_root"
    root.type = .stack
    root.layoutStyle.direction = .vertical
    root.layoutStyle.width.dp = 288
    root.children = [headerBox, scroll]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "table_bench_\(lazy)"
    screen.root = root
    var initHeader = Aetherux_Protocol_LiteralValue()
    initHeader.stringValue = "100 rows, stride 10"
    screen.initialState["header_text"] = initHeader
    var initSel = Aetherux_Protocol_LiteralValue()
    initSel.stringValue = "0"
    screen.initialState["selected_id"] = initSel
    return TestLinker.link(screen)
  }

  /// Exercises `FlatScreenView` + `KeyedEntityListSync` across the 6 TableBench scenarios
  /// (`selectRow`, `updateEvery10th`, `swapRows`, `removeRow`, `appendRows`, `replaceAll`) in both
  /// virtualized (`lazy = true`) and non-virtualized (`lazy = false`) modes.
  func testTableBenchFlatScreenBenchmark() throws {
    let savedFlat = PerfFlags.flatCanvasLists
    let savedFastText = PerfFlags.fastText
    let savedWindow = PerfFlags.repeaterWindow
    PerfFlags.flatCanvasLists = true
    PerfFlags.fastText = true
    defer {
      PerfFlags.flatCanvasLists = savedFlat
      PerfFlags.fastText = savedFastText
      PerfFlags.repeaterWindow = savedWindow
    }

    let rowCount = 100
    var lines: [String] = []
    lines.append("")
    lines.append(
      "=== IOS TABLEBENCH FLATSCREENVIEW + KEYEDENTITYLISTSYNC BENCHMARK [\(Self.buildMode)] ==="
    )
    lines.append(
      String(
        format: "%-12s | %10s | %10s | %10s | %10s | %10s | %10s | %10s",
        cstr("Mode"),
        cstr("Mount(us)"),
        cstr("Select(us)"),
        cstr("Upd10th"),
        cstr("Swap(us)"),
        cstr("Remove(us)"),
        cstr("Append(us)"),
        cstr("ReplaceAll")
      )
    )
    lines.append(String(repeating: "-", count: 104))

    for lazy in [true, false] {
      PerfFlags.repeaterWindow = lazy ? PerfFlags.defaultRepeaterWindow : 0
      let payload = buildTableBenchPayload(lazy: lazy)

      var mountSamples: [Int64] = []
      var selectSamples: [Int64] = []
      var updateSamples: [Int64] = []
      var swapSamples: [Int64] = []
      var removeSamples: [Int64] = []
      var appendSamples: [Int64] = []
      var replaceSamples: [Int64] = []

      let totalIters = Self.secondaryWarmupIterations + Self.secondaryMeasuredIterations
      for iter in 0..<totalIters {
        let store = StateStore()
        let syncer = KeyedEntityListSync<BenchRow>(
          setId: "set:rows",
          entityType: "row",
          keyOf: { String($0.id) }
        ) { w, item, prev in
          if prev == nil || prev?.id != item.id { w.putString("id", String(item.id)) }
          if prev == nil || prev?.label != item.label { w.putString("label", item.label) }
        }

        var rows = (1...rowCount).map { BenchRow(id: $0, label: "Row \($0)") }
        let screenView = FlatScreenView(
          frame: CGRect(x: 0, y: 0, width: 288, height: 320),
          stateStore: store
        )

        let m0 = Self.nowNs()
        _ = syncer.sync(store: store, items: rows)
        screenView.setLayout(route: "tb_\(lazy)", layoutBytes: payload)
        screenView.layoutIfNeeded()
        let m1 = Self.nowNs()
        XCTAssertTrue(screenView.showingFlat)

        // S1: selectRow
        let s1Start = Self.nowNs()
        _ = screenView.applyStateString(key: "selected_id", value: "5")
        screenView.layoutIfNeeded()
        let s1End = Self.nowNs()

        // S2: updateEvery10th
        for idx in stride(from: 0, to: rows.count, by: 10) {
          rows[idx].label += " !"
        }
        let s2Start = Self.nowNs()
        _ = syncer.sync(store: store, items: rows)
        _ = screenView.viewportState.applyChangedKeysFast(["set:rows"])
        screenView.layoutIfNeeded()
        let s2End = Self.nowNs()

        // S3: swapRows
        rows.swapAt(1, rows.count - 2)
        let s3Start = Self.nowNs()
        _ = syncer.sync(store: store, items: rows)
        _ = screenView.viewportState.applyChangedKeysFast(["set:rows"])
        screenView.layoutIfNeeded()
        let s3End = Self.nowNs()

        // S4: removeRow
        rows.remove(at: 2)
        let s4Start = Self.nowNs()
        _ = syncer.sync(store: store, items: rows)
        _ = screenView.viewportState.applyChangedKeysFast(["set:rows"])
        screenView.layoutIfNeeded()
        let s4End = Self.nowNs()

        // S5: appendRows
        let appended = ((rowCount + 1)...(rowCount + 20)).map {
          BenchRow(id: $0, label: "Row \($0)")
        }
        rows.append(contentsOf: appended)
        let s5Start = Self.nowNs()
        _ = syncer.sync(store: store, items: rows)
        _ = screenView.viewportState.applyChangedKeysFast(["set:rows"])
        screenView.layoutIfNeeded()
        let s5End = Self.nowNs()

        // S6: replaceAll
        rows = (1001...(1000 + rowCount)).map { BenchRow(id: $0, label: "New Row \($0)") }
        let s6Start = Self.nowNs()
        _ = syncer.sync(store: store, items: rows)
        _ = screenView.viewportState.applyChangedKeysFast(["set:rows"])
        screenView.layoutIfNeeded()
        let s6End = Self.nowNs()

        if iter >= Self.secondaryWarmupIterations {
          mountSamples.append(Self.us(m0, m1))
          selectSamples.append(Self.us(s1Start, s1End))
          updateSamples.append(Self.us(s2Start, s2End))
          swapSamples.append(Self.us(s3Start, s3End))
          removeSamples.append(Self.us(s4Start, s4End))
          appendSamples.append(Self.us(s5Start, s5End))
          replaceSamples.append(Self.us(s6Start, s6End))
        }
        screenView.release()
      }

      lines.append(
        String(
          format: "%-12s | %10lld | %10lld | %10lld | %10lld | %10lld | %10lld | %10lld",
          cstr(lazy ? "lazy" : "eager"),
          Self.p50p90(mountSamples).p50,
          Self.p50p90(selectSamples).p50,
          Self.p50p90(updateSamples).p50,
          Self.p50p90(swapSamples).p50,
          Self.p50p90(removeSamples).p50,
          Self.p50p90(appendSamples).p50,
          Self.p50p90(replaceSamples).p50
        )
      )
    }
    lines.append(String(repeating: "=", count: 104))
    print(lines.joined(separator: "\n"))
    XCTAssertTrue(NativeReaper.drain())
  }
}
