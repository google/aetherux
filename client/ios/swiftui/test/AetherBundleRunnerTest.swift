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

@testable import AetherUXSdk

final class AetherBundleRunnerTests: XCTestCase {
  func testDefaultStorageDatabasePathCreatesBackupExcludedDirectory() throws {
    let dirName = "AetherUXRunnerTest-\(UUID().uuidString)"
    let path = try XCTUnwrap(AetherBundleRunner.defaultStorageDatabasePath(directoryName: dirName))
    let dirURL = URL(fileURLWithPath: path).deletingLastPathComponent()
    defer { try? FileManager.default.removeItem(at: dirURL) }

    var isDir: ObjCBool = false
    XCTAssertTrue(FileManager.default.fileExists(atPath: dirURL.path, isDirectory: &isDir))
    XCTAssertTrue(isDir.boolValue)
    let values = try dirURL.resourceValues(forKeys: [.isExcludedFromBackupKey])
    XCTAssertEqual(values.isExcludedFromBackup, true)
  }

  @MainActor
  func testRunnerBindsPersistentStorageAcrossRestartAndInvokesHooksOnce() async throws {
    let tempDir = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_runner_\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: tempDir) }
    let dbPath = tempDir.appendingPathComponent("cache.db").path

    var nativeViewsCalls = 0
    var hostFnCalls = 0
    var telemetryCalls = 0

    let first = AetherBundleRunner(
      onRegisterNativeViews: { nativeViewsCalls += 1 },
      onRegisterHostFunctions: { hostFnCalls += 1 },
      onConfigureTelemetry: { _ in telemetryCalls += 1 }
    )
    let firstInit = await first.prepareStorage(databasePath: dbPath)
    XCTAssertTrue(firstInit)
    first.registerHooks()
    first.registerHooks()
    first.stateStore.setState(key: "storage.theme", value: "dark")

    XCTAssertEqual(nativeViewsCalls, 1)
    XCTAssertEqual(hostFnCalls, 1)
    XCTAssertEqual(telemetryCalls, 1)

    let second = AetherBundleRunner()
    // Simulate a pre-storage startup read that hits persistent_misses before prepareStorage().
    XCTAssertNil(second.stateStore.getState(key: "storage.theme"))
    let secondInit = await second.prepareStorage(databasePath: dbPath)
    XCTAssertTrue(secondInit)
    XCTAssertEqual(second.stateStore.getState(key: "storage.theme"), "dark")

    let missing = await second.loadBundledRoute(
      initialRoute: "/missing_route", bundle: Bundle(for: Self.self))
    XCTAssertNil(missing)
    XCTAssertFalse(Notifications.shared.policy.enabled)
  }

  @MainActor
  func testMissingBundleResetsAllPoliciesAndStartFailsClosedWhenUnprepared() async {
    RuntimeEnv.shared.appPolicy = ClientAppPolicy(
      devHost: true, externalAllow: ["https://other.example"], perOriginTrust: true)
    MediaSessions.shared.policy = MediaAppPolicy(
      backgroundAudio: true, pip: true, remotePlayback: ["airplay"], castReceiverAppId: "app")
    RuntimeEnv.shared.basePath = "/stale"
    Auth.shared.policy = ClientAuthPolicy(enabled: true, mode: .bearer, origins: [])
    OfflineQueue.shared.policy = OfflinePolicy(queue: ["/api/test"])
    Notifications.shared.policy = NotificationsPolicy(enabled: true)

    // Calling start()/loadBundledRoute() before prepareStorage() fails closed instead of crashing.
    let unprepared = AetherBundleRunner()
    let nilRoute = await unprepared.start(
      initialRoute: "/index", bundleBytes: Data([0x01, 0x02, 0x03]))
    XCTAssertNil(nilRoute)
    XCTAssertFalse(RuntimeEnv.shared.appPolicy.devHost)
    XCTAssertEqual(RuntimeEnv.shared.appPolicy.externalAllow, [])
    XCTAssertFalse(RuntimeEnv.shared.appPolicy.perOriginTrust)
    XCTAssertFalse(MediaSessions.shared.policy.backgroundAudio)
    XCTAssertFalse(MediaSessions.shared.policy.pip)
    XCTAssertEqual(RuntimeEnv.shared.basePath, "")
    XCTAssertFalse(Auth.shared.policy.enabled)
    XCTAssertEqual(OfflineQueue.shared.policy, .closed)
    XCTAssertFalse(Notifications.shared.policy.enabled)
  }
}
