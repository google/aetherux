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
import SwiftProtobuf
import XCTest

@testable import AetherUXSdk

/// Pins `ClientProtocol.swift` -- the SDK's protobuf-free readers and writers -- against the
/// generated SwiftProtobuf types.
///
/// Each read test serializes a generated message, decodes it with the SDK's `Client*` type (Rust
/// UPB parse, cursor, Swift reader) and compares field for field, so a reader that drifts from its
/// writer in `core/src/cursor_codec.rs` / `core/src/proto_cursor.rs` fails here. The write test
/// goes the other way: `ClientPluginResult.serializedData()` must parse as the generated message.
final class ClientProtocolTests: XCTestCase {

  // MARK: - Helpers

  private func lit(_ s: String) -> Aetherux_Protocol_LiteralValue {
    var v = Aetherux_Protocol_LiteralValue()
    v.stringValue = s
    return v
  }

  private func ident(_ name: String) -> Google_Api_Expr_V1alpha1_Expr {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.identExpr.name = name
    return e
  }

  private func select(_ operand: Google_Api_Expr_V1alpha1_Expr, _ field: String)
    -> Google_Api_Expr_V1alpha1_Expr
  {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.selectExpr.operand = operand
    e.selectExpr.field = field
    return e
  }

  private func setState(_ key: String, _ value: String) -> Aetherux_Protocol_Command {
    var p = Aetherux_Protocol_SetStateParams()
    p.key = key
    p.value = lit(value)
    var c = Aetherux_Protocol_Command()
    c.type = .setState
    c.setStateParams = p
    return c
  }

  // MARK: - Commands and actions

  func testCommandDecodesNestedPayloads() throws {
    var server = Aetherux_Protocol_ServerActionParams()
    server.url = "/api/save"
    server.params = ["id": lit("42")]
    server.targetStateKey = "result"
    server.onSuccess = [setState("saved", "yes")]
    server.onError = [setState("saved", "no")]
    server.errorStateKey = "err"
    server.optimisticState = ident("pending")
    server.rollbackOnError = true
    server.rollbackID = "rb1"
    server.mobileTransport = .grpc
    server.grpcPath = "/acme.Saver/Save"
    server.endpointOrigin = "https://grpc.example.test"
    server.timeoutMs = 1500
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .serverAction
    cmd.serverActionParams = server

    let decoded = try ClientCommand(serializedBytes: cmd.serializedData())
    XCTAssertEqual(decoded.type, .serverAction)
    let p = decoded.serverActionParams
    XCTAssertEqual(p.url, "/api/save")
    XCTAssertEqual(p.params["id"]?.stringValue, "42")
    XCTAssertEqual(p.targetStateKey, "result")
    XCTAssertEqual(p.onSuccess.map(\.setStateParams.key), ["saved"])
    XCTAssertEqual(p.onSuccess.first?.setStateParams.value.stringValue, "yes")
    XCTAssertEqual(p.onError.first?.setStateParams.value.stringValue, "no")
    XCTAssertEqual(p.errorStateKey, "err")
    XCTAssertTrue(p.hasOptimisticState)
    XCTAssertEqual(p.optimisticState.rawBytes, try ident("pending").serializedData())
    XCTAssertTrue(p.rollbackOnError)
    XCTAssertEqual(p.rollbackID, "rb1")
    XCTAssertEqual(p.mobileTransport, 2)
    XCTAssertEqual(p.grpcPath, "/acme.Saver/Save")
    XCTAssertEqual(p.endpointOrigin, "https://grpc.example.test")
    XCTAssertEqual(p.timeoutMs, 1500)

    // A command nested two deep (DELAYED -> NAVIGATE) keeps its own payload.
    var nav = Aetherux_Protocol_NavigateParams()
    nav.screenID = "/next"
    nav.replace = true
    nav.historyDelta = -2
    nav.transition = .slideRight
    var navCmd = Aetherux_Protocol_Command()
    navCmd.type = .navigate
    navCmd.navigateParams = nav
    var delayed = Aetherux_Protocol_DelayedCommandParams()
    delayed.delayMs = 250
    delayed.command = navCmd
    var outer = Aetherux_Protocol_Command()
    outer.type = .delayed
    outer.delayedCommandParams = delayed

    let decodedOuter = try ClientCommand(serializedBytes: outer.serializedData())
    XCTAssertEqual(decodedOuter.type, .delayed)
    XCTAssertEqual(decodedOuter.delayedCommandParams.delayMs, 250)
    XCTAssertTrue(decodedOuter.delayedCommandParams.hasCommand)
    let inner = decodedOuter.delayedCommandParams.command
    XCTAssertEqual(inner.type, .navigate)
    XCTAssertEqual(inner.navigateParams.screenID, "/next")
    XCTAssertTrue(inner.navigateParams.replace)
    XCTAssertEqual(inner.navigateParams.historyDelta, -2)
    XCTAssertEqual(inner.navigateParams.transition, .slideRight)
    XCTAssertFalse(inner.navigateParams.hasScreenIDExpr)
  }

  func testActionDecodesEveryField() throws {
    var action = Aetherux_Protocol_Action()
    action.trigger = "onTap"
    action.commands = [setState("a", "1"), setState("b", "2")]
    action.scriptPayload = "doThing()"
    action.debounceMs = 30
    action.throttleMs = 40

    let decoded = try ClientAction(serializedBytes: action.serializedData())
    XCTAssertEqual(decoded.trigger, "onTap")
    XCTAssertEqual(decoded.commands.map(\.setStateParams.key), ["a", "b"])
    XCTAssertEqual(decoded.scriptPayload, "doThing()")
    XCTAssertEqual(decoded.debounceMs, 30)
    XCTAssertEqual(decoded.throttleMs, 40)
  }

  func testLiteralValueDecodesNestedListsAndStructs() throws {
    var inner = Aetherux_Protocol_LiteralValue()
    inner.intValue = -7
    var list = Aetherux_Protocol_LiteralValue()
    list.listValue.items = [lit("x"), inner]
    var flag = Aetherux_Protocol_LiteralValue()
    flag.boolValue = false
    var value = Aetherux_Protocol_LiteralValue()
    value.structValue.fields = ["list": list, "flag": flag]

    let decoded = try ClientLiteralValue(serializedBytes: value.serializedData())
    XCTAssertTrue(decoded.hasStructValue)
    XCTAssertFalse(decoded.hasStringValue)
    let fields = decoded.structValue.fields
    XCTAssertEqual(fields.count, 2)
    XCTAssertEqual(fields["list"]?.listValue.items.first?.stringValue, "x")
    XCTAssertEqual(fields["list"]?.listValue.items.last?.intValue, -7)
    // Explicit presence survives: a `false` bool is set, not absent.
    XCTAssertEqual(fields["flag"]?.hasBoolValue, true)
    XCTAssertEqual(fields["flag"]?.boolValue, false)
  }

  func testExprDecodesTheKindsTheRendererInspects() throws {
    // Identifier.
    let a = try ClientExpr(serializedBytes: ident("count").serializedData())
    guard case .identExpr(let id)? = a.exprKind else {
      return XCTFail("\(String(describing: a.exprKind))")
    }
    XCTAssertEqual(id.name, "count")

    // Select chain `user.profile.name`.
    let chain = select(select(ident("user"), "profile"), "name")
    let b = try ClientExpr(serializedBytes: chain.serializedData())
    guard case .selectExpr(let s)? = b.exprKind else { return XCTFail() }
    XCTAssertEqual(s.field, "name")
    guard case .selectExpr(let s2)? = s.operand.exprKind else { return XCTFail() }
    XCTAssertEqual(s2.field, "profile")
    guard case .identExpr(let root)? = s2.operand.exprKind else { return XCTFail() }
    XCTAssertEqual(root.name, "user")

    // Call with a target and constant args.
    var call = Google_Api_Expr_V1alpha1_Expr()
    call.callExpr.target = ident("s")
    call.callExpr.function = "startsWith"
    var arg = Google_Api_Expr_V1alpha1_Expr()
    arg.constExpr.stringValue = "ab"
    var n = Google_Api_Expr_V1alpha1_Expr()
    n.constExpr.int64Value = 9
    call.callExpr.args = [arg, n]
    let c = try ClientExpr(serializedBytes: call.serializedData())
    guard case .callExpr(let cc)? = c.exprKind else { return XCTFail() }
    XCTAssertEqual(cc.function, "startsWith")
    XCTAssertTrue(cc.hasTarget)
    XCTAssertEqual(cc.args.count, 2)
    XCTAssertEqual(
      cc.args[0].exprKind, try ClientExpr(serializedBytes: arg.serializedData()).exprKind)
    guard case .constExpr(let k)? = cc.args[1].exprKind else { return XCTFail() }
    XCTAssertEqual(k.constantKind, .int64Value(9))

    // A list is not inspected in Swift: `.other`, but its bytes are kept for evaluation.
    var listExpr = Google_Api_Expr_V1alpha1_Expr()
    listExpr.listExpr.elements = [ident("x")]
    let d = try ClientExpr(serializedBytes: listExpr.serializedData())
    XCTAssertEqual(d.exprKind, .other)
    XCTAssertEqual(d.rawBytes, try listExpr.serializedData())
    XCTAssertEqual(try d.serializedData(), try listExpr.serializedData())

    // Identity is the serialized bytes.
    XCTAssertEqual(a, try ClientExpr(serializedBytes: ident("count").serializedData()))
    XCTAssertNotEqual(a, b)
  }

  // MARK: - Plugin calls and results

  func testPluginCallDecodesRequests() throws {
    var push = Aetherux_Protocol_PluginCall()
    push.callbackID = "cb1"
    push.routerPush.path = "/detail"
    push.routerPush.transition = .zoom
    let p = try ClientPluginCall(serializedBytes: push.serializedData())
    XCTAssertEqual(p.callbackID, "cb1")
    guard case .routerPush(let r)? = p.request else { return XCTFail() }
    XCTAssertEqual(r.path, "/detail")
    XCTAssertEqual(r.transition, .zoom)

    var fetch = Aetherux_Protocol_PluginCall()
    fetch.httpFetch.url = "https://example.com/x"
    fetch.httpFetch.method = "POST"
    fetch.httpFetch.headers = ["A": "1", "B": "2"]
    fetch.httpFetch.body = "{}"
    fetch.httpFetch.timeoutMs = 5000
    fetch.httpFetch.maxBytes = 1024
    fetch.httpFetch.requestID = "fetch_1"
    fetch.httpFetch.cacheMode = "no-store"
    var secretRef = Aetherux_Protocol_SecretHeaderRef()
    secretRef.headerName = "Authorization"
    secretRef.secretKey = "openai"
    secretRef.prefix = "Bearer "
    fetch.httpFetch.secretHeaders = [secretRef]
    let f = try ClientPluginCall(serializedBytes: fetch.serializedData())
    guard case .httpFetch(let h)? = f.request else { return XCTFail() }
    XCTAssertEqual(h.url, "https://example.com/x")
    XCTAssertEqual(h.method, "POST")
    XCTAssertEqual(h.headers, ["A": "1", "B": "2"])
    XCTAssertEqual(h.body, "{}")
    XCTAssertEqual(h.timeoutMs, 5000)
    XCTAssertEqual(h.maxBytes, 1024)
    XCTAssertEqual(h.requestID, "fetch_1")
    XCTAssertEqual(h.cacheMode, "no-store")
    XCTAssertEqual(h.secretHeaders.count, 1)
    XCTAssertEqual(h.secretHeaders[0].headerName, "Authorization")
    XCTAssertEqual(h.secretHeaders[0].secretKey, "openai")
    XCTAssertEqual(h.secretHeaders[0].prefix, "Bearer ")

    var ssSet = Aetherux_Protocol_PluginCall()
    ssSet.callbackID = "sec_1"
    ssSet.secureStorageSet.key = "openai"
    ssSet.secureStorageSet.value = "sk-wire-123"
    ssSet.secureStorageSet.allowedHosts = ["api.openai.com", "::1"]
    guard
      case .secureStorageSet(let ssr)? = try ClientPluginCall(
        serializedBytes: ssSet.serializedData()
      ).request
    else { return XCTFail() }
    XCTAssertEqual(ssr.key, "openai")
    XCTAssertEqual(ssr.value, "sk-wire-123")
    XCTAssertEqual(ssr.allowedHosts, ["api.openai.com", "::1"])
    XCTAssertFalse(String(describing: ssr).contains("sk-wire-123"))
    XCTAssertFalse(String(reflecting: ssr).contains("sk-wire-123"))

    var ssHas = Aetherux_Protocol_PluginCall()
    ssHas.secureStorageHas.key = "openai"
    guard
      case .secureStorageHas(let ssh)? = try ClientPluginCall(
        serializedBytes: ssHas.serializedData()
      ).request
    else { return XCTFail() }
    XCTAssertEqual(ssh.key, "openai")

    var ssRem = Aetherux_Protocol_PluginCall()
    ssRem.secureStorageRemove.key = "openai"
    guard
      case .secureStorageRemove(let ssm)? = try ClientPluginCall(
        serializedBytes: ssRem.serializedData()
      ).request
    else { return XCTFail() }
    XCTAssertEqual(ssm.key, "openai")

    let bid = "blob_11111111-2222-4333-8444-555555555555"
    var bs = Aetherux_Protocol_PluginCall()
    bs.callbackID = "blob_1"
    bs.blobStat.blobID = bid
    guard case .blobStat(let bsr)? = try ClientPluginCall(serializedBytes: bs.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(bsr.blobID, bid)

    var br = Aetherux_Protocol_PluginCall()
    br.blobRelease.blobID = bid
    guard case .blobRelease(let brr)? = try ClientPluginCall(serializedBytes: br.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(brr.blobID, bid)

    var bu = Aetherux_Protocol_PluginCall()
    bu.blobURL.blobID = bid
    guard case .blobUrl(let bur)? = try ClientPluginCall(serializedBytes: bu.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(bur.blobID, bid)

    var fp = Aetherux_Protocol_PluginCall()
    fp.filePicker.mimeTypes = ["image/png"]
    fp.filePicker.multiple = true
    fp.filePicker.returnHandles = true
    guard case .filePicker(let fpr)? = try ClientPluginCall(serializedBytes: fp.serializedData()).request
    else { return XCTFail() }
    XCTAssertTrue(fpr.returnHandles)

    var sh = Aetherux_Protocol_PluginCall()
    sh.share.title = "T"
    sh.share.blobID = bid
    guard case .share(let shr)? = try ClientPluginCall(serializedBytes: sh.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(shr.blobID, bid)

    var bhf = Aetherux_Protocol_PluginCall()
    bhf.httpFetch.url = "https://api.example.com/upload"
    bhf.httpFetch.method = "POST"
    bhf.httpFetch.responseType = "blob"
    bhf.httpFetch.bodyBlobID = bid
    var mp = Aetherux_Protocol_MultipartPart()
    mp.name = "f"
    mp.blobID = bid
    mp.filename = "a.png"
    bhf.httpFetch.bodyMultipart = [mp]
    var sub = Aetherux_Protocol_BlobSubstitution()
    sub.placeholder = "__B__"
    sub.blobID = bid
    sub.encoding = "base64"
    bhf.httpFetch.bodyBlobSubstitutions = [sub]
    guard case .httpFetch(let bhfr)? = try ClientPluginCall(serializedBytes: bhf.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(bhfr.responseType, "blob")
    XCTAssertEqual(bhfr.bodyBlobID, bid)
    XCTAssertEqual(bhfr.bodyMultipart.count, 1)
    XCTAssertEqual(bhfr.bodyMultipart[0].filename, "a.png")
    XCTAssertEqual(bhfr.bodyBlobSubstitutions.count, 1)
    XCTAssertEqual(bhfr.bodyBlobSubstitutions[0].encoding, "base64")

    var abort = Aetherux_Protocol_PluginCall()
    abort.httpAbort.requestID = "fetch_1"
    guard case .httpAbort(let a)? = try ClientPluginCall(serializedBytes: abort.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(a.requestID, "fetch_1")

    var rep = Aetherux_Protocol_PluginCall()
    rep.routerReplace.path = "/next"
    guard case .routerReplace(let rr)? = try ClientPluginCall(serializedBytes: rep.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(rr.path, "/next")

    var upd = Aetherux_Protocol_PluginCall()
    upd.routerUpdateLocation.search = "?a=1"
    upd.routerUpdateLocation.hash = "#h"
    upd.routerUpdateLocation.stateJson = "{\"k\":1}"
    upd.routerUpdateLocation.updateTitle = true
    upd.routerUpdateLocation.title = "T"
    upd.routerUpdateLocation.replace = true
    guard case .routerUpdateLocation(let ul)? = try ClientPluginCall(serializedBytes: upd.serializedData()).request
    else { return XCTFail() }
    XCTAssertEqual(ul.search, "?a=1")
    XCTAssertEqual(ul.hash, "#h")
    XCTAssertEqual(ul.stateJson, "{\"k\":1}")
    XCTAssertTrue(ul.hasTitle)
    XCTAssertEqual(ul.title, "T")
    XCTAssertTrue(ul.replace)

    var pop = Aetherux_Protocol_PluginCall()
    pop.routerPop = Aetherux_Protocol_RouterPopRequest()
    XCTAssertEqual(try ClientPluginCall(serializedBytes: pop.serializedData()).request, .routerPop)

    // A method number this build does not know is kept, not folded into BLUR.
    var method = Aetherux_Protocol_PluginCall()
    method.nodeMethod.targetNodeID = "n1"
    method.nodeMethod.method = .UNRECOGNIZED(7)
    let m = try ClientPluginCall(serializedBytes: method.serializedData())
    guard case .nodeMethod(let nm)? = m.request else { return XCTFail() }
    XCTAssertEqual(nm.targetNodeID, "n1")
    XCTAssertEqual(nm.method, .UNRECOGNIZED(7))
    XCTAssertFalse(nm.hasScrollIntoView)
  }

  func testScriptExecutionResponseDecodes() throws {
    var response = Aetherux_Protocol_ScriptExecutionResponse()
    response.result = "ok"
    response.error = "warn"
    var call = Aetherux_Protocol_PluginCall()
    call.timerSet.delayMs = 1500
    response.pluginCalls = [call]
    let decoded = try ClientScriptExecutionResponse(serializedBytes: response.serializedData())
    XCTAssertEqual(decoded.result, "ok")
    XCTAssertEqual(decoded.error, "warn")
    guard case .timerSet(let t)? = decoded.pluginCalls.first?.request else { return XCTFail() }
    XCTAssertEqual(t.delayMs, 1500)
  }

  func testPluginResultEncodesEveryPayload() throws {
    let payloads: [ClientPluginResult.OneOf_Payload?] = [
      nil,
      .error("boom"),
      .ack(.pluginAckStatusDowngraded),
      .http(status: 404, body: "missing", headers: ["content-type": "text/plain"]),
      .clipboardText("copied"),
      .media(uri: "file:///a.jpg"),
      .position(latitude: 37.5, longitude: -122.25, accuracy: 3),
      .biometric(status: "success", method: "face"),
      .files([.init(uri: "u1", name: "n1"), .init(uri: "u2", name: "n2")]),
      .timerFired,
      .hostInvoke(resultJson: #"{"ok":true}"#, handled: true),
      .hostInvoke(resultJson: "", handled: false),
    ]
    for payload in payloads {
      let result = ClientPluginResult(callbackID: "cb", payload: payload)
      let proto = try Aetherux_Protocol_PluginResult(serializedBytes: result.serializedData())
      XCTAssertEqual(proto.callbackID, "cb")
      switch payload {
      case nil: XCTAssertNil(proto.payload)
      case .error(let m)?: XCTAssertEqual(proto.error, m)
      case .ack(let s)?: XCTAssertEqual(proto.ack.status.rawValue, Int(s.rawValue))
      case .http(let status, let body, let headers)?:
        XCTAssertEqual(proto.http.status, status)
        XCTAssertEqual(proto.http.body, body)
        XCTAssertEqual(proto.http.headers, headers)
      case .clipboardText(let t)?: XCTAssertEqual(proto.clipboardText.text, t)
      case .media(let uri)?: XCTAssertEqual(proto.media.uri, uri)
      case .position(let lat, let lng, let acc)?:
        XCTAssertEqual(proto.position.latitude, lat)
        XCTAssertEqual(proto.position.longitude, lng)
        XCTAssertEqual(proto.position.accuracy, acc)
      case .biometric(let status, let method)?:
        XCTAssertEqual(proto.biometric.status, status)
        XCTAssertEqual(proto.biometric.method, method)
      case .files(let files)?:
        XCTAssertEqual(proto.files.files.map(\.uri), files.map(\.uri))
        XCTAssertEqual(proto.files.files.map(\.name), files.map(\.name))
      case .timerFired?:
        guard case .timerFired? = proto.payload else { return XCTFail("\(proto)") }
      case .hostInvoke(let resultJson, let handled)?:
        guard case .hostInvoke(let resp)? = proto.payload else { return XCTFail("\(proto)") }
        XCTAssertEqual(resp.resultJson, resultJson)
        XCTAssertEqual(resp.handled, handled)
      }
    }
  }

  // MARK: - SVG

  func testSvgSceneDecodesStaticElementsAndAe2dFlag() throws {
    var rect = Aetherux_Protocol_SvgElement()
    rect.type = .rect
    var x = Google_Api_Expr_V1alpha1_Expr()
    x.constExpr.doubleValue = 4
    rect.x = x
    rect.fill = ident("color")
    var dashed = Aetherux_Protocol_SvgElement()
    dashed.type = .line
    dashed.strokeLinecap = .round
    var root = Aetherux_Protocol_SvgElement()
    root.type = .svg
    root.viewBox = "0 0 24 24"
    root.children = [rect, dashed]
    var node = Aetherux_Protocol_UINode()
    node.svgElement = root

    let scene = try ClientSvgScene(nodeBytes: node.serializedData())
    let svg = try XCTUnwrap(scene.svgElement)
    XCTAssertEqual(svg.type, .svg)
    XCTAssertEqual(svg.viewBox, "0 0 24 24")
    XCTAssertFalse(svg.needsAe2dAttributes)
    XCTAssertEqual(svg.children.count, 2)
    let r = svg.children[0]
    XCTAssertEqual(r.type, .rect)
    XCTAssertEqual(r.x?.rawBytes, try x.serializedData())
    XCTAssertNotNil(r.fill)
    XCTAssertNil(r.y)
    XCTAssertFalse(r.needsAe2dAttributes)
    // A non-default line cap is something only AE2D draws.
    XCTAssertTrue(svg.children[1].needsAe2dAttributes)

    // A node without an SVG element has an empty scene.
    var plain = Aetherux_Protocol_UINode()
    plain.id = "p"
    XCTAssertNil(try ClientSvgScene(nodeBytes: plain.serializedData()).svgElement)
  }

  func testSvgSceneDecodesHitRegionsAndHitTestPriority() throws {
    var sg = Aetherux_Protocol_SvgHitRegion()
    sg.id = "sg_outer"
    sg.kind = "subgraph"
    sg.label = "Cluster"
    sg.x = 5
    sg.y = 5
    sg.width = 90
    sg.height = 90

    var nodeBig = Aetherux_Protocol_SvgHitRegion()
    nodeBig.id = "node_big"
    nodeBig.kind = "node"
    nodeBig.label = "Big"
    nodeBig.x = 10
    nodeBig.y = 10
    nodeBig.width = 50
    nodeBig.height = 50

    var nodeSmall = Aetherux_Protocol_SvgHitRegion()
    nodeSmall.id = "node_small"
    nodeSmall.kind = "node"
    nodeSmall.label = "Small"
    nodeSmall.x = 20
    nodeSmall.y = 20
    nodeSmall.width = 10
    nodeSmall.height = 10
    nodeSmall.callback = "openSmall"
    nodeSmall.tooltip = "Small tooltip"

    var root = Aetherux_Protocol_SvgElement()
    root.type = .svg
    root.viewBox = "0 0 100 100"
    root.preserveAspectRatio = "xMidYMid meet"
    root.hitRegions = [sg, nodeBig, nodeSmall]

    var node = Aetherux_Protocol_UINode()
    node.svgElement = root

    let scene = try ClientSvgScene(nodeBytes: node.serializedData())
    let svg = try XCTUnwrap(scene.svgElement)
    XCTAssertEqual(svg.preserveAspectRatio, "xMidYMid meet")
    XCTAssertEqual(svg.hitRegions.count, 3)
    XCTAssertEqual(svg.hitRegions[2].id, "node_small")
    XCTAssertEqual(svg.hitRegions[2].callback, "openSmall")
    XCTAssertEqual(svg.hitRegions[2].tooltip, "Small tooltip")
    XCTAssertTrue(svgElementNeedsAe2d(svg, isAnimated: false))

    let viewSize = CGSize(width: 200, height: 100)
    let hitSmall = hitTestSvgRegions(
      svg.hitRegions,
      viewBox: svg.viewBox,
      preserveAspectRatio: svg.preserveAspectRatio,
      viewSize: viewSize,
      point: CGPoint(x: 75, y: 25)
    )
    XCTAssertEqual(hitSmall?.id, "node_small")

    let hitBig = hitTestSvgRegions(
      svg.hitRegions,
      viewBox: svg.viewBox,
      preserveAspectRatio: svg.preserveAspectRatio,
      viewSize: viewSize,
      point: CGPoint(x: 95, y: 45)
    )
    XCTAssertEqual(hitBig?.id, "node_big")

    let hitSg = hitTestSvgRegions(
      svg.hitRegions,
      viewBox: svg.viewBox,
      preserveAspectRatio: svg.preserveAspectRatio,
      viewSize: viewSize,
      point: CGPoint(x: 130, y: 80)
    )
    XCTAssertEqual(hitSg?.id, "sg_outer")

    let hitOutside = hitTestSvgRegions(
      svg.hitRegions,
      viewBox: svg.viewBox,
      preserveAspectRatio: svg.preserveAspectRatio,
      viewSize: viewSize,
      point: CGPoint(x: 10, y: 50)
    )
    XCTAssertNil(hitOutside)
  }

  func testSvgSceneDecodesHitRegionOutlinesAndHitTestsThem() throws {
    var diamond = Aetherux_Protocol_SvgHitRegion()
    diamond.id = "diamond"
    diamond.kind = "node"
    diamond.width = 40
    diamond.height = 40
    diamond.polygon = [20, 0, 40, 20, 20, 40, 0, 20]

    var square = Aetherux_Protocol_SvgHitRegion()
    square.id = "square"
    square.kind = "node"
    square.width = 40
    square.height = 40

    var edge = Aetherux_Protocol_SvgHitRegion()
    edge.id = "edge"
    edge.kind = "message"
    edge.x = 48
    edge.y = 48
    edge.width = 44
    edge.height = 44
    edge.polygon = [50, 50, 90, 50, 90, 90]
    edge.strokeSlop = 2

    var root = Aetherux_Protocol_SvgElement()
    root.type = .svg
    root.viewBox = "0 0 100 100"
    root.hitRegions = [square, diamond, edge]
    var node = Aetherux_Protocol_UINode()
    node.svgElement = root

    let svg = try XCTUnwrap(ClientSvgScene(nodeBytes: node.serializedData()).svgElement)
    XCTAssertEqual(svg.hitRegions[1].polygon, [20, 0, 40, 20, 20, 40, 0, 20])
    XCTAssertEqual(svg.hitRegions[2].strokeSlop, 2)
    XCTAssertEqual(svg.hitRegions[0].polygon, [])
    func hit(_ x: CGFloat, _ y: CGFloat) -> String? {
      hitTestSvgRegions(
        svg.hitRegions, viewBox: svg.viewBox, preserveAspectRatio: "",
        viewSize: CGSize(width: 100, height: 100), point: CGPoint(x: x, y: y))?.id
    }
    XCTAssertEqual(hit(20, 20), "diamond", "its outline is smaller than the square")
    XCTAssertEqual(hit(2, 2), "square", "outside the diamond")
    XCTAssertEqual(hit(70, 51.5), "edge")
    XCTAssertNil(hit(60, 80), "inside the polyline's bounds, far from it")
  }

  func testSvgSceneDecodesEdgeEndpointsAndRanksNodesOverEdges() throws {
    var node = Aetherux_Protocol_SvgHitRegion()
    node.id = "big"
    node.kind = "node"
    node.width = 90
    node.height = 90
    var edge = Aetherux_Protocol_SvgHitRegion()
    edge.id = "e1"
    edge.kind = "edge"
    edge.width = 10
    edge.height = 10
    edge.fromID = "A"
    edge.toID = "B"
    var root = Aetherux_Protocol_SvgElement()
    root.type = .svg
    root.viewBox = "0 0 100 100"
    root.hitRegions = [edge, node]
    var uiNode = Aetherux_Protocol_UINode()
    uiNode.svgElement = root
    let svg = try XCTUnwrap(ClientSvgScene(nodeBytes: uiNode.serializedData()).svgElement)
    XCTAssertEqual(svg.hitRegions[0].fromId, "A")
    XCTAssertEqual(svg.hitRegions[0].toId, "B")
    XCTAssertEqual(svg.hitRegions[0].a11yName, "A → B")
    let hit = hitTestSvgRegions(
      svg.hitRegions, viewBox: svg.viewBox, preserveAspectRatio: "",
      viewSize: CGSize(width: 100, height: 100), point: CGPoint(x: 1, y: 1))
    XCTAssertEqual(hit?.id, "big", "nodes beat edges")
  }

  // MARK: - Malformed input

  func testMalformedBytesThrowInsteadOfDecodingPartially() {
    let truncatedVarint = Data([0xFF])
    XCTAssertThrowsError(try ClientCommand(serializedBytes: truncatedVarint)) {
      XCTAssertTrue($0 is ClientProtocolDecodingError)
    }
    XCTAssertThrowsError(try ClientAction(serializedBytes: truncatedVarint))
    XCTAssertThrowsError(try ClientPluginCall(serializedBytes: truncatedVarint))
    XCTAssertThrowsError(try ClientLiteralValue(serializedBytes: truncatedVarint))
    XCTAssertThrowsError(try ClientExpr(serializedBytes: truncatedVarint))
    // Empty bytes are a valid, all-default message.
    XCTAssertEqual(try ClientCommand(serializedBytes: Data()).payload, nil)
  }
}
