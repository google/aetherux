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
    // Probe on a separate sibling directory so ancestor backup-exclusion inheritance cannot mask
    // whether defaultStorageDatabasePath marks the cache directory itself.
    let probeDir = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_runner_probe_\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: probeDir, withIntermediateDirectories: true)
    var probeValues = URLResourceValues()
    probeValues.isExcludedFromBackup = true
    var mutableProbeDir = probeDir
    try? mutableProbeDir.setResourceValues(probeValues)
    let supportsBackupExclusion =
      (try? probeDir.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup)
      == true
    try? FileManager.default.removeItem(at: probeDir)

    let baseDir = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_runner_base_\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: baseDir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: baseDir) }

    let dirName = "AetherUXRunnerTest-\(UUID().uuidString)"
    let path = try XCTUnwrap(
      AetherBundleRunner.defaultStorageDatabasePath(
        baseDirectoryURL: baseDir, directoryName: dirName))
    let dirURL = URL(fileURLWithPath: path).deletingLastPathComponent()

    var isDir: ObjCBool = false
    XCTAssertTrue(FileManager.default.fileExists(atPath: dirURL.path, isDirectory: &isDir))
    XCTAssertTrue(isDir.boolValue)
    #if os(iOS)
      let values = try dirURL.resourceValues(forKeys: [.isExcludedFromBackupKey])
      XCTAssertEqual(values.isExcludedFromBackup, true)
    #else
      if supportsBackupExclusion {
        let values = try dirURL.resourceValues(forKeys: [.isExcludedFromBackupKey])
        XCTAssertEqual(values.isExcludedFromBackup, true)
      }
    #endif
  }

  @MainActor
  func testRunnerBindsPersistentStorageAcrossRestartAndInvokesHooksOnce() async throws {
    let savedAppPolicy = RuntimeEnv.shared.appPolicy
    let savedBasePath = RuntimeEnv.shared.basePath
    let savedMediaPolicy = MediaSessions.shared.policy
    let savedAuthPolicy = Auth.shared.policy
    defer {
      RuntimeEnv.shared.appPolicy = savedAppPolicy
      RuntimeEnv.shared.basePath = savedBasePath
      MediaSessions.shared.policy = savedMediaPolicy
      Auth.shared.policy = savedAuthPolicy
      OfflineQueue.shared.resetForTest()
      Notifications.shared.resetForTesting()
    }

    let tempDir = FileManager.default.temporaryDirectory.appendingPathComponent(
      "aether_runner_\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
    defer {
      _ = LayoutCache().loadNativeSeed(seedBytes: Data())
      try? FileManager.default.removeItem(at: tempDir)
    }
    let dbPath = tempDir.appendingPathComponent("cache.db").path

    var nativeViewsCalls = 0
    var hostFnCalls = 0
    var telemetryCalls = 0

    do {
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
    }

    // Clear NATIVE_ASSETS' retained StorageProvider so the first SQLite handle closes before reopen.
    _ = LayoutCache().loadNativeSeed(seedBytes: Data())

    do {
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
  }

  @MainActor
  func testMissingBundleResetsAllPoliciesAndStartFailsClosedWhenUnprepared() async {
    let savedAppPolicy = RuntimeEnv.shared.appPolicy
    let savedBasePath = RuntimeEnv.shared.basePath
    let savedMediaPolicy = MediaSessions.shared.policy
    let savedAuthPolicy = Auth.shared.policy
    defer {
      RuntimeEnv.shared.appPolicy = savedAppPolicy
      RuntimeEnv.shared.basePath = savedBasePath
      MediaSessions.shared.policy = savedMediaPolicy
      Auth.shared.policy = savedAuthPolicy
      OfflineQueue.shared.resetForTest()
      Notifications.shared.resetForTesting()
    }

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
