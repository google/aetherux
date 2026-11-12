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

/// Agent tools on iOS (`Intents.swift` over `core/src/agent_tools.rs`).
@MainActor
final class AgentToolsTest: XCTestCase {
  private func ident(_ name: String) -> Google_Api_Expr_V1alpha1_Expr {
    var e = Google_Api_Expr_V1alpha1_Expr()
    e.identExpr.name = name
    return e
  }

  private func searchTool(form: String = "", guarded: Bool = false)
    -> Aetherux_Protocol_AgentToolDeclaration
  {
    var origin = Aetherux_Protocol_AgentToolParam()
    origin.name = "origin"
    origin.type = .string
    origin.required = true
    origin.boundStateKey = "origin"
    var cmd = Aetherux_Protocol_Command()
    cmd.type = .setState
    cmd.setStateParams.key = "searched"
    cmd.setStateParams.value.stringValue = "yes"
    var exec = Aetherux_Protocol_Action()
    exec.trigger = "onExecute"
    exec.commands = [cmd]
    var t = Aetherux_Protocol_AgentToolDeclaration()
    t.name = "search_flights"
    t.description_p = "Search for flights."
    t.parameters = [origin]
    t.onExecute = exec
    t.resultExpr = ident("origin")
    t.sourceFormNodeID = form
    if guarded { t.availabilityGuard = ident("loggedIn") }
    return t
  }

  private final class Recorder {
    var keys: [String] = []
  }

  private func applied(_ tool: Aetherux_Protocol_AgentToolDeclaration) throws -> (
    UiViewportState, StateStore, Recorder
  ) {
    let viewport = UiViewportState()
    let store = StateStore()
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "agent_tools_test_\(tool.sourceFormNodeID)"
    screen.root = root
    screen.agentTools = [tool]
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: store)
    let recorder = Recorder()
    Intents.shared.attach(
      viewportState: viewport, stateStore: store, dispatch: { _, key in recorder.keys.append(key) })
    return (viewport, store, recorder)
  }

  override func tearDown() async throws {
    Intents.shared.cancelPending("test over")
    try await super.tearDown()
  }

  func testCatalogFollowsTheGuardAndTheScreen() throws {
    let (viewport, store, _) = try applied(searchTool(guarded: true))
    var seen: [[AgentTool]] = []
    let token = Intents.shared.addListener { seen.append($0) }
    defer { Intents.shared.removeListener(token) }
    let tool = try XCTUnwrap(Intents.shared.tools.first)
    XCTAssertEqual(tool.wireName, "search_flights")
    XCTAssertFalse(tool.available)
    XCTAssertTrue(tool.parametersJson.contains("\"boundStateKey\":\"origin\""))
    store.setState(key: "loggedIn", value: "true")
    StateChangeDrain.drain(for: store).drainNow()
    XCTAssertTrue(Intents.shared.tools.first?.available ?? false)
    store.setState(key: "loggedIn", value: "false")
    StateChangeDrain.drain(for: store).drainNow()
    XCTAssertFalse(Intents.shared.tools.first?.available ?? true)
    Intents.shared.detach(viewportState: viewport)
    XCTAssertEqual(Intents.shared.tools, [])
    XCTAssertEqual(seen.last, [])
  }

  func testInvokeWritesBoundStateDispatchesAndReturnsTheResult() async throws {
    let (viewport, store, recorder) = try applied(searchTool())
    defer { Intents.shared.detach(viewportState: viewport) }
    let result = try await Intents.shared.invoke(
      tool: "search_flights", arguments: ["origin": "SFO"])
    XCTAssertEqual(result, "SFO")
    XCTAssertEqual(store.getState(key: "origin"), "SFO")
    XCTAssertEqual(recorder.keys, ["agent:search_flights:0"])
    do {
      _ = try await Intents.shared.invoke(tool: "search_flights", arguments: [:])
      XCTFail("missing argument accepted")
    } catch let e as AgentToolError {
      XCTAssertTrue(e.message.contains("Missing required argument: origin"))
    }
  }

  func testFormToolWithoutAutoSubmitWaitsForTheUsersSubmit() async throws {
    let (viewport, store, recorder) = try applied(searchTool(form: "flightForm"))
    defer { Intents.shared.detach(viewportState: viewport) }
    let call = Task { @MainActor in
      try await Intents.shared.invoke(
        tool: "search_flights", arguments: ["origin": "SFO"])
    }
    for _ in 0..<5 { await Task.yield() }
    XCTAssertEqual(store.getState(key: "origin"), "SFO")
    XCTAssertTrue(recorder.keys.isEmpty)
    store.setState(key: "origin", value: "OAK")
    Intents.shared.formSubmitted(viewportState: viewport, formId: "flightForm")
    let result = try await call.value
    XCTAssertEqual(result, "OAK")
    XCTAssertEqual(recorder.keys, ["agent:search_flights:submit:0"])
  }

  func testMalformedBuffersAreRefused() {
    XCTAssertFalse(Intents.decodeInvocation(Data()).ok)
    XCTAssertFalse(Intents.decodeInvocation(Data([1])).ok)
    XCTAssertEqual(Intents.decodeCatalog(Data([1, 0, 0, 0])), [])
    XCTAssertEqual(Intents.decodeSubmission(Data([9])).result, "")
    XCTAssertEqual(Intents.jsonObject("{\"a\":1}") as? [String: Int], ["a": 1])
    XCTAssertEqual(Intents.jsonObject("nope") as? String, "nope")
  }

  func testUnboundFormFieldIsFilledAndCollectedAfterInvoke() async throws {
    let viewport = UiViewportState()
    let store = StateStore()
    var input = Aetherux_Protocol_UINode()
    input.id = "city_in"
    input.type = .input
    input.formFieldName = "departure_city"
    var form = Aetherux_Protocol_UINode()
    form.id = "ticketForm"
    form.semanticTag = .form
    form.children = [input]
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.children = [form]
    var cityParam = Aetherux_Protocol_AgentToolParam()
    cityParam.name = "city"
    cityParam.type = .string
    cityParam.required = true
    cityParam.boundNodeID = "city_in"
    var tool = Aetherux_Protocol_AgentToolDeclaration()
    tool.name = "book_ticket"
    tool.description_p = "Book a ticket."
    tool.sourceFormNodeID = "ticketForm"
    tool.parameters = [cityParam]
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "agent_tools_unbound_form"
    screen.root = root
    screen.agentTools = [tool]
    try applySerializedLayout(
      bytes: TestLinker.link(screen), viewportState: viewport, stateStore: store)
    FormRegistry.shared.registerField(
      formId: "ticketForm", fieldName: "departure_city", nodeId: "city_in"
    ) { "" }
    Intents.shared.attach(
      viewportState: viewport, stateStore: store, dispatch: { _, _ in })
    defer {
      FormRegistry.shared.clear()
      Intents.shared.detach(viewportState: viewport)
    }

    let call = Task { @MainActor in
      try await Intents.shared.invoke(
        tool: "book_ticket", arguments: ["city": "SFO"])
    }
    for _ in 0..<5 { await Task.yield() }
    let data = collectFormData(
      formNodeId: "ticketForm",
      vp: viewport.getRawPointerOrZero(),
      stateStore: store,
      trust: .hostOwned)
    XCTAssertEqual(data["departure_city"] as? String, "SFO")
    Intents.shared.formSubmitted(viewportState: viewport, formId: "ticketForm")
    let result = try await call.value
    XCTAssertTrue(result.contains("\"city\":\"SFO\""))
  }

  func testLazySubScreensExposeToolsInMountOrderWithRootWinning() async throws {
    let rootVp = UiViewportState()
    let subVp1 = UiViewportState()
    let subVp2 = UiViewportState()
    let store = StateStore()

    var emptyRoot = Aetherux_Protocol_UIScreen()
    emptyRoot.screenID = "lazy_root_empty"
    var rootNode = Aetherux_Protocol_UINode()
    rootNode.id = "root"
    emptyRoot.root = rootNode
    try applySerializedLayout(
      bytes: TestLinker.link(emptyRoot), viewportState: rootVp, stateStore: store)

    var subTool1 = searchTool()
    subTool1.name = "lazy_search"
    var subScreen1 = Aetherux_Protocol_UIScreen()
    subScreen1.screenID = "lazy_sub_1"
    subScreen1.root = rootNode
    subScreen1.agentTools = [subTool1]
    try applySerializedLayout(
      bytes: TestLinker.link(subScreen1), viewportState: subVp1, stateStore: store)

    let rootRec = Recorder()
    let sub1Rec = Recorder()
    let sub2Rec = Recorder()
    Intents.shared.attach(
      viewportState: rootVp, stateStore: store, dispatch: { _, k in rootRec.keys.append(k) })
    defer { Intents.shared.detach(viewportState: rootVp) }
    XCTAssertEqual(Intents.shared.tools, [])

    Intents.shared.addSubViewport(
      viewportState: subVp1, stateStore: store, dispatch: { _, k in sub1Rec.keys.append(k) })
    XCTAssertEqual(Intents.shared.tools.map(\.wireName), ["lazy_search"])
    let res = try await Intents.shared.invoke(
      tool: "lazy_search", arguments: ["origin": "DEN"])
    XCTAssertEqual(res, "DEN")
    XCTAssertTrue(rootRec.keys.isEmpty)
    XCTAssertEqual(sub1Rec.keys, ["agent:lazy_search:0"])

    Intents.shared.removeSubViewport(viewportState: subVp1)
    XCTAssertEqual(Intents.shared.tools, [])

    // Duplicate wireName: root wins (even when guarded off), then mount order.
    var rootGuarded = searchTool(guarded: true)
    rootGuarded.description_p = "root_desc"
    var rootWithTool = Aetherux_Protocol_UIScreen()
    rootWithTool.screenID = "lazy_root_with_tool"
    rootWithTool.root = rootNode
    rootWithTool.agentTools = [rootGuarded]
    try applySerializedLayout(
      bytes: TestLinker.link(rootWithTool), viewportState: rootVp, stateStore: store)

    var sub1Dup = searchTool()
    sub1Dup.description_p = "sub1_desc"
    var shared1 = searchTool(form: "sharedForm")
    shared1.name = "shared_lazy"
    shared1.description_p = "first_lazy"
    var subScreenDup1 = Aetherux_Protocol_UIScreen()
    subScreenDup1.screenID = "lazy_sub_dup_1"
    subScreenDup1.root = rootNode
    subScreenDup1.agentTools = [sub1Dup, shared1]
    try applySerializedLayout(
      bytes: TestLinker.link(subScreenDup1), viewportState: subVp1, stateStore: store)

    var shared2 = searchTool(form: "sharedForm")
    shared2.name = "shared_lazy"
    shared2.description_p = "second_lazy"
    var subScreenDup2 = Aetherux_Protocol_UIScreen()
    subScreenDup2.screenID = "lazy_sub_dup_2"
    subScreenDup2.root = rootNode
    subScreenDup2.agentTools = [shared2]
    try applySerializedLayout(
      bytes: TestLinker.link(subScreenDup2), viewportState: subVp2, stateStore: store)

    Intents.shared.attach(
      viewportState: rootVp, stateStore: store, dispatch: { _, k in rootRec.keys.append(k) })
    Intents.shared.addSubViewport(
      viewportState: subVp1, stateStore: store, dispatch: { _, k in sub1Rec.keys.append(k) })
    Intents.shared.addSubViewport(
      viewportState: subVp2, stateStore: store, dispatch: { _, k in sub2Rec.keys.append(k) })

    XCTAssertEqual(
      Intents.shared.tools.map(\.wireName), ["search_flights", "shared_lazy"])
    XCTAssertEqual(Intents.shared.tools[0].description, "root_desc")
    XCTAssertFalse(Intents.shared.tools[0].available)
    XCTAssertEqual(Intents.shared.tools[1].description, "first_lazy")

    do {
      _ = try await Intents.shared.invoke(
        tool: "search_flights", arguments: ["origin": "SFO"])
      XCTFail("shadowed guarded root tool should refuse")
    } catch let e as AgentToolError {
      XCTAssertTrue(e.message.contains("not available"))
    }

    let waiting = Task { @MainActor in
      try await Intents.shared.invoke(
        tool: "shared_lazy", arguments: ["origin": "PDX"])
    }
    for _ in 0..<5 { await Task.yield() }
    // Submitting subVp2's form does not satisfy subVp1's pending call.
    Intents.shared.formSubmitted(viewportState: subVp2, formId: "sharedForm")
    for _ in 0..<3 { await Task.yield() }
    Intents.shared.removeSubViewport(viewportState: subVp1)
    do {
      _ = try await waiting.value
      XCTFail("unmounting lazy view should cancel waiting call")
    } catch let e as AgentToolError {
      XCTAssertTrue(e.message.contains("screen changed"))
    }
    XCTAssertEqual(Intents.shared.tools.last?.description, "second_lazy")

    let waiting2 = Task { @MainActor in
      try await Intents.shared.invoke(
        tool: "shared_lazy", arguments: ["origin": "SEA"])
    }
    for _ in 0..<5 { await Task.yield() }
    Intents.shared.formSubmitted(viewportState: subVp2, formId: "sharedForm")
    let sea = try await waiting2.value
    XCTAssertEqual(sea, "SEA")
    XCTAssertEqual(sub2Rec.keys, ["agent:shared_lazy:submit:0"])
  }

  private func loadAgentToolsCorpusData() throws -> Data {
    if let srcDir = ProcessInfo.processInfo.environment["TEST_SRCDIR"] {
      let enumerator = FileManager.default.enumerator(atPath: srcDir)
      while let element = enumerator?.nextObject() as? String {
        if element.hasSuffix("agent_tools_corpus.json") {
          return try Data(contentsOf: URL(fileURLWithPath: "\(srcDir)/\(element)"))
        }
      }
    }
    let bundle = Bundle(for: type(of: self))
    if let url = bundle.url(forResource: "agent_tools_corpus", withExtension: "json") {
      return try Data(contentsOf: url)
    }
    throw XCTSkip("agent_tools_corpus.json not present in runfiles")
  }

  private final class TrackedAgentCall {
    var settled = false
    var result: String?
    var error: String?
    var task: Task<Void, Never>?
  }

  func testReplaysSharedAgentToolsConformanceCorpus() async throws {
    let data = try loadAgentToolsCorpusData()
    let raw = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
    let cases = try XCTUnwrap(raw["cases"] as? [[String: Any]])
    XCTAssertGreaterThanOrEqual(cases.count, 7)

    for rawCase in cases {
      let caseId = try XCTUnwrap(rawCase["id"] as? String)
      let isTrusted = try XCTUnwrap(rawCase["is_trusted"] as? Bool)
      let trust = RouteTrust(isTrusted: isTrusted, allowedRpc: [])
      let store = StateStore()
      RouteTrustRegistry.shared.register(trust, for: store)
      FormRegistry.shared.clear()

      if let initial = rawCase["initial_state"] as? [String: String] {
        for (k, v) in initial {
          store.setState(key: k, value: v)
        }
      }

      let rootVp = UiViewportState()
      var subSlots: [String: UiViewportState] = [:]
      var pendingCalls: [String: TrackedAgentCall] = [:]

      let dispatchFor: (UiViewportState) -> Intents.Dispatch = { _ in
        return { action, key in
          handleProtoAction(
            action,
            stateStore: store,
            navigationListener: nil,
            trust: trust,
            actionKey: key)
        }
      }

      func loadIntoViewport(_ vpState: UiViewportState, pbBase64: String) throws {
        let pbData = try XCTUnwrap(Data(base64Encoded: pbBase64), "[\(caseId)] valid base64")
        try applySerializedLayout(bytes: pbData, viewportState: vpState, stateStore: store)
        RouteTrustRegistry.shared.register(trust, for: store)
      }

      defer {
        for tracked in pendingCalls.values {
          tracked.task?.cancel()
        }
        FormRegistry.shared.clear()
        for subVp in subSlots.values {
          Intents.shared.removeSubViewport(viewportState: subVp)
        }
        Intents.shared.detach(viewportState: rootVp)
        ViewportRegistry.shared.unregister(rootVp, for: store)
        RouteTrustRegistry.shared.unregister(store)
      }

      try loadIntoViewport(rootVp, pbBase64: try XCTUnwrap(rawCase["screen_pb_base64"] as? String))
      ViewportRegistry.shared.register(rootVp, for: store)
      Intents.shared.attach(
        viewportState: rootVp, stateStore: store, dispatch: dispatchFor(rootVp))
      _ = StateChangeDrain.drain(for: store).drainNow()

      let subScreens = (rawCase["sub_screens"] as? [String: [String: Any]]) ?? [:]
      let steps = try XCTUnwrap(rawCase["steps"] as? [[String: Any]])

      for (stepIdx, step) in steps.enumerated() {
        let op = try XCTUnwrap(step["op"] as? String)
        let ctx = "[\(caseId) step \(stepIdx) \(op)]"
        switch op {
        case "assert_catalog":
          _ = StateChangeDrain.drain(for: store).drainNow()
          let cat = Intents.shared.tools
          let expectedAll = (step["all_wire_names"] as? [String]) ?? []
          let expectedAvail = (step["available_wire_names"] as? [String]) ?? []
          XCTAssertEqual(cat.map(\.wireName), expectedAll, "\(ctx) all_wire_names")
          XCTAssertEqual(
            cat.filter(\.available).map(\.wireName), expectedAvail, "\(ctx) available_wire_names")
          if let expTools = step["expected_tools"] as? [[String: Any]], !expTools.isEmpty {
            XCTAssertEqual(cat.count, expTools.count, "\(ctx) expected_tools count")
            for (i, exp) in expTools.enumerated() where i < cat.count {
              let got = cat[i]
              XCTAssertEqual(got.name, exp["name"] as? String, "\(ctx) tool[\(i)].name")
              XCTAssertEqual(
                got.wireName, exp["wire_name"] as? String, "\(ctx) tool[\(i)].wireName")
              XCTAssertEqual(
                got.description, exp["description"] as? String, "\(ctx) tool[\(i)].description")
              XCTAssertEqual(
                got.available, exp["available"] as? Bool, "\(ctx) tool[\(i)].available")
              XCTAssertEqual(
                got.consequentialHint,
                (exp["consequential_hint"] as? Bool) ?? false,
                "\(ctx) tool[\(i)].consequentialHint")
              XCTAssertEqual(
                got.readOnlyHint,
                (exp["read_only_hint"] as? Bool) ?? false,
                "\(ctx) tool[\(i)].readOnlyHint")
            }
          }

        case "set_state":
          let key = try XCTUnwrap(step["key"] as? String)
          let value = try XCTUnwrap(step["value"] as? String)
          if (step["is_json"] as? Bool) == true {
            _ = store.writeGatedTypedState(
              key: key, value: value, asJson: true, source: .layoutCommand, isTrusted: true)
          } else {
            store.setState(key: key, value: value)
          }
          _ = StateChangeDrain.drain(for: store).drainNow()

        case "edit_control":
          let vpId = try XCTUnwrap(step["viewport"] as? String)
          let formId = try XCTUnwrap(step["form_id"] as? String)
          let nodeId = try XCTUnwrap(step["node_id"] as? String)
          let stateKey = (step["state_key"] as? String) ?? ""
          let implicitKey = (step["implicit_state_key"] as? String) ?? ""
          let value = try XCTUnwrap(step["value"] as? String)
          if !stateKey.isEmpty {
            _ = store.writeGatedState(
              key: stateKey, value: value, source: .layoutCommand, isTrusted: isTrusted)
          } else if !implicitKey.isEmpty {
            _ = vpId == "root" ? rootVp : subSlots[vpId]
            FormRegistry.shared.registerField(
              formId: formId, fieldName: implicitKey, nodeId: nodeId
            ) { value }
          }
          _ = StateChangeDrain.drain(for: store).drainNow()

        case "assert_state":
          let expected = try XCTUnwrap(step["expected"] as? [String: String])
          for (key, exp) in expected {
            let actual = store.getState(key: key)
            if exp == "__ABSENT__" {
              XCTAssertNil(actual, "\(ctx) expected state[\(key)] absent")
            } else {
              XCTAssertEqual(actual, exp, "\(ctx) state[\(key)]")
            }
          }

        case "invoke_ok":
          let tool = try XCTUnwrap(step["tool"] as? String)
          let argsJson = try XCTUnwrap(step["args_json"] as? String)
          let exp = try XCTUnwrap(step["expected_result"] as? String)
          let got = try await Intents.shared.invokeJson(
            tool: tool, argumentsJson: argsJson)
          _ = StateChangeDrain.drain(for: store).drainNow()
          XCTAssertEqual(got, exp, ctx)

        case "invoke_err":
          let tool = try XCTUnwrap(step["tool"] as? String)
          let argsJson = try XCTUnwrap(step["args_json"] as? String)
          let needle = try XCTUnwrap(step["expected_error_substring"] as? String)
          do {
            _ = try await Intents.shared.invokeJson(
              tool: tool, argumentsJson: argsJson)
            XCTFail("\(ctx) expected invoke_err to throw")
          } catch let e as AgentToolError {
            XCTAssertTrue(
              e.message.contains(needle), "\(ctx) expected '\(needle)' in '\(e.message)'")
          }
          _ = StateChangeDrain.drain(for: store).drainNow()

        case "start_pending_invoke":
          let callId = try XCTUnwrap(step["call_id"] as? String)
          let tool = try XCTUnwrap(step["tool"] as? String)
          let argsJson = try XCTUnwrap(step["args_json"] as? String)
          let tracked = TrackedAgentCall()
          tracked.task = Task { @MainActor in
            do {
              let r = try await Intents.shared.invokeJson(
                tool: tool, argumentsJson: argsJson)
              tracked.settled = true
              tracked.result = r
            } catch let e as AgentToolError {
              tracked.settled = true
              tracked.error = e.message
            } catch {
              tracked.settled = true
              tracked.error = "\(error)"
            }
          }
          for _ in 0..<5 { await Task.yield() }
          _ = StateChangeDrain.drain(for: store).drainNow()
          pendingCalls[callId] = tracked

        case "assert_pending":
          let callId = try XCTUnwrap(step["call_id"] as? String)
          let tracked = try XCTUnwrap(pendingCalls[callId], "\(ctx) missing call \(callId)")
          XCTAssertFalse(tracked.settled, "\(ctx) expected '\(callId)' still pending")

        case "submit_form":
          let vpId = try XCTUnwrap(step["viewport"] as? String)
          let formId = try XCTUnwrap(step["form_id"] as? String)
          if let slotVp = vpId == "root" ? rootVp : subSlots[vpId] {
            let vp = slotVp.getRawPointerOrZero()
            let formNode = upbFindById(vp: vp, id: formId)
            if formNode.isValid {
              var submitBtn: UpbNode?
              forEachFormMember(formId: formId, vp: vp) { member in
                if submitBtn == nil, member.buttonType(vp: vp) == 2 {
                  submitBtn = member
                }
              }
              if let submitBtn {
                let compCtx = SwiftUIComponentContext(
                  stateStore: store,
                  navigationListener: nil,
                  layoutCache: nil,
                  activeNamespace: "default",
                  viewportState: slotVp,
                  vp: vp,
                  parent: nil,
                  trust: trust)
                performFormButtonAction(
                  node: submitBtn, vp: vp, buttonType: .submit, context: compCtx)
              } else {
                if let submitProto = formNode.protoAction(forTrigger: "onSubmit", vp: vp) {
                  dispatchFor(slotVp)(submitProto, "\(formId):onSubmit")
                }
                Intents.shared.formSubmitted(viewportState: slotVp, formId: formId)
              }
            } else {
              Intents.shared.formSubmitted(viewportState: slotVp, formId: formId)
            }
          }
          for _ in 0..<5 { await Task.yield() }
          _ = StateChangeDrain.drain(for: store).drainNow()

        case "await_call_ok":
          let callId = try XCTUnwrap(step["call_id"] as? String)
          let exp = try XCTUnwrap(step["expected_result"] as? String)
          let tracked = try XCTUnwrap(pendingCalls[callId], "\(ctx) missing call \(callId)")
          await tracked.task?.value
          _ = StateChangeDrain.drain(for: store).drainNow()
          XCTAssertNil(tracked.error, "\(ctx) unexpected error: \(tracked.error ?? "")")
          XCTAssertEqual(tracked.result, exp, ctx)

        case "await_call_err":
          let callId = try XCTUnwrap(step["call_id"] as? String)
          let needle = try XCTUnwrap(step["expected_error_substring"] as? String)
          let tracked = try XCTUnwrap(pendingCalls[callId], "\(ctx) missing call \(callId)")
          await tracked.task?.value
          _ = StateChangeDrain.drain(for: store).drainNow()
          let err = try XCTUnwrap(tracked.error, "\(ctx) expected error")
          XCTAssertTrue(err.contains(needle), "\(ctx) expected '\(needle)' in '\(err)'")

        case "mount_sub_screen":
          let slotId = try XCTUnwrap(step["slot"] as? String)
          let subId = try XCTUnwrap(step["sub_screen_id"] as? String)
          let subPb = try XCTUnwrap(subScreens[subId]?["screen_pb_base64"] as? String)
          if let existingVp = subSlots[slotId] {
            try loadIntoViewport(existingVp, pbBase64: subPb)
            Intents.shared.addSubViewport(
              viewportState: existingVp, stateStore: store, dispatch: dispatchFor(existingVp))
          } else {
            let subVp = UiViewportState()
            try loadIntoViewport(subVp, pbBase64: subPb)
            subSlots[slotId] = subVp
            Intents.shared.addSubViewport(
              viewportState: subVp, stateStore: store, dispatch: dispatchFor(subVp))
          }
          for _ in 0..<5 { await Task.yield() }
          _ = StateChangeDrain.drain(for: store).drainNow()

        case "unmount_sub_screen":
          let slotId = try XCTUnwrap(step["slot"] as? String)
          if let subVp = subSlots.removeValue(forKey: slotId) {
            Intents.shared.removeSubViewport(viewportState: subVp)
          }
          for _ in 0..<5 { await Task.yield() }
          _ = StateChangeDrain.drain(for: store).drainNow()

        case "replace_root_screen":
          let subId = try XCTUnwrap(step["sub_screen_id"] as? String)
          let subPb = try XCTUnwrap(subScreens[subId]?["screen_pb_base64"] as? String)
          try loadIntoViewport(rootVp, pbBase64: subPb)
          Intents.shared.attach(
            viewportState: rootVp, stateStore: store, dispatch: dispatchFor(rootVp))
          for _ in 0..<5 { await Task.yield() }
          _ = StateChangeDrain.drain(for: store).drainNow()

        default:
          XCTFail("\(ctx) unhandled step op '\(op)'")
        }
      }
    }
  }
}
