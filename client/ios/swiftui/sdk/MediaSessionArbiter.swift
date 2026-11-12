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

import Foundation

/// Media session ownership (STATE_SEMANTICS.md §23): which media node owns the app's one media
/// session. The same machine as the core's `media_session::MediaSessionArbiter`
/// (`core/src/media_session.rs`), the web runtime's `media_session.ts` and Android's
/// `MediaSessionArbiter`, held to it by `conformance/testdata/media_session_corpus.json`.
///
/// `MediaSessions` feeds it and applies each `Step`. Main thread only.
public final class MediaSessionArbiter {
  /// `MediaPipPolicy`, after clamping.
  public enum PipMode: Equatable, Sendable {
    case never, manual, auto

    /// From the `MediaPipPolicy` number; anything else is `.never`.
    public static func from(number: Int32) -> PipMode {
      switch number {
      case 1: return .manual
      case 2: return .auto
      default: return .never
      }
    }

    public static func parse(_ s: String?) -> PipMode {
      switch s {
      case "manual": return .manual
      case "auto": return .auto
      default: return .never
      }
    }
  }

  /// What a mounted media node may do, already clamped to policy and trust.
  public struct Caps: Equatable, Sendable {
    public var session: Bool
    public var backgroundAudio: Bool
    public var pip: PipMode
    public var video: Bool

    public init(
      session: Bool = false, backgroundAudio: Bool = false, pip: PipMode = .never,
      video: Bool = true
    ) {
      self.session = session
      self.backgroundAudio = backgroundAudio
      self.pip = pip
      self.video = video
    }
  }

  /// What the platform does after one step.
  public struct Step: Equatable, Sendable {
    public var owner: String?
    public var pause: [String]
    public var enterPip: String?
    public var exitPip: String?
    public var route: String?
  }

  private struct NodeState {
    var caps = Caps()
    var playing = false
    var muted = false
    var pip = false
  }

  private struct Out {
    var pause = Set<String>()
    var enterPip: String?
    var exitPip: String?
    var route: String?
  }

  private var nodes: [String: NodeState] = [:]
  private var background = false
  public private(set) var owner: String?

  public init() {}

  public func inPip(_ id: String) -> Bool { nodes[id]?.pip == true }

  /// A media node mounted, or its capabilities changed.
  @discardableResult
  public func mount(_ id: String, caps: Caps) -> Step {
    var out = Out()
    var node = nodes[id] ?? NodeState()
    node.caps = caps
    if !caps.session && owner == id {
      owner = nil
      if node.pip { out.exitPip = id }
    }
    nodes[id] = node
    return finish(out)
  }

  /// The node started playing.
  @discardableResult
  public func play(_ id: String, muted: Bool) -> Step {
    var out = Out()
    var node = nodes[id] ?? NodeState()
    node.playing = true
    node.muted = muted
    nodes[id] = node
    claim(id, &out)
    enforceBackground(id, &out)
    return finish(out)
  }

  /// The node paused or ended.
  @discardableResult
  public func pause(_ id: String) -> Step {
    nodes[id]?.playing = false
    return finish(Out())
  }

  /// The node was muted or unmuted.
  @discardableResult
  public func setMuted(_ id: String, muted: Bool) -> Step {
    var out = Out()
    guard nodes[id] != nil else { return finish(out) }
    nodes[id]!.muted = muted
    if nodes[id]!.playing { claim(id, &out) }
    return finish(out)
  }

  /// The node unmounted; `movedTo` names the node a shared-element move gave it to.
  @discardableResult
  public func unmount(_ id: String, movedTo: String? = nil) -> Step {
    var out = Out()
    guard let gone = nodes.removeValue(forKey: id) else { return finish(out) }
    let target = movedTo.flatMap { $0 != id && nodes[$0] != nil ? $0 : nil }
    if owner == id {
      if let t = target, var next = nodes[t], next.caps.session {
        next.playing = next.playing || gone.playing
        next.muted = gone.muted
        next.pip = next.pip || gone.pip
        nodes[t] = next
        owner = t
      } else {
        owner = nil
        if gone.pip { out.exitPip = id }
      }
    } else if gone.pip {
      out.exitPip = id
    }
    return finish(out)
  }

  /// A remote, headset or lock-screen command: where it goes (nil ignores it).
  @discardableResult
  public func remote() -> Step {
    var out = Out()
    out.route = owner
    return finish(out)
  }

  /// The app went to the background.
  @discardableResult
  public func goBackground() -> Step {
    var out = Out()
    background = true
    for id in nodes.keys.sorted() {
      var node = nodes[id]!
      if !node.playing || node.pip { continue }
      let isOwner = owner == id
      if isOwner && node.caps.video && node.caps.pip == .auto {
        out.enterPip = id
      } else if !(isOwner && node.caps.backgroundAudio) {
        node.playing = false
        out.pause.insert(id)
        nodes[id] = node
      }
    }
    return finish(out)
  }

  /// The app came back to the foreground.
  @discardableResult
  public func goForeground() -> Step {
    background = false
    return finish(Out())
  }

  /// The platform reports that `id` entered or left picture-in-picture.
  @discardableResult
  public func pipChanged(_ id: String, active: Bool) -> Step {
    var out = Out()
    guard var node = nodes[id] else { return finish(out) }
    node.pip = active && node.caps.pip != .never
    if !active && background && node.playing && !(owner == id && node.caps.backgroundAudio) {
      node.playing = false
      out.pause.insert(id)
    }
    nodes[id] = node
    return finish(out)
  }

  private func claim(_ id: String, _ out: inout Out) {
    guard let node = nodes[id], node.caps.session, !node.muted, owner != id else { return }
    let prev = owner
    owner = id
    guard let p = prev, var previous = nodes[p] else { return }
    if previous.playing {
      previous.playing = false
      out.pause.insert(p)
    }
    if previous.pip { out.exitPip = p }
    nodes[p] = previous
  }

  private func enforceBackground(_ id: String, _ out: inout Out) {
    guard background, var node = nodes[id] else { return }
    if !node.pip && !(owner == id && node.caps.backgroundAudio) {
      node.playing = false
      out.pause.insert(id)
      nodes[id] = node
    }
  }

  private func finish(_ out: Out) -> Step {
    Step(
      owner: owner, pause: out.pause.sorted(), enterPip: out.enterPip, exitPip: out.exitPip,
      route: out.route)
  }
}
