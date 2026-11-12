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

/// Hands out "old" and, on refresh, "new" bearer tokens, counting the calls.
private final class FakeProvider: CredentialProvider, @unchecked Sendable {
  var asked: [CredentialRequest] = []
  var refreshes = 0

  func credential(for request: CredentialRequest) async -> Credential? {
    asked.append(request)
    return .bearer("old")
  }

  func refresh(_ request: CredentialRequest, rejected: Credential) async -> Credential? {
    refreshes += 1
    return .bearer("new")
  }
}

/// The credential provider (STATE_SEMANTICS.md §22): which requests carry the user's credentials
/// (the core's attachment rule) and one refresh and retry on a 401.
final class AuthTest: XCTestCase {
  private var provider: FakeProvider!
  private var savedBaseURL: URL!

  override func setUp() {
    super.setUp()
    savedBaseURL = RuntimeEnv.shared.baseURL
    RuntimeEnv.shared.baseURL = URL(string: "https://app.example.com")!
    provider = FakeProvider()
    Auth.shared.policy = ClientAuthPolicy(
      enabled: true, mode: .bearer, origins: ["https://api.example.com"])
    Auth.shared.provider = provider
  }

  override func tearDown() {
    Auth.shared.provider = nil
    Auth.shared.policy = ClientAuthPolicy(enabled: false, mode: .none, origins: [])
    RuntimeEnv.shared.baseURL = savedBaseURL
    super.tearDown()
  }

  /// Sends a GET for `url` through `Auth`, answering with `codes` in turn; returns the
  /// `Authorization` header of each request sent.
  private func send(
    _ url: String, codes: [Int], kind: ClientAuthRequestKind = .route,
    trust: RouteTrust = .hostOwned, endpointAuth: Int32 = 0
  ) async throws -> [String?] {
    var sent: [String?] = []
    _ = try await Auth.shared.data(
      for: URLRequest(url: URL(string: url)!), kind: kind, trust: trust,
      endpointAuth: endpointAuth
    ) { request in
      sent.append(request.value(forHTTPHeaderField: "Authorization"))
      let response = HTTPURLResponse(
        url: request.url!, statusCode: codes[sent.count - 1], httpVersion: nil,
        headerFields: nil)!
      return (Data(), response)
    }
    return sent
  }

  func testAppRequestsCarryTheBearerTokenAndRetryOnceOn401() async throws {
    let sent = try await send("https://app.example.com/watch", codes: [401, 200])
    XCTAssertEqual(sent, ["Bearer old", "Bearer new"])
    XCTAssertEqual(provider.refreshes, 1)
    XCTAssertEqual(
      provider.asked, [CredentialRequest(origin: "https://app.example.com", kind: .bearer)])

    // The refreshed credential is cached for the next request.
    let next = try await send("https://app.example.com/home", codes: [200])
    XCTAssertEqual(next, ["Bearer new"])
    XCTAssertEqual(provider.asked.count, 1)
  }

  func testASecond401IsTheAnswer() async throws {
    let sent = try await send("https://app.example.com/watch", codes: [401, 401])
    XCTAssertEqual(sent.count, 2)
    XCTAssertEqual(provider.refreshes, 1)
  }

  func testAuthOriginsGetCredentialsAndForeignOriginsDoNot() async throws {
    let api = try await send("https://api.example.com/feed", codes: [200], kind: .resource)
    XCTAssertEqual(api, ["Bearer old"])
    let foreign = try await send("https://evil.example/feed", codes: [401], kind: .resource)
    XCTAssertEqual(foreign, [nil])
    XCTAssertEqual(provider.refreshes, 0)
  }

  func testServerActionsFollowTheirOwnAuthAndTheirRoutesTrust() async throws {
    let none = try await send(
      "https://app.example.com/api/ping", codes: [200], kind: .serverAction)
    XCTAssertEqual(none, [nil])
    let session = try await send(
      "https://app.example.com/api/pay", codes: [200], kind: .serverAction, endpointAuth: 3)
    XCTAssertEqual(session, ["Bearer old"])
    XCTAssertEqual(provider.asked.last?.kind, .session)
    let untrusted = try await send(
      "https://app.example.com/api/pay", codes: [200], kind: .serverAction,
      trust: .untrusted(route: "/x", allowedRpc: []), endpointAuth: 2)
    XCTAssertEqual(untrusted, [nil])
  }

  func testSessionsDisabledPoliciesAndNoProviderSendNothing() async throws {
    let inSession = try await send(
      "https://app.example.com/home", codes: [200],
      trust: RouteTrust(isTrusted: true, sessionOrigin: "https://other.example"))
    XCTAssertEqual(inSession, [nil])

    Auth.shared.policy = ClientAuthPolicy(enabled: false, mode: .bearer, origins: [])
    let disabled = try await send("https://app.example.com/home", codes: [200])
    XCTAssertEqual(disabled, [nil])

    Auth.shared.policy = ClientAuthPolicy(enabled: true, mode: .bearer, origins: [])
    Auth.shared.provider = nil
    let noProvider = try await send("https://app.example.com/home", codes: [200])
    XCTAssertEqual(noProvider, [nil])
    XCTAssertTrue(provider.asked.isEmpty)
  }

  func testCredentialsNeverPrintTheirValues() {
    XCTAssertFalse(Credential.bearer("secret").description.contains("secret"))
    let multi = Credential(
      headers: [
        "Authorization": "Bearer test_oauth_SECRET_ACCESS_TOKEN",
        "Cookie": "SID=SECRET_COOKIE_VALUE",
      ],
      expiresAt: Date(timeIntervalSince1970: 1_700_000_000)
    )
    XCTAssertFalse(multi.description.contains("SECRET"))
  }

  func testOidcPkceS256VectorAndAuthorizationUrlAndSnapshotRedaction() async {
    // RFC 7636 Appendix B test vector:
    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    XCTAssertEqual(
      OidcCredentialProvider.pkceCodeChallengeS256(verifier),
      "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    )

    let secretToken = "test_oauth_IOS_SECRET_BEARER_TOKEN"
    let ada = AuthAccountInfo(
      id: "u_ada",
      displayName: "Ada Lovelace",
      email: "ada@example.com",
      avatarUrl: "https://example.com/ada.png"
    )
    let grace = AuthAccountInfo(
      id: "u_grace",
      displayName: "Grace Hopper",
      email: "grace@example.com"
    )
    let oidc = OidcCredentialProvider(
      issuer: "https://accounts.example.com/",
      clientId: "ios_client_1",
      scopes: ["openid", "profile", "email"],
      redirectUri: "https://app.example.com/oauth/callback",
      initialAccount: ada,
      initialAccounts: [ada, grace],
      tokenSupplier: { (token: secretToken, expiresAt: nil) }
    )

    let authUrl = oidc.buildAuthorizationUrl(
      codeVerifier: verifier,
      state: "st_42",
      loginHint: "ada@example.com"
    )
    XCTAssertTrue(
      authUrl.contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"))
    XCTAssertTrue(authUrl.contains("code_challenge_method=S256"))
    XCTAssertTrue(authUrl.contains("login_hint=ada%40example.com"))

    let cred = await oidc.credential(
      for: CredentialRequest(origin: "https://app.example.com", kind: .bearer))
    XCTAssertEqual(cred?.headers["Authorization"], "Bearer \(secretToken)")
    XCTAssertFalse(String(describing: cred).contains(secretToken))

    final class SnapshotBox: @unchecked Sendable {
      var items: [AuthSnapshot] = []
    }
    let observedSnapshots = SnapshotBox()
    let unsub = oidc.observe { snap in
      observedSnapshots.items.append(snap)
    }
    XCTAssertEqual(observedSnapshots.items.last?.status, "signed_in")
    XCTAssertEqual(observedSnapshots.items.last?.account?.id, "u_ada")

    let switchRes = await oidc.switchAccount(accountId: "u_grace")
    XCTAssertEqual(switchRes, .success(grace))
    XCTAssertEqual(observedSnapshots.items.last?.account?.id, "u_grace")

    let signOutRes = await oidc.signOut()
    XCTAssertEqual(signOutRes, .success(nil))
    XCTAssertEqual(observedSnapshots.items.last?.status, "signed_out")
    XCTAssertNil(observedSnapshots.items.last?.account)

    for snap in observedSnapshots.items {
      XCTAssertFalse(snap.toJson().contains(secretToken))
    }
    unsub()
  }
}
