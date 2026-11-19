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
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// `ActionScheduler` identity-checked bookkeeping and the plugin-callback funnel (audit round 2,
/// P2 "ActionScheduler" / "resolvePluginCallback").
final class ActionSchedulerTests: XCTestCase {
  // MARK: - Helpers

  /// Spins the main run loop until `condition` holds or `timeout` elapses. Scheduler bodies run on
  /// the main actor and plugin callbacks hop through background queues, so the main run loop must
  /// keep turning while we wait.
  @discardableResult
  private func waitUntil(
    timeout: TimeInterval = 3, _ what: String, file: StaticString = #filePath,
    line: UInt = #line, _ condition: () -> Bool
  ) -> Bool {
    let deadline = Date().addingTimeInterval(timeout)
    while Date() < deadline {
      if condition() { return true }
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
    if condition() { return true }
    XCTFail("timed out waiting for \(what)", file: file, line: line)
    return false
  }

  private func settle(_ seconds: TimeInterval) {
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
  }

  // MARK: - Debounce / timers

  func testDebounceBurstRunsOnlyTheLastBodyOnce() {
    let scheduler = ActionScheduler()
    nonisolated(unsafe) var fired: [Int] = []
    for i in 0..<5 {
      scheduler.debounce(key: "k", delayMs: 60) { fired.append(i) }
    }
    XCTAssertEqual(scheduler.pendingCount, 1, "one live entry per key")
    waitUntil("debounced body") { !fired.isEmpty }
    settle(0.2)
    XCTAssertEqual(fired, [4])
    XCTAssertEqual(scheduler.pendingCount, 0)
  }

  func testTimersUnderDifferentIdsAreIndependent() {
    let scheduler = ActionScheduler()
    nonisolated(unsafe) var fired: Set<String> = []
    scheduler.setTimeout(id: "a", delayMs: 20) { fired.insert("a") }
    scheduler.setTimeout(id: "b", delayMs: 20) { fired.insert("b") }
    XCTAssertEqual(scheduler.pendingCount, 2)
    waitUntil("both timers") { fired.count == 2 }
    XCTAssertEqual(scheduler.pendingCount, 0)
  }

  func testClearTimeoutPreventsFiringAndReportsWhetherItWasPending() {
    let scheduler = ActionScheduler()
    let mustNotFire = expectation(description: "cleared timer must not fire")
    mustNotFire.isInverted = true
    scheduler.setTimeout(id: "t", delayMs: 50) { mustNotFire.fulfill() }
    XCTAssertTrue(scheduler.clearTimeout(id: "t"), "a pending timer was cleared")
    XCTAssertFalse(scheduler.clearTimeout(id: "t"), "nothing left to clear")
    XCTAssertFalse(scheduler.clearTimeout(id: "never-existed"))
    XCTAssertEqual(scheduler.pendingCount, 0)
    wait(for: [mustNotFire], timeout: 0.4)
  }

  func testTimerIdReuseCancelsThePreviousTimer() {
    let scheduler = ActionScheduler()
    nonisolated(unsafe) var fired: [String] = []
    scheduler.setTimeout(id: "same", delayMs: 40) { fired.append("first") }
    scheduler.setTimeout(id: "same", delayMs: 40) { fired.append("second") }
    XCTAssertEqual(scheduler.pendingCount, 1)
    waitUntil("the surviving timer") { !fired.isEmpty }
    settle(0.15)
    XCTAssertEqual(fired, ["second"])
    XCTAssertEqual(scheduler.pendingCount, 0)
  }

  func testZeroDelayEntryDoesNotLingerInTheTable() {
    let scheduler = ActionScheduler()
    nonisolated(unsafe) var fired = 0
    scheduler.setTimeout(id: "z", delayMs: 0) { fired += 1 }
    waitUntil("zero-delay body") { fired == 1 }
    // Whether the task claimed its entry before or after the handle was stored, the table ends
    // empty and a later clearTimeout finds nothing.
    waitUntil("table drained") { scheduler.pendingCount == 0 }
    XCTAssertFalse(scheduler.clearTimeout(id: "z"))
  }

  /// A body that already fired must not remove the *newer* entry scheduled under the same key.
  /// Before the identity check, a stale zero-delay task waking up after the key was re-scheduled
  /// dropped the new handle from the table, so `cancelAll()` could no longer cancel it and the
  /// body ran after the canvas was gone.
  func testStaleWakeUpDoesNotDropTheNewerEntryUnderCancelAll() {
    let scheduler = ActionScheduler()
    let lateBody = expectation(description: "superseding body must not run after cancelAll")
    lateBody.isInverted = true
    nonisolated(unsafe) var earlyFired = 0
    for _ in 0..<200 {
      scheduler.debounce(key: "k", delayMs: 0) { earlyFired += 1 }
      scheduler.debounce(key: "k", delayMs: 30) { lateBody.fulfill() }
    }
    scheduler.cancelAll()
    XCTAssertEqual(scheduler.pendingCount, 0)
    wait(for: [lateBody], timeout: 0.3)
    XCTAssertLessThanOrEqual(earlyFired, 200)
  }

  func testCancelAllStopsPendingBodiesAndResetsThrottle() {
    let scheduler = ActionScheduler()
    let body = expectation(description: "pending bodies must not run")
    body.isInverted = true
    scheduler.debounce(key: "d", delayMs: 50) { body.fulfill() }
    scheduler.setTimeout(id: "t", delayMs: 50) { body.fulfill() }
    XCTAssertTrue(scheduler.shouldFire(throttleKey: "th", windowMs: 10_000))
    XCTAssertFalse(scheduler.shouldFire(throttleKey: "th", windowMs: 10_000))
    XCTAssertEqual(scheduler.pendingCount, 2)
    scheduler.cancelAll()
    XCTAssertEqual(scheduler.pendingCount, 0)
    XCTAssertTrue(
      scheduler.shouldFire(throttleKey: "th", windowMs: 10_000), "throttle window forgotten")
    wait(for: [body], timeout: 0.3)
  }

  func testNextTimerIdIsUniqueAndCannotCollideWithScriptIds() {
    let scheduler = ActionScheduler()
    let ids = (0..<5).map { _ in scheduler.nextTimerId() }
    XCTAssertEqual(Set(ids).count, 5)
    XCTAssertTrue(ids.allSatisfy { $0.hasPrefix("_aether_timer_") })
  }

  func testDelayIsClampedToOneDay() {
    // Absurd delays must neither trap nor overflow the nanosecond conversion; the entry is simply
    // pending. (Int.max ms would overflow UInt64 nanoseconds without the clamp.)
    // A negative delay is clamped to zero, so that timer runs at once rather than staying pending.
    let scheduler = ActionScheduler()
    scheduler.setTimeout(id: "far", delayMs: Int.max) {}
    XCTAssertEqual(scheduler.pendingCount, 1)
    let ranAtOnce = expectation(description: "a negative delay runs as zero")
    scheduler.setTimeout(id: "past", delayMs: -5) { ranAtOnce.fulfill() }
    wait(for: [ranAtOnce], timeout: 2)
    XCTAssertEqual(scheduler.pendingCount, 1, "only the clamped one-day timer is pending")
    XCTAssertEqual(ActionScheduler.maxDelayMs, 86_400_000)
    scheduler.cancelAll()
    XCTAssertEqual(scheduler.pendingCount, 0)
  }

  // MARK: - Plugin callback funnel

  /// A continuation that queues another plugin call used to leave it in the engine's pending
  /// queue until an unrelated script response happened to drain it. `resolvePluginCallback` now
  /// flushes and dispatches the chained calls, so a timer callback that schedules the next timer
  /// (the `setInterval` idiom, a countdown) keeps going -- past `maxPluginChainDepth`, because
  /// asynchronously resolved hops do not count against it.
  func testChainedTimerCallbacksAreDispatchedBeyondTheSynchronousDepthLimit() {
    let store = StateStore()
    let scheduler = ActionScheduler()
    defer { scheduler.cancelAll() }
    let hops = maxPluginChainDepth + 4
    let script = """
      var n = 0;
      function hop(ok, r) {
        n += 1;
        Aether.write('chain.step', String(n));
        if (n < \(hops)) {
          globalThis._aether_callbacks['cb_t_' + n] = hop;
          globalThis._aether_plugin_queue.push({
            plugin: 'timer', method: 'setTimeout', callbackId: 'cb_t_' + n, params: '{"delayMs": 0}'
          });
        }
      }
      globalThis._aether_callbacks['cb_t_0'] = hop;
      globalThis._aether_plugin_queue.push({
        plugin: 'timer', method: 'setTimeout', callbackId: 'cb_t_0', params: '{"delayMs": 0}'
      });
      """
    runScriptPayload(
      script, actionKey: "n1:onTap", stateStore: store, namespace: "global", trust: .hostOwned,
      scheduler: scheduler)
    waitUntil(timeout: 5, "the timer chain to complete") {
      store.getState(key: "chain.step") == "\(hops)"
    }
    XCTAssertEqual(store.getState(key: "chain.step"), "\(hops)")
  }

  /// A continuation that synchronously re-queues a synchronously resolved plugin call
  /// (`haptic.trigger` resolves inside the dispatch) is cut off after `maxPluginChainDepth` hops
  /// instead of keeping the callback queue busy forever.
  func testSynchronousPluginCallLoopIsBoundedByChainDepth() {
    let store = StateStore()
    let scheduler = ActionScheduler()
    defer { scheduler.cancelAll() }
    let script = """
      var n = 0;
      function hop(ok, r) {
        n += 1;
        Aether.write('loop.count', String(n));
        globalThis._aether_callbacks['cb_h_' + n] = hop;
        globalThis._aether_plugin_queue.push({
          plugin: 'haptic', method: 'trigger', callbackId: 'cb_h_' + n, params: '{"type": "selection"}'
        });
      }
      globalThis._aether_callbacks['cb_h_0'] = hop;
      globalThis._aether_plugin_queue.push({
        plugin: 'haptic', method: 'trigger', callbackId: 'cb_h_0', params: '{"type": "selection"}'
      });
      """
    runScriptPayload(
      script, actionKey: "n1:onTap", stateStore: store, namespace: "global", trust: .hostOwned,
      scheduler: scheduler)
    // Calls are dispatched at depths 0...maxPluginChainDepth, so the callback runs depth + 1
    // times and the call the last one queues is dropped.
    let expected = "\(maxPluginChainDepth + 1)"
    waitUntil(timeout: 5, "the loop to be cut off") {
      store.getState(key: "loop.count") == expected
    }
    settle(0.3)
    XCTAssertEqual(store.getState(key: "loop.count"), expected, "the loop must not continue")
  }
}
