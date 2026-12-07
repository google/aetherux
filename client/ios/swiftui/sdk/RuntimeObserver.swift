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

import Darwin
import Foundation
import os
import aether_client_core_shared

/// The previously installed uncaught-exception handler, chained after ours so that host crash
/// reporters (Crashlytics, etc.) still receive the exception. Stored at file scope because the
/// `NSSetUncaughtExceptionHandler` closure cannot capture context; written once under
/// `RuntimeObserver.shared.lock` before the handler is installed.
private nonisolated(unsafe) var previousUncaughtExceptionHandler: NSUncaughtExceptionHandler?

// MARK: - Crash breadcrumb (async-signal-safe)
//
// `NSSetUncaughtExceptionHandler` only sees Objective-C exceptions. A Swift runtime trap (force
// unwrap of nil, index out of range, `fatalError`, integer overflow, `precondition`) is a
// `SIGTRAP`/`SIGILL`; `abort()` is a `SIGABRT`. To surface those next to the dev server logs as
// well, dev mode installs signal handlers that leave a *breadcrumb* -- the signal name and raw
// program-counter frames -- in a file, and the next `configure(baseUrl:)` uploads it.
//
// Everything below this line may run inside a signal handler, where the process is in an
// undefined state (the crashing thread may hold the malloc lock, a dyld lock, an ObjC runtime
// lock, or a Swift refcount, or may have exhausted its own call stack). The only things the
// handler does are therefore:
//   - run on a dedicated 64 KiB alternate signal stack (`sigaltstack(2)` + `SA_ONSTACK`) installed
//     at setup time, so stack-overflow traps (`SIGSEGV`/`SIGBUS` on the stack guard page) are
//     captured rather than double-faulting;
//   - read file-scope globals that were fully initialised before the handler was installed
//     (the descriptor, the frame buffer, the saved dispositions) -- no lazy initialisation runs;
//   - call `write(2)`, `fsync(2)`, `sigaction(2)` and `raise(3)`, which are POSIX
//     async-signal-safe, plus `backtrace(3)` (stack frame pointer walk, no allocation on Darwin),
//     and format each PC in hexadecimal into a fixed stack buffer without calling
//     `backtrace_symbols_fd(3)` or `dladdr(3)` (which take dyld locks and could deadlock if the
//     crash occurred inside dyld);
//   - restore the disposition that was installed before ours and re-raise, so the host's crash
//     reporter and the default action still run.
// No Swift `String`, `Array` mutation, closure context, lock, `dladdr`, `os_log`, or ObjC message
// send is used.

/// Signals a Swift runtime trap or `abort()` arrives as. `SIGKILL` cannot be caught.
private let crashSignals: [Int32] = [SIGTRAP, SIGILL, SIGABRT, SIGSEGV, SIGBUS, SIGFPE]

/// Descriptor of the breadcrumb file, opened when the handlers are installed; -1 until then.
private nonisolated(unsafe) var crashBreadcrumbFd: Int32 = -1

/// Dispositions that were in place before ours, in `crashSignals` order. Raw storage so the
/// handler touches no Swift collection.
private nonisolated(unsafe) let previousCrashActions =
  UnsafeMutablePointer<sigaction>.allocate(capacity: 6)

private let crashBacktraceCapacity = 128
/// Frame buffer for `backtrace`, allocated once so the handler never allocates.
private nonisolated(unsafe) let crashBacktraceFrames =
  UnsafeMutablePointer<UnsafeMutableRawPointer?>.allocate(capacity: crashBacktraceCapacity)

/// Size of the alternate signal stack (at least 64 KiB and at least `SIGSTKSZ`).
internal let crashAlternateStackSize: Int = max(Int(SIGSTKSZ), 64 * 1024)
/// Backing memory for `sigaltstack(2)`, allocated once before handlers are installed.
private nonisolated(unsafe) let crashAlternateStackStorage =
  UnsafeMutableRawPointer.allocate(byteCount: crashAlternateStackSize, alignment: 16)

/// Index of `sig` in `crashSignals`, or -1. A `switch` rather than a lookup so it is allocation-
/// and lock-free inside the handler.
private func crashSignalIndex(_ sig: Int32) -> Int {
  switch sig {
  case SIGTRAP: return 0
  case SIGILL: return 1
  case SIGABRT: return 2
  case SIGSEGV: return 3
  case SIGBUS: return 4
  case SIGFPE: return 5
  default: return -1
  }
}

private func crashSignalName(_ sig: Int32) -> StaticString {
  switch sig {
  case SIGTRAP: return "SIGTRAP"
  case SIGILL: return "SIGILL"
  case SIGABRT: return "SIGABRT"
  case SIGSEGV: return "SIGSEGV"
  case SIGBUS: return "SIGBUS"
  case SIGFPE: return "SIGFPE"
  default: return "SIGNAL"
  }
}

/// `write(2)` of a compile-time string; `StaticString` hands out its constant bytes directly.
private func writeStatic(_ text: StaticString, to fd: Int32) {
  text.withUTF8Buffer { buffer in
    guard let base = buffer.baseAddress else { return }
    _ = write(fd, base, buffer.count)
  }
}

/// Formats `count` raw frame pointers (`#0  0x0000000102030405\n`) directly to `fd` using only a
/// stack-allocated byte tuple and `write(2)`. Avoids `backtrace_symbols_fd` / `dladdr` so the
/// signal handler never acquires dyld locks or touches the heap.
internal func writeCrashBacktraceFrames(
  _ frames: UnsafePointer<UnsafeMutableRawPointer?>, count: Int, to fd: Int32
) {
  guard fd >= 0, count > 0 else { return }
  let clamped = min(count, crashBacktraceCapacity)
  for idx in 0..<clamped {
    // 32 bytes on the stack: `#<idx>  0x<16 hex digits>\n` (max 26 bytes for idx < 1000).
    var buf:
      (
        UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
        UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
        UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
        UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8
      ) = (
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
      )
    let addr = frames[idx].map { UInt(bitPattern: $0) } ?? 0
    withUnsafeMutableBytes(of: &buf) { raw in
      var pos = 0
      raw[pos] = UInt8(ascii: "#")
      pos += 1
      if idx >= 100 {
        raw[pos] = UInt8(ascii: "0") + UInt8((idx / 100) % 10)
        pos += 1
      }
      if idx >= 10 {
        raw[pos] = UInt8(ascii: "0") + UInt8((idx / 10) % 10)
        pos += 1
      }
      raw[pos] = UInt8(ascii: "0") + UInt8(idx % 10)
      pos += 1
      raw[pos] = UInt8(ascii: " ")
      pos += 1
      raw[pos] = UInt8(ascii: " ")
      pos += 1
      raw[pos] = UInt8(ascii: "0")
      pos += 1
      raw[pos] = UInt8(ascii: "x")
      pos += 1
      for shift in stride(from: 60, through: 0, by: -4) {
        let nibble = UInt8((addr >> UInt(shift)) & 0xF)
        raw[pos] = nibble < 10 ? (UInt8(ascii: "0") + nibble) : (UInt8(ascii: "a") + nibble - 10)
        pos += 1
      }
      raw[pos] = UInt8(ascii: "\n")
      pos += 1
      if let base = raw.baseAddress {
        _ = write(fd, base, pos)
      }
    }
  }
}

/// The signal handler. `@convention(c)` and capture-free so it can be handed to `sigaction`.
private let crashSignalHandler: @convention(c) (Int32) -> Void = { sig in
  let fd = crashBreadcrumbFd
  if fd >= 0 {
    // First line: the signal name; the rest: one raw hexadecimal PC frame per line.
    writeStatic(crashSignalName(sig), to: fd)
    writeStatic("\n", to: fd)
    let frames = backtrace(crashBacktraceFrames, Int32(crashBacktraceCapacity))
    if frames > 0 {
      writeCrashBacktraceFrames(UnsafePointer(crashBacktraceFrames), count: Int(frames), to: fd)
    }
    fsync(fd)
  }
  // Hand the signal on: restore what was there before us (the host's crash reporter, or the
  // default action) and re-raise. The signal is blocked while this handler runs, so the re-raise
  // is delivered as soon as it returns, to the restored disposition.
  let index = crashSignalIndex(sig)
  if index >= 0 {
    sigaction(sig, previousCrashActions + index, nil)
  } else {
    signal(sig, SIG_DFL)
  }
  raise(sig)
}

/// Opens the breadcrumb file, configures the alternate signal stack (`sigaltstack`), and installs
/// `crashSignalHandler` with `SA_ONSTACK` for every crash signal, saving the previous dispositions.
/// Returns `false` when the file could not be opened, in which case nothing is installed.
private func installCrashSignalHandlers(breadcrumbPath: String) -> Bool {
  let fd = open(breadcrumbPath, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0o600)
  guard fd >= 0 else { return false }
  // Touch every global the handler reads so its lazy initialisation runs here, not in the
  // handler.
  crashBreadcrumbFd = fd
  crashBacktraceFrames.initialize(repeating: nil, count: crashBacktraceCapacity)
  previousCrashActions.initialize(repeating: sigaction(), count: crashSignals.count)

  // Install a dedicated alternate signal stack so a stack overflow (SIGSEGV/SIGBUS on the stack
  // guard page) can still execute `crashSignalHandler` without double-faulting.
  var altStack = stack_t(
    ss_sp: crashAlternateStackStorage,
    ss_size: crashAlternateStackSize,
    ss_flags: 0
  )
  _ = sigaltstack(&altStack, nil)

  for (index, sig) in crashSignals.enumerated() {
    var action = sigaction()
    action.__sigaction_u = __sigaction_u(__sa_handler: crashSignalHandler)
    sigemptyset(&action.sa_mask)
    action.sa_flags = SA_ONSTACK
    sigaction(sig, &action, previousCrashActions + index)
  }
  return true
}

// MARK: - RuntimeObserver

/// Forwards client-side errors and crashes to the Aether dev server so they show up next to the
/// server logs during development. Only active when `RuntimeEnv.shared.isDevMode` is set.
///
/// Log records are posted to `<base>/_aether/api/dev/logs` as a protobuf `ClientLogBatch`
/// (`Content-Type: application/x-protobuf`), the body the server's `dev_logs.rs` accepts from
/// native SDKs and the one Android's `RuntimeObserver` sends; web posts JSON. `<base>` is the URL
/// given to `configure(baseUrl:)` or, until then, the *current* `RuntimeEnv.shared.baseURL`
/// at the time of each post. (The endpoint used to be captured when the singleton was first
/// touched, so a host that set `baseURL` after its first `logError` kept posting to the DEBUG
/// default.)
///
/// Crashes: Objective-C exceptions are forwarded synchronously from the uncaught-exception hook;
/// Swift traps and `abort()` leave a breadcrumb file (see the crash-breadcrumb section above)
/// that the next `configure(baseUrl:)` uploads as a `FATAL` record and deletes.
///
/// `@unchecked Sendable`: all mutable state (`endpointOverride`, `handlerInstalled`,
/// `crashHandlersInstalled`, `_session`, `_crashBreadcrumbURL`) is guarded by `lock`.
public final class RuntimeObserver: @unchecked Sendable {
  public static let shared = RuntimeObserver()

  private static let logsPath = "/_aether/api/dev/logs"

  private let lock = NSLock()
  private var endpointOverride: URL?
  private var handlerInstalled = false
  private var crashHandlersInstalled = false
  private let queue = DispatchQueue(label: "com.google.aetherux.runtime_observer", qos: .utility)

  private var _session: URLSession = .shared
  private var _crashBreadcrumbURL: URL = RuntimeObserver.defaultBreadcrumbURL()

  private init() {}

  /// Session used for every post. Internal so tests can install a stub `URLProtocol`.
  internal var session: URLSession {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _session
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _session = newValue
    }
  }

  /// Where the crash handler writes its breadcrumb and where `configure(baseUrl:)` looks for
  /// one from the previous launch. The handler binds to the value current when it is installed
  /// (once per process); later changes only affect where `configure` looks. Internal for tests.
  internal var crashBreadcrumbURL: URL {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _crashBreadcrumbURL
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      _crashBreadcrumbURL = newValue
    }
  }

  /// The endpoint fixed by `configure(baseUrl:)`, if any; `nil` means "resolve against the
  /// current base URL at post time". Internal so tests can clear it.
  internal var endpointOverrideForTesting: URL? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return endpointOverride
    }
    set {
      lock.lock()
      defer { lock.unlock() }
      endpointOverride = newValue
    }
  }

  /// Whether the crash-signal handlers are installed in this process. Internal for tests.
  internal var crashSignalHandlersInstalled: Bool {
    lock.lock()
    defer { lock.unlock() }
    return crashHandlersInstalled
  }

  private static func defaultBreadcrumbURL() -> URL {
    let caches =
      FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
      ?? FileManager.default.temporaryDirectory
    return caches.appendingPathComponent("aether_last_crash.txt")
  }

  /// Points the observer at a dev server, uploads the previous launch's crash breadcrumb if
  /// there is one, and installs the crash hooks (once per process).
  ///
  /// This is a no-op outside dev mode so release builds never ship diagnostics to a developer
  /// endpoint nor install signal handlers. Pass an absolute `http(s)://` URL or a path relative to
  /// `RuntimeEnv.shared.baseURL`.
  public func configure(baseUrl: String) {
    guard RuntimeEnv.shared.isDevMode else { return }
    let trimmed = baseUrl.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
    let endpoint = RuntimeEnv.shared.resolve(trimmed + Self.logsPath)

    lock.lock()
    endpointOverride = endpoint
    let needsInstall = !handlerInstalled
    handlerInstalled = true
    let breadcrumbURL = _crashBreadcrumbURL
    lock.unlock()

    // Read and delete synchronously: installing the handlers below truncates the file.
    reportPreviousCrashIfPresent(at: breadcrumbURL)

    guard needsInstall else { return }
    previousUncaughtExceptionHandler = NSGetUncaughtExceptionHandler()
    NSSetUncaughtExceptionHandler { exception in
      RuntimeObserver.shared.dispatchFatalCrashSync(
        name: exception.name.rawValue,
        reason: exception.reason ?? "Unknown NSException",
        callStack: exception.callStackSymbols
      )
      previousUncaughtExceptionHandler?(exception)
    }
    let installed = installCrashSignalHandlers(breadcrumbPath: breadcrumbURL.path)
    lock.lock()
    crashHandlersInstalled = installed
    lock.unlock()
    if !installed {
      RuntimeEnv.shared.logger.error(
        "RuntimeObserver: could not open the crash breadcrumb file; Swift traps will not be forwarded"
      )
    }
  }

  public func logError(tag: String, message: String, error: Error? = nil) {
    let stack = error.map { "\($0)" }
    dispatchLog(level: "ERROR", tag: tag, message: message, stack: stack)
  }

  public func logWarn(tag: String, message: String) {
    dispatchLog(level: "WARN", tag: tag, message: message, stack: nil)
  }

  /// Sends a FATAL record and blocks (bounded) until it is delivered. Only used from the
  /// uncaught-exception path, where the process is about to terminate and an asynchronous send
  /// would be lost.
  public func dispatchFatalCrashSync(name: String, reason: String, callStack: [String]) {
    let batch = buildLogBatch(
      level: "FATAL",
      tag: "iOSCrash",
      message: "Uncaught NSException: \(name) - \(reason)",
      stack: callStack.joined(separator: "\n"))
    guard let request = makeRequest(batch) else { return }
    let sema = DispatchSemaphore(value: 0)
    session.dataTask(with: request) { _, _, _ in
      sema.signal()
    }.resume()
    _ = sema.wait(timeout: .now() + 2.0)
  }

  /// Uploads a non-empty breadcrumb left by the crash handler as a FATAL record, then deletes it.
  private func reportPreviousCrashIfPresent(at url: URL) {
    guard let contents = try? String(contentsOf: url, encoding: .utf8) else { return }
    let trimmed = contents.trimmingCharacters(in: .whitespacesAndNewlines)
    guard !trimmed.isEmpty else { return }
    try? FileManager.default.removeItem(at: url)
    let signalName = trimmed.split(separator: "\n", maxSplits: 1).first.map(String.init) ?? "signal"
    post(
      buildLogBatch(
        level: "FATAL",
        tag: "iOSCrash",
        message: "Previous launch terminated by \(signalName)",
        stack: trimmed))
  }

  private func dispatchLog(level: String, tag: String, message: String, stack: String?) {
    guard RuntimeEnv.shared.isDevMode else { return }
    post(buildLogBatch(level: level, tag: tag, message: message, stack: stack))
  }

  /// Builds the wire body for `POST /_aether/api/dev/logs`. The server accepts exactly one
  /// protobuf message type on that endpoint, `ClientLogBatch`, so a single line is sent as a batch
  /// of one -- the body Android's `RuntimeObserver.buildLogBatch` sends, with `source` naming this
  /// platform. The message is serialized by the core (`aetherClientLogBatch`), so the SDK links
  /// no protobuf runtime. Internal so tests can pin the shape.
  internal func buildLogBatch(
    level: String, tag: String, message: String, stack: String?
  ) -> Data {
    return aetherClientLogBatch(
      level: level, tag: tag, source: "ios:client", message: message, stack: stack)
  }

  /// Fire and forget on the observer's queue: the dev server acknowledges with `204 No Content`
  /// and there is nothing useful to do on failure. The `URLRequest` is built before `queue.async`
  /// so only a value type crosses the `@Sendable` closure boundary.
  private func post(_ batch: Data) {
    guard let request = makeRequest(batch) else { return }
    // The session is resolved now, with the endpoint, so a line goes out through the session that
    // was current when it was logged even if the queue only gets to it after that changes.
    let session = self.session
    queue.async {
      session.dataTask(with: request).resume()
    }
  }

  private func makeRequest(_ batch: Data) -> URLRequest? {
    lock.lock()
    let override = endpointOverride
    lock.unlock()
    // Resolved per request so a base URL set after the first log lands where the host expects.
    guard let url = override ?? RuntimeEnv.shared.resolve(Self.logsPath), !batch.isEmpty
    else { return nil }
    let data = batch

    var req = URLRequest(url: url)
    req.httpMethod = "POST"
    req.setValue("application/x-protobuf", forHTTPHeaderField: "Content-Type")
    req.timeoutInterval = 2.0
    req.httpBody = data
    return req
  }
}
