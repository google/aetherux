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
import aether_client_core_shared

/// Hands something that happened in the app (a file opened from another app, a keyboard shortcut)
/// to the script of the screen on display, which listens with `Aether.onHostEvent(type, handler)`.
///
/// ```swift
/// HostEvents.emit(stateStore, type: "file-opened", payloadJson: #"{"uri": "file:///..."}"#)
/// ```
public enum HostEvents {
  private final class Wake {
    let call: @Sendable () -> Void
    init(_ call: @escaping @Sendable () -> Void) { self.call = call }
  }

  private final class Wakes: @unchecked Sendable {
    private let lock = NSLock()
    private let byStore = NSMapTable<StateStore, Wake>.weakToStrongObjects()

    func set(_ wake: Wake, for store: StateStore) {
      lock.lock()
      defer { lock.unlock() }
      byStore.setObject(wake, forKey: store)
    }

    func get(_ store: StateStore) -> Wake? {
      lock.lock()
      defer { lock.unlock() }
      return byStore.object(forKey: store)
    }
  }

  private static let wakes = Wakes()

  /// Sends an event to `store`'s screen. `payloadJson` is what the handler gets, as JSON; empty
  /// means `null`. Call it from any thread.
  ///
  /// An event nobody listens for yet is held, so one sent at a cold start or just before a
  /// navigation is not lost. It goes to the first trusted route with a listener for `type`. At
  /// most 64 events and 1 MiB are held; past that the oldest are dropped.
  ///
  /// Returns false when the event was refused: `type` is empty or over 256 bytes, the payload is
  /// not JSON of at most 256 KiB and 16 levels, or the store shows an MCP App or another origin's
  /// app.
  @discardableResult
  public static func emit(_ store: StateStore, type: String, payloadJson: String = "") -> Bool {
    guard store.emitHostEvent(eventType: type, payloadJson: payloadJson) else { return false }
    wakes.get(store)?.call()
    return true
  }

  /// Calls `wake` now and after every event, in place of the store's previous one.
  static func subscribe(_ store: StateStore, wake: @escaping @Sendable () -> Void) {
    wakes.set(Wake(wake), for: store)
    wake()
  }
}
