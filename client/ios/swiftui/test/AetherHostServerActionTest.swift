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
import AetherProtocol
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

// Server action responses, gRPC server actions, SseClient validation, the ImageCache disk
// cache and per-node segment gating.
extension AetherHostTests {

  // MARK: - Server action response contract (parity with Android)

  /// Answers every server-action request with `body` under `contentType` and records the
  /// requests. The caller resets `urlSessionForServerActions` with a `defer`.
  private func stubServerActionResponses(
    contentType: String?, body: Data, status: Int = 200,
    matching: (@Sendable (URLRequest) -> Bool)? = nil
  ) -> () -> [URLRequest] {
    let lock = NSLock()
    var requests: [URLRequest] = []
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
    MockURLProtocol.requestHandler = { request in
      if let matching, !matching(request) { throw URLError(.cancelled) }
      lock.lock()
      requests.append(request)
      lock.unlock()
      var headers: [String: String] = [:]
      if let contentType { headers["Content-Type"] = contentType }
      let response = HTTPURLResponse(
        url: request.url!, statusCode: status, httpVersion: nil, headerFields: headers)!
      return (response, body)
    }
    return {
      lock.lock()
      defer { lock.unlock() }
      return requests
    }
  }

  /// A non-2xx response writes the canonical `HTTP <status> <phrase>` and `<key>_status`
  /// (STATE_SEMANTICS §6), never the URL; a transport failure maps onto the fixed kinds.
  @MainActor
  func testServerActionHttpErrorWritesCanonicalMessageAndStatus() async {
    defer { urlSessionForServerActions = URLSession.shared }
    let stateStore = StateStore()
    _ = stubServerActionResponses(contentType: "text/plain", body: Data("nope".utf8), status: 404)
    await executeServerAction(
      urlStr: "https://example.com/api/save?token=secret", params: [:], targetKey: nil,
      errorStateKey: "save_error", stateStore: stateStore, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "save_error"), "HTTP 404 Not Found")
    XCTAssertEqual(stateStore.getState(key: "save_error_status"), "404")

    XCTAssertEqual(networkErrorKind(for: URLError(.timedOut)), "timeout")
    XCTAssertEqual(networkErrorKind(for: URLError(.cannotFindHost)), "dns")
    XCTAssertEqual(networkErrorKind(for: URLError(.serverCertificateUntrusted)), "tls")
    XCTAssertEqual(networkErrorKind(for: URLError(.notConnectedToInternet)), "offline")
    XCTAssertEqual(networkErrorKind(for: URLError(.cancelled)), "aborted")
    XCTAssertEqual(networkErrorKind(for: CancellationError()), "aborted")
    XCTAssertEqual(networkErrorKind(for: URLError(.badServerResponse)), "unknown")
    XCTAssertEqual(networkErrorMessage(for: URLError(.timedOut)), "Network error: timeout")
    XCTAssertEqual(aetherHttpErrorMessage(status: 599), "HTTP 599")
  }

  /// `COMMAND_TYPE_FETCH_RESOURCE` must write `target_binding` and `error_state_key` through
  /// `writeGatedState(.layoutCommand)` so untrusted routes cannot overwrite `sys.*` or escape
  /// `sandbox.*` containment.
  @MainActor
  func testFetchResourceGatesTargetBindingAndErrorStateKeyOnUntrustedRoute() async {
    let savedBase = RuntimeEnv.shared.baseURL
    defer {
      RuntimeEnv.shared.baseURL = savedBase
      urlSessionForServerActions = URLSession.shared
      ResourceCacheManager.shared.clear()
    }
    RuntimeEnv.shared.baseURL = URL(string: "https://example.invalid")!
    ResourceCacheManager.shared.clear()

    let untrusted = RouteTrust.untrusted(route: "/untrusted", allowedRpc: ["/api/*"])
    let stateStore = StateStore()
    stateStore.setState(key: "sys.screen_title", value: "HostTitle")
    stateStore.setState(key: "sys.active_route", value: "/home")

    // 1. Cached 2xx replay: reserved `sys.screen_title` is dropped; `storage.pref` lands in sandbox.
    ResourceCacheManager.shared.set(
      resourceId: "gate_res",
      url: "https://example.invalid/api/public",
      contentType: "application/json",
      body: Data("{\"ok\":true}".utf8)
    )
    var reservedBindingCmd = Aetherux_Protocol_Command()
    reservedBindingCmd.type = .fetchResource
    reservedBindingCmd.fetchResourceParams.resourceID = "gate_res"
    reservedBindingCmd.fetchResourceParams.url = "https://example.invalid/api/public"
    reservedBindingCmd.fetchResourceParams.targetBinding = "sys.screen_title"
    handleProtoCommand(
      reservedBindingCmd, stateStore: stateStore, navigationListener: nil, trust: untrusted)
    XCTAssertEqual(stateStore.getState(key: "sys.screen_title"), "HostTitle")

    var storageBindingCmd = reservedBindingCmd
    storageBindingCmd.fetchResourceParams.targetBinding = "storage.pref"
    handleProtoCommand(
      storageBindingCmd, stateStore: stateStore, navigationListener: nil, trust: untrusted)
    XCTAssertNil(stateStore.getState(key: "storage.pref"))
    XCTAssertEqual(stateStore.getState(key: "sandbox.storage.pref"), "{\"ok\":true}")

    // 2. Network error: reserved `sys.active_route` is dropped; `session.err` lands in sandbox.
    _ = stubServerActionResponses(contentType: "text/plain", body: Data("fail".utf8), status: 500)
    var errReservedCmd = Aetherux_Protocol_Command()
    errReservedCmd.type = .fetchResource
    errReservedCmd.fetchResourceParams.resourceID = "gate_err_res"
    errReservedCmd.fetchResourceParams.url = "https://example.invalid/api/fail"
    errReservedCmd.fetchResourceParams.forceRefetch = true
    errReservedCmd.fetchResourceParams.errorStateKey = "sys.active_route"
    handleProtoCommand(
      errReservedCmd, stateStore: stateStore, navigationListener: nil, trust: untrusted)
    let deadline1 = Date().addingTimeInterval(2.0)
    while stateStore.getState(key: "resource.gate_err_res.status") != "error", Date() < deadline1 {
      try? await Task.sleep(nanoseconds: 20_000_000)
    }
    XCTAssertEqual(stateStore.getState(key: "resource.gate_err_res.status"), "error")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")

    var errSessionCmd = Aetherux_Protocol_Command()
    errSessionCmd.type = .fetchResource
    errSessionCmd.fetchResourceParams.resourceID = "gate_err_res2"
    errSessionCmd.fetchResourceParams.url = "https://example.invalid/api/fail2"
    errSessionCmd.fetchResourceParams.forceRefetch = true
    errSessionCmd.fetchResourceParams.errorStateKey = "session.err"
    handleProtoCommand(
      errSessionCmd, stateStore: stateStore, navigationListener: nil, trust: untrusted)
    let deadline2 = Date().addingTimeInterval(2.0)
    while stateStore.getState(key: "sandbox.session.err") == nil, Date() < deadline2 {
      try? await Task.sleep(nanoseconds: 20_000_000)
    }
    XCTAssertNil(stateStore.getState(key: "session.err"))
    XCTAssertEqual(stateStore.getState(key: "sandbox.session.err"), "HTTP 500 Internal Server Error")
  }

  // MARK: - gRPC server actions

  /// Answers every request with `body`, `status` and `headers`, recording the requests (with
  /// their bodies read back from the stream `URLProtocol` hands over).
  private func stubGrpcResponses(
    status: Int = 200, headers: [String: String], body: Data,
    matching: (@Sendable (URLRequest) -> Bool)? = nil
  ) -> () -> [(URLRequest, Data)] {
    let lock = NSLock()
    var requests: [(URLRequest, Data)] = []
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
    MockURLProtocol.requestHandler = { request in
      if let matching, !matching(request) { throw URLError(.cancelled) }
      let sent = request.httpBody ?? request.httpBodyStream.map { Data(reading: $0) } ?? Data()
      lock.lock()
      requests.append((request, sent))
      lock.unlock()
      let response = HTTPURLResponse(
        url: request.url!, statusCode: status, httpVersion: nil, headerFields: headers)!
      return (response, body)
    }
    return {
      lock.lock()
      defer { lock.unlock() }
      return requests
    }
  }

  /// One gRPC length-prefixed frame: `flags`, a big-endian length, then `payload`.
  private func grpcFrame(_ flags: UInt8, _ payload: Data) -> Data {
    var frame = Data([flags])
    let length = UInt32(payload.count).bigEndian
    withUnsafeBytes(of: length) { frame.append(contentsOf: $0) }
    frame.append(payload)
    return frame
  }

  private func actionResult(_ text: String) throws -> Data {
    var response = Aetherux_Protocol_ActionResponse()
    response.result = stringLiteral(text)
    return try response.serializedData()
  }

  /// With no host transport, a gRPC action is a gRPC-Web POST of a framed `FormData` to the
  /// endpoint's origin + method, with the metadata and deadline, and `ActionResponse.result` lands
  /// in the target key.
  @MainActor
  func testGrpcServerActionUsesTheBuiltInGrpcWebTransport() async throws {
    defer {
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
    }
    let stateStore = StateStore()
    let body =
      grpcFrame(0, try actionResult("Hello, Ada"))
      + grpcFrame(0x80, Data("grpc-status: 0\r\n".utf8))
    let requests = stubGrpcResponses(
      headers: ["Content-Type": "application/grpc-web+proto"], body: body,
      matching: { $0.url?.host == "grpc.example.test" })

    let result = await executeServerAction(
      urlStr: "/api/greet", params: ["name": "Ada"], targetKey: "greeting",
      stateStore: stateStore, trust: .hostOwned, rollbackId: "rb_1",
      transport: actionTransportGrpc, endpointOrigin: "https://grpc.example.test/",
      timeoutMs: 2500)

    XCTAssertEqual(try result.get().body, "Hello, Ada")
    XCTAssertEqual(stateStore.getState(key: "greeting"), "Hello, Ada")
    let (request, sent) = try XCTUnwrap(requests().first)
    XCTAssertEqual(
      request.url?.absoluteString,
      "https://grpc.example.test/aetherux.protocol.AetherActionService/SubmitAction")
    XCTAssertEqual(request.httpMethod, "POST")
    XCTAssertEqual(
      request.value(forHTTPHeaderField: "Content-Type"), "application/grpc-web+proto")
    XCTAssertEqual(request.value(forHTTPHeaderField: "x-grpc-web"), "1")
    XCTAssertEqual(request.value(forHTTPHeaderField: "grpc-timeout"), "2500m")
    XCTAssertEqual(request.value(forHTTPHeaderField: "x-aether-rollback-id"), "rb_1")
    XCTAssertEqual(request.value(forHTTPHeaderField: "x-aether-platform"), "ios")
    XCTAssertEqual(request.timeoutInterval, 2.5, accuracy: 0.001)

    XCTAssertEqual(sent.first, 0)
    XCTAssertGreaterThan(sent.count, 5)
    let form = try Aetherux_Protocol_FormData(serializedBytes: sent.dropFirst(5))
    XCTAssertEqual(form.action, "/api/greet")
    XCTAssertEqual(form.rollbackID, "rb_1")
    XCTAssertEqual(form.fields["name"]?.stringValue, "Ada")
  }

  /// A non-OK status (a trailers-only `UNAUTHENTICATED`) takes the error path: the decoded
  /// `grpc-message` in `error_state_key`, the code in `<error_state_key>_code`, the target rolled
  /// back and the rollback flag set.
  @MainActor
  func testGrpcServerActionErrorStatusWritesMessageAndCode() async throws {
    defer { urlSessionForServerActions = URLSession.shared }
    let stateStore = StateStore()
    stateStore.setState(key: "greeting", value: "before")
    _ = stubGrpcResponses(
      headers: [
        "Content-Type": "application/grpc-web+proto", "grpc-status": "16",
        "grpc-message": "login%20required",
      ],
      body: Data())

    let result = await executeServerAction(
      urlStr: "/api/greet", params: [:], targetKey: "greeting", errorStateKey: "greet_error",
      stateStore: stateStore, snapshot: ["greeting": "before"], rollbackOnError: true,
      trust: .hostOwned, rollbackId: "greet_failed", transport: actionTransportGrpc)

    guard case .failure(let error) = result else { return XCTFail("expected a failure") }
    XCTAssertEqual(error.kind, .grpcStatus(16))
    XCTAssertEqual(stateStore.getState(key: "greet_error"), "login required")
    XCTAssertEqual(stateStore.getState(key: "greet_error_code"), "16")
    XCTAssertEqual(stateStore.getState(key: "greeting"), "before")
    XCTAssertEqual(stateStore.getState(key: "greet_failed"), "true")
  }

  /// An HTTP error with no `grpc-status` maps to the gRPC spec's code (503 -> `UNAVAILABLE`).
  @MainActor
  func testGrpcServerActionHttpErrorMapsToGrpcCode() async throws {
    defer { urlSessionForServerActions = URLSession.shared }
    let stateStore = StateStore()
    _ = stubGrpcResponses(status: 503, headers: [:], body: Data())
    await executeServerAction(
      urlStr: "/api/greet", params: [:], targetKey: nil, errorStateKey: "greet_error",
      stateStore: stateStore, trust: .hostOwned, transport: actionTransportGrpc)
    XCTAssertEqual(stateStore.getState(key: "greet_error"), "HTTP 503 Service Unavailable")
    XCTAssertEqual(stateStore.getState(key: "greet_error_code"), "14")
  }

  private struct FakeGrpcTransport: GrpcTransport {
    let handler: @Sendable (String, Data, [String: String]) async throws -> Data
    func unaryCall(grpcPath: String, requestProto: Data, headers: [String: String]) async throws
      -> Data
    {
      try await handler(grpcPath, requestProto, headers)
    }
  }

  private final class CallLog: @unchecked Sendable {
    let lock = NSLock()
    private var _calls: [(String, Data, [String: String])] = []
    func append(_ call: (String, Data, [String: String])) {
      lock.lock()
      defer { lock.unlock() }
      _calls.append(call)
    }
    var calls: [(String, Data, [String: String])] {
      lock.lock()
      defer { lock.unlock() }
      return _calls
    }
  }

  /// A registered `GrpcTransport` carries the call instead of HTTP: it gets the method, the
  /// unframed `FormData` and lowercase metadata, and its unframed `ActionResponse` is applied.
  @MainActor
  func testGrpcServerActionUsesTheHostTransport() async throws {
    defer {
      RuntimeEnv.shared.grpcTransport = nil
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
    }
    let requests = stubGrpcResponses(
      headers: [:], body: Data(),
      matching: {
        $0.url?.path == "/acme.Greeter/Greet"
          || $0.url?.path == "/aetherux.protocol.AetherActionService/SubmitAction"
      })
    let log = CallLog()
    let reply = try actionResult("from host")
    RuntimeEnv.shared.grpcTransport = FakeGrpcTransport { path, request, headers in
      log.append((path, request, headers))
      return reply
    }
    let stateStore = StateStore()
    let result = await executeServerAction(
      urlStr: "/api/greet", params: ["name": "Ada"], targetKey: "greeting",
      stateStore: stateStore, trust: .hostOwned, rollbackId: "rb_2",
      transport: actionTransportGrpc, grpcPath: "/acme.Greeter/Greet")

    XCTAssertNoThrow(try result.get())
    XCTAssertEqual(stateStore.getState(key: "greeting"), "from host")
    XCTAssertTrue(requests().isEmpty, "the host transport carries the call")
    let (path, request, headers) = try XCTUnwrap(log.calls.first)
    XCTAssertEqual(path, "/acme.Greeter/Greet")
    let form = try Aetherux_Protocol_FormData(serializedBytes: request)
    XCTAssertEqual(form.action, "/api/greet")
    XCTAssertEqual(form.fields["name"]?.stringValue, "Ada")
    XCTAssertEqual(headers["x-aether-rollback-id"], "rb_2")
    XCTAssertEqual(headers["x-aether-platform"], "ios")
  }

  /// A trusted route of an app a developer host opened in a session of its own never goes through
  /// the host's gRPC channel, which carries the host's credentials: it uses gRPC-Web instead.
  @MainActor
  func testSessionGrpcServerActionNeverUsesTheHostTransport() async throws {
    defer {
      RuntimeEnv.shared.grpcTransport = nil
      urlSessionForServerActions = URLSession.shared
    }
    let body =
      grpcFrame(0, try actionResult("from the session's server"))
      + grpcFrame(0x80, Data("grpc-status: 0\r\n".utf8))
    let requests = stubGrpcResponses(
      headers: ["Content-Type": "application/grpc-web+proto"], body: body)
    let log = CallLog()
    RuntimeEnv.shared.grpcTransport = FakeGrpcTransport { path, request, headers in
      log.append((path, request, headers))
      return Data()
    }
    let stateStore = StateStore()
    let trust = RouteTrust(
      isTrusted: true, allowedRpc: [], currentRoute: "/app",
      sessionOrigin: "http://192.168.1.50:3000")
    _ = await executeServerAction(
      urlStr: "/api/greet", params: ["name": "Ada"], targetKey: "greeting",
      stateStore: stateStore, trust: trust, transport: actionTransportGrpc)

    XCTAssertTrue(log.calls.isEmpty, "the host's channel is never used for a session")
    XCTAssertFalse(requests().isEmpty, "the call goes out as gRPC-Web")
  }

  /// Which `URLSession` a server action uses: the host's routes the shared one, untrusted routes
  /// the cookieless one, and a session's trusted routes the session's own network identity (or,
  /// with none set, the cookieless one), never the host's cookies.
  func testServerActionSessionKeepsASessionOffTheHostsCookies() {
    defer { RuntimeEnv.shared.sessionURLSession = nil }
    let sessionTrust = RouteTrust(
      isTrusted: true, allowedRpc: [], currentRoute: "/app",
      sessionOrigin: "http://192.168.1.50:3000")
    XCTAssertTrue(serverActionSession(trust: .hostOwned) === URLSession.shared)
    XCTAssertTrue(
      serverActionSession(trust: RouteTrust(isTrusted: false)) === untrustedRouteSession)
    XCTAssertTrue(serverActionSession(trust: sessionTrust) === untrustedRouteSession)
    let own = URLSession(configuration: .ephemeral)
    RuntimeEnv.shared.sessionURLSession = own
    XCTAssertTrue(serverActionSession(trust: sessionTrust) === own)
    XCTAssertTrue(serverActionSession(trust: .hostOwned) === URLSession.shared)
    XCTAssertTrue(RuntimeEnv.shared.defaultURLSession === own)
    RuntimeEnv.shared.sessionURLSession = nil
    XCTAssertTrue(RuntimeEnv.shared.defaultURLSession === URLSession.shared)
  }

  /// `timeout_ms` bounds a host call; running past it is `DEADLINE_EXCEEDED` (4). An
  /// `GrpcError` from the host carries its own code.
  @MainActor
  func testGrpcServerActionHostDeadlineAndErrorCodes() async throws {
    defer { RuntimeEnv.shared.grpcTransport = nil }
    let stateStore = StateStore()

    RuntimeEnv.shared.grpcTransport = FakeGrpcTransport { _, _, _ in
      try await Task.sleep(nanoseconds: 30_000_000_000)
      return Data()
    }
    await executeServerAction(
      urlStr: "/api/greet", params: [:], targetKey: nil, errorStateKey: "greet_error",
      stateStore: stateStore, trust: .hostOwned, transport: actionTransportGrpc, timeoutMs: 50)
    XCTAssertEqual(stateStore.getState(key: "greet_error_code"), "4")
    XCTAssertEqual(stateStore.getState(key: "greet_error"), "Deadline exceeded")

    RuntimeEnv.shared.grpcTransport = FakeGrpcTransport { _, _, _ in
      throw GrpcError(code: 7, message: "not yours")
    }
    await executeServerAction(
      urlStr: "/api/greet", params: [:], targetKey: nil, errorStateKey: "greet_error",
      stateStore: stateStore, trust: .hostOwned, transport: actionTransportGrpc)
    XCTAssertEqual(stateStore.getState(key: "greet_error_code"), "7")
    XCTAssertEqual(stateStore.getState(key: "greet_error"), "not yours")
  }

  private func replaceOp(
    statePath: String, _ literal: Aetherux_Protocol_LiteralValue
  ) -> Aetherux_Protocol_StatePatchOperation {
    var op = Aetherux_Protocol_StatePatchOperation()
    op.op = .patchOpReplace
    op.statePath = statePath
    op.value = literal
    return op
  }

  private func boolLiteral(_ value: Bool) -> Aetherux_Protocol_LiteralValue {
    var literal = Aetherux_Protocol_LiteralValue()
    literal.boolValue = value
    return literal
  }

  private func intLiteral(_ value: Int64) -> Aetherux_Protocol_LiteralValue {
    var literal = Aetherux_Protocol_LiteralValue()
    literal.intValue = value
    return literal
  }

  private func stringLiteral(_ value: String) -> Aetherux_Protocol_LiteralValue {
    var literal = Aetherux_Protocol_LiteralValue()
    literal.stringValue = value
    return literal
  }

  /// A JSON response with no target is read by the Rust parser web and Android use: the
  /// `state_delta` envelope's `replace` operations (with `/` dropped) and nothing else from the
  /// envelope; a bare object merged key by key in the store's string forms.
  @MainActor
  func testServerActionJsonResponseIsReadByTheSharedParser() async throws {
    defer { urlSessionForServerActions = URLSession.shared }
    let stateStore = StateStore()

    let envelope = """
      {"state_delta":{"operations":[
        {"op":"replace","path":"/saved","value":true},
        {"op":"replace","state_path":"/count","value":3},
        {"op":"replace","entity_id":"e1","path":"/name","value":"skipped"}]},
       "ignored":1}
      """
    _ = stubServerActionResponses(
      contentType: "application/json; charset=utf-8", body: Data(envelope.utf8))
    let result = await executeServerAction(
      urlStr: "https://example.com/api/save", params: [:], targetKey: nil, stateStore: stateStore,
      trust: .hostOwned)
    XCTAssertEqual(try result.get().statusCode, 200)
    XCTAssertEqual(stateStore.getState(key: "saved"), "true")
    XCTAssertEqual(stateStore.getState(key: "count"), "3")
    XCTAssertNil(
      stateStore.getState(key: "name"), "entity-targeted operations are not screen state")
    XCTAssertNil(stateStore.getState(key: "state_delta"), "the envelope itself is not merged")
    XCTAssertNil(stateStore.getState(key: "ignored"))

    // A bare object, with the value spellings the store holds (`null` is empty, containers are
    // JSON text) -- what a backend that never heard of `state_delta` answers.
    _ = stubServerActionResponses(
      contentType: "application/json", body: Data(#"{"count":4,"nested":{"a":1},"none":null}"#.utf8)
    )
    await executeServerAction(
      urlStr: "https://example.com/api/save", params: [:], targetKey: nil, stateStore: stateStore,
      trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "count"), "4")
    XCTAssertEqual(stateStore.getState(key: "nested"), #"{"a":1}"#)
    XCTAssertEqual(stateStore.getState(key: "none"), "")

    // A body that is not JSON state is a 2xx the layout cannot read: logged, nothing written, and
    // the action still succeeds (the server did answer).
    _ = stubServerActionResponses(contentType: "text/plain", body: Data("OK".utf8))
    let plain = await executeServerAction(
      urlStr: "https://example.com/api/save", params: [:], targetKey: nil, stateStore: stateStore,
      trust: .hostOwned)
    XCTAssertEqual(try plain.get().body, "OK")
    XCTAssertEqual(stateStore.getState(key: "count"), "4")
  }

  /// A server action over HTTP answers JSON. A protobuf or gRPC `Content-Type` is refused by the
  /// core -- binary answers come only from endpoints configured as `"grpc"` -- so nothing is
  /// written, not even under a target key, and the action fails (error key, `on_error`), as on
  /// Android.
  @MainActor
  func testServerActionProtobufResponseIsRefused() async throws {
    defer { urlSessionForServerActions = URLSession.shared }
    let stateStore = StateStore()
    stateStore.setState(key: "count", value: "1")

    var layout = Aetherux_Protocol_LayoutResponse()
    layout.stateDelta.operations = [replaceOp(statePath: "count", intLiteral(3))]
    let layoutBytes = try layout.serializedData()

    for contentType in [
      "application/x-protobuf; charset=binary", "application/octet-stream",
      "application/grpc+proto",
    ] {
      for targetKey in [nil, "raw_body"] as [String?] {
        _ = stubServerActionResponses(contentType: contentType, body: layoutBytes)
        let result = await executeServerAction(
          urlStr: "https://example.com/api/save", params: [:], targetKey: targetKey,
          errorStateKey: "save_error", stateStore: stateStore, trust: .hostOwned)
        guard case .failure(let error) = result else {
          XCTFail("\(contentType): a binary body must fail the action")
          continue
        }
        XCTAssertEqual(error.kind, .undecodableBody, contentType)
        XCTAssertEqual(stateStore.getState(key: "save_error"), error.message, contentType)
        XCTAssertEqual(stateStore.getState(key: "count"), "1", contentType)
        XCTAssertNil(stateStore.getState(key: "raw_body"), contentType)
      }
    }

    // No `Content-Type` at all is JSON, the default both mobile clients apply.
    _ = stubServerActionResponses(contentType: nil, body: Data(#"{"untyped":"yes"}"#.utf8))
    let untyped = await executeServerAction(
      urlStr: "https://example.com/api/save", params: [:], targetKey: nil, stateStore: stateStore,
      trust: .hostOwned)
    XCTAssertFalse(try untyped.get().isProtobuf)
    XCTAssertEqual(stateStore.getState(key: "untyped"), "yes")
  }

  /// A response reaching an untrusted route writes only inside `sandbox.` and never the
  /// renderer's reserved keys.
  @MainActor
  func testServerActionResponseOnUntrustedRouteStaysInSandbox() async throws {
    defer { urlSessionForServerActions = URLSession.shared }
    let untrusted = RouteTrust.untrusted(route: "/third_party", allowedRpc: [])

    let jsonStore = StateStore()
    _ = stubServerActionResponses(
      contentType: "application/json",
      body: Data(#"{"sandbox.ok":"1","leak":"1","sys.active_route":"/admin"}"#.utf8))
    await executeServerAction(
      urlStr: "https://example.com/api/save", params: [:], targetKey: nil, stateStore: jsonStore,
      trust: untrusted)
    XCTAssertEqual(jsonStore.getState(key: "sandbox.ok"), "1")
    XCTAssertNil(jsonStore.getState(key: "leak"))
    XCTAssertNil(jsonStore.getState(key: "sys.active_route"))
  }

  /// The media types Android's `isProtobufContentType` accepts, parameters and case ignored.
  func testIsProtobufContentTypeMatchesAndroid() {
    XCTAssertTrue(isProtobufContentType("application/x-protobuf"))
    XCTAssertTrue(isProtobufContentType("application/x-protobuf; charset=binary"))
    XCTAssertTrue(isProtobufContentType("Application/Protobuf"))
    XCTAssertTrue(isProtobufContentType("application/octet-stream"))
    XCTAssertTrue(isProtobufContentType(" application/octet-stream ;x=y"))
    XCTAssertFalse(isProtobufContentType("application/json"))
    XCTAssertFalse(isProtobufContentType("application/json; charset=utf-8"))
    XCTAssertFalse(isProtobufContentType("text/plain"))
    XCTAssertFalse(isProtobufContentType(""))
    XCTAssertFalse(isProtobufContentType(nil))
  }

  /// `FETCH_RESOURCE` is a GET with `Accept: application/x-protobuf, application/json;q=0.9`
  /// (matching Android's `executeFetchResource`), with no request body and none of the
  /// layout-request `X-Aether-*` headers.
  @MainActor
  func testFetchResourceSendsAPlainGet() async {
    defer {
      MockURLProtocol.requestHandler = nil
      urlSessionForServerActions = URLSession.shared
    }
    let stateStore = StateStore()
    let resourceId = "plain_get_\(UUID().uuidString)"
    let expectedPath = "/data/\(resourceId).json"
    let requests = stubServerActionResponses(
      contentType: "application/json", body: Data(#"{"items":[1,2]}"#.utf8),
      matching: { $0.url?.host == "example.com" && $0.url?.path == expectedPath })

    await fetchResource(
      resourceId: resourceId, urlStr: "https://example.com/data/\(resourceId).json",
      stateStore: stateStore, trust: .hostOwned)

    XCTAssertEqual(requests().count, 1)
    let request = requests().first
    XCTAssertEqual(request?.httpMethod, "GET")
    XCTAssertNil(request?.httpBody)
    XCTAssertNil(request?.value(forHTTPHeaderField: "Content-Type"))
    XCTAssertNil(request?.value(forHTTPHeaderField: "X-Aether-Client"))
    XCTAssertEqual(
      request?.value(forHTTPHeaderField: "Accept"),
      "application/x-protobuf, application/json;q=0.9")
    XCTAssertEqual(stateStore.getState(key: "resource.\(resourceId).data"), #"{"items":[1,2]}"#)
    XCTAssertEqual(stateStore.getState(key: "resource.\(resourceId).status"), "loaded")
  }

  /// An untrusted route whose declarative `UIScreen.resources` includes a URL outside
  /// `allowedRpc` must keep that URL blocked when `COMMAND_TYPE_INVALIDATE_RESOURCES` refetches it
  /// by tag pattern (`promo_*`).
  @MainActor
  func testUntrustedInvalidateResourcesEnforcesAllowedRpc() async throws {
    defer {
      urlSessionForServerActions = URLSession.shared
      MockURLProtocol.requestHandler = nil
    }
    ResourceCacheManager.shared.clear()
    defer { ResourceCacheManager.shared.clear() }

    let rawRequests = stubServerActionResponses(
      contentType: "application/json", body: Data(#"{"ok":true}"#.utf8))
    // `MockURLProtocol.requestHandler` is process-wide; ignore any in-flight route prefetches
    // (`http://localhost:8080/*.pb`) left over from earlier tests in the suite.
    let requests = {
      rawRequests().filter {
        let host = $0.url?.host
        return host == "allowed.example" || host == "attacker.example"
      }
    }
    let stateStore = StateStore()
    let viewport = AetherHostState()
    let trust = RouteTrust.untrusted(route: "/promo", allowedRpc: ["https://allowed.example/*"])

    var root = Aetherux_Protocol_UINode()
    root.id = "promo_root"
    root.type = .box

    var leakRes = Aetherux_Protocol_Resource()
    leakRes.id = "promo_leak"
    leakRes.fetchURL = "https://attacker.example/exfil"
    leakRes.tags = ["promo_leak"]

    var okRes = Aetherux_Protocol_Resource()
    okRes.id = "promo_ok"
    okRes.fetchURL = "https://allowed.example/feed"
    okRes.tags = ["promo_ok"]

    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "promo_screen"
    screen.root = root
    screen.resources = [leakRes, okRes]

    try applyAetherLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: stateStore)

    fetchDeclarativeResources(
      resourceIds: ["promo_leak", "promo_ok"], stateStore: stateStore, trust: trust)
    let deadline1 = Date().addingTimeInterval(2)
    while requests().count < 1 && Date() < deadline1 {
      try await Task.sleep(nanoseconds: 20_000_000)
    }
    XCTAssertEqual(requests().map { $0.url?.absoluteString }, ["https://allowed.example/feed"])

    var invCmd = Aetherux_Protocol_Command()
    invCmd.type = .invalidateResources
    var invParams = Aetherux_Protocol_InvalidateResourcesParams()
    invParams.tagPattern = "promo_*"
    invCmd.payload = .invalidateResourcesParams(invParams)
    handleProtoCommand(invCmd, stateStore: stateStore, navigationListener: nil, trust: trust)

    let deadline2 = Date().addingTimeInterval(2)
    while requests().count < 2 && Date() < deadline2 {
      try await Task.sleep(nanoseconds: 20_000_000)
    }
    XCTAssertEqual(
      requests().map { $0.url?.absoluteString },
      ["https://allowed.example/feed", "https://allowed.example/feed"])
  }

  // MARK: - SseClient response validation

  private static let sseProbeBody = "data: {\"dynamic_state\":{\"sse_probe\":\"1\"}}\n\n"

  private func makeSseClient(host: String, store: ObservableStateStore) -> SseClient {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    return SseClient(
      baseUrl: URL(string: "https://\(host)")!, stateStore: store, sessionConfiguration: config)
  }

  /// Control for the rejection tests below: a 200 `text/event-stream` response is parsed, the
  /// event reaches `onEvent`, and its `dynamic_state` lands in the store. The store is registered
  /// as host-owned: SSE state writes go through the route-trust gate, which fails closed.
  func testSseClientAcceptsEventStreamResponse() {
    let ownHost = "sse-ok.example"
    MockURLProtocol.requestHandler = { request in
      let isOwn = request.url?.host == ownHost
      let resp = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil,
        headerFields: isOwn ? ["Content-Type": "text/event-stream; charset=utf-8"] : nil)!
      return (resp, isOwn ? Data(Self.sseProbeBody.utf8) : Data())
    }
    let store = ObservableStateStore(coreStore: StateStore())
    RouteTrustRegistry.shared.register(.hostOwned, for: store.core)
    defer { RouteTrustRegistry.shared.unregister(store.core) }
    let client = makeSseClient(host: ownHost, store: store)
    defer { client.close() }

    let received = expectation(description: "onEvent fired")
    received.assertForOverFulfill = false
    client.onEvent = { name, json in
      XCTAssertEqual(name, "message")
      XCTAssertNotNil(json["dynamic_state"])
      received.fulfill()
    }
    client.connect(channel: "test")
    wait(for: [received], timeout: 5)

    // The client queues the hook on main first and the state write after it, once it has mapped
    // the payload to writes on its own queue; on a loaded runner that mapping can finish after a
    // block the test queues behind the hook, so wait for the write itself (counting run-loop
    // turns, so a stall costs one turn).
    for _ in 0..<1_500 where store.getState(key: "sse_probe") != "1" {
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
    XCTAssertEqual(store.getState(key: "sse_probe"), "1")
  }

  /// Opens a stream against a server answering `status` / `contentType` with a body that *would*
  /// parse as a valid event, and asserts the event never reaches the client while a reconnect is
  /// still attempted. Before `didReceive response:` validated the response, this body was parsed
  /// and `sse_probe` was written into the store.
  private func assertSseClientRejects(
    status: Int, contentType: String, host: String, file: StaticString = #filePath,
    line: UInt = #line
  ) {
    let requestCount = NSLock()
    var ownRequests = 0
    MockURLProtocol.requestHandler = { request in
      let isOwn = request.url?.host == host
      if isOwn {
        requestCount.lock()
        ownRequests += 1
        requestCount.unlock()
      }
      let resp = HTTPURLResponse(
        url: request.url!, statusCode: isOwn ? status : 200, httpVersion: nil,
        headerFields: ["Content-Type": isOwn ? contentType : "text/event-stream"])!
      return (resp, isOwn ? Data(Self.sseProbeBody.utf8) : Data())
    }
    let store = ObservableStateStore(coreStore: StateStore())
    let client = makeSseClient(host: host, store: store)
    defer { client.close() }

    let received = expectation(description: "onEvent must not fire for a rejected response")
    received.isInverted = true
    var eventFired = false
    client.onEvent = { _, _ in
      eventFired = true
      received.fulfill()
    }
    client.connect(channel: "test")
    wait(for: [received], timeout: 3)

    // The first backoff step is 1 s x [1.0, 1.5) jitter, so the reconnect is normally in by now,
    // but on a loaded runner the client's queue and the URL loading system can take longer than
    // the 3 s above to get there: wait for the second attempt itself (counting run-loop turns, so
    // a process stall costs one turn) instead of reading the count once.
    let attempts = { () -> Int in
      requestCount.lock()
      defer { requestCount.unlock() }
      return ownRequests
    }
    for _ in 0..<1_500 where attempts() < 2 {
      RunLoop.current.run(until: Date().addingTimeInterval(0.01))
    }
    XCTAssertGreaterThanOrEqual(
      attempts(), 2, "a rejected response must schedule a reconnect", file: file, line: line)
    XCTAssertFalse(
      eventFired, "onEvent must not fire for a rejected response", file: file, line: line)
    XCTAssertNil(
      store.getState(key: "sse_probe"),
      "rejected response body must not be applied as state", file: file, line: line)
  }

  /// A 503 from a restarting dev server (or a 401/403) must not have its error body parsed as
  /// events.
  func testSseClientRejectsNon2xxResponse() {
    assertSseClientRejects(status: 503, contentType: "text/event-stream", host: "sse-503.example")
  }

  /// A 200 that is not an event stream (captive portal, proxy login page) is equally not a
  /// connection.
  func testSseClientRejectsNonEventStreamContentType() {
    assertSseClientRejects(status: 200, contentType: "text/html", host: "sse-html.example")
  }

  // MARK: - ImageCache disk cache

  /// `storeToDisk` round-trips through `loadFromDisk`, evicts an entry that no longer decodes,
  /// and reports (instead of silently swallowing) a cache folder that cannot be created.
  func testImageCacheStoreToDiskReportsFailureAndRoundTrips() throws {
    let fm = FileManager.default
    let folder = fm.temporaryDirectory.appendingPathComponent(
      "aether_image_cache_test_\(UUID().uuidString)", isDirectory: true)
    let blocker = fm.temporaryDirectory.appendingPathComponent(
      "aether_image_cache_blocker_\(UUID().uuidString)")
    defer {
      ImageCache.cacheFolderOverride = nil
      try? fm.removeItem(at: folder)
      try? fm.removeItem(at: blocker)
    }

    let png = makeSolidTestPngData(width: 1, height: 1)
    let url = "https://images.example/one.png"
    let entryPath = folder.appendingPathComponent(ImageCache.hashUrl(url)).path

    ImageCache.cacheFolderOverride = folder
    XCTAssertTrue(ImageCache.storeToDisk(url: url, data: png))
    XCTAssertTrue(fm.fileExists(atPath: entryPath))
    XCTAssertNotNil(ImageCache.loadFromDisk(url: url), "fresh entry must round-trip")

    // A payload that no longer decodes is evicted on read rather than returned.
    XCTAssertTrue(ImageCache.storeToDisk(url: url, data: Data("not an image".utf8)))
    XCTAssertNil(ImageCache.loadFromDisk(url: url))
    XCTAssertFalse(fm.fileExists(atPath: entryPath), "undecodable entry must be evicted")
    XCTAssertFalse(fm.fileExists(atPath: entryPath + ".meta"))

    // A cache folder nested under a regular file cannot be created; the failure must surface.
    try Data().write(to: blocker)
    ImageCache.cacheFolderOverride = blocker.appendingPathComponent("cache", isDirectory: true)
    XCTAssertFalse(ImageCache.storeToDisk(url: url, data: png))
  }

  /// `persistInBackground` returns immediately and the entry lands in the disk cache shortly
  /// after; the fetch path relies on this instead of a synchronous write before showing the
  /// image.
  func testImageCachePersistInBackgroundLandsTheEntryWithoutBlockingTheCaller() async throws {
    let fm = FileManager.default
    let folder = fm.temporaryDirectory.appendingPathComponent(
      "aether_image_cache_bg_test_\(UUID().uuidString)", isDirectory: true)
    defer {
      ImageCache.cacheFolderOverride = nil
      try? fm.removeItem(at: folder)
    }
    let png = makeSolidTestPngData(width: 1, height: 1, r: 0, g: 0, b: 255)
    let url = "https://images.example/background.png"
    let entryPath = folder.appendingPathComponent(ImageCache.hashUrl(url)).path

    ImageCache.cacheFolderOverride = folder
    ImageCache.persistInBackground(url: url, data: png)

    // `storeToDisk` writes the entry and then its `.meta`; wait for the latter so both exist.
    let start = Date()
    while !fm.fileExists(atPath: entryPath + ".meta"), Date().timeIntervalSince(start) < 5.0 {
      try await Task.sleep(nanoseconds: 10_000_000)  // 10ms
    }
    XCTAssertTrue(fm.fileExists(atPath: entryPath), "background persist must land the entry")
    XCTAssertTrue(fm.fileExists(atPath: entryPath + ".meta"), "and its metadata")
    XCTAssertNotNil(ImageCache.loadFromDisk(url: url), "persisted entry must round-trip")
  }

  /// `loadAsset(named:)` misses cleanly for an unknown name, refuses names that could escape
  /// the OTA assets directory, and prefers an OTA file over the bundle when one is present.
  func testImageCacheLoadAssetPrefersTheOtaFileAndRejectsTraversal() throws {
    let fm = FileManager.default
    let scratch = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
    ImageCache.otaAssetsFolderOverride = scratch.appendingPathComponent(
      "aether_ota_assets", isDirectory: true)
    defer {
      ImageCache.otaAssetsFolderOverride = nil
      try? fm.removeItem(at: scratch)
    }
    let missing = "aether_missing_asset_\(UUID().uuidString)"
    XCTAssertNil(ImageCache.loadAsset(named: missing))
    XCTAssertNil(ImageCache.loadAsset(named: "../\(missing)"))
    XCTAssertNil(ImageCache.otaAssetURL(named: "../\(missing)"))
    XCTAssertNil(ImageCache.otaAssetURL(named: "sub/\(missing)"))
    XCTAssertNil(ImageCache.otaAssetURL(named: ""))

    let name = "aether_ota_asset_\(UUID().uuidString).png"
    let otaURL = try XCTUnwrap(ImageCache.otaAssetURL(named: name))
    XCTAssertEqual(otaURL.lastPathComponent, name)
    XCTAssertEqual(otaURL.deletingLastPathComponent().lastPathComponent, "aether_ota_assets")
    try fm.createDirectory(
      at: otaURL.deletingLastPathComponent(), withIntermediateDirectories: true)
    let png = makeSolidTestPngData(width: 3, height: 2, r: 0, g: 255, b: 0)
    try png.write(to: otaURL)

    let loaded = try XCTUnwrap(ImageCache.loadAsset(named: name), "OTA file must load")
    XCTAssertEqual(loaded.size.width, 3)
    XCTAssertEqual(loaded.size.height, 2)

    // A traversal-shaped spelling of a file that does exist must not reach it through the
    // bundle fallback either: `UIImage(named:)` accepts paths, so the name is refused up front.
    XCTAssertNil(ImageCache.loadAsset(named: otaURL.path), "absolute paths are refused")
    XCTAssertNil(
      ImageCache.loadAsset(named: "../aether_ota_assets/\(name)"), "`..` is refused")
    XCTAssertNil(ImageCache.loadAsset(named: "aether_ota_assets\\\(name)"), "`\\` is refused")

    // Once the OTA file is gone the name falls back to the bundle, which does not have it.
    try fm.removeItem(at: otaURL)
    XCTAssertNil(ImageCache.loadAsset(named: name))
  }

  /// `fetchImage(url:persistAs:)` shares one download between concurrent persisting callers and
  /// publishes the result to the memory cache; a persisting caller arriving after that download
  /// finished is served from memory, not the network; and a non-persisting (full-res) fetch in
  /// flight for the same URL never swallows a persisting caller's publish.
  @MainActor
  func testFetchImageCoalescesAndPublishesForEveryPersistingCaller() async throws {
    let fm = FileManager.default
    let folder = fm.temporaryDirectory.appendingPathComponent(
      "aether_image_cache_fetch_test_\(UUID().uuidString)", isDirectory: true)
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let session = URLSession(configuration: config)
    let savedMemoryCache = ImageCache.memoryCacheOverride
    ImageCache.sessionOverride = session
    ImageCache.cacheFolderOverride = folder
    ImageCache.memoryCacheOverride = DeterministicImageMemoryCache()
    defer {
      ImageCache.sessionOverride = nil
      ImageCache.cacheFolderOverride = nil
      ImageCache.memoryCacheOverride = savedMemoryCache
      session.invalidateAndCancel()
      try? fm.removeItem(at: folder)
    }
    let png = makeSolidTestPngData(width: 2, height: 2)
    let requests = ImageRequestCounter()
    MockURLProtocol.requestHandler = { request in
      requests.increment()
      // Long enough that the second concurrent caller registers while this one is in flight.
      Thread.sleep(forTimeInterval: 0.3)
      let response = try XCTUnwrap(
        HTTPURLResponse(
          url: try XCTUnwrap(request.url), statusCode: 200, httpVersion: nil,
          headerFields: ["Content-Type": "image/png"]))
      return (response, png)
    }

    let key = "https://images.example/coalesce-\(UUID().uuidString).png"
    let url = try XCTUnwrap(URL(string: key))
    async let first = CachedImage.fetchImage(url: url, persistAs: key)
    async let second = CachedImage.fetchImage(url: url, persistAs: key)
    let (a, b) = await (first, second)
    let image = try XCTUnwrap(a, "the download must decode")
    XCTAssertTrue(image === b, "concurrent persisting callers share one task")
    XCTAssertEqual(requests.value, 1, "and one download")
    XCTAssertTrue(ImageCache.memoryCache.object(forKey: key as NSString) === image)

    // The first download has finished; a late persisting caller (whose own memory miss predates
    // the publish) is served from memory by the re-check inside the task.
    let late = await CachedImage.fetchImage(url: url, persistAs: key)
    XCTAssertTrue(late === image, "a caller after `finish` hits the published image")
    XCTAssertEqual(requests.value, 1, "without another download")

    // A full-res fetch (no `persistAs`) for the same URL in flight alongside a persisting one:
    // the persisting caller runs its own task, so its image is still published.
    let otherKey = "https://images.example/full-res-\(UUID().uuidString).png"
    let otherURL = try XCTUnwrap(URL(string: otherKey))
    async let fullRes = CachedImage.fetchImage(url: otherURL)
    async let persisted = CachedImage.fetchImage(url: otherURL, persistAs: otherKey)
    let (fullResImage, persistedImage) = await (fullRes, persisted)
    XCTAssertNotNil(fullResImage)
    XCTAssertNotNil(persistedImage)
    XCTAssertNotNil(
      ImageCache.memoryCache.object(forKey: otherKey as NSString),
      "a full-res fetch must not swallow the persisting caller's publish")
    XCTAssertEqual(requests.value, 3)
  }

  // MARK: - Per-node segment gating

  /// The renderer skips the semantics segment when this reports no treatment, so every field the
  /// modifier's body reads must make it false.
  func testAccessibilityModifierIsNoOpOnlyWithoutAnyTreatment() {
    func make(
      label: String? = nil, stateText: String = "", traits: AccessibilityTraits = [],
      isHidden: Bool = false, isContainer: Bool = false, announcesOnAppear: Bool = false,
      isInert: Bool = false, testId: String = ""
    ) -> NodeAccessibilityModifier {
      NodeAccessibilityModifier(
        label: label, stateText: stateText, traits: traits, isHidden: isHidden,
        isContainer: isContainer, announcesOnAppear: announcesOnAppear, isInert: isInert,
        testId: testId)
    }
    XCTAssertTrue(make().isNoOp)
    XCTAssertTrue(make(label: "").isNoOp, "an empty label is never applied")
    XCTAssertFalse(make(label: "Close").isNoOp)
    XCTAssertFalse(make(stateText: "Expanded").isNoOp)
    XCTAssertFalse(make(traits: .isHeader).isNoOp)
    XCTAssertFalse(make(isHidden: true).isNoOp)
    XCTAssertFalse(make(isContainer: true).isNoOp)
    XCTAssertFalse(make(announcesOnAppear: true).isNoOp)
    XCTAssertFalse(make(isInert: true).isNoOp)
    XCTAssertFalse(make(testId: "submit").isNoOp)
  }
}
