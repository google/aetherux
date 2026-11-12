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
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

/// Native streamed layouts (STATE_SEMANTICS.md §27 rule 6). Android's `LayoutStreamTest`.
@MainActor
final class LayoutStreamTests: XCTestCase {

  /// `payload` as one frame: a varint length, then the bytes.
  private func frame(_ payload: Data) -> Data {
    var out = Data()
    var len = payload.count
    while len >= 0x80 {
      out.append(UInt8(len & 0x7f) | 0x80)
      len >>= 7
    }
    out.append(UInt8(len))
    out.append(payload)
    return out
  }

  /// The bytes of `data`, one at a time.
  private struct Bytes: AsyncSequence {
    typealias Element = UInt8
    let data: Data

    struct AsyncIterator: AsyncIteratorProtocol {
      var rest: Data.Iterator
      mutating func next() async -> UInt8? { rest.next() }
    }

    func makeAsyncIterator() -> AsyncIterator { AsyncIterator(rest: data.makeIterator()) }
  }

  func testFramesSplitOutHoweverTheBytesArrive() async throws {
    let big = Data(repeating: 7, count: 300)
    let reader = LayoutStreamReader(
      bytes: Bytes(data: frame(Data("shell".utf8)) + frame(Data()) + frame(big)))
    let first = try await reader.nextFrame()
    XCTAssertEqual(first, Data("shell".utf8))
    let empty = try await reader.nextFrame()
    XCTAssertEqual(empty, Data())
    let third = try await reader.nextFrame()
    XCTAssertEqual(third, big)
    let end = try await reader.nextFrame()
    XCTAssertNil(end)
  }

  func testAStreamCutInsideAFrameFails() async throws {
    let stream = frame(Data("shell".utf8)) + frame(Data("content".utf8))
    let reader = LayoutStreamReader(bytes: Bytes(data: stream.dropLast(2)))
    let first = try await reader.nextFrame()
    XCTAssertEqual(first, Data("shell".utf8))
    do {
      _ = try await reader.nextFrame()
      XCTFail("a stream cut inside a frame must fail")
    } catch {}
  }

  private func node(_ id: String, _ type: Aetherux_Protocol_NodeType) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = type
    return n
  }

  func testTheRestOfAStreamFollowsTheShellIntoTheViewport() async throws {
    var suspense = node("s", .suspense)
    suspense.children = [node("", .fallback)]
    var root = node("root", .box)
    root.children = [suspense]
    var shell = Aetherux_Protocol_LayoutResponse()
    shell.visualTree = TestLinker.link(root: root)
    shell.streamedSuspenseIds = ["s"]

    var insert = Aetherux_Protocol_InsertNode()
    insert.parentID = "s"
    insert.index = 1
    insert.node = TestLinker.linkedNode(node("t", .text))
    var patch = Aetherux_Protocol_TreePatch()
    patch.insert = insert
    var content = Aetherux_Protocol_LayoutResponse()
    content.treePatches.patches = [patch]
    content.settledSuspenseIds = ["s"]

    let shellBytes = try shell.serializedData()
    let reader = LayoutStreamReader(
      bytes: Bytes(data: frame(shellBytes) + frame(try content.serializedData())))
    let bytes = try await LayoutStream.readShell(reader)
    XCTAssertEqual(bytes, shellBytes)

    let store = StateStore()
    let viewport = UiViewportState()
    try applyAetherLayout(bytes: shellBytes, viewportState: viewport, stateStore: store)
    // The shell's first frame shows the FALLBACK.
    XCTAssertEqual(store.getState(key: aetherSuspensePendingKey), "s")

    // The content frame follows on its own, and the suspense reveals.
    let deadline = Date().addingTimeInterval(5)
    while (store.getState(key: aetherSuspensePendingKey) ?? "") != "", Date() < deadline {
      try await Task.sleep(nanoseconds: 10_000_000)
    }
    XCTAssertEqual(store.getState(key: aetherSuspensePendingKey) ?? "", "")
    XCTAssertEqual(store.getState(key: aetherSuspenseSourcesKey) ?? "", "")
    withExtendedLifetime(viewport) {}
  }

  func testOnlyAStreamedContentTypeIsAStream() {
    func response(_ contentType: String) -> URLResponse {
      HTTPURLResponse(
        url: URL(string: "https://example.com/r")!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Type": contentType])!
    }
    XCTAssertTrue(LayoutStream.isStream(response("application/x-aether-layout-stream")))
    XCTAssertFalse(LayoutStream.isStream(response("application/octet-stream")))
  }
}
