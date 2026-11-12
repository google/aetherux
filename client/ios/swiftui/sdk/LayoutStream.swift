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
import os
import aether_client_core_shared

/// Native streamed layouts (STATE_SEMANTICS.md §27 rule 6).
///
/// A layout request that accepts `contentType` may be answered with one chunked response of
/// frames: the shell (frame 0, a `LayoutResponse` whose streamed `SUSPENSE`s hold only their
/// `FALLBACK`), then one frame per suspense carrying the `tree_patches` that deliver its content.
/// The fetch reads frame 0 (`readShell`) and hands it on as the layout; the rest of the response
/// waits in `LayoutStreams` until `applyAetherLayout` applies those bytes, and then follows
/// into the same viewport frame by frame. Android's `LayoutStream`.
public enum LayoutStream {
  /// The media type of a streamed layout response, and the `Accept` value that asks for one.
  public static let contentType = "application/x-aether-layout-stream"

  /// The `Accept` header of a layout request: the stream preferred, a whole layout accepted.
  public static let accept =
    "\(contentType), application/x-protobuf, application/octet-stream"

  /// Whether `response` is a streamed layout.
  public static func isStream(_ response: URLResponse) -> Bool {
    guard let http = response as? HTTPURLResponse,
      let value = http.value(forHTTPHeaderField: "Content-Type")
    else { return false }
    let mediaType = value.split(separator: ";", maxSplits: 1).first ?? ""
    return mediaType.trimmingCharacters(in: .whitespaces).lowercased() == contentType
  }

  /// Reads frame 0 of a streamed response from `reader` and registers the rest with
  /// `LayoutStreams` under the bytes `complete` makes of it (the bytes that will be
  /// applied). Returns those bytes, or nil when the stream has no frame or `complete` refuses it.
  public static func readShell(
    _ reader: LayoutStreamReader, complete: (Data) -> Data? = { $0 }
  ) async throws -> Data? {
    guard let shell = try await reader.nextFrame(), let bytes = complete(shell) else {
      reader.cancel()
      return nil
    }
    LayoutStreams.shared.register(shell: bytes, reader: reader)
    return bytes
  }

  /// Sends a layout request that accepts a stream: for a streamed response, the shell (frame 0,
  /// the rest registered with `LayoutStreams`); for any other, the whole body. A drop-in for
  /// `URLSession.data(for:)` in layout fetches.
  public static func load(
    _ request: URLRequest, session: URLSession = RuntimeEnv.shared.defaultURLSession
  ) async throws -> (Data, URLResponse) {
    var request = request
    request.setValue(accept, forHTTPHeaderField: "Accept")
    let (bytes, response) = try await session.bytes(for: request)
    if isStream(response),
      (response as? HTTPURLResponse).map({ (200..<300).contains($0.statusCode) }) ?? false
    {
      let reader = LayoutStreamReader(bytes: bytes, onCancel: { bytes.task.cancel() })
      return (try await readShell(reader) ?? Data(), response)
    }
    var data = Data()
    if let length = (response as? HTTPURLResponse)?.expectedContentLength, length > 0 {
      data.reserveCapacity(Int(length))
    }
    for try await byte in bytes { data.append(byte) }
    return (data, response)
  }
}

/// Reads the frames of a streamed layout response as its bytes arrive. The framing (a varint
/// length, then the payload) is read by the core (`layoutStreamFrameHeader`).
public final class LayoutStreamReader: @unchecked Sendable {
  public enum StreamError: Error {
    case malformed
    case truncated
  }

  private var nextByte: () async throws -> UInt8?
  private let onCancel: () -> Void
  private var buf = Data()

  /// Reads from any byte sequence (`URLSession.AsyncBytes`, or a test's).
  public init<S: AsyncSequence>(bytes: S, onCancel: @escaping () -> Void = {})
  where S.Element == UInt8 {
    var iterator = bytes.makeAsyncIterator()
    nextByte = { try await iterator.next() }
    self.onCancel = onCancel
  }

  /// The next frame, or nil at the end of the stream.
  public func nextFrame() async throws -> Data? {
    while true {
      if !buf.isEmpty {
        let header = layoutStreamFrameHeader(prefix: Data(buf.prefix(10)))
        if header == -2 { throw StreamError.malformed }
        if header >= 0 {
          let headerLen = Int(header >> 32)
          let total = headerLen + Int(header & 0xffff_ffff)
          if buf.count >= total {
            let start = buf.startIndex
            let frame = Data(buf[(start + headerLen)..<(start + total)])
            buf = Data(buf[(start + total)...])
            return frame
          }
        }
      }
      guard let byte = try await nextByte() else {
        if buf.isEmpty { return nil }
        throw StreamError.truncated
      }
      buf.append(byte)
    }
  }

  /// Stops reading (the response is cancelled).
  public func cancel() { onCancel() }
}

/// The streamed layouts whose shell was fetched but not yet applied, keyed by the shell's bytes.
/// `applyAetherLayout`, which every SDK layout apply goes through, claims the rest with the bytes
/// it applied. Android's `LayoutStreams`.
public final class LayoutStreams: @unchecked Sendable {
  public static let shared = LayoutStreams()

  private struct Pending {
    let shell: Data
    let reader: LayoutStreamReader
    let at: Date
  }

  private static let maxPending = 4
  private static let maxAge: TimeInterval = 30

  private let lock = NSLock()
  private var pending: [Pending] = []

  /// Holds `reader`, the rest of the stream whose frame 0 is `shell`, until `shell` is applied.
  public func register(shell: Data, reader: LayoutStreamReader) {
    var dropped: [LayoutStreamReader] = []
    lock.lock()
    let now = Date()
    pending.removeAll { p in
      let old = now.timeIntervalSince(p.at) > Self.maxAge
      if old { dropped.append(p.reader) }
      return old
    }
    pending.append(Pending(shell: shell, reader: reader, at: now))
    while pending.count > Self.maxPending { dropped.append(pending.removeFirst().reader) }
    lock.unlock()
    dropped.forEach { $0.cancel() }
  }

  /// The rest of the stream whose frame 0 is `applied`, if one waits.
  public func claim(_ applied: Data) -> LayoutStreamReader? {
    lock.lock()
    defer { lock.unlock() }
    guard !pending.isEmpty, let i = pending.firstIndex(where: { $0.shell == applied }) else {
      return nil
    }
    return pending.remove(at: i).reader
  }

  /// Applies the rest of `reader`'s stream to `viewportState`, frame by frame on the main actor
  /// (where the suspension sources register too), until the stream ends or the viewport shows
  /// another layout. A suspense the stream never delivers keeps its `FALLBACK`, as on the web.
  func drain(_ reader: LayoutStreamReader, into viewportState: UiViewportState) {
    let vp = viewportState.getRawPointerOrZero()
    guard vp != 0 else {
      reader.cancel()
      return
    }
    let generation = c_upb_tree_generation(vp)
    Task.detached(priority: .userInitiated) {
      defer { reader.cancel() }
      do {
        while let frame = try await reader.nextFrame() {
          let applied = await MainActor.run { () -> Bool in
            guard viewportState.getRawPointerOrZero() == vp,
              c_upb_tree_generation(vp) == generation
            else { return false }
            // A settled suspense may be seeded (rule 5): the viewport root's settler drops the
            // unclaimed seeds once the patched tree (a new revision) has rendered.
            viewportState.applyTreePatchesFast(frame)
            return true
          }
          if !applied { break }
        }
      } catch {
        RuntimeEnv.shared.logger.warning(
          "Layout stream stopped: \(String(describing: error), privacy: .public)")
      }
    }
  }
}
