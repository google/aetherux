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

import AVFoundation
import Foundation
import WebKit

/// Starts WebKit and the media stack before a screen needs them.
///
/// The first web view or media player in a process pays a one-time framework start-up cost --
/// several hundred milliseconds on a screen with both -- on the main thread of whichever frame
/// mounts it. This moves as much of that as the platform allows off that frame:
///  - **Media**: AVFoundation is thread-safe to initialise, so the first `AVPlayer` is created on a
///    background queue, which loads the framework and connects to the media server there.
///  - **Web**: `WKWebView` may only be created on the main thread. Its expensive part, launching the
///    WebContent and networking processes, is asynchronous and out of process once a first web
///    view exists, so one throwaway web view is created on a later main-queue turn (not inside the
///    frame that triggered it) and kept alive until a real one is made, which then starts against
///    running processes.
///
/// The canvas calls `prewarmIfNeeded(vp:)` after every layout it applies; a host that knows it
/// will show web or media content can call `prewarm(_:)` earlier, e.g. once its first screen is up.
/// Each kind is started at most once per process. Android does the same (`MediaPrewarm.kt`), using
/// `WebViewCompat.startUpWebView` for the web half.
public final class MediaPrewarm: @unchecked Sendable {
  /// What to start.
  public struct Kinds: OptionSet, Sendable {
    public let rawValue: Int
    public init(rawValue: Int) { self.rawValue = rawValue }

    /// WebKit, for HTML nodes and `html` / `iframe` custom nodes.
    public static let web = Kinds(rawValue: 1 << 0)
    /// AVFoundation, for VIDEO nodes and `video` / `audio` custom nodes.
    public static let media = Kinds(rawValue: 1 << 1)
    public static let all: Kinds = [.web, .media]
  }

  public static let shared = MediaPrewarm()

  private let lock = NSLock()
  private var started: Kinds = []

  /// How long the throwaway web view is kept when no real web view shows up to take over.
  private static let warmWebViewLifetime: TimeInterval = 30
  @MainActor private var warmWebView: WKWebView?

  private init() {}

  /// Starts every kind in `kinds` that has not been started yet. Safe from any thread.
  public func prewarm(_ kinds: Kinds) {
    let toStart = claim(kinds)
    if toStart.contains(.media) {
      DispatchQueue.global(qos: .utility).async {
        // Creating the first player loads AVFoundation and connects to the media server; the
        // player itself is not needed.
        _ = AVPlayer()
      }
    }
    if toStart.contains(.web) {
      // Always a later turn, even from the main thread: this is usually called while a layout is
      // being applied, and the point is to stay out of that frame.
      Task { @MainActor in self.startWebKit() }
    }
  }

  /// Starts whatever the tree mounted at `vp` will need. Walks the tree only while some kind has
  /// not been started, so once both are warm this is a lock and a comparison.
  public func prewarmIfNeeded(vp: Int64) {
    let pending = Kinds.all.subtracting(startedKinds)
    guard !pending.isEmpty, vp != 0 else { return }
    let needed = Self.kinds(inTreeAt: vp, lookingFor: pending)
    if !needed.isEmpty {
      prewarm(needed)
    }
  }

  /// The kinds the render tree at `vp` contains, among `wanted`. Stops walking once all of
  /// `wanted` have been seen.
  static func kinds(inTreeAt vp: Int64, lookingFor wanted: Kinds = .all) -> Kinds {
    let root = upbRoot(vp: vp)
    guard root.resolves(vp: vp) else { return [] }
    var found: Kinds = []
    func visit(_ node: UpbNode) {
      guard !found.isSuperset(of: wanted) else { return }
      switch node.nodeType(vp: vp) {
      case .html:
        found.insert(.web)
      case .video, .audio:
        found.insert(.media)
      default:
        break
      }
      node.forEachChild(vp: vp) { visit($0) }
    }
    visit(root)
    return found.intersection(wanted)
  }

  /// Marks `kinds` as started and returns the ones that were not already.
  func claim(_ kinds: Kinds) -> Kinds {
    lock.lock()
    defer { lock.unlock() }
    let fresh = kinds.subtracting(started)
    started.formUnion(fresh)
    return fresh
  }

  var startedKinds: Kinds {
    lock.lock()
    defer { lock.unlock() }
    return started
  }

  /// Forgets what was started. Tests only.
  func resetForTesting() {
    lock.lock()
    defer { lock.unlock() }
    started = []
  }

  @MainActor
  private func startWebKit() {
    guard warmWebView == nil else { return }
    let webView = WKWebView(frame: .zero)
    // Loading anything is what launches the WebContent process.
    webView.loadHTMLString("", baseURL: nil)
    warmWebView = webView
    Task { @MainActor in
      try? await Task.sleep(nanoseconds: UInt64(Self.warmWebViewLifetime * 1_000_000_000))
      if self.warmWebView === webView {
        self.warmWebView = nil
      }
    }
  }

  /// Called when a real web view is created: the processes it needs are running (or starting),
  /// so the throwaway one can go.
  @MainActor
  func webViewCreated() {
    warmWebView = nil
  }
}
