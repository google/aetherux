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
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

/// Regression coverage for the route / RPC / plugin trust boundaries.
class SecurityHardeningTests: XCTestCase {
  private var savedBaseURL: URL!
  private var savedDevMode = false

  /// Every RPC same-origin decision is relative to `RuntimeEnv.shared.baseURL`, so the
  /// suite pins it and restores whatever the process had afterwards.
  override func setUp() {
    super.setUp()
    savedBaseURL = RuntimeEnv.shared.baseURL
    savedDevMode = RuntimeEnv.shared.isDevMode
    RuntimeEnv.shared.baseURL = URL(string: "https://app.example.com")!
  }

  override func tearDown() {
    RuntimeEnv.shared.baseURL = savedBaseURL
    RuntimeEnv.shared.isDevMode = savedDevMode
    super.tearDown()
  }

  // MARK: - #10 scheme allowlist fails closed

  func testSchemeAllowlistFailsClosedOnMalformedSchemes() {
    let untrusted = RouteTrust.untrusted(route: "/x", allowedRpc: [])
    let trusted = RouteTrust.hostOwned
    for denied in [
      "java\tscript:alert(1)", "java\nscript:alert(1)", "java\rscript:alert(1)",
      "java script:alert(1)", "JAVASCRIPT:alert(1)", "1http://x", "\u{FF4A}avascript:alert(1)",
      "java\u{0}script:alert(1)", "data:text/html,x", "//evil.example/x",
    ] {
      XCTAssertFalse(untrusted.allowsScheme(of: denied), denied)
      XCTAssertFalse(trusted.allowsScheme(of: denied), denied)
    }
    XCTAssertTrue(untrusted.allowsScheme(of: "https://x"))
    XCTAssertTrue(untrusted.allowsScheme(of: "HTTPS://x"))
    XCTAssertTrue(untrusted.allowsScheme(of: "\t https://x \n"))
    XCTAssertTrue(untrusted.allowsScheme(of: "/relative"))
    XCTAssertTrue(untrusted.allowsScheme(of: "foo/bar"))
    XCTAssertTrue(untrusted.allowsScheme(of: "#x"))
    XCTAssertTrue(untrusted.allowsScheme(of: "?q=1"))
    XCTAssertTrue(untrusted.allowsScheme(of: "/a:b"))
    XCTAssertTrue(untrusted.allowsScheme(of: "foo/bar:baz"))

    XCTAssertEqual(RouteTrust.classifyScheme(of: "java\tscript:x"), .malformed)
    XCTAssertEqual(RouteTrust.classifyScheme(of: "//evil.example/x"), .malformed)
    XCTAssertEqual(RouteTrust.classifyScheme(of: "/x:y"), .relative)
    XCTAssertEqual(RouteTrust.classifyScheme(of: "MailTo:x"), .scheme("mailto"))
    XCTAssertNil(RouteTrust.scheme(of: "java\tscript:x"))
    XCTAssertNil(RouteTrust.scheme(of: "/bundle.js"))
    XCTAssertEqual(RouteTrust.scheme(of: "HTTPS://x"), "https")
  }

  // MARK: - #11 canonicalisation

  func testDestinationDenylistSeesThroughEncodingAndTraversal() {
    for denied in [
      "/%61dmin", "/%2561dmin", "admin/x", "/x/../admin", "/x/%2E%2E/admin", "//admin",
      "/./admin", "/Admin", "/x/..%2Fadmin", "/x\\..\\admin", "https://any.host/admin",
      "/ad\tmin", "/settings%3Ffoo", "mailto:admin@example.com",
    ] {
      XCTAssertFalse(isDestinationAllowed(target: denied, isTrusted: false), denied)
    }
    for allowed in [
      "/dashboard", "dashboard", "/guest/admin", "/x/../dashboard", "/adm/../dashboard",
    ] {
      XCTAssertTrue(isDestinationAllowed(target: allowed, isTrusted: false), allowed)
    }
    XCTAssertTrue(isDestinationAllowed(target: "/%61dmin", isTrusted: true))

    XCTAssertEqual(normalizeRoutePath("admin/x"), "/admin/x")
    XCTAssertEqual(normalizeRoutePath("/%61dmin/../settings"), "/settings")
    XCTAssertEqual(normalizeRoutePath("/a/./b/../c//d"), "/a/c/d")
    XCTAssertEqual(
      normalizeRoutePath("HTTPS://Example.COM:8443/a/%2E%2E/b"), "https://example.com:8443/b")
    XCTAssertEqual(normalizeRoutePath(""), "")
    XCTAssertEqual(normalizeRoutePath("?q=1"), "/")

    let malformed = NormalizedRoute(parsing: "/ad\tmin")
    XCTAssertTrue(malformed.isMalformed)
    XCTAssertEqual(malformed.path, "/admin")
    XCTAssertEqual(NormalizedRoute.percentDecodedLossy("%41%zz%"), "A%zz%")
    XCTAssertEqual(NormalizedRoute.percentDecodedLossy("%FF"), "\u{FFFD}")
  }

  func testRpcAllowlistIsOriginAware() {
    let apiGlob = ["*/api/*"]
    let apiPath = ["/api/*"]
    // Path patterns match same-origin endpoints only.
    XCTAssertTrue(isRpcAllowed(endpoint: "/api/x", allowedRpc: apiGlob))
    XCTAssertTrue(isRpcAllowed(endpoint: "api/x", allowedRpc: apiPath))
    XCTAssertTrue(isRpcAllowed(endpoint: "https://app.example.com/api/x", allowedRpc: apiGlob))
    XCTAssertTrue(isRpcAllowed(endpoint: "https://APP.example.com:443/api/x", allowedRpc: apiPath))
    XCTAssertTrue(isRpcAllowed(endpoint: "/anything/at/all", allowedRpc: ["*"]))
    XCTAssertFalse(isRpcAllowed(endpoint: "https://evil.example/api/x", allowedRpc: apiGlob))
    XCTAssertFalse(isRpcAllowed(endpoint: "https://evil.example/api/x", allowedRpc: ["*"]))
    XCTAssertFalse(isRpcAllowed(endpoint: "http://app.example.com/api/x", allowedRpc: apiPath))
    XCTAssertFalse(
      isRpcAllowed(endpoint: "https://app.example.com:8443/api/x", allowedRpc: apiPath))
    XCTAssertFalse(
      isRpcAllowed(endpoint: "https://app.example.com@evil.example/api/x", allowedRpc: apiPath))

    // Endpoints are canonicalised before matching; malformed ones never match.
    XCTAssertTrue(isRpcAllowed(endpoint: "/api/../api/users", allowedRpc: apiPath))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/../admin/users", allowedRpc: apiPath))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/%2E%2E/admin", allowedRpc: apiPath))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/x\ty", allowedRpc: apiPath))
    XCTAssertFalse(isRpcAllowed(endpoint: "javascript:/api/x", allowedRpc: ["*"]))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/x", allowedRpc: []))

    // Origin patterns name the origin explicitly.
    let v1 = ["https://api.example.com/v1/*"]
    XCTAssertTrue(isRpcAllowed(endpoint: "https://api.example.com/v1/users", allowedRpc: v1))
    XCTAssertFalse(isRpcAllowed(endpoint: "https://api.example.com/v2/users", allowedRpc: v1))
    XCTAssertFalse(isRpcAllowed(endpoint: "https://evil.example/v1/users", allowedRpc: v1))
    XCTAssertFalse(isRpcAllowed(endpoint: "http://api.example.com/v1/users", allowedRpc: v1))
    XCTAssertFalse(isRpcAllowed(endpoint: "/v1/users", allowedRpc: v1))
    let subdomains = ["https://*.example.com"]
    XCTAssertTrue(
      isRpcAllowed(endpoint: "https://cdn.example.com/anything", allowedRpc: subdomains))
    XCTAssertFalse(isRpcAllowed(endpoint: "https://example.com/anything", allowedRpc: subdomains))
    let cdnPort = ["*://cdn.example.com:8080/*"]
    XCTAssertTrue(isRpcAllowed(endpoint: "http://cdn.example.com:8080/a", allowedRpc: cdnPort))
    XCTAssertFalse(isRpcAllowed(endpoint: "http://cdn.example.com/a", allowedRpc: cdnPort))

    // Exact patterns still match exactly.
    let exact = ["/resources/delta_append.json"]
    XCTAssertTrue(isRpcAllowed(endpoint: "/resources/delta_append.json", allowedRpc: exact))
    XCTAssertTrue(isRpcAllowed(endpoint: "/resources/delta_append.json?x=1#y", allowedRpc: exact))
    XCTAssertFalse(isRpcAllowed(endpoint: "/resources/delta_append.json.bak", allowedRpc: exact))

    // The URL overload agrees with the string one.
    let allowedURL = URL(string: "https://api.example.com/v1/users")!
    let deniedURL = URL(string: "https://evil.example/v1/users")!
    XCTAssertTrue(isRpcAllowed(url: allowedURL, allowedRpc: v1))
    XCTAssertFalse(isRpcAllowed(url: deniedURL, allowedRpc: v1))
  }

  func testGlobRegexCacheReusesCompiledPatterns() {
    let first = GlobRegexCache.shared.regex(forGlob: "/api/*/items")
    let second = GlobRegexCache.shared.regex(forGlob: "/api/*/items")
    XCTAssertNotNil(first)
    XCTAssertTrue(first === second)
    XCTAssertTrue(isRpcAllowed(endpoint: "/api/1/items", allowedRpc: ["/api/*/items"]))
    XCTAssertTrue(isRpcAllowed(endpoint: "/api/1/items", allowedRpc: ["/api/*/items"]))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/1/other", allowedRpc: ["/api/*/items"]))
    XCTAssertFalse(isRpcAllowed(endpoint: "/api/1/other", allowedRpc: ["/api/*/items"]))
  }

  // MARK: - #11(d) fetch redirects

  func testFetchPolicyDeniesForeignHostsAndDowngrades() {
    let savedDevMode = RuntimeEnv.shared.isDevMode
    let savedAppPolicy = RuntimeEnv.shared.appPolicy
    defer {
      RuntimeEnv.shared.isDevMode = savedDevMode
      RuntimeEnv.shared.appPolicy = savedAppPolicy
    }
    RuntimeEnv.shared.isDevMode = false
    RuntimeEnv.shared.appPolicy = ClientAppPolicy(
      devHost: false, externalAllow: [], perOriginTrust: false)
    let untrusted = ScriptFetchPolicy(
      trust: .untrusted(route: "/x", allowedRpc: ["https://api.example.com/v1/*"]),
      initialScheme: "https")
    XCTAssertNil(untrusted.denialReason(for: URL(string: "https://api.example.com/v1/items")!))
    XCTAssertNotNil(untrusted.denialReason(for: URL(string: "https://evil.example/v1/items")!))
    XCTAssertNotNil(untrusted.denialReason(for: URL(string: "http://api.example.com/v1/items")!))
    XCTAssertNotNil(untrusted.denialReason(for: URL(string: "ftp://api.example.com/v1/items")!))

    let trusted = ScriptFetchPolicy(trust: .hostOwned, initialScheme: "https")
    XCTAssertNil(trusted.denialReason(for: URL(string: "https://anywhere.example/x")!))
    XCTAssertNotNil(trusted.denialReason(for: URL(string: "http://anywhere.example/x")!))

    RuntimeEnv.shared.isDevMode = true
    XCTAssertNotNil(
      trusted.denialReason(for: URL(string: "http://anywhere.example/x")!),
      "an https request may not be redirected to http even in dev mode")
    let devHttp = ScriptFetchPolicy(trust: .hostOwned, initialScheme: "http")
    XCTAssertNil(devHttp.denialReason(for: URL(string: "http://localhost:8080/x")!))

    // `allowLoopbackHttp` only permits strict loopback hosts on trusted, non-guest, non-session routes.
    RuntimeEnv.shared.isDevMode = false
    let loopTrusted = ScriptFetchPolicy(
      trust: RouteTrust(isTrusted: true, allowLoopbackHttp: true), initialScheme: "http")
    XCTAssertNil(loopTrusted.denialReason(for: URL(string: "http://127.0.0.1:4311/health")!))
    XCTAssertNil(loopTrusted.denialReason(for: URL(string: "http://localhost:4311/health")!))
    XCTAssertNil(loopTrusted.denialReason(for: URL(string: "http://[::1]:4311/health")!))
    XCTAssertNotNil(loopTrusted.denialReason(for: URL(string: "http://192.168.1.1/x")!))
    XCTAssertNotNil(loopTrusted.denialReason(for: URL(string: "http://169.254.169.254/latest")!))
    XCTAssertNotNil(loopTrusted.denialReason(for: URL(string: "http://localhost.evil.com/x")!))

    let loopDefaultOff = ScriptFetchPolicy(trust: .hostOwned, initialScheme: "http")
    XCTAssertNotNil(loopDefaultOff.denialReason(for: URL(string: "http://127.0.0.1:4311/health")!))

    let loopUntrusted = ScriptFetchPolicy(
      trust: RouteTrust(
        isTrusted: false, allowedRpc: ["http://127.0.0.1:4311/*"], allowLoopbackHttp: true),
      initialScheme: "http")
    XCTAssertNotNil(loopUntrusted.denialReason(for: URL(string: "http://127.0.0.1:4311/health")!))

    let loopSession = ScriptFetchPolicy(
      trust: RouteTrust(
        isTrusted: true, sessionOrigin: "https://foreign.example", allowLoopbackHttp: true),
      initialScheme: "http")
    XCTAssertNotNil(loopSession.denialReason(for: URL(string: "http://127.0.0.1:4311/health")!))

    let loopDowngrade = ScriptFetchPolicy(
      trust: RouteTrust(isTrusted: true, allowLoopbackHttp: true), initialScheme: "https")
    XCTAssertNotNil(loopDowngrade.denialReason(for: URL(string: "http://127.0.0.1:4311/health")!))

    let loopMcpGuest = ScriptFetchPolicy(
      trust: RouteTrust(isTrusted: true, allowLoopbackHttp: true),
      initialScheme: "http",
      isMcpGuest: true)
    XCTAssertNotNil(loopMcpGuest.denialReason(for: URL(string: "http://127.0.0.1:4311/health")!))
    XCTAssertFalse(isStrictLoopbackHost("[127.0.0.1]"))
    XCTAssertFalse(isStrictLoopbackHost("[::1"))
    XCTAssertTrue(isStrictLoopbackHost("[::1]"))
  }

  func testRedirectGuardStopsDeniedHops() {
    let session = scriptFetchSession
    let origin = URL(string: "https://api.example.com/v1/items")!
    // Never resumed: the guard is driven directly, exactly as URLSession would drive it.
    let task = session.dataTask(with: origin)
    let redirectGuard = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(
        trust: .untrusted(route: "/x", allowedRpc: ["https://api.example.com/v1/*"]),
        initialScheme: "https"))
    let response = HTTPURLResponse(
      url: origin, statusCode: 302, httpVersion: nil, headerFields: nil)!

    var decisions: [URLRequest?] = []
    func redirect(via redirectGuard: ScriptFetchRedirectGuard, to target: String) {
      redirectGuard.urlSession(
        session, task: task, willPerformHTTPRedirection: response,
        newRequest: URLRequest(url: URL(string: target)!)
      ) { decisions.append($0) }
    }
    redirect(via: redirectGuard, to: "https://api.example.com/v1/next")
    redirect(via: redirectGuard, to: "https://evil.example/v1/next")
    redirect(via: redirectGuard, to: "http://api.example.com/v1/next")
    redirect(via: ScriptFetchRedirectGuard(policy: nil), to: "https://api.example.com/v1/next")

    XCTAssertEqual(decisions.count, 4)
    XCTAssertNotNil(decisions[0], "same-origin allowlisted hop is followed")
    XCTAssertNil(decisions[1], "hop to a host outside the allowlist is stopped")
    XCTAssertNil(decisions[2], "https to http downgrade is stopped")
    XCTAssertNil(decisions[3], "the policy-less session fallback follows nothing")
    XCTAssertNotNil(
      session.delegate as? ScriptFetchRedirectGuard, "the fetch session carries the fallback guard")
    XCTAssertNil(session.configuration.urlCache, "scriptFetchSession must not cache responses")
  }

  func testRedirectGuardStripsCrossOriginHeadersAndBlocksHttpHttpsHttp() {
    let savedDevMode = RuntimeEnv.shared.isDevMode
    let savedAppPolicy = RuntimeEnv.shared.appPolicy
    defer {
      RuntimeEnv.shared.isDevMode = savedDevMode
      RuntimeEnv.shared.appPolicy = savedAppPolicy
    }
    RuntimeEnv.shared.isDevMode = false
    RuntimeEnv.shared.appPolicy = ClientAppPolicy(
      devHost: false, externalAllow: [], perOriginTrust: false)

    let session = scriptFetchSession
    let start = URL(string: "http://127.0.0.1:4311/start")!
    let mid = URL(string: "https://api.example.com/mid")!
    let end = URL(string: "http://127.0.0.1:4311/back")!
    let task = session.dataTask(with: start)
    let guardObj = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(
        trust: RouteTrust(isTrusted: true, allowLoopbackHttp: true), initialScheme: "http"))

    var hop1Req = URLRequest(url: mid)
    hop1Req.httpMethod = "GET"
    hop1Req.setValue("Bearer secret", forHTTPHeaderField: "Authorization")
    hop1Req.setValue("k1", forHTTPHeaderField: "X-Api-Key")
    hop1Req.setValue("k2", forHTTPHeaderField: "X-Goog-Api-Key")
    hop1Req.setValue("application/json", forHTTPHeaderField: "Content-Type")
    hop1Req.setValue("text/plain", forHTTPHeaderField: "Accept")
    let resp1 = HTTPURLResponse(url: start, statusCode: 302, httpVersion: nil, headerFields: nil)!
    var out1: URLRequest?
    guardObj.urlSession(
      session, task: task, willPerformHTTPRedirection: resp1, newRequest: hop1Req
    ) { out1 = $0 }
    XCTAssertNotNil(out1)
    XCTAssertNil(out1?.value(forHTTPHeaderField: "Authorization"))
    XCTAssertNil(out1?.value(forHTTPHeaderField: "X-Api-Key"))
    XCTAssertNil(out1?.value(forHTTPHeaderField: "X-Goog-Api-Key"))
    XCTAssertNil(out1?.value(forHTTPHeaderField: "Content-Type"))
    XCTAssertEqual(out1?.value(forHTTPHeaderField: "Accept"), "text/plain")

    let resp2 = HTTPURLResponse(url: mid, statusCode: 302, httpVersion: nil, headerFields: nil)!
    var out2: URLRequest?
    guardObj.urlSession(
      session, task: task, willPerformHTTPRedirection: resp2, newRequest: URLRequest(url: end)
    ) { out2 = $0 }
    XCTAssertNil(out2, "http -> https -> http redirect downgrade must be blocked")
  }

  func testScriptFetchTaskDelegateAndActiveFetchRegistry() {
    final class OutcomeBox: @unchecked Sendable {
      private let lock = NSLock()
      private var _outcome: ScriptFetchTaskDelegate.Outcome?
      private var _error: String?
      var outcome: ScriptFetchTaskDelegate.Outcome? {
        get { lock.lock(); defer { lock.unlock() }; return _outcome }
        set { lock.lock(); defer { lock.unlock() }; _outcome = newValue }
      }
      var error: String? {
        get { lock.lock(); defer { lock.unlock() }; return _error }
        set { lock.lock(); defer { lock.unlock() }; _error = newValue }
      }
    }

    let session = scriptFetchSession
    let url = URL(string: "https://api.example.com/item")!
    let policy = ScriptFetchPolicy(trust: .hostOwned, initialScheme: "https")
    let cancelledErr = NSError(domain: NSURLErrorDomain, code: NSURLErrorCancelled)

    // 1. Success: lowercases headers and strips Set-Cookie / Set-Cookie2.
    let okBox = OutcomeBox()
    let okTask = session.dataTask(with: url)
    let okDelegate = ScriptFetchTaskDelegate(policy: policy, maxBytes: 64) { _, res, _ in
      if case .success(let outcome) = res { okBox.outcome = outcome }
    }
    let okResp = HTTPURLResponse(
      url: url,
      statusCode: 201,
      httpVersion: nil,
      headerFields: [
        "Content-Type": "text/plain",
        "Set-Cookie": "sid=secret",
        "Set-Cookie2": "sid2=secret",
      ])!
    var disp: URLSession.ResponseDisposition = .cancel
    okDelegate.urlSession(session, dataTask: okTask, didReceive: okResp) { disp = $0 }
    XCTAssertEqual(disp, .allow)
    okDelegate.urlSession(session, dataTask: okTask, didReceive: Data("hello".utf8))
    okDelegate.urlSession(session, task: okTask, didCompleteWithError: nil)
    if let outcome = okBox.outcome {
      XCTAssertEqual(outcome.status, 201)
      XCTAssertEqual(outcome.body, "hello")
      XCTAssertEqual(outcome.headers["content-type"], "text/plain")
      XCTAssertNil(outcome.headers["set-cookie"])
      XCTAssertNil(outcome.headers["set-cookie2"])
    } else {
      XCTFail("expected success outcome")
    }

    // 2. expectedContentLength > maxBytes cancels and wins over NSURLErrorCancelled.
    let clBox = OutcomeBox()
    let clTask = session.dataTask(with: url)
    let clDelegate = ScriptFetchTaskDelegate(policy: policy, maxBytes: 16) { _, res, _ in
      if case .failure(let err) = res { clBox.error = err.localizedDescription }
    }
    let clResp = HTTPURLResponse(
      url: url, statusCode: 200, httpVersion: nil, headerFields: ["Content-Length": "100"])!
    var clDisp: URLSession.ResponseDisposition = .allow
    clDelegate.urlSession(session, dataTask: clTask, didReceive: clResp) { clDisp = $0 }
    XCTAssertEqual(clDisp, .cancel)
    clDelegate.urlSession(session, task: clTask, didCompleteWithError: cancelledErr)
    XCTAssertTrue(clBox.error?.contains("maxBytes") == true)

    // 3. Streamed chunks > maxBytes wins over NSURLErrorCancelled.
    let stBox = OutcomeBox()
    let stTask = session.dataTask(with: url)
    let stDelegate = ScriptFetchTaskDelegate(policy: policy, maxBytes: 8) { _, res, _ in
      if case .failure(let err) = res { stBox.error = err.localizedDescription }
    }
    stDelegate.urlSession(
      session, dataTask: stTask,
      didReceive: HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)!
    ) { _ in }
    stDelegate.urlSession(session, dataTask: stTask, didReceive: Data(repeating: 65, count: 5))
    stDelegate.urlSession(session, dataTask: stTask, didReceive: Data(repeating: 66, count: 5))
    stDelegate.urlSession(session, task: stTask, didCompleteWithError: cancelledErr)
    XCTAssertTrue(stBox.error?.contains("maxBytes") == true)

    // 4. Oversized header count and oversized header bytes cancel and win over NSURLErrorCancelled.
    let hcBox = OutcomeBox()
    let hcTask = session.dataTask(with: url)
    let hcDelegate = ScriptFetchTaskDelegate(policy: policy, maxBytes: 64) { _, res, _ in
      if case .failure(let err) = res { hcBox.error = err.localizedDescription }
    }
    var many: [String: String] = [:]
    for i in 0...128 { many["X-H-\(i)"] = "1" }
    var hcDisp: URLSession.ResponseDisposition = .allow
    hcDelegate.urlSession(
      session, dataTask: hcTask,
      didReceive: HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: many)!
    ) { hcDisp = $0 }
    XCTAssertEqual(hcDisp, .cancel)
    hcDelegate.urlSession(session, task: hcTask, didCompleteWithError: cancelledErr)
    XCTAssertTrue(hcBox.error?.contains("Response headers exceed") == true)

    let hbBox = OutcomeBox()
    let hbTask = session.dataTask(with: url)
    let hbDelegate = ScriptFetchTaskDelegate(policy: policy, maxBytes: 64) { _, res, _ in
      if case .failure(let err) = res { hbBox.error = err.localizedDescription }
    }
    let hugeHdr = String(repeating: "a", count: 32 * 1024)
    var hbDisp: URLSession.ResponseDisposition = .allow
    hbDelegate.urlSession(
      session, dataTask: hbTask,
      didReceive: HTTPURLResponse(
        url: url, statusCode: 200, httpVersion: nil, headerFields: ["X-Big": hugeHdr])!
    ) { hbDisp = $0 }
    XCTAssertEqual(hbDisp, .cancel)
    hbDelegate.urlSession(session, task: hbTask, didCompleteWithError: cancelledErr)
    XCTAssertTrue(hbBox.error?.contains("Response headers exceed") == true)

    // 5. timedOut wins over NSURLErrorCancelled.
    let toBox = OutcomeBox()
    let toTask = session.dataTask(with: url)
    let toDelegate = ScriptFetchTaskDelegate(policy: policy, maxBytes: 64) { _, res, _ in
      if case .failure(let err) = res { toBox.error = err.localizedDescription }
    }
    toDelegate.startTimeout(milliseconds: 30_000, task: toTask)
    XCTAssertTrue(toDelegate.markTimedOut())
    toDelegate.urlSession(session, task: toTask, didCompleteWithError: cancelledErr)
    XCTAssertTrue(toBox.error?.hasPrefix("TimeoutError:") == true)

    // 6. ActiveFetchRegistry.cancel and RouteTrustRegistry.unregister cancel tracked tasks.
    let store = StateStore()
    let t1 = session.dataTask(with: url)
    ActiveFetchRegistry.shared.register(store: store, requestID: "req_1", task: t1)
    XCTAssertEqual(ActiveFetchRegistry.shared.activeCount(for: store), 1)
    XCTAssertTrue(ActiveFetchRegistry.shared.cancel(store: store, requestID: "req_1"))
    XCTAssertEqual(ActiveFetchRegistry.shared.activeCount(for: store), 0)

    let t2 = session.dataTask(with: url)
    ActiveFetchRegistry.shared.register(store: store, requestID: "req_2", task: t2)
    RouteTrustRegistry.shared.unregister(store)
    XCTAssertEqual(ActiveFetchRegistry.shared.activeCount(for: store), 0)
  }

  // MARK: - #8 trap-free numeric conversions

  func testClampedMillisecondsNeverTraps() {
    XCTAssertEqual(clampedMilliseconds(.infinity), 0)
    XCTAssertEqual(clampedMilliseconds(-.infinity), 0)
    XCTAssertEqual(clampedMilliseconds(.nan), 0)
    XCTAssertEqual(clampedMilliseconds(1e300), SecurityConstants.maxTimerMs)
    XCTAssertEqual(clampedMilliseconds(-1e300), 0)
    XCTAssertEqual(clampedMilliseconds(-5), 0)
    XCTAssertEqual(clampedMilliseconds(250.7), 250)
    XCTAssertEqual(clampedMilliseconds(10, min: 50), 50)
    XCTAssertEqual(clampedMilliseconds(.nan, min: 50), 50)
    XCTAssertEqual(clampedMilliseconds(5000, min: 0, max: 1000), 1000)
    XCTAssertEqual(
      Int32(clamping: clampedMilliseconds(1e300)), Int32(SecurityConstants.maxTimerMs))
  }

  func testScriptTimerSurvivesHugeDelaysAndMintsIdsWithoutCallbacks() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)
    let scheduler = ActionScheduler()
    defer { scheduler.cancelAll() }
    let untrusted = RouteTrust.untrusted(route: "/x", allowedRpc: [])

    for delay in ["1e300", "-1e300", "1e18", "0"] {
      dispatchNativePluginCall(
        plugin: "timer", method: "setTimeout", callbackId: "cb_\(delay)",
        params: "{\"delayMs\": \(delay)}", engine: engine, trust: untrusted, stateStore: stateStore,
        scheduler: scheduler)
    }
    // A day-long timer is pending and clearable exactly once; unknown ids report `false`.
    XCTAssertTrue(scheduler.clearTimeout(id: "cb_1e300"))
    XCTAssertFalse(scheduler.clearTimeout(id: "cb_1e300"))
    XCTAssertTrue(scheduler.clearTimeout(id: "cb_1e18"))
    XCTAssertFalse(scheduler.clearTimeout(id: "never_set"))

    // Calls without a callback id get distinct timer ids instead of sharing "".
    for _ in 0..<2 {
      dispatchNativePluginCall(
        plugin: "timer", method: "setTimeout", callbackId: "", params: "{\"delayMs\": 60000}",
        engine: engine, trust: untrusted, stateStore: stateStore, scheduler: scheduler)
    }
    XCTAssertFalse(scheduler.clearTimeout(id: ""))
    XCTAssertTrue(scheduler.clearTimeout(id: "_aether_timer_1"))
    XCTAssertTrue(scheduler.clearTimeout(id: "_aether_timer_2"))

    // Haptic durations and intensities take the same clamped path: an out-of-range value must
    // reach `Int32`/`Float` without trapping.
    dispatchNativePluginCall(
      plugin: "haptic", method: "trigger", callbackId: "cb_haptic",
      params: "{\"type\":\"light\",\"durationMs\": 3000000000, \"intensity\": 1e300}",
      engine: engine, trust: .hostOwned, stateStore: stateStore, scheduler: scheduler)
  }

  func testClearedTimerDoesNotFire() async {
    let scheduler = ActionScheduler()
    let fired = expectation(description: "cleared timer fired")
    fired.isInverted = true
    scheduler.setTimeout(id: "t", delayMs: 30) { fired.fulfill() }
    XCTAssertTrue(scheduler.clearTimeout(id: "t"))
    await fulfillment(of: [fired], timeout: 0.3)
  }

  // MARK: - #14 capability gates and per-store sandbox purge

  /// Never seeds or reads `UIPasteboard.general`: the pasteboard daemon is absent in the headless
  /// simulator Bazel uses and the call hangs (see `testProtoClipboardWritesAndReads`). The gate is
  /// asserted through its table, and the dispatch calls below return at that gate before any
  /// parameter is read, so they are safe to make here.
  func testClipboardWriteAndShareNeedAUserGestureOnUntrustedRoutes() {
    XCTAssertEqual(
      untrustedRouteDenial(plugin: "clipboard", method: "writeText"),
      "SecurityError: Clipboard write on an untrusted route needs a user gesture")
    XCTAssertEqual(
      untrustedRouteDenial(plugin: "clipboard", method: "readText"),
      "SecurityError: Clipboard read is blocked on untrusted routes")
    XCTAssertEqual(
      untrustedRouteDenial(plugin: "share", method: "send"),
      "SecurityError: Share on an untrusted route needs a user gesture")
    // Right after a gesture, writing and sharing are allowed; reading never is.
    XCTAssertNil(
      untrustedRouteDenial(plugin: "clipboard", method: "writeText", hasUserActivation: true))
    XCTAssertNil(untrustedRouteDenial(plugin: "share", method: "send", hasUserActivation: true))
    XCTAssertEqual(
      untrustedRouteDenial(plugin: "clipboard", method: "readText", hasUserActivation: true),
      "SecurityError: Clipboard read is blocked on untrusted routes")
    // The untrusted clipboard cap: exactly the cap is allowed, one character more is refused
    // whole with the CLIPBOARD command's message (STATE_SEMANTICS.md §6).
    XCTAssertNil(
      untrustedRouteDenial(
        plugin: "clipboard", method: "writeText", hasUserActivation: true, textLength: 10_000))
    XCTAssertEqual(
      untrustedRouteDenial(
        plugin: "clipboard", method: "writeText", hasUserActivation: true, textLength: 10_001),
      "clipboard.writeText on an untrusted route is limited to 10000 characters")
    var overCap = ClientClipboardParams()
    overCap.action = .write
    overCap.text = String(repeating: "a", count: 10_001)
    XCTAssertEqual(
      untrustedRouteDenial(.clipboard(overCap), hasUserActivation: true),
      "clipboard.writeText on an untrusted route is limited to 10000 characters")
    for (plugin, method) in [("haptic", "trigger"), ("timer", "setTimeout"), ("dialog", "show")] {
      XCTAssertNil(untrustedRouteDenial(plugin: plugin, method: method), "\(plugin).\(method)")
    }

    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)
    let untrusted = RouteTrust.untrusted(route: "/x", allowedRpc: [])
    dispatchNativePluginCall(
      plugin: "clipboard", method: "writeText", callbackId: "cb_write",
      params: "{\"text\":\"exfiltrated\"}", engine: engine, trust: untrusted,
      stateStore: stateStore)
    dispatchNativePluginCall(
      plugin: "share", method: "send", callbackId: "cb_share", params: "{\"text\":\"x\"}",
      engine: engine, trust: untrusted, stateStore: stateStore)
  }

  /// A gesture lasts `UserActivation.windowSeconds`, per store; consuming it ends it.
  func testUserActivationIsTransientPerStoreAndConsumable() {
    var now: TimeInterval = 100
    let activation = UserActivation(clock: { now })
    let store = StateStore()
    let other = StateStore()
    XCTAssertFalse(activation.isActive(for: store))
    activation.notifyGesture(for: store)
    XCTAssertTrue(activation.isActive(for: store))
    XCTAssertFalse(activation.isActive(for: other), "activation is per canvas")
    now += UserActivation.windowSeconds + 0.1
    XCTAssertFalse(activation.isActive(for: store), "it expires")
    activation.notifyGesture(for: store)
    XCTAssertTrue(activation.consume(for: store))
    XCTAssertFalse(activation.consume(for: store), "one gesture, one share")
    XCTAssertFalse(activation.isActive(for: store))
  }

  func testSandboxPurgeIsScopedToTheStoreThatRecordedTheKey() {
    let storeA = StateStore()
    let storeB = StateStore()
    storeA.setState(key: "sandbox.storage.token", value: "a")
    storeB.setState(key: "sandbox.storage.token", value: "b")
    recordSandboxKey(key: "sandbox.storage.token", stateStore: storeA)
    recordSandboxKey(key: "sandbox.storage.token", stateStore: storeB)

    purgeSandboxState(stateStore: storeA)
    XCTAssertEqual(storeA.getState(key: "sandbox.storage.token"), "")
    XCTAssertEqual(storeB.getState(key: "sandbox.storage.token"), "b")
    XCTAssertTrue(SandboxKeyRegistry.shared.keys(for: storeA).isEmpty)
    XCTAssertEqual(SandboxKeyRegistry.shared.keys(for: storeB), ["sandbox.storage.token"])

    purgeSandboxState(stateStore: storeB)
    XCTAssertEqual(storeB.getState(key: "sandbox.storage.token"), "")
    XCTAssertTrue(SandboxKeyRegistry.shared.keys(for: storeB).isEmpty)
  }

  func testStorelessSandboxRecordIsClearedByEveryStoreOnce() {
    let storeA = StateStore()
    let storeB = StateStore()
    storeA.setState(key: "sandbox.session.x", value: "a")
    storeB.setState(key: "sandbox.session.x", value: "b")
    recordSandboxKey(key: "sandbox.session.x")

    purgeSandboxState(stateStore: storeA)
    XCTAssertEqual(storeA.getState(key: "sandbox.session.x"), "")
    XCTAssertEqual(storeB.getState(key: "sandbox.session.x"), "b")

    purgeSandboxState(stateStore: storeB)
    XCTAssertEqual(storeB.getState(key: "sandbox.session.x"), "")

    // The registration has been consumed for this store: a later value survives the next purge.
    storeB.setState(key: "sandbox.session.x", value: "b2")
    purgeSandboxState(stateStore: storeB)
    XCTAssertEqual(storeB.getState(key: "sandbox.session.x"), "b2")
  }

  // MARK: - #12 query composition

  func testResolveSurvivesMalformedQuery() {
    let environment = RuntimeEnv.shared
    let url = environment.resolve("/search?q=100%&x=a b&ok=%20done&u=\u{E9}")
    XCTAssertEqual(
      url?.absoluteString, "https://app.example.com/search?q=100%25&x=a%20b&ok=%20done&u=%C3%A9")
    XCTAssertEqual(
      environment.resolve("api/items?page=2")?.absoluteString,
      "https://app.example.com/api/items?page=2")
    XCTAssertEqual(environment.resolve("/plain")?.absoluteString, "https://app.example.com/plain")
    XCTAssertEqual(environment.resolve("/")?.absoluteString, "https://app.example.com")
    XCTAssertEqual(
      environment.resolve("https://other.example/x?y=1")?.absoluteString,
      "https://other.example/x?y=1")
    XCTAssertNil(environment.resolve("javascript:alert(1)"))
    XCTAssertNil(environment.resolve("java\tscript:alert(1)"))
    XCTAssertNil(environment.resolve("data:text/html,x"))
    XCTAssertEqual(RuntimeEnv.percentEncodedQuery("a=%zz%"), "a=%25zz%25")
  }

  // MARK: - Capability consent for apps a developer host opened in a session of their own

  /// The session origin survives a route change and takes part in equality, so no copy of a
  /// session's trust can pass for one of the host's own routes.
  func testSessionOriginStaysWithTheRoute() {
    let session = RouteTrust(
      isTrusted: true, currentRoute: "/a", sessionOrigin: "http://192.168.1.20:8080")
    XCTAssertEqual(session.withRoute("/b").sessionOrigin, "http://192.168.1.20:8080")
    XCTAssertNotEqual(session, RouteTrust(isTrusted: true, currentRoute: "/a"))
    XCTAssertNil(RouteTrust.hostOwned.sessionOrigin)
    XCTAssertNil(RouteTrust.untrusted(route: "/x", allowedRpc: []).sessionOrigin)
  }

  /// The host's own routes use the capability at once without asking anyone.
  @MainActor
  func testCapabilityConsentIsNotAskedForHostRoutes() {
    let saved = RuntimeEnv.shared.capabilityConsent
    defer { RuntimeEnv.shared.capabilityConsent = saved }
    RuntimeEnv.shared.capabilityConsent = { _, _, onResult in
      XCTFail("the host's own route asked for consent")
      onResult(false)
    }
    var granted = 0
    for capability in [
      Capability.camera, Capability.clipboardRead, Capability.location,
    ] {
      withCapabilityConsent(
        capability, trust: .hostOwned, denied: { XCTFail("refused \(capability)") }
      ) { granted += 1 }
    }
    XCTAssertEqual(granted, 3)
  }

  /// A session's app is refused every capability when the host installed nobody to ask.
  @MainActor
  func testCapabilityConsentRefusesSessionsWithoutAHandler() {
    let saved = RuntimeEnv.shared.capabilityConsent
    defer { RuntimeEnv.shared.capabilityConsent = saved }
    RuntimeEnv.shared.capabilityConsent = nil
    let session = RouteTrust(
      isTrusted: true, currentRoute: "/x", sessionOrigin: "http://192.168.1.20:8080")
    var denied = 0
    for capability in [
      Capability.camera, Capability.clipboardRead, Capability.location,
    ] {
      withCapabilityConsent(capability, trust: session, denied: { denied += 1 }) {
        XCTFail("granted \(capability) without a handler")
      }
    }
    XCTAssertEqual(denied, 3)
  }

  /// The handler decides for a session's app, is told the origin and capability, and only its
  /// first answer counts.
  @MainActor
  func testCapabilityConsentHandlerDecidesForSessions() async {
    let saved = RuntimeEnv.shared.capabilityConsent
    defer { RuntimeEnv.shared.capabilityConsent = saved }
    let asked = ConsentLog()
    RuntimeEnv.shared.capabilityConsent = { origin, capability, onResult in
      asked.append("\(origin) \(capability)")
      onResult(capability == Capability.camera)
      // A second answer is ignored.
      onResult(capability != Capability.camera)
    }
    let session = RouteTrust(
      isTrusted: true, currentRoute: "/x", sessionOrigin: "http://192.168.1.20:8080")
    let cameraGranted = expectation(description: "camera granted")
    withCapabilityConsent(
      Capability.camera, trust: session, denied: { XCTFail("camera refused") }
    ) { cameraGranted.fulfill() }
    let locationRefused = expectation(description: "location refused")
    withCapabilityConsent(
      Capability.location, trust: session, denied: { locationRefused.fulfill() }
    ) { XCTFail("location granted") }
    await fulfillment(of: [cameraGranted, locationRefused], timeout: 2)
    XCTAssertEqual(
      asked.entries,
      ["http://192.168.1.20:8080 camera", "http://192.168.1.20:8080 location"])
  }

  func testSecureStorageAndSecretHeadersRedirectGuard() throws {
    let prevBackend = SecureStorageRegistry.shared.backend
    let backend = InMemorySecureStorageBackend()
    SecureStorageRegistry.shared.backend = backend
    defer { SecureStorageRegistry.shared.backend = prevBackend }

    let store = StateStore()
    store.setRouteTrusted(trusted: true)
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    let trust = RouteTrust(isTrusted: true, currentRoute: "/settings")
    RouteTrustRegistry.shared.register(trust, for: store)
    defer { RouteTrustRegistry.shared.unregister(store) }

    func waitUntil(_ label: String, _ predicate: () -> Bool) {
      let deadline = Date().addingTimeInterval(5.0)
      while !predicate() && Date() < deadline {
        Thread.sleep(forTimeInterval: 0.005)
      }
      XCTAssertTrue(predicate(), "Timed out waiting for \(label)")
    }

    let secret = "sk-ios-secret-888"
    let setData = engine.evaluateScriptSandboxedInRowScope(
      script: """
        Aether.secureStorage.set('api', '\(secret)', { allowedHosts: ['api.example.com', 'api2.example.com'] })
          .then(function() { return Aether.secureStorage.has('api'); })
          .then(function(h) { Aether.write('h1', String(h)); });
        """,
      namespaceId: "sec-ios", isTrusted: true, allowedRpc: [], rowScope: Data())
    let setResp = try ClientScriptExecutionResponse(serializedBytes: setData)
    let ctx = PluginCallContext(engine: engine, trust: trust, stateStore: store, namespace: "sec-ios")
    for call in setResp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("secureStorage set+has") { store.getState(key: "h1") == "true" }

    // sessionOrigin isolation.
    let otherTrust = RouteTrust(
      isTrusted: true, currentRoute: "/settings", sessionOrigin: "https://other.dev")
    let otherCtx = PluginCallContext(
      engine: engine, trust: otherTrust, stateStore: store, namespace: "sec-ios")
    let isoData = engine.evaluateScriptSandboxedInRowScope(
      script: "Aether.secureStorage.has('api').then(function(h) { Aether.write('ho', String(h)); });",
      namespaceId: "sec-ios", isTrusted: true, allowedRpc: [], rowScope: Data())
    let isoResp = try ClientScriptExecutionResponse(serializedBytes: isoData)
    for call in isoResp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: otherCtx)
    }
    waitUntil("secureStorage isolation") { store.getState(key: "ho") == "false" }

    // Wrong host rejected with SecurityError without leaking secret.
    let badData = engine.evaluateScriptSandboxedInRowScope(
      script: """
        fetch('https://evil.example.com/v1', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'api', prefix: 'Bearer ' }]
        }).catch(function(e) { Aether.write('bad', e.name + ':' + e.message); });
        """,
      namespaceId: "sec-ios", isTrusted: true, allowedRpc: [], rowScope: Data())
    let badResp = try ClientScriptExecutionResponse(serializedBytes: badData)
    for call in badResp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("wrong host rejection") { store.getState(key: "bad") != nil }
    let badMsg = store.getState(key: "bad") ?? ""
    XCTAssertTrue(badMsg.hasPrefix("SecurityError:"), "unexpected: \(badMsg)")
    XCTAssertFalse(badMsg.contains(secret))

    // Drive ScriptFetchRedirectGuard directly (no URLProtocol wasRedirectedTo).
    let session = scriptFetchSession
    let origin = URL(string: "https://api.example.com/v1")!
    let task = session.dataTask(with: origin)
    let resp302 = HTTPURLResponse(
      url: origin, statusCode: 302, httpVersion: nil, headerFields: nil)!
    let guardObj = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(trust: trust, initialScheme: "https"),
      secretHeaderAllowedHosts: ["authorization": ["api.example.com", "api2.example.com"]],
      allowLoopbackForSecrets: false)

    var okReq = URLRequest(url: URL(string: "https://api2.example.com/v2")!)
    okReq.setValue("Bearer \(secret)", forHTTPHeaderField: "Authorization")
    var forwardedOk: URLRequest?
    guardObj.urlSession(
      session, task: task, willPerformHTTPRedirection: resp302, newRequest: okReq
    ) { forwardedOk = $0 }
    XCTAssertEqual(forwardedOk?.value(forHTTPHeaderField: "Authorization"), "Bearer \(secret)")

    var evilReq = URLRequest(url: URL(string: "https://evil.example.com/v2")!)
    evilReq.setValue("Bearer \(secret)", forHTTPHeaderField: "Authorization")
    var forwardedEvil: URLRequest?
    guardObj.urlSession(
      session, task: task, willPerformHTTPRedirection: resp302, newRequest: evilReq
    ) { forwardedEvil = $0 }
    XCTAssertNotNil(forwardedEvil)
    XCTAssertNil(forwardedEvil?.value(forHTTPHeaderField: "Authorization"))

    // Validation & normalization parity.
    XCTAssertEqual(SecureStorageRegistry.normalizeHost("[::1]"), "::1")
    XCTAssertEqual(SecureStorageRegistry.normalizeHost("API.Example.COM"), "api.example.com")
    XCTAssertNil(SecureStorageRegistry.normalizeHost("*.example.com"))
    XCTAssertNil(SecureStorageRegistry.normalizeHost("api.example.com:443"))
    XCTAssertTrue(SecureStorageRegistry.isForbiddenSecretHeader("cookie"))
    XCTAssertTrue(SecureStorageRegistry.isForbiddenSecretHeader("proxy-authorization"))
    XCTAssertFalse(SecureStorageRegistry.isForbiddenSecretHeader("authorization"))

    // Remove -> has(false).
    let rmData = engine.evaluateScriptSandboxedInRowScope(
      script: "Aether.secureStorage.remove('api').then(function() { return Aether.secureStorage.has('api'); }).then(function(h) { Aether.write('h2', String(h)); });",
      namespaceId: "sec-ios", isTrusted: true, allowedRpc: [], rowScope: Data())
    let rmResp = try ClientScriptExecutionResponse(serializedBytes: rmData)
    for call in rmResp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("secureStorage remove") { store.getState(key: "h2") == "false" }
  }

  func testSecureStorageHostHelpersMigrateAndRebind() throws {
    /// Widens the window between the check and the write of a migration, and can hold an entry that
    /// cannot be read.
    final class SlowBackend: SecureStorageBackend, @unchecked Sendable {
      let memory = InMemorySecureStorageBackend()
      func set(namespace: String, key: String, entry: SecureStorageEntry) throws {
        try memory.set(namespace: namespace, key: key, entry: entry)
      }
      func get(namespace: String, key: String) throws -> SecureStorageEntry? {
        if key == "corrupt" { throw SecureStorageError.invalidEntry }
        let entry = try memory.get(namespace: namespace, key: key)
        Thread.sleep(forTimeInterval: 0.002)
        return entry
      }
      func has(namespace: String, key: String) throws -> Bool {
        try memory.has(namespace: namespace, key: key)
      }
      func remove(namespace: String, key: String) throws {
        try memory.remove(namespace: namespace, key: key)
      }
    }
    let registry = SecureStorageRegistry.shared
    let prevBackend = registry.backend
    let backend = SlowBackend()
    registry.backend = backend
    defer { registry.backend = prevBackend }
    let ns = SecureStorageRegistry.namespace(sessionOrigin: nil)

    XCTAssertTrue(
      try registry.migrateIfAbsent(
        key: "api", value: "old", allowedHosts: ["API.example.com", "api.example.com"]))
    XCTAssertEqual(
      try backend.get(namespace: ns, key: "api"),
      SecureStorageEntry(value: "old", allowedHosts: ["api.example.com"]))
    // A stored secret wins over a second migration, hosts included.
    XCTAssertFalse(
      try registry.migrateIfAbsent(key: "api", value: "new", allowedHosts: ["evil.example.com"]))
    XCTAssertEqual(try backend.get(namespace: ns, key: "api")?.value, "old")

    let rebound = SecureStorageEntry(value: "old", allowedHosts: ["::1", "b.example.com"])
    XCTAssertTrue(
      try registry.rebindAllowedHosts(key: "api", allowedHosts: ["[::1]", "b.example.com"]))
    XCTAssertEqual(try backend.get(namespace: ns, key: "api"), rebound)
    XCTAssertFalse(
      try registry.rebindAllowedHosts(key: "missing", allowedHosts: ["b.example.com"]))
    XCTAssertFalse(try backend.has(namespace: ns, key: "missing"))

    for hosts in [[], ["*.example.com"], ["b.example.com:443"], ["\u{212a}.com"]] {
      XCTAssertThrowsError(try registry.rebindAllowedHosts(key: "api", allowedHosts: hosts))
      XCTAssertThrowsError(
        try registry.migrateIfAbsent(key: "other", value: "v", allowedHosts: hosts))
    }
    let tooLong = String(repeating: "x", count: 16 * 1024 + 1)
    for (key, value) in [("bad key", "v"), ("k", ""), ("k", "caf\u{e9}"), ("k", tooLong)] {
      XCTAssertThrowsError(
        try registry.migrateIfAbsent(key: key, value: value, allowedHosts: ["b.example.com"]))
    }
    XCTAssertEqual(try backend.get(namespace: ns, key: "api"), rebound)
    XCTAssertFalse(try backend.has(namespace: ns, key: "other"))

    // The check and the write are one step: of many racing migrations one wins.
    let wins = NSLock()
    var stored = 0
    DispatchQueue.concurrentPerform(iterations: 8) { n in
      let won = try? registry.migrateIfAbsent(
        key: "race", value: "v\(n)", allowedHosts: ["b.example.com"])
      wins.lock()
      if won == true { stored += 1 }
      wins.unlock()
    }
    XCTAssertEqual(stored, 1)

    // An entry that cannot be read is an error, never "already stored".
    XCTAssertThrowsError(
      try registry.migrateIfAbsent(key: "corrupt", value: "v", allowedHosts: ["b.example.com"]))
    XCTAssertFalse(try backend.has(namespace: ns, key: "corrupt"))
  }

  func testSecureStorageAndSecretHeadersHardeningMatrix() throws {
    let prevBackend = SecureStorageRegistry.shared.backend
    let prevDevMode = RuntimeEnv.shared.isDevMode
    let backend = InMemorySecureStorageBackend()
    SecureStorageRegistry.shared.backend = backend

    let captured = LockedRequestBox()
    let secretA = "sk-ios-alpha-111"
    let secretB = "sk-ios-beta-222"
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let testSession = URLSession(
      configuration: config, delegate: ScriptFetchRedirectGuard(policy: nil), delegateQueue: nil)
    ActiveFetchRegistry.shared.sessionOverride = testSession
    MockURLProtocol.requestHandler = { req in
      captured.request = req
      if req.url?.path == "/fail-leak" {
        throw NSError(
          domain: "test", code: 1,
          userInfo: [NSLocalizedDescriptionKey: "boom Bearer \(secretA)"])
      }
      let resp = HTTPURLResponse(
        url: req.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (resp, Data("ok".utf8))
    }
    defer {
      ActiveFetchRegistry.shared.sessionOverride = nil
      MockURLProtocol.requestHandler = nil
      testSession.invalidateAndCancel()
      RuntimeEnv.shared.isDevMode = prevDevMode
      SecureStorageRegistry.shared.backend = prevBackend
    }

    let store = StateStore()
    store.setRouteTrusted(trusted: true)
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    let trust = RouteTrust(isTrusted: true, currentRoute: "/settings")
    RouteTrustRegistry.shared.register(trust, for: store)
    defer { RouteTrustRegistry.shared.unregister(store) }
    let ctx = PluginCallContext(engine: engine, trust: trust, stateStore: store, namespace: "sec-m")

    func waitUntil(_ label: String, _ predicate: () -> Bool) {
      let deadline = Date().addingTimeInterval(5.0)
      while !predicate() && Date() < deadline {
        Thread.sleep(forTimeInterval: 0.005)
      }
      XCTAssertTrue(predicate(), "Timed out waiting for \(label)")
    }

    let nsHost = SecureStorageRegistry.namespace(sessionOrigin: nil)
    XCTAssertTrue(nsHost.hasSuffix(":h:"))
    XCTAssertTrue(SecureStorageRegistry.namespace(sessionOrigin: "").hasSuffix(":s:0:"))
    XCTAssertNotEqual(nsHost, SecureStorageRegistry.namespace(sessionOrigin: "host"))
    XCTAssertEqual(
      SecureStorageRegistry.redactSecrets("tok-long", secrets: ["tok", "tok-long"]), "[REDACTED]")
    try backend.set(
      namespace: nsHost, key: "a",
      entry: SecureStorageEntry(value: secretA, allowedHosts: ["a.example.com", "b.example.com"]))
    try backend.set(
      namespace: nsHost, key: "only_a",
      entry: SecureStorageEntry(value: secretB, allowedHosts: ["a.example.com"]))
    try backend.set(
      namespace: nsHost, key: "plain",
      entry: SecureStorageEntry(value: secretA, allowedHosts: ["plain.example.com"]))

    // String(describing:) / String(reflecting:) redaction.
    let sampleEntry = SecureStorageEntry(value: secretA, allowedHosts: ["a.example.com"])
    XCTAssertFalse(String(describing: sampleEntry).contains(secretA))
    XCTAssertFalse(String(reflecting: sampleEntry).contains(secretA))

    // Empty callbackID set & remove still execute on the backend.
    var emptySet = ClientPluginCall()
    emptySet.callbackID = ""
    var setReq = ClientPluginCall.SecureStorageSetRequest()
    setReq.key = "fire_and_forget"
    setReq.value = "ff-val-123"
    setReq.allowedHosts = ["a.example.com"]
    emptySet.request = .secureStorageSet(setReq)
    AetherUXSdk.dispatchNativePluginCall(call: emptySet, context: ctx)
    waitUntil("empty cb set") { (try? backend.has(namespace: nsHost, key: "fire_and_forget")) == true }

    var emptyRem = ClientPluginCall()
    emptyRem.callbackID = ""
    var remReq = ClientPluginCall.SecureStorageRemoveRequest()
    remReq.key = "fire_and_forget"
    emptyRem.request = .secureStorageRemove(remReq)
    AetherUXSdk.dispatchNativePluginCall(call: emptyRem, context: ctx)
    waitUntil("empty cb remove") {
      (try? backend.has(namespace: nsHost, key: "fire_and_forget")) == false
    }

    // Colliding script header is stripped and replaced on async httpFetch; non-colliding kept.
    let fData = engine.evaluateScriptSandboxedInRowScope(
      script: """
        fetch('https://a.example.com/ok', {
          headers: { 'x-my-custom-secret': 'spoof', 'X-Keep': 'yes' },
          secretHeaders: [
            { headerName: 'Authorization', secretKey: 'a', prefix: 'Bearer ' },
            { headerName: 'X-My-Custom-Secret', secretKey: 'only_a' }
          ]
        }).then(function(r) { Aether.write('f_ok', String(r.status)); });
        """,
      namespaceId: "sec-m", isTrusted: true, allowedRpc: [], rowScope: Data())
    for call in try ClientScriptExecutionResponse(serializedBytes: fData).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("colliding fetch") { store.getState(key: "f_ok") == "200" }
    XCTAssertEqual(captured.request?.value(forHTTPHeaderField: "Authorization"), "Bearer \(secretA)")
    XCTAssertEqual(captured.request?.value(forHTTPHeaderField: "X-My-Custom-Secret"), secretB)
    XCTAssertEqual(captured.request?.value(forHTTPHeaderField: "X-Keep"), "yes")

    // Underlying network error containing secret is redacted.
    let errData = engine.evaluateScriptSandboxedInRowScope(
      script: """
        fetch('https://a.example.com/fail-leak', {
          secretHeaders: [{ headerName: 'Authorization', secretKey: 'a', prefix: 'Bearer ' }]
        }).catch(function(e) { Aether.write('f_err', String(e.message)); });
        """,
      namespaceId: "sec-m", isTrusted: true, allowedRpc: [], rowScope: Data())
    for call in try ClientScriptExecutionResponse(serializedBytes: errData).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("error redaction") { store.getState(key: "f_err") != nil }
    let fErr = store.getState(key: "f_err") ?? ""
    XCTAssertFalse(fErr.contains(secretA), "secret leaked in error: \(fErr)")

    // CTL prefix and non-ASCII value rejected via direct plugin calls without leaking secret.
    _ = engine.evaluateScriptSandboxedInRowScope(
      script: """
        globalThis._aether_callbacks['ctl_cb'] = function(ok, r) { Aether.write('ctl_r', ok ? 'ok' : String(r.error)); };
        globalThis._aether_callbacks['asc_cb'] = function(ok, r) { Aether.write('asc_r', ok ? 'ok' : String(r.error)); };
        """,
      namespaceId: "sec-m", isTrusted: true, allowedRpc: [], rowScope: Data())
    var ctlCall = ClientPluginCall()
    ctlCall.callbackID = "ctl_cb"
    var ctlFetch = ClientPluginCall.HttpFetchRequest()
    ctlFetch.url = "https://a.example.com/ok"
    ctlFetch.method = "GET"
    var ctlRef = ClientPluginCall.SecretHeaderRef()
    ctlRef.headerName = "Authorization"
    ctlRef.secretKey = "a"
    ctlRef.prefix = "Bearer\u{0B}"
    ctlFetch.secretHeaders = [ctlRef]
    ctlCall.request = .httpFetch(ctlFetch)
    AetherUXSdk.dispatchNativePluginCall(call: ctlCall, context: ctx)
    waitUntil("ctl reject") { store.getState(key: "ctl_r") != nil }
    let ctlR = store.getState(key: "ctl_r") ?? ""
    XCTAssertNotEqual(ctlR, "ok")
    XCTAssertFalse(ctlR.contains(secretA))

    var ascCall = ClientPluginCall()
    ascCall.callbackID = "asc_cb"
    var ascReq = ClientPluginCall.SecureStorageSetRequest()
    ascReq.key = "bad"
    ascReq.value = "\(secretA)\u{00E9}"
    ascReq.allowedHosts = ["a.example.com"]
    ascCall.request = .secureStorageSet(ascReq)
    AetherUXSdk.dispatchNativePluginCall(call: ascCall, context: ctx)
    waitUntil("non-ascii reject") { store.getState(key: "asc_r") != nil }
    let ascR = store.getState(key: "asc_r") ?? ""
    XCTAssertNotEqual(ascR, "ok")
    XCTAssertFalse(ascR.contains(secretA))

    // isDevMode = true does NOT allow non-loopback http:// for secretHeaders.
    RuntimeEnv.shared.isDevMode = true
    let dbgData = engine.evaluateScriptSandboxedInRowScope(
      script: """
        fetch('http://plain.example.com/v1', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 'plain' }]
        }).catch(function(e) { Aether.write('dbg_r', e.name + ':' + e.message); });
        """,
      namespaceId: "sec-m", isTrusted: true, allowedRpc: [], rowScope: Data())
    for call in try ClientScriptExecutionResponse(serializedBytes: dbgData).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("devMode plain reject") { store.getState(key: "dbg_r") != nil }
    XCTAssertTrue((store.getState(key: "dbg_r") ?? "").hasPrefix("SecurityError:"))
    RuntimeEnv.shared.isDevMode = false

    // sessionOrigin != nil + allowLoopbackHttp = true rejects http://127.0.0.1 for secretHeaders.
    let sessTrust = RouteTrust(
      isTrusted: true, currentRoute: "/settings", sessionOrigin: "https://sess.example.com",
      allowLoopbackHttp: true)
    let nsSess = SecureStorageRegistry.namespace(sessionOrigin: sessTrust.sessionOrigin)
    try backend.set(
      namespace: nsSess, key: "s",
      entry: SecureStorageEntry(value: secretA, allowedHosts: ["127.0.0.1"]))
    let sessCtx = PluginCallContext(
      engine: engine, trust: sessTrust, stateStore: store, namespace: "sec-m")
    let sessData = engine.evaluateScriptSandboxedInRowScope(
      script: """
        fetch('http://127.0.0.1:8080/ok', {
          secretHeaders: [{ headerName: 'X-Key', secretKey: 's' }]
        }).catch(function(e) { Aether.write('sess_r', e.name + ':' + e.message); });
        """,
      namespaceId: "sec-m", isTrusted: true, allowedRpc: [], rowScope: Data())
    for call in try ClientScriptExecutionResponse(serializedBytes: sessData).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: sessCtx)
    }
    waitUntil("session loopback reject") { store.getState(key: "sess_r") != nil }
    XCTAssertTrue((store.getState(key: "sess_r") ?? "").hasPrefix("SecurityError:"))

    // Untrusted route (typed + legacy string) and MCP App guest rejected with SecurityError.
    let untrustedTrust = RouteTrust(
      isTrusted: false, allowedRpc: ["https://a.example.com/*"], currentRoute: "/untrusted")
    let untrustedCtx = PluginCallContext(
      engine: engine, trust: untrustedTrust, stateStore: store, namespace: "sec-m")
    _ = engine.evaluateScriptSandboxedInRowScope(
      script: """
        globalThis._aether_callbacks['leg_u'] = function(ok, r) { Aether.write('leg_u', ok ? 'ok' : String(r.error)); };
        globalThis._aether_callbacks['leg_pfx'] = function(ok, r) { Aether.write('leg_pfx', ok ? 'ok' : String(r.error)); };
        globalThis._aether_callbacks['leg_null'] = function(ok, r) { Aether.write('leg_null', ok ? 'ok' : String(r.error)); };
        globalThis._aether_callbacks['leg_t'] = function(ok, r) { Aether.write('leg_t', ok ? String(r) : 'err'); };
        """,
      namespaceId: "sec-m", isTrusted: true, allowedRpc: [], rowScope: Data())
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "secureStorage", method: "has", callbackId: "leg_u", params: #"{"key":"a"}"#,
      context: untrustedCtx)
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "http", method: "fetch", callbackId: "leg_pfx",
      params: #"{"url":"https://a.example.com/ok","options":{"secretHeaders":[{"headerName":"X-Key","secretKey":"a","prefix":123}]}}"#,
      context: ctx)
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "http", method: "fetch", callbackId: "leg_null",
      params: #"{"url":"https://a.example.com/ok","options":{"secretHeaders":null}}"#,
      context: ctx)
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "secureStorage", method: "set", callbackId: "",
      params: #"{"key":"leg_k","value":"leg_v","options":{"allowedHosts":["a.example.com"]}}"#,
      context: ctx)
    waitUntil("legacy untrusted") { store.getState(key: "leg_u") != nil }
    waitUntil("legacy bad prefix") { store.getState(key: "leg_pfx") != nil }
    waitUntil("legacy null secrets") { store.getState(key: "leg_null") == "ok" }
    waitUntil("legacy set") { (try? backend.has(namespace: nsHost, key: "leg_k")) == true }
    XCTAssertTrue((store.getState(key: "leg_u") ?? "").contains("SecurityError"))
    XCTAssertTrue((store.getState(key: "leg_pfx") ?? "").contains("string"))

    let guestStore = StateStore()
    guestStore.setRouteTrusted(trusted: true)
    let guestEngine = AotEngine(stateStore: guestStore, layoutCache: nil)
    let guestCtx = PluginCallContext(
      engine: guestEngine, trust: trust, stateStore: guestStore, namespace: "sec-g")
    McpAppGuestRegistry.shared.register(
      McpAppGuestHandle(
        embedId: "embed_sec", trusted: true, serverOrigin: nil, notifyOutbox: {},
        onToolCall: { _, _ in }, onOpenLink: { _ in }),
      for: guestStore)
    defer { McpAppGuestRegistry.shared.unregister(guestStore) }
    _ = guestEngine.evaluateScriptSandboxedInRowScope(
      script: """
        globalThis._aether_callbacks['g_cb'] = function(ok, r) { Aether.write('g_r', ok ? 'ok' : String(r.error)); };
        """,
      namespaceId: "sec-g", isTrusted: true, allowedRpc: [], rowScope: Data())
    var gCall = ClientPluginCall()
    gCall.callbackID = "g_cb"
    var gHas = ClientPluginCall.SecureStorageHasRequest()
    gHas.key = "a"
    gCall.request = .secureStorageHas(gHas)
    AetherUXSdk.dispatchNativePluginCall(call: gCall, context: guestCtx)
    waitUntil("guest reject") { guestStore.getState(key: "g_r") != nil }
    XCTAssertTrue((guestStore.getState(key: "g_r") ?? "").contains("SecurityError"))

    // ScriptFetchRedirectGuard: per-header allowedHosts, custom header stripping, multi-hop
    // tombstone (re-passing stripped header on hop back to a.example.com stays stripped),
    // https -> http downgrade blocked, and 127.0.0.1 -> localhost stripped.
    let urlA = URL(string: "https://a.example.com/v1")!
    let urlB = URL(string: "https://b.example.com/v2")!
    let urlEvil = URL(string: "https://evil.example.com/v3")!
    let dummyTask = scriptFetchSession.dataTask(with: urlA)
    let respA = HTTPURLResponse(url: urlA, statusCode: 302, httpVersion: nil, headerFields: nil)!
    let respB = HTTPURLResponse(url: urlB, statusCode: 302, httpVersion: nil, headerFields: nil)!
    let respEvil = HTTPURLResponse(
      url: urlEvil, statusCode: 302, httpVersion: nil, headerFields: nil)!
    let multiGuard = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(trust: trust, initialScheme: "https"),
      secretHeaderAllowedHosts: [
        "authorization": ["a.example.com", "b.example.com"],
        "x-my-custom-secret": ["a.example.com"],
      ],
      allowLoopbackForSecrets: false)
    var hop1 = URLRequest(url: urlB)
    hop1.setValue("Bearer \(secretA)", forHTTPHeaderField: "Authorization")
    hop1.setValue(secretB, forHTTPHeaderField: "X-My-Custom-Secret")
    var out1: URLRequest?
    multiGuard.urlSession(
      scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: respA, newRequest: hop1
    ) { out1 = $0 }
    XCTAssertEqual(out1?.value(forHTTPHeaderField: "Authorization"), "Bearer \(secretA)")
    XCTAssertNil(out1?.value(forHTTPHeaderField: "X-My-Custom-Secret"))

    // Tombstone check: even if URLSession replays X-My-Custom-Secret back to a.example.com, strip it.
    var hop2 = URLRequest(url: urlA)
    hop2.setValue("Bearer \(secretA)", forHTTPHeaderField: "Authorization")
    hop2.setValue(secretB, forHTTPHeaderField: "X-My-Custom-Secret")
    var out2: URLRequest?
    multiGuard.urlSession(
      scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: respB, newRequest: hop2
    ) { out2 = $0 }
    XCTAssertEqual(out2?.value(forHTTPHeaderField: "Authorization"), "Bearer \(secretA)")
    XCTAssertNil(out2?.value(forHTTPHeaderField: "X-My-Custom-Secret"))

    // Hop a -> evil -> b strips Authorization permanently.
    var hop3 = URLRequest(url: urlEvil)
    hop3.setValue("Bearer \(secretA)", forHTTPHeaderField: "Authorization")
    var out3: URLRequest?
    multiGuard.urlSession(
      scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: respA, newRequest: hop3
    ) { out3 = $0 }
    XCTAssertNil(out3?.value(forHTTPHeaderField: "Authorization"))

    var hop4 = URLRequest(url: urlB)
    hop4.setValue("Bearer \(secretA)", forHTTPHeaderField: "Authorization")
    var out4: URLRequest?
    multiGuard.urlSession(
      scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: respEvil, newRequest: hop4
    ) { out4 = $0 }
    XCTAssertNil(out4?.value(forHTTPHeaderField: "Authorization"))

    // https -> http downgrade is denied (nil).
    let downReq = URLRequest(url: URL(string: "http://a.example.com/down")!)
    var outDown: URLRequest?
    multiGuard.urlSession(
      scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: respA, newRequest: downReq
    ) { outDown = $0 }
    XCTAssertNil(outDown)

    // 127.0.0.1 -> localhost strips secret when only 127.0.0.1 is allowed.
    let lbTrust = RouteTrust(isTrusted: true, currentRoute: "/settings", allowLoopbackHttp: true)
    let lbGuard = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(trust: lbTrust, initialScheme: "http", allowLoopbackHttp: true),
      secretHeaderAllowedHosts: ["x-my-custom-secret": ["127.0.0.1"]],
      allowLoopbackForSecrets: true)
    let lbResp = HTTPURLResponse(
      url: URL(string: "http://127.0.0.1:8080/a")!, statusCode: 302, httpVersion: nil,
      headerFields: nil)!
    var lbReq = URLRequest(url: URL(string: "http://localhost:8080/b")!)
    lbReq.setValue(secretA, forHTTPHeaderField: "X-My-Custom-Secret")
    var outLb: URLRequest?
    lbGuard.urlSession(
      scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: lbResp, newRequest: lbReq
    ) { outLb = $0 }
    XCTAssertNotNil(outLb)
    XCTAssertNil(outLb?.value(forHTTPHeaderField: "X-My-Custom-Secret"))
  }

  func testOpaqueBlobHandlesLifecycleFetchAndSecurity() throws {
    let store = StateStore()
    store.setRouteTrusted(trusted: true)
    let otherStore = StateStore()
    otherStore.setRouteTrusted(trusted: true)
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    let trust = RouteTrust(isTrusted: true, currentRoute: "/studio")
    RouteTrustRegistry.shared.register(trust, for: store)
    RouteTrustRegistry.shared.register(trust, for: otherStore)
    defer {
      RouteTrustRegistry.shared.unregister(store)
      RouteTrustRegistry.shared.unregister(otherStore)
    }

    // 1. Small in-memory + large temp-file spill (> 512 KiB) + isolation + budget + releaseAll.
    let small = try AetherBlobRegistry.shared.register(
      store: store, data: Data("hello-blob".utf8), mimeType: "text/plain", name: "../hi.txt")
    XCTAssertTrue(AetherBlobRegistry.isValidBlobId(small.blobId))
    XCTAssertEqual(small.name, "hi.txt")
    XCTAssertEqual(AetherBlobRegistry.shared.read(store: store, blobId: small.blobId), Data("hello-blob".utf8))
    XCTAssertNil(AetherBlobRegistry.shared.stat(store: otherStore, blobId: small.blobId))
    XCTAssertNil(
      AetherBlobRegistry.shared.stat(
        store: store, blobId: small.blobId,
        owner: BlobOwner(isTrusted: true, isMcpGuest: false, sessionOrigin: "https://other.test")))
    XCTAssertNil(
      AetherBlobRegistry.shared.stat(
        store: store, blobId: small.blobId,
        owner: BlobOwner(isTrusted: false, isMcpGuest: false)))
    XCTAssertFalse(AetherBlobRegistry.shared.release(store: otherStore, blobId: small.blobId))

    let bigData = Data(repeating: 0xAB, count: 600 * 1024)
    let big = try AetherBlobRegistry.shared.register(
      store: store, data: bigData, mimeType: "image/png", name: "big.png")
    let bigURL = try XCTUnwrap(AetherBlobRegistry.shared.backingFileURL(store: store, blobId: big.blobId))
    XCTAssertTrue(FileManager.default.fileExists(atPath: bigURL.path))
    XCTAssertEqual(AetherBlobRegistry.shared.read(store: store, blobId: big.blobId), bigData)
    XCTAssertTrue(AetherBlobRegistry.shared.release(store: store, blobId: big.blobId))
    XCTAssertFalse(FileManager.default.fileExists(atPath: bigURL.path))
    XCTAssertNil(AetherBlobRegistry.shared.stat(store: store, blobId: big.blobId))

    // Budget enforcement + teardown unlink via RouteTrustRegistry.unregister.
    let cappedStore = StateStore()
    AetherBlobRegistry.shared.setMaxStoreBytes(for: cappedStore, maxBytes: 1024)
    XCTAssertThrowsError(
      try AetherBlobRegistry.shared.register(store: cappedStore, data: Data(repeating: 1, count: 2048))
    )
    AetherBlobRegistry.shared.setMaxStoreBytes(for: cappedStore, maxBytes: 2 * 1024 * 1024)
    let leaked = try AetherBlobRegistry.shared.register(store: cappedStore, data: bigData)
    let leakedURL = try XCTUnwrap(
      AetherBlobRegistry.shared.backingFileURL(store: cappedStore, blobId: leaked.blobId))
    XCTAssertTrue(FileManager.default.fileExists(atPath: leakedURL.path))
    RouteTrustRegistry.shared.unregister(cappedStore)
    XCTAssertFalse(FileManager.default.fileExists(atPath: leakedURL.path))

    // 2. Single-pass substitutions (no re-scan), base64 + utf8, multipart, and expansion cap.
    let b0 = try AetherBlobRegistry.shared.register(
      store: store, data: Data("__B1__".utf8), mimeType: "text/plain")
    let b1 = try AetherBlobRegistry.shared.register(
      store: store, data: Data("NOPE".utf8), mimeType: "text/plain")
    var s0 = ClientPluginCall.BlobSubstitution()
    s0.placeholder = "__B0__"
    s0.blobID = b0.blobId
    s0.encoding = "utf8"
    var s1 = ClientPluginCall.BlobSubstitution()
    s1.placeholder = "__B1__"
    s1.blobID = b1.blobId
    s1.encoding = "base64"
    let subMat = try AetherBlobRegistry.shared.materializeSubstitutions(
      store: store, template: "A=__B0__&B=__B1__", subs: [s0, s1], owner: BlobOwner())
    defer { subMat.cleanup() }
    guard case .data(let subData, _) = subMat else { return XCTFail("expected inline data") }
    XCTAssertEqual(String(data: subData, encoding: .utf8), "A=__B1__&B=Tk9QRQ==")

    var mp0 = ClientPluginCall.MultipartPart()
    mp0.name = "note"
    mp0.value = "hi"
    var mp1 = ClientPluginCall.MultipartPart()
    mp1.name = "file"
    mp1.blobID = small.blobId
    mp1.filename = "x.txt"
    let mpMat = try AetherBlobRegistry.shared.materializeMultipart(
      store: store, parts: [mp0, mp1], owner: BlobOwner())
    defer { mpMat.cleanup() }
    guard case .data(let mpData, let mpCT) = mpMat else { return XCTFail("expected inline multipart") }
    XCTAssertTrue((mpCT ?? "").hasPrefix("multipart/form-data; boundary=----AetherBlob"))
    let mpStr = String(data: mpData, encoding: .utf8) ?? ""
    XCTAssertTrue(mpStr.contains("filename=\"x.txt\""))
    XCTAssertTrue(mpStr.contains("hello-blob"))

    // 3. ScriptFetchRedirectGuard: cross-origin 307/308 rejected when hasBlobBody; 302 drops body.
    let rg = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(trust: trust, initialScheme: "https"), hasBlobBody: true)
    let dummyTask = scriptFetchSession.dataTask(with: URL(string: "https://api.example.com/a")!)
    let r307 = HTTPURLResponse(
      url: URL(string: "https://api.example.com/a")!, statusCode: 307, httpVersion: nil,
      headerFields: nil)!
    var req307 = URLRequest(url: URL(string: "https://other.example.com/b")!)
    req307.httpMethod = "POST"
    var out307: URLRequest? = req307
    rg.urlSession(scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: r307, newRequest: req307) {
      out307 = $0
    }
    XCTAssertNil(out307)
    XCTAssertTrue((rg.rejectedError ?? "").contains("SecurityError"))

    let rg302 = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(trust: trust, initialScheme: "https"), hasBlobBody: true)
    let r302 = HTTPURLResponse(
      url: URL(string: "https://api.example.com/a")!, statusCode: 302, httpVersion: nil,
      headerFields: nil)!
    var req302 = URLRequest(url: URL(string: "https://api.example.com/b")!)
    req302.httpMethod = "GET"
    req302.httpBody = Data("x".utf8)
    req302.setValue("1", forHTTPHeaderField: "Content-Length")
    req302.setValue("text/plain", forHTTPHeaderField: "Content-Type")
    var out302: URLRequest?
    rg302.urlSession(scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: r302, newRequest: req302) {
      out302 = $0
    }
    XCTAssertNotNil(out302)
    XCTAssertNil(out302?.httpBody)
    XCTAssertNil(out302?.value(forHTTPHeaderField: "Content-Length"))
    XCTAssertNil(out302?.value(forHTTPHeaderField: "Content-Type"))

    // 4. fetch responseType:'blob' > 256 KiB via MockURLProtocol + legacy empty-callback release.
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    let testSession = URLSession(
      configuration: config, delegate: ScriptFetchRedirectGuard(policy: nil), delegateQueue: nil)
    ActiveFetchRegistry.shared.sessionOverride = testSession
    let dlPayload = Data(repeating: 0x5A, count: 600 * 1024)
    MockURLProtocol.requestHandler = { req in
      let resp = HTTPURLResponse(
        url: req.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Type": "image/png"])!
      return (resp, dlPayload)
    }
    defer {
      ActiveFetchRegistry.shared.sessionOverride = nil
      MockURLProtocol.requestHandler = nil
      testSession.invalidateAndCancel()
    }
    let ctx = PluginCallContext(engine: engine, trust: trust, stateStore: store, namespace: "blob-t")
    let evalBytes = engine.evaluateScriptSandboxedInRowScope(
      script:
        "fetch('https://api.example.com/pic', { responseType: 'blob' }).then(function(r) { Aether.write('dl_id', r.blob.blobId); Aether.write('dl_len', String(r.blob.byteLength)); });",
      namespaceId: "blob-t", isTrusted: true, allowedRpc: [], rowScope: Data())
    let evalResp = try ClientScriptExecutionResponse(serializedBytes: evalBytes)
    for c in evalResp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: c, context: ctx)
    }
    let deadline = Date().addingTimeInterval(5.0)
    while store.getState(key: "dl_id") == nil && Date() < deadline {
      Thread.sleep(forTimeInterval: 0.005)
    }
    let dlId = try XCTUnwrap(store.getState(key: "dl_id"))
    XCTAssertEqual(store.getState(key: "dl_len"), String(dlPayload.count))
    XCTAssertEqual(AetherBlobRegistry.shared.read(store: store, blobId: dlId), dlPayload)

    // Empty callbackId still executes release (via legacy JSON dispatch).
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "blobs", method: "release", callbackId: "",
      params: "{\"blobId\":\"\(dlId)\"}", context: ctx)
    XCTAssertNil(AetherBlobRegistry.shared.stat(store: store, blobId: dlId))

    // 5. 512 blob count cap.
    let countStore = StateStore()
    defer { AetherBlobRegistry.shared.releaseAll(for: countStore) }
    for _ in 0..<AetherBlobRegistry.maxBlobCount {
      _ = try AetherBlobRegistry.shared.register(store: countStore, data: Data([1]))
    }
    XCTAssertThrowsError(
      try AetherBlobRegistry.shared.register(store: countStore, data: Data([1])))

    // 6. Longest-key-first matching & > 128 MiB substitution expansion cap.
    let bShort = try AetherBlobRegistry.shared.register(store: store, data: Data("S".utf8))
    let bLong = try AetherBlobRegistry.shared.register(store: store, data: Data("L".utf8))
    var sShort = ClientPluginCall.BlobSubstitution()
    sShort.placeholder = "__B__"
    sShort.blobID = bShort.blobId
    sShort.encoding = "utf8"
    var sLong = ClientPluginCall.BlobSubstitution()
    sLong.placeholder = "__B__LONG__"
    sLong.blobID = bLong.blobId
    sLong.encoding = "utf8"
    let lkfMat = try AetherBlobRegistry.shared.materializeSubstitutions(
      store: store, template: "__B__LONG__/__B__", subs: [sShort, sLong], owner: BlobOwner())
    defer { lkfMat.cleanup() }
    guard case .data(let lkfData, _) = lkfMat else { return XCTFail("expected inline data") }
    XCTAssertEqual(String(data: lkfData, encoding: .utf8), "L/S")

    let threeMiB = try AetherBlobRegistry.shared.register(
      store: store, data: Data(repeating: 0x41, count: 3 * 1024 * 1024))
    var sBig = ClientPluginCall.BlobSubstitution()
    sBig.placeholder = "__X__"
    sBig.blobID = threeMiB.blobId
    sBig.encoding = "utf8"
    let tpl44 = String(repeating: "__X__", count: 44)  // 132 MiB > 128 MiB
    XCTAssertThrowsError(
      try AetherBlobRegistry.shared.materializeSubstitutions(
        store: store, template: tpl44, subs: [sBig], owner: BlobOwner()))
    AetherBlobRegistry.shared.release(store: store, blobId: threeMiB.blobId)

    // 7. 301/302 on PUT/PATCH drops small blob body & switches to GET; 308 cross-origin rejected.
    for (code, method) in [(301, "PUT"), (302, "PATCH")] {
      let g = ScriptFetchRedirectGuard(
        policy: ScriptFetchPolicy(trust: trust, initialScheme: "https"), hasBlobBody: true)
      let resp = HTTPURLResponse(
        url: URL(string: "https://api.example.com/a")!, statusCode: code, httpVersion: nil,
        headerFields: nil)!
      var req = URLRequest(url: URL(string: "https://api.example.com/b")!)
      req.httpMethod = method
      req.httpBody = Data("small-blob".utf8)
      req.setValue("10", forHTTPHeaderField: "Content-Length")
      req.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
      req.setValue("chunked", forHTTPHeaderField: "Transfer-Encoding")
      var out: URLRequest?
      g.urlSession(scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: resp, newRequest: req) {
        out = $0
      }
      XCTAssertEqual(out?.httpMethod, "GET")
      XCTAssertNil(out?.httpBody)
      XCTAssertNil(out?.httpBodyStream)
      XCTAssertNil(out?.value(forHTTPHeaderField: "Content-Length"))
      XCTAssertNil(out?.value(forHTTPHeaderField: "Content-Type"))
      XCTAssertNil(out?.value(forHTTPHeaderField: "Transfer-Encoding"))
    }
    let g308 = ScriptFetchRedirectGuard(
      policy: ScriptFetchPolicy(trust: trust, initialScheme: "https"), hasBlobBody: true)
    let r308 = HTTPURLResponse(
      url: URL(string: "https://api.example.com/a")!, statusCode: 308, httpVersion: nil,
      headerFields: nil)!
    var req308 = URLRequest(url: URL(string: "https://evil.example.com/b")!)
    req308.httpMethod = "PUT"
    var out308: URLRequest? = req308
    g308.urlSession(scriptFetchSession, task: dummyTask, willPerformHTTPRedirection: r308, newRequest: req308) {
      out308 = $0
    }
    XCTAssertNil(out308)
    XCTAssertTrue((g308.rejectedError ?? "").contains("SecurityError"))

    // 8. Strict raster decode accepts 1x1 PNG and rejects SVG/PDF bytes.
    let pngData = try XCTUnwrap(
      Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="))
    XCTAssertNotNil(ImageCache.decodeStrictRasterImage(from: pngData))
    XCTAssertNil(ImageCache.decodeStrictRasterImage(from: Data("<svg xmlns=\"http://www.w3.org/2000/svg\"/>".utf8)))
    XCTAssertNil(ImageCache.decodeStrictRasterImage(from: Data("%PDF-1.4\n%%EOF".utf8)))

    // 9. blobs + secretHeaders combo (secrets on SecureStorageRegistry.queue, blob on concurrent queue).
    let prevBackend = SecureStorageRegistry.shared.backend
    let memBackend = InMemorySecureStorageBackend()
    SecureStorageRegistry.shared.backend = memBackend
    defer { SecureStorageRegistry.shared.backend = prevBackend }
    let secNs = SecureStorageRegistry.namespace(sessionOrigin: nil)
    try memBackend.set(
      namespace: secNs, key: "blob_api",
      entry: SecureStorageEntry(value: "sk-combo-99", allowedHosts: ["api.example.com"]))
    let comboBox = LockedRequestBox()
    MockURLProtocol.requestHandler = { req in
      comboBox.request = req
      let resp = HTTPURLResponse(
        url: req.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Type": "application/octet-stream"])!
      return (resp, Data("combo-ok".utf8))
    }
    let comboBytes = engine.evaluateScriptSandboxedInRowScope(
      script:
        "fetch('https://api.example.com/combo', { method: 'POST', body: '__D__', bodyBlobSubstitutions: { '__D__': { blobId: '\(small.blobId)', encoding: 'base64' } }, secretHeaders: [{ headerName: 'Authorization', secretKey: 'blob_api', prefix: 'Bearer ' }], responseType: 'blob' }).then(function(r) { Aether.write('combo_len', String(r.blob.byteLength)); });",
      namespaceId: "blob-t", isTrusted: true, allowedRpc: [], rowScope: Data())
    for c in try ClientScriptExecutionResponse(serializedBytes: comboBytes).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: c, context: ctx)
    }
    let comboDeadline = Date().addingTimeInterval(5.0)
    while store.getState(key: "combo_len") == nil && Date() < comboDeadline {
      Thread.sleep(forTimeInterval: 0.005)
    }
    XCTAssertEqual(store.getState(key: "combo_len"), "8")
    XCTAssertEqual(comboBox.request?.value(forHTTPHeaderField: "Authorization"), "Bearer sk-combo-99")

    // 10. showFilePicker({ returnHandles: true }) picked + cancel.
    let prevPicker = DeviceHardware.shared.filePickerAdapter
    defer { DeviceHardware.shared.filePickerAdapter = prevPicker }
    let fpURL = FileManager.default.temporaryDirectory.appendingPathComponent("fp_\(UUID().uuidString).png")
    try pngData.write(to: fpURL)
    defer { try? FileManager.default.removeItem(at: fpURL) }
    let picker = StubBlobFilePicker()
    picker.setNext([PickedFile(uri: fpURL.absoluteString, name: "fp.png")])
    DeviceHardware.shared.filePickerAdapter = picker
    let fpBytes = engine.evaluateScriptSandboxedInRowScope(
      script:
        "Aether.device.showFilePicker({ returnHandles: true }).then(function(l) { Aether.write('fp_res', l.length + ':' + (l[0] ? l[0].mimeType : '')); });",
      namespaceId: "blob-t", isTrusted: true, allowedRpc: [], rowScope: Data())
    for c in try ClientScriptExecutionResponse(serializedBytes: fpBytes).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: c, context: ctx)
    }
    let fpDeadline = Date().addingTimeInterval(5.0)
    while store.getState(key: "fp_res") == nil && Date() < fpDeadline {
      Thread.sleep(forTimeInterval: 0.005)
    }
    XCTAssertEqual(store.getState(key: "fp_res"), "1:image/png")

    picker.setNext([])
    let fpCancelBytes = engine.evaluateScriptSandboxedInRowScope(
      script:
        "Aether.device.showFilePicker({ returnHandles: true }).then(function(l) { Aether.write('fp_cancel', String(l.length)); });",
      namespaceId: "blob-t", isTrusted: true, allowedRpc: [], rowScope: Data())
    for c in try ClientScriptExecutionResponse(serializedBytes: fpCancelBytes).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: c, context: ctx)
    }
    let fpcDeadline = Date().addingTimeInterval(5.0)
    while store.getState(key: "fp_cancel") == nil && Date() < fpcDeadline {
      Thread.sleep(forTimeInterval: 0.005)
    }
    XCTAssertEqual(store.getState(key: "fp_cancel"), "0")

    // 11. share({ blobId }) presents materialized file; untrusted & guest plugin dispatch rejected.
    let shareLog = ConsentLog()
    let sharePresented = expectation(description: "blob share sheet presented")
    CanvasPresenter.shareSheetTestHandler = { items, _, _ in
      for item in items {
        if let u = item as? URL {
          shareLog.append(u.lastPathComponent)
        }
      }
      sharePresented.fulfill()
    }
    defer { CanvasPresenter.shareSheetTestHandler = nil }
    var shCall = ClientPluginCall()
    var shParams = ClientShareParams()
    shParams.blobID = small.blobId
    shCall.request = .share(shParams)
    AetherUXSdk.dispatchNativePluginCall(call: shCall, context: ctx)
    wait(for: [sharePresented], timeout: 5.0)
    XCTAssertEqual(shareLog.entries.first, "hi.txt")

    let untrustedTrust = RouteTrust.untrusted(route: "/u", allowedRpc: ["https://api.example.com/*"])
    let untrustedCtx = PluginCallContext(
      engine: engine, trust: untrustedTrust, stateStore: store, namespace: "blob-u")
    let uDenial = untrustedRouteDenial(plugin: "blobs", method: "stat")
    XCTAssertTrue((uDenial ?? "").contains("SecurityError"))
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "blobs", method: "release", callbackId: "",
      params: "{\"blobId\":\"\(small.blobId)\"}", context: untrustedCtx)
    XCTAssertNotNil(AetherBlobRegistry.shared.stat(store: store, blobId: small.blobId))
    let guestStore = StateStore()
    guestStore.setRouteTrusted(trusted: true)
    let guestHandle = McpAppGuestHandle(
      embedId: "e_blob", trusted: true, serverOrigin: nil, notifyOutbox: {},
      onToolCall: { _, _ in }, onOpenLink: { _ in })
    McpAppGuestRegistry.shared.register(guestHandle, for: guestStore)
    defer { McpAppGuestRegistry.shared.unregister(guestStore) }
    let gBlob = try AetherBlobRegistry.shared.register(store: guestStore, data: Data([7]))
    defer { AetherBlobRegistry.shared.releaseAll(for: guestStore) }
    let guestCtx = PluginCallContext(
      engine: AotEngine(stateStore: guestStore, layoutCache: nil), trust: trust,
      stateStore: guestStore, namespace: "mcp:blob")
    AetherUXSdk.dispatchNativePluginCall(
      plugin: "blobs", method: "release", callbackId: "",
      params: "{\"blobId\":\"\(gBlob.blobId)\"}", context: guestCtx)
    XCTAssertNotNil(AetherBlobRegistry.shared.stat(store: guestStore, blobId: gBlob.blobId))
  }
}

private final class LockedRequestBox: @unchecked Sendable {
  private let lock = NSLock()
  private var _request: URLRequest?

  var request: URLRequest? {
    get {
      lock.lock()
      defer { lock.unlock() }
      return _request
    }
    set {
      lock.lock()
      _request = newValue
      lock.unlock()
    }
  }
}

/// What a test consent handler was asked, in order.
private final class StubBlobFilePicker: FilePickerAdapter, @unchecked Sendable {
  private let lock = NSLock()
  private var nextFiles: [PickedFile] = []

  func setNext(_ files: [PickedFile]) {
    lock.lock()
    nextFiles = files
    lock.unlock()
  }

  func showFilePicker(
    options: FilePickerOptions, completion: @escaping @Sendable ([PickedFile]?) -> Void
  ) {
    lock.lock()
    let snapshot = nextFiles
    lock.unlock()
    completion(snapshot)
  }
}

private final class ConsentLog: @unchecked Sendable {
  private let lock = NSLock()
  private var items: [String] = []

  func append(_ entry: String) {
    lock.lock()
    items.append(entry)
    lock.unlock()
  }

  var entries: [String] {
    lock.lock()
    defer { lock.unlock() }
    return items
  }
}
