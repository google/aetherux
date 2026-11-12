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

@testable import aether_client_ios_sdk

/// `Playback` against `conformance/testdata/playback_corpus.json`, the corpus the core,
/// web and Android playbacks run too.
final class PlaybackTest: XCTestCase {

  private struct Corpus: Decodable {
    let cases: [Case]
  }

  private struct Case: Decodable {
    let name: String
    let duration: Double
    let steps: [Step]
  }

  private struct Step: Decodable {
    let `in`: Input
    let out: Output
  }

  private struct Input: Decodable {
    let t: Double?
    let duration: Double?
    let progress: Double?
    let start: Double?
    let end: Double?
    let speed: Double?
    let state: String?
    let loop: Bool?
  }

  private struct Output: Decodable {
    let progress: Double
    let playing: Bool
    let completed: Bool
    let stopped: Bool
    let loops: Int
  }

  private func loadCorpus() throws -> Data {
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("playback_corpus.json") {
          return try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
        }
      }
    }
    let bundle = Bundle(for: type(of: self))
    if let url = bundle.url(forResource: "playback_corpus", withExtension: "json") {
      return try Data(contentsOf: url)
    }
    throw XCTSkip("playback_corpus.json not present in runfiles")
  }

  func testConformanceCorpus() throws {
    let corpus = try JSONDecoder().decode(Corpus.self, from: loadCorpus())
    XCTAssertGreaterThanOrEqual(corpus.cases.count, 10)
    for c in corpus.cases {
      var playback = Playback()
      for (i, step) in c.steps.enumerated() {
        let input = step.in
        let got = playback.advance(
          Playback.Inputs(
            tMs: input.t ?? 0, durationMs: input.duration ?? c.duration,
            progress: input.progress, progressStart: input.start ?? 0,
            progressEnd: input.end ?? 1, speed: input.speed ?? 1,
            state: Playback.State.parse(input.state ?? "playing"),
            looping: input.loop ?? false))
        let ctx = "\(c.name) step \(i): \(got)"
        XCTAssertEqual(got.progress, step.out.progress, accuracy: 1e-9, ctx)
        XCTAssertEqual(got.playing, step.out.playing, "\(ctx) playing")
        XCTAssertEqual(got.completed, step.out.completed, "\(ctx) completed")
        XCTAssertEqual(got.stopped, step.out.stopped, "\(ctx) stopped")
        XCTAssertEqual(got.loops, step.out.loops, "\(ctx) loops")
      }
    }
  }

  func testParsesPlaybackState() {
    XCTAssertEqual(Playback.State.parse("playing"), .playing)
    XCTAssertEqual(Playback.State.parse("PAUSED"), .paused)
    XCTAssertEqual(Playback.State.parse(nil), .stopped)
    XCTAssertEqual(Playback.State.parse("bogus"), .stopped)
  }
}
