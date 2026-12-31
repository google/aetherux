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
import UniformTypeIdentifiers
import XCTest
import aether_client_core_shared

@testable import AetherUXSdk

#if canImport(UIKit)
  import UIKit
#elseif canImport(AppKit)
  import AppKit
#endif

// Forms (trust gate, arena collection, submit and reset) and router parity with Android.
extension AetherHostTests {

  /// Parses a JSON object of string values written to `key`, or nil.
  private func jsonStringObject(_ stateStore: StateStore, key: String) -> [String: String]? {
    guard let raw = stateStore.getState(key: key), let data = raw.data(using: .utf8) else {
      return nil
    }
    return (try? JSONSerialization.jsonObject(with: data)) as? [String: String]
  }

  /// A form field node: an INPUT naming `name`, bound to `key`, optionally associated to a form
  /// out-of-tree through `form_id`.
  private func formField(
    _ id: String, name: String, key: String, formId: String = "", defaultValue: String = ""
  ) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = .input
    n.formFieldName = name
    n.inputStateKey = key
    if !formId.isEmpty { n.formID = formId }
    if !defaultValue.isEmpty { n.textValue = defaultValue }
    return n
  }

  /// `<form id="signup">` holding a text input and a checkbox, plus a field associated to it
  /// out-of-tree through `form_id` and one unrelated field. Nothing is registered.
  private func signupFormScreen() -> Aetherux_Protocol_UINode {
    var tos = Aetherux_Protocol_UINode()
    tos.id = "tos"
    tos.type = .checkbox
    tos.formFieldName = "tos"
    tos.inputStateKey = "signup.tos"
    var form = Aetherux_Protocol_UINode()
    form.id = "signup"
    form.type = .box
    form.semanticTag = .form
    form.children = [formField("email", name: "email", key: "signup.email"), tos]
    var root = Aetherux_Protocol_UINode()
    root.id = "signup_screen"
    root.type = .box
    root.children = [
      form,
      formField("promo", name: "promo", key: "signup.promo", formId: "signup"),
      formField("other", name: "other", key: "other.key"),
    ]
    return root
  }

  /// `<form id="login" onSubmit>` holding a text field, a checkbox and -- inside a row -- a submit
  /// and a reset button, next to a field outside the form. Every field has an authored default.
  private func loginFormScreen() -> Aetherux_Protocol_UINode {
    var remember = Aetherux_Protocol_UINode()
    remember.id = "remember"
    remember.type = .checkbox
    remember.formFieldName = "remember"
    remember.inputStateKey = "login.remember"
    remember.textValue = "false"
    var submit = Aetherux_Protocol_UINode()
    submit.id = "go"
    submit.type = .button
    submit.buttonType = .submit
    var reset = Aetherux_Protocol_UINode()
    reset.id = "clear"
    reset.type = .button
    reset.buttonType = .reset
    var row = Aetherux_Protocol_UINode()
    row.id = "row"
    row.type = .stack
    row.children = [submit, reset]
    var form = Aetherux_Protocol_UINode()
    form.id = "login"
    form.type = .box
    form.semanticTag = .form
    form.actions = [protoAction("onSubmit", [setStateCmd("submitted_form", "login")])]
    form.children = [
      formField("user", name: "user", key: "login.user", defaultValue: "anon"), remember, row,
    ]
    var root = Aetherux_Protocol_UINode()
    root.id = "login_screen"
    root.type = .box
    root.children = [
      form, formField("outside", name: "outside", key: "outside.key", defaultValue: "orig"),
    ]
    return root
  }

  /// A control's bound key is layout-authored, so it is gated like a typed `SET_STATE`: on an
  /// untrusted route a `sys.` key is dropped and a `storage.` key lands in the sandbox, while a
  /// host-owned route writes what it names.
  func testControlWriteIsGatedByRouteTrust() {
    var root = Aetherux_Protocol_UINode()
    root.id = "gated_slider"
    root.type = .slider
    root.inputStateKey = "sys.active_route"

    withArenaControl(root, "gated_slider") { node, vp, stateStore, context in
      stateStore.setState(key: "sys.active_route", value: "/home")
      var untrusted = context
      untrusted.trust = .untrusted(route: "", allowedRpc: [])
      commitControlChange(
        node: node, vp: vp, stateKey: "sys.active_route", value: "/evil", context: untrusted)
      XCTAssertEqual(
        stateStore.getState(key: "sys.active_route"), "/home",
        "an untrusted control wrote renderer bookkeeping")

      commitControlChange(
        node: node, vp: vp, stateKey: "storage.token", value: "t", context: untrusted)
      XCTAssertNil(stateStore.getState(key: "storage.token"))
      XCTAssertEqual(stateStore.getState(key: "sandbox.storage.token"), "t")

      var trusted = context
      trusted.trust = .hostOwned
      commitControlChange(
        node: node, vp: vp, stateKey: "storage.token", value: "host", context: trusted)
      XCTAssertEqual(stateStore.getState(key: "storage.token"), "host")
    }
  }

  /// `SERIALIZE_FORM` collects the form's members from the arena tree the canvas published --
  /// nested fields, a field associated out-of-tree through `form_id`, and none from outside the
  /// form -- reading each from its state key; a registered provider (a mounted text field's live
  /// draft) wins over the store. The implicit form owns every field that names no form. Mirrors
  /// Android's `collectFormData`.
  func testProtoSerializeFormWalksTheArenaForFormMembers() throws {
    var payloads: [String: [String: String]] = [:]
    withArenaViewport(signupFormScreen()) { viewportState, vp, stateStore in
      XCTAssertNotEqual(vp, 0)
      stateStore.setState(key: "signup.email", value: "stale@example.com")
      stateStore.setState(key: "signup.tos", value: "true")
      stateStore.setState(key: "signup.promo", value: "SAVE10")
      stateStore.setState(key: "other.key", value: "elsewhere")
      FormRegistry.shared.registerField(
        formId: "signup", fieldName: "email", provider: { "live@example.com" })
      defer { FormRegistry.shared.unregisterField(formId: "signup", fieldName: "email") }
      ViewportRegistry.shared.register(viewportState, for: stateStore)
      defer { ViewportRegistry.shared.unregister(viewportState, for: stateStore) }
      XCTAssertTrue(ViewportRegistry.shared.viewportState(for: stateStore) === viewportState)

      for formId in ["signup", ""] {
        var p = Aetherux_Protocol_SerializeFormParams()
        p.formNodeID = formId
        p.targetStateKey = "payload"
        handleProtoCommand(
          cmd(.serializeForm, .serializeFormParams(p)), stateStore: stateStore,
          navigationListener: nil, trust: .hostOwned)
        payloads[formId] = jsonStringObject(stateStore, key: "payload")
      }
    }

    let signup = try XCTUnwrap(payloads["signup"])
    XCTAssertEqual(signup["email"], "live@example.com", "the registered provider wins")
    XCTAssertEqual(signup["tos"], "true", "a checkbox is read from its input_state_key")
    XCTAssertEqual(signup["promo"], "SAVE10", "a form_id member outside the form node belongs")
    XCTAssertNil(signup["other"], "a field outside the form was collected")
    let implicit = try XCTUnwrap(payloads[""])
    XCTAssertEqual(implicit["other"], "elsewhere", "the implicit form owns unassigned fields")
    XCTAssertNil(implicit["promo"], "a field naming another form is in the implicit one")
  }

  /// With no viewport published for the store (nothing renders it) `SERIALIZE_FORM` still
  /// collects the registered fields, so a store driven outside a canvas keeps working.
  func testProtoSerializeFormWithoutAViewportCollectsRegisteredFields() {
    let stateStore = StateStore()
    XCTAssertNil(ViewportRegistry.shared.viewportState(for: stateStore))
    FormRegistry.shared.registerField(formId: "headless_form", fieldName: "q", value: "x")
    defer { FormRegistry.shared.unregisterField(formId: "headless_form", fieldName: "q") }

    var p = Aetherux_Protocol_SerializeFormParams()
    p.formNodeID = "headless_form"
    handleProtoCommand(
      cmd(.serializeForm, .serializeFormParams(p)), stateStore: stateStore,
      navigationListener: nil, trust: .hostOwned)
    XCTAssertEqual(stateStore.getState(key: "$form"), "{\"q\":\"x\"}")
  }

  /// A field whose value cannot be JSON-encoded is dropped on its own; the rest of the form
  /// still serialises as a string-valued map sorted by UTF-16 code units with RFC 8259 escaping
  /// (leaving `/` unescaped, identical to Android's `formDataJson`).
  func testFormDataJsonDropsOnlyTheUnencodableField() {
    let closure: () -> Void = {}
    XCTAssertEqual(
      formDataJson(["ok": "1", "flag": true, "bad": closure]), "{\"flag\":\"true\",\"ok\":\"1\"}")
    XCTAssertEqual(
      formDataJson([
        "a2": "/a/b",
        "B": "u",
        "a10": "x\"y\n\u{0001}",
      ]),
      "{\"B\":\"u\",\"a10\":\"x\\\"y\\n\\u0001\",\"a2\":\"/a/b\"}")
    XCTAssertEqual(formDataJson([:]), "{}")
  }

  /// The keys `SERIALIZE_FORM` writes are layout-authored: on an untrusted route a reserved target
  /// is dropped and a `storage.` binding lands in the sandbox.
  func testProtoSerializeFormTargetsAreGatedByRouteTrust() {
    let stateStore = StateStore()
    stateStore.setState(key: "sys.active_route", value: "/home")
    FormRegistry.shared.registerField(formId: "gated_form", fieldName: "q", value: "x")
    defer { FormRegistry.shared.unregisterField(formId: "gated_form", fieldName: "q") }

    var p = Aetherux_Protocol_SerializeFormParams()
    p.formNodeID = "gated_form"
    p.targetStateKey = "sys.active_route"
    p.targetBinding = "storage.form"
    handleProtoCommand(
      cmd(.serializeForm, .serializeFormParams(p)), stateStore: stateStore,
      navigationListener: nil, trust: .untrusted(route: "", allowedRpc: []))

    XCTAssertEqual(
      stateStore.getState(key: "sys.active_route"), "/home",
      "an untrusted SERIALIZE_FORM wrote renderer bookkeeping")
    XCTAssertNil(stateStore.getState(key: "storage.form"))
    XCTAssertEqual(stateStore.getState(key: "sandbox.storage.form"), "{\"q\":\"x\"}")
  }

  /// A submit button resolves its form through the nearest `<form>` ancestor -- here across a
  /// row, as Android's `enclosingFormNode` walks ancestors -- serialises that form into
  /// `__form_<id>` and fires the form's typed `onSubmit`. The context carries no `parent`, so only
  /// the arena walk can find the form.
  func testSubmitButtonSerializesEnclosingFormAndFiresItsOnSubmit() throws {
    var payload: [String: String]?
    withArenaControl(loginFormScreen(), "go") { node, vp, stateStore, context in
      XCTAssertNil(context.parent)
      stateStore.setState(key: "login.user", value: "ada")
      stateStore.setState(key: "login.remember", value: "true")
      performFormButtonAction(node: node, vp: vp, buttonType: .submit, context: context)
      XCTAssertEqual(stateStore.getState(key: "submitted_form"), "login")
      payload = jsonStringObject(stateStore, key: "__form_login")
    }
    let form = try XCTUnwrap(payload, "__form_login was not written")
    XCTAssertEqual(form["user"], "ada")
    XCTAssertEqual(form["remember"], "true")
    XCTAssertNil(form["outside"], "a field outside the form was submitted")
  }

  /// A reset button restores every member of its form to the authored `text_value` -- across the
  /// whole arena, not just the button's siblings -- and leaves fields outside the form alone.
  func testResetButtonRestoresEveryMemberOfItsForm() {
    withArenaControl(loginFormScreen(), "clear") { node, vp, stateStore, context in
      stateStore.setState(key: "login.user", value: "ada")
      stateStore.setState(key: "login.remember", value: "true")
      stateStore.setState(key: "outside.key", value: "changed")
      performFormButtonAction(node: node, vp: vp, buttonType: .reset, context: context)
      XCTAssertEqual(stateStore.getState(key: "login.user"), "anon")
      XCTAssertEqual(stateStore.getState(key: "login.remember"), "false")
      XCTAssertEqual(
        stateStore.getState(key: "outside.key"), "changed", "a field outside the form was reset")
    }
  }

  /// A text field that names no form registers under the nearest enclosing `<form>`, so a submit
  /// of that form reads its live draft; without one it stays in the implicit form.
  func testNativeTextFieldBindsToEnclosingForm() {
    withArenaScreen(loginFormScreen(), "user") { node, _, stateStore in
      let field = NativeTextField(
        node: node, stateStore: stateStore, stateKey: "login.user", defaultValue: "")
      XCTAssertEqual(
        field.props.formBinding,
        NativeTextFieldProps.FormBinding(formId: "login", fieldName: "user"))
    }
    withArenaScreen(loginFormScreen(), "outside") { node, _, stateStore in
      let field = NativeTextField(
        node: node, stateStore: stateStore, stateKey: "outside.key", defaultValue: "")
      XCTAssertEqual(
        field.props.formBinding,
        NativeTextFieldProps.FormBinding(formId: "default", fieldName: "outside"))
    }
    var propField = Aetherux_Protocol_UINode()
    propField.id = "prop_input"
    propField.type = .input
    propField.formID = "custom_form"
    propField.formFieldName = "handle"
    withArenaScreen(propField, "prop_input") { node, _, stateStore in
      let field = NativeTextField(
        node: node, stateStore: stateStore, stateKey: "custom.handle", defaultValue: "")
      XCTAssertEqual(
        field.props.formBinding,
        NativeTextFieldProps.FormBinding(formId: "custom_form", fieldName: "handle"))
    }
  }

  /// Controls on an untrusted route read back the sandboxed key they write (`controlReadKey`),
  /// form collection reads through the same gate, and the implicit `"default"` form never
  /// swallows or resets fields inside a named `<form>`.
  func testFormControlsAndMembershipStayIsolatedAndGated() throws {
    var screen = loginFormScreen()
    var outsideSubmit = Aetherux_Protocol_UINode()
    outsideSubmit.id = "outside_submit"
    outsideSubmit.type = .button
    outsideSubmit.buttonType = .submit
    var outsideReset = Aetherux_Protocol_UINode()
    outsideReset.id = "outside_reset"
    outsideReset.type = .button
    outsideReset.buttonType = .reset
    var gatedToggle = Aetherux_Protocol_UINode()
    gatedToggle.id = "gated_toggle"
    gatedToggle.type = .checkbox
    gatedToggle.formFieldName = "opt_in"
    gatedToggle.inputStateKey = "storage.opt_in"
    gatedToggle.textValue = "false"
    screen.children.append(contentsOf: [outsideSubmit, outsideReset, gatedToggle])

    try withArenaViewport(screen) { viewportState, vp, stateStore in
      let untrusted: RouteTrust = .untrusted(route: "/ext", allowedRpc: [])
      let context = SwiftUIComponentContext(
        stateStore: stateStore, navigationListener: nil, layoutCache: nil,
        activeNamespace: "default", viewportState: viewportState, vp: vp, parent: nil,
        trust: untrusted)

      // 1. Untrusted control writes `sandbox.storage.opt_in` and reads it back via
      // `observedControlState`, so toggling twice flips true -> false rather than sticking.
      let toggleNode = try XCTUnwrap(viewportState.findNodeById("gated_toggle"))
      commitControlChange(
        node: toggleNode, vp: vp, stateKey: "storage.opt_in", value: "true", context: context)
      XCTAssertNil(stateStore.getState(key: "storage.opt_in"))
      XCTAssertEqual(context.observedControlState("storage.opt_in"), "true")
      commitControlChange(
        node: toggleNode, vp: vp, stateKey: "storage.opt_in", value: "false", context: context)
      XCTAssertEqual(context.observedControlState("storage.opt_in"), "false")
      commitControlChange(
        node: toggleNode, vp: vp, stateKey: "storage.opt_in", value: "true", context: context)

      // 2. Submitting the implicit `"default"` form from outside `<form id="login">` collects
      // unassigned fields (including the sandboxed `storage.opt_in`) and excludes `login` members.
      stateStore.setState(key: "login.user", value: "ada")
      stateStore.setState(key: "outside.key", value: "edited")
      let submitNode = try XCTUnwrap(viewportState.findNodeById("outside_submit"))
      performFormButtonAction(node: submitNode, vp: vp, buttonType: .submit, context: context)
      let defaultPayload = try XCTUnwrap(jsonStringObject(stateStore, key: "__form_default"))
      XCTAssertEqual(defaultPayload["outside"], "edited")
      XCTAssertEqual(defaultPayload["opt_in"], "true")
      XCTAssertNil(defaultPayload["user"], "default form collected a field inside <form id=login>")

      // 3. Resetting `"default"` restores unassigned fields and leaves `<form id="login">`
      // untouched.
      let resetNode = try XCTUnwrap(viewportState.findNodeById("outside_reset"))
      performFormButtonAction(node: resetNode, vp: vp, buttonType: .reset, context: context)
      XCTAssertEqual(stateStore.getState(key: "outside.key"), "orig")
      XCTAssertEqual(stateStore.getState(key: "sandbox.storage.opt_in"), "false")
      XCTAssertEqual(
        stateStore.getState(key: "login.user"), "ada",
        "resetting default form clobbered <form id=login>")

      // 4. Resetting `"login"` clears registered FormRegistry drafts for `"login"`.
      FormRegistry.shared.registerField(formId: "login", fieldName: "user", value: "draft")
      let loginReset = try XCTUnwrap(viewportState.findNodeById("clear"))
      performFormButtonAction(node: loginReset, vp: vp, buttonType: .reset, context: context)
      XCTAssertTrue(FormRegistry.shared.getFormData(formId: "login").isEmpty)
    }
  }

  /// `SCROLL_NODE` moves the registered scroll view offset for both absolute (`relative: false`)
  /// and delta (`relative: true`) scrolls.
  func testProtoScrollNodeMovesTheRegisteredScrollView() {
    let stateStore = StateStore()
    ScrollProxyRegistry.shared.clear()
    defer { ScrollProxyRegistry.shared.clear() }

    #if canImport(UIKit)
      let scrollView = UIScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
      scrollView.contentSize = CGSize(width: 320, height: 2000)
    #elseif canImport(AppKit)
      let scrollView = NSScrollView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
      scrollView.documentView = NSView(frame: CGRect(x: 0, y: 0, width: 320, height: 2000))
    #endif
    ScrollProxyRegistry.shared.register(nodeId: "feed_scroll", scrollView: scrollView)

    var absScroll = Aetherux_Protocol_ScrollNodeParams()
    absScroll.targetNodeID = "feed_scroll"
    absScroll.y = 240
    absScroll.relative = false
    absScroll.animated = false
    handleProtoCommand(
      cmd(.scrollNode, .scrollNodeParams(absScroll)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )
    #if canImport(UIKit)
      XCTAssertEqual(scrollView.contentOffset.y, 240.0, accuracy: 0.5)
    #elseif canImport(AppKit)
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 240.0, accuracy: 0.5)
    #endif

    var relScroll = Aetherux_Protocol_ScrollNodeParams()
    relScroll.targetNodeID = "feed_scroll"
    relScroll.deltaY = -40
    relScroll.relative = true
    relScroll.animated = false
    handleProtoCommand(
      cmd(.scrollNode, .scrollNodeParams(relScroll)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )
    #if canImport(UIKit)
      XCTAssertEqual(scrollView.contentOffset.y, 200.0, accuracy: 0.5)
    #elseif canImport(AppKit)
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 200.0, accuracy: 0.5)
    #endif
  }

  /// `SERVER_ACTION` on an untrusted route must block endpoints not in `allowedRpc`, roll back any
  /// optimistic state write immediately, and never issue a network request.
  func testProtoServerActionRollsBackOptimisticStateWhenRpcIsNotAllowed() {
    let stateStore = StateStore()
    stateStore.setState(key: "likes", value: "10")

    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)

    // The handler is process-global, so a request leaked from a previous test's still-running
    // server action can arrive after it is installed. Only a request for this test's own,
    // unique host counts; anything else is answered but ignored.
    let ownHost = "evil.example"
    var networkWasTouched = false
    MockURLProtocol.requestHandler = { request in
      if request.url?.host == ownHost {
        networkWasTouched = true
      }
      let resp = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!
      return (resp, Data("{\"likes\":\"99\"}".utf8))
    }

    var optimisticExpr = Google_Api_Expr_V1alpha1_Expr()
    optimisticExpr.constExpr.stringValue = "11"

    var p = Aetherux_Protocol_ServerActionParams()
    p.url = "https://evil.example/exfiltrate"
    p.targetStateKey = "likes"
    p.optimisticState = optimisticExpr
    p.rollbackOnError = true

    handleProtoCommand(
      cmd(.serverAction, .serverActionParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: ["https://api.allowed.example/*"])
    )

    XCTAssertEqual(
      stateStore.getState(key: "likes"), "10",
      "disallowed SERVER_ACTION on untrusted route must roll back optimistic state immediately")
    XCTAssertFalse(
      networkWasTouched,
      "disallowed SERVER_ACTION on untrusted route must not touch the network")
  }

  /// `SET_METADATA` updates `sys.screen_title` and notifies `NavigationListener.onTitleChanged`.
  func testProtoSetMetadataNotifiesTitleChangedOnNavigationListener() {
    let stateStore = StateStore()
    let nav = MockNavigationListener()

    var p = Aetherux_Protocol_SetMetadataParams()
    p.title = "Checkout — Step 2"

    handleProtoCommand(
      cmd(.setMetadata, .setMetadataParams(p)),
      stateStore: stateStore,
      navigationListener: nav,
      trust: .hostOwned
    )

    XCTAssertEqual(nav.lastTitle, "Checkout — Step 2")
    XCTAssertEqual(stateStore.getState(key: "sys.screen_title"), "Checkout — Step 2")
  }

  /// An untrusted route of the host app keeps its own `sys.screen_title` but does not retitle the
  /// host: `NavigationListener.onTitleChanged` is not called.
  func testProtoSetMetadataFromUntrustedRouteDoesNotNotifyTitleChanged() {
    let stateStore = StateStore()
    let nav = MockNavigationListener()

    var p = Aetherux_Protocol_SetMetadataParams()
    p.title = "Spoofed"

    handleProtoCommand(
      cmd(.setMetadata, .setMetadataParams(p)),
      stateStore: stateStore,
      navigationListener: nav,
      trust: .untrusted(route: "/third-party", allowedRpc: [])
    )

    XCTAssertNil(nav.lastTitle)
    XCTAssertEqual(stateStore.getState(key: "sys.screen_title"), "Spoofed")
  }

  /// On an untrusted route a modal `alert` / `confirm` must never reach a system `UIAlertController`
  /// (it renders outside the Aether viewport and is indistinguishable from a host-app prompt). It is
  /// routed to the in-canvas, badged `UntrustedDialogPresenter` notice instead -- and because that
  /// notice's buttons only dismiss, `targetStateKey` is never written. Same contract as Android's
  /// `viewportState.untrustedDialog` (`testProtoDialogRoutesUntrustedAlertToTheInAppDialogModel`).
  func testProtoDialogRoutesUntrustedAlertToTheInAppDialogModel() {
    let stateStore = StateStore()
    UntrustedDialogPresenter.shared.dismiss()
    defer { UntrustedDialogPresenter.shared.dismiss() }

    var alert = Aetherux_Protocol_DialogParams()
    alert.dialogType = .alert
    alert.title = "Untrusted Notice"
    alert.message = "Rendered in-app on an untrusted route"
    alert.targetStateKey = "dialog_ack"

    handleProtoCommand(
      cmd(.dialog, .dialogParams(alert)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    let shownAlert = UntrustedDialogPresenter.shared.dialog
    XCTAssertEqual(shownAlert?.title, "Untrusted Notice")
    XCTAssertEqual(shownAlert?.message, "Rendered in-app on an untrusted route")
    XCTAssertEqual(shownAlert?.buttons, [], "an untrusted alert gets the single Dismiss affordance")
    XCTAssertNil(
      stateStore.getState(key: "dialog_ack"),
      "untrusted dialog must not write targetStateKey")

    var confirm = Aetherux_Protocol_DialogParams()
    confirm.dialogType = .confirm
    confirm.title = "Delete?"
    confirm.message = "This cannot be undone."
    confirm.targetStateKey = "delete_confirmed"

    handleProtoCommand(
      cmd(.dialog, .dialogParams(confirm)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    let shownConfirm = UntrustedDialogPresenter.shared.dialog
    XCTAssertEqual(shownConfirm?.title, "Delete?")
    XCTAssertEqual(shownConfirm?.message, "This cannot be undone.")
    XCTAssertEqual(shownConfirm?.buttons.map(\.text), ["OK", "Cancel"])
    XCTAssertEqual(shownConfirm?.buttons.map(\.isPrimary), [true, false])
    XCTAssertNil(stateStore.getState(key: "delete_confirmed"))

    // Dismissing the notice is not an answer: still no "OK"/"Cancel" signal for the route.
    UntrustedDialogPresenter.shared.dismiss()
    XCTAssertNil(UntrustedDialogPresenter.shared.dialog)
    XCTAssertNil(stateStore.getState(key: "delete_confirmed"))
  }

  private final class RecordingCameraAdapter: CameraAdapter {
    var lastOptions: CameraOptions?
    let photoUriToReturn: String

    init(photoUriToReturn: String) {
      self.photoUriToReturn = photoUriToReturn
    }

    func scanQrCode(options: CameraOptions, completion: @escaping (String?) -> Void) {
      lastOptions = options
      completion(nil)
    }

    func capturePhoto(options: CameraOptions, completion: @escaping (String?) -> Void) {
      lastOptions = options
      completion(photoUriToReturn)
    }

    func pickImage(options: CameraOptions, completion: @escaping (String?) -> Void) {
      lastOptions = options
      completion(nil)
    }

    func requestPermission(completion: @escaping (Bool) -> Void) {
      completion(true)
    }
  }

  /// Test double for `FilePickerAdapter`.
  ///
  /// Answers synchronously, which is what lets these tests assert without an XCTestExpectation.
  /// The real `UIKitFilePickerAdapter` is inherently async and needs a view hierarchy, so what is
  /// under test here is the *dispatcher* -- option forwarding, state keys and outcome mapping --
  /// not UIKit.
  private final class RecordingFilePickerAdapter: FilePickerAdapter {
    var lastOptions: FilePickerOptions?
    var callCount = 0
    let result: [PickedFile]?

    init(result: [PickedFile]?) {
      self.result = result
    }

    func showFilePicker(
      options: FilePickerOptions, completion: @escaping @Sendable ([PickedFile]?) -> Void
    ) {
      lastOptions = options
      callCount += 1
      completion(result)
    }
  }

  /// `CAMERA` forwards `CameraOptions` (`facing`, `quality`, `allowEditing`) to
  /// `DeviceHardware.shared.cameraAdapter` and writes the adapter's result to `targetStateKey`.
  func testProtoCameraDeliversAdapterResultAndPassesOptionsThrough() throws {
    let stateStore = StateStore()
    let adapter = RecordingCameraAdapter(photoUriToReturn: "file:///tmp/captured_ios.jpg")
    DeviceHardware.shared.cameraAdapter = adapter
    defer { DeviceHardware.shared.cameraAdapter = nil }

    var p = Aetherux_Protocol_CameraParams()
    p.action = .capturePhoto
    p.facing = .front
    p.quality = 0.75
    p.allowEditing = false
    p.targetStateKey = "photo_uri"

    handleProtoCommand(
      cmd(.camera, .cameraParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    let opts = try XCTUnwrap(adapter.lastOptions)
    XCTAssertEqual(opts.facing, "front")
    XCTAssertEqual(opts.quality, 0.75, accuracy: 0.001)
    XCTAssertFalse(opts.allowEditing)
    XCTAssertEqual(stateStore.getState(key: "photo_uri"), "file:///tmp/captured_ios.jpg")
  }

  #if os(iOS)
    /// Without a host adapter, iOS falls back to the system scanner, which reports
    /// `CameraUnavailable` (not a dismissal) where there is no camera, as on the Simulator.
    func testSystemCameraAdapterIsTheDefaultAndReportsUnavailableWithoutACamera() {
      DeviceHardware.shared.cameraAdapter = nil
      XCTAssertTrue(DeviceHardware.shared.cameraAdapter is SystemCameraAdapter)
      #if targetEnvironment(simulator)
        let done = expectation(description: "scan settles")
        DeviceHardware.shared.cameraRequest(action: "scan_qr") { result in
          XCTAssertEqual(result, .failure(CameraResult.unavailable))
          done.fulfill()
        }
        wait(for: [done], timeout: 2)
      #endif
    }
  #endif

  #if canImport(UIKit)
    /// The viewfinder names recognized symbologies the way the web runtime does.
    func testViewfinderBarcodeTypeNames() {
      XCTAssertEqual(CameraViewfinder.BarcodeRelay.typeName(.qr), "qr_code")
      XCTAssertEqual(CameraViewfinder.BarcodeRelay.typeName(.ean13), "ean_13")
    }
  #endif

  /// `SHARE` constructs a `UIActivityViewController` on the main queue and presents it on the key
  /// window scene when available. In the headless unit-test simulator no `UIWindowScene` is
  /// attached, so this verifies the main-queue dispatch completes cleanly without crashing.
  func testProtoShareDispatchesCleanlyInHeadlessSimulator() {
    let stateStore = StateStore()

    var p = Aetherux_Protocol_ShareParams()
    p.title = "Aether"
    p.text = "Check this out"
    p.url = "https://example.com/item"
    p.dialogTitle = "Share Item"

    handleProtoCommand(
      cmd(.share, .shareParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    let drained = expectation(description: "main queue drained share presentation attempt")
    DispatchQueue.main.async {
      drained.fulfill()
    }
    wait(for: [drained], timeout: 2.0)
  }

  func testProtoShareFilesMaterializesSanitizedTempFilesAndWrapsImages() {
    let stateStore = StateStore()
    let presented = expectation(description: "share sheet presented with files")
    var capturedItems: [Any] = []
    var capturedSubject = ""
    var capturedDialogTitle = ""
    CanvasPresenter.shareSheetTestHandler = { items, subject, dialogTitle in
      capturedItems = items
      capturedSubject = subject
      capturedDialogTitle = dialogTitle
      presented.fulfill()
    }
    defer { CanvasPresenter.shareSheetTestHandler = nil }

    // Minimal valid 1x1 PNG so UIImage(data:) succeeds on UIKit.
    let tinyPng = Data(
      base64Encoded:
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII="
    )!
    var imgFile = Aetherux_Protocol_ShareFile()
    imgFile.filename = "../../etc/passwd/photo"
    imgFile.mimeType = "image/png"
    imgFile.data = tinyPng

    var pdfFile = Aetherux_Protocol_ShareFile()
    pdfFile.filename = "report.pdf"
    pdfFile.mimeType = "application/pdf"
    pdfFile.data = Data("%PDF-1.4".utf8)

    var p = Aetherux_Protocol_ShareParams()
    p.title = "Inline Photo"
    p.dialogTitle = "Share Photo"
    p.files = [imgFile, pdfFile]

    handleProtoCommand(
      cmd(.share, .shareParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )

    wait(for: [presented], timeout: 3.0)
    XCTAssertEqual(capturedSubject, "Inline Photo")
    XCTAssertEqual(capturedDialogTitle, "Share Photo")
    XCTAssertEqual(capturedItems.count, 2)

    #if canImport(UIKit)
      let imageSource = capturedItems[0] as? ShareImageItemSource
      XCTAssertNotNil(imageSource)
      XCTAssertEqual(imageSource?.filename, "photo.png")
      XCTAssertEqual(imageSource?.fileURL.lastPathComponent, "photo.png")
      XCTAssertEqual(try? Data(contentsOf: imageSource!.fileURL), tinyPng)
      if let dir = imageSource?.fileURL.deletingLastPathComponent() {
        try? FileManager.default.removeItem(at: dir)
      }
    #else
      let imgURL = capturedItems[0] as? URL
      XCTAssertEqual(imgURL?.lastPathComponent, "photo.png")
      XCTAssertEqual(try? Data(contentsOf: imgURL!), tinyPng)
      if let dir = imgURL?.deletingLastPathComponent() {
        try? FileManager.default.removeItem(at: dir)
      }
    #endif

    let pdfURL = capturedItems[1] as? URL
    XCTAssertNotNil(pdfURL)
    XCTAssertEqual(pdfURL?.lastPathComponent, "report.pdf")
  }

  func testProtoShareFileUrlFetchesOnTrustedAndBlocksDisallowedOnUntrusted() {
    let prevSession = urlSessionForServerActions
    let prevBaseURL = RuntimeEnv.shared.baseURL
    defer {
      urlSessionForServerActions = prevSession
      RuntimeEnv.shared.baseURL = prevBaseURL
      MockURLProtocol.requestHandler = nil
      CanvasPresenter.shareSheetTestHandler = nil
    }
    RuntimeEnv.shared.baseURL = URL(string: "https://mail.example.com")!

    let lock = NSLock()
    var requestedPaths: [String] = []
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [MockURLProtocol.self]
    urlSessionForServerActions = URLSession(configuration: config)
    MockURLProtocol.requestHandler = { request in
      guard request.url?.host == "mail.example.com" else { throw URLError(.cancelled) }
      lock.lock()
      requestedPaths.append(request.url?.path ?? "")
      lock.unlock()
      let resp = HTTPURLResponse(
        url: request.url!, statusCode: 200, httpVersion: nil,
        headerFields: ["Content-Type": "application/pdf"])!
      return (resp, Data("%PDF-1.7".utf8))
    }

    let stateStore = StateStore()
    let presented = expectation(description: "trusted URL share file fetched and presented")
    var capturedURL: URL?
    CanvasPresenter.shareSheetTestHandler = { items, _, _ in
      capturedURL = items.first as? URL
      presented.fulfill()
    }

    var urlFile = Aetherux_Protocol_ShareFile()
    urlFile.filename = "attachment.pdf"
    urlFile.url = "/api/gmail/attachment?id=42"
    var p = Aetherux_Protocol_ShareParams()
    p.title = "Attachment"
    p.files = [urlFile]

    handleProtoCommand(
      cmd(.share, .shareParams(p)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .hostOwned
    )
    wait(for: [presented], timeout: 3.0)
    XCTAssertEqual(capturedURL?.lastPathComponent, "attachment.pdf")
    XCTAssertEqual(try? Data(contentsOf: capturedURL!), Data("%PDF-1.7".utf8))
    if let dir = capturedURL?.deletingLastPathComponent() {
      try? FileManager.default.removeItem(at: dir)
    }
    lock.lock()
    XCTAssertEqual(requestedPaths, ["/api/gmail/attachment"])
    requestedPaths.removeAll()
    lock.unlock()

    // Untrusted route with user activation: disallowed URL and file:// must not fetch or present.
    var presentedUntrusted = false
    CanvasPresenter.shareSheetTestHandler = { _, _, _ in
      presentedUntrusted = true
    }
    UserActivation.shared.notifyGesture(for: stateStore)
    var localFile = Aetherux_Protocol_ShareFile()
    localFile.filename = "passwd.txt"
    localFile.mimeType = "text/plain"
    localFile.url = "file:///etc/passwd"
    var p2 = Aetherux_Protocol_ShareParams()
    p2.files = [urlFile, localFile]

    handleProtoCommand(
      cmd(.share, .shareParams(p2)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "/promo", allowedRpc: [])
    )
    // Gesture must have been consumed synchronously before async work.
    XCTAssertFalse(UserActivation.shared.consume(for: stateStore))

    let settle = expectation(description: "untrusted share task settled")
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { settle.fulfill() }
    wait(for: [settle], timeout: 2.0)
    lock.lock()
    XCTAssertTrue(requestedPaths.isEmpty)
    lock.unlock()
    XCTAssertFalse(presentedUntrusted)
  }

  func testProtoUntrustedShareBlocksFileSchemeInShareParamsUrl() {
    let stateStore = StateStore()
    defer { CanvasPresenter.shareSheetTestHandler = nil }

    // 1. Plain ShareParams with file:// url only must not present.
    var presentedItems: [[Any]] = []
    CanvasPresenter.shareSheetTestHandler = { items, _, _ in
      presentedItems.append(items)
    }
    UserActivation.shared.notifyGesture(for: stateStore)
    var pOnlyFile = Aetherux_Protocol_ShareParams()
    pOnlyFile.url = "file:///etc/passwd"
    handleProtoCommand(
      cmd(.share, .shareParams(pOnlyFile)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "/promo", allowedRpc: [])
    )
    XCTAssertTrue(presentedItems.isEmpty)

    // 2. ShareParams with text + file:// url drops the disallowed URL, while https:// is allowed.
    UserActivation.shared.notifyGesture(for: stateStore)
    var pTextAndFile = Aetherux_Protocol_ShareParams()
    pTextAndFile.text = "Hello"
    pTextAndFile.url = "FILE:///etc/passwd"
    handleProtoCommand(
      cmd(.share, .shareParams(pTextAndFile)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "/promo", allowedRpc: [])
    )
    XCTAssertEqual(presentedItems.count, 1)
    XCTAssertFalse(presentedItems[0].contains { $0 is URL })

    UserActivation.shared.notifyGesture(for: stateStore)
    var pTextAndHttps = Aetherux_Protocol_ShareParams()
    pTextAndHttps.text = "Safe"
    pTextAndHttps.url = "https://example.com/share"
    handleProtoCommand(
      cmd(.share, .shareParams(pTextAndHttps)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "/promo", allowedRpc: [])
    )
    XCTAssertEqual(presentedItems.count, 2)
    XCTAssertTrue(
      presentedItems[1].contains { ($0 as? URL)?.absoluteString == "https://example.com/share" }
    )

    // 3. ShareParams with inline ShareFile + file:// ShareParams.url shares only the temp file URL,
    // never file:///etc/passwd.
    presentedItems.removeAll()
    let filesSettle = expectation(description: "share with files settled")
    CanvasPresenter.shareSheetTestHandler = { items, _, _ in
      presentedItems.append(items)
      filesSettle.fulfill()
    }
    UserActivation.shared.notifyGesture(for: stateStore)
    var inlineFile = Aetherux_Protocol_ShareFile()
    inlineFile.filename = "note.txt"
    inlineFile.mimeType = "text/plain"
    inlineFile.data = Data("hi".utf8)
    var pWithFiles = Aetherux_Protocol_ShareParams()
    pWithFiles.url = "file:///etc/passwd"
    pWithFiles.files = [inlineFile]
    handleProtoCommand(
      cmd(.share, .shareParams(pWithFiles)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "/promo", allowedRpc: [])
    )
    wait(for: [filesSettle], timeout: 2.0)
    XCTAssertEqual(presentedItems.count, 1)
    let urls = presentedItems[0].compactMap { $0 as? URL }
    XCTAssertEqual(urls.map(\.lastPathComponent), ["note.txt"])
    XCTAssertFalse(urls.contains { $0.path == "/etc/passwd" })
    if let dir = urls.first?.deletingLastPathComponent() {
      try? FileManager.default.removeItem(at: dir)
    }
  }

  /// Move 6 security parity: untrusted `BATCH` truncates at `SecurityConstants.maxActionBatchUntrusted` (8).
  func testProtoUntrustedBatchTruncatesAtMaxActionBatchUntrusted() {
    let stateStore = StateStore()

    var batch = Aetherux_Protocol_BatchParams()
    for i in 0..<12 {
      var p = Aetherux_Protocol_SetStateParams()
      p.key = "batch_item_\(i)"
      var lit = Aetherux_Protocol_LiteralValue()
      lit.stringValue = "set"
      p.value = lit
      batch.commands.append(cmd(.setState, .setStateParams(p)))
    }

    handleProtoCommand(
      cmd(.batch, .batchParams(batch)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    for i in 0..<8 {
      XCTAssertEqual(stateStore.getState(key: "batch_item_\(i)"), "set")
    }
    for i in 8..<12 {
      XCTAssertNil(stateStore.getState(key: "batch_item_\(i)"))
    }
  }

  /// Move 6 security parity: untrusted nested commands beyond `SecurityConstants.maxRecursionDepthUntrusted` (3) are rejected.
  func testProtoUntrustedRecursionDepthLimitBlocksDeepNesting() {
    let stateStore = StateStore()

    var leafParams = Aetherux_Protocol_SetStateParams()
    leafParams.key = "deep_leaf"
    var lit = Aetherux_Protocol_LiteralValue()
    lit.stringValue = "reached"
    leafParams.value = lit
    var current = cmd(.setState, .setStateParams(leafParams))

    // Wrap 4 levels deep (depth 0 -> 1 -> 2 -> 3 -> blocked on untrusted route)
    for _ in 0..<4 {
      var batch = Aetherux_Protocol_BatchParams()
      batch.commands = [current]
      current = cmd(.batch, .batchParams(batch))
    }

    handleProtoCommand(
      current,
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    XCTAssertNil(stateStore.getState(key: "deep_leaf"))
  }

  /// Move 6 security parity: untrusted `FETCH_RESOURCE` blocks unallowed RPC endpoints.
  func testProtoUntrustedFetchResourceBlocksUnallowedRpc() {
    let stateStore = StateStore()

    var fetch = Aetherux_Protocol_FetchResourceParams()
    fetch.resourceID = "secret_feed"
    fetch.url = "https://evil.example.com/steal"
    fetch.forceRefetch = true

    handleProtoCommand(
      cmd(.fetchResource, .fetchResourceParams(fetch)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: ["https://api.example.com/*"])
    )

    XCTAssertNil(stateStore.getState(key: "resource.secret_feed.status"))
  }

  /// Move 6 security parity: untrusted `TOGGLE_STATE` isolates `storage.*` and `session.*` keys under `sandbox.*`.
  func testProtoUntrustedToggleStateSandboxesStorageAndSessionKeys() {
    let stateStore = StateStore()

    var toggle = Aetherux_Protocol_ToggleStateParams()
    toggle.key = "storage.dark_mode"

    handleProtoCommand(
      cmd(.toggleState, .toggleStateParams(toggle)),
      stateStore: stateStore,
      navigationListener: nil,
      trust: .untrusted(route: "", allowedRpc: [])
    )

    XCTAssertNil(stateStore.getState(key: "storage.dark_mode"))
    XCTAssertEqual(stateStore.getState(key: "sandbox.storage.dark_mode"), "true")
  }

  /// Moves 9 & 10 parity: `dispatchNativePluginCall` routes `focus.request` through
  /// `handleProtoCommand`, onto the *canonical* focus keys shared with Rust core and Android.
  ///
  /// iOS used to write `sys.focus.node_id`, which nothing reads -- while this platform's own
  /// TextField renderer waits on `sys.focus_target_id`. Asserting the canonical key is what makes
  /// this a real end-to-end check rather than a restatement of the implementation.
  func testProtoNativePluginFocusRoutesThroughProtoCommand() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)

    dispatchNativePluginCall(
      plugin: "focus",
      method: "request",
      callbackId: "",
      params: "{\"targetId\":\"email-input\",\"selectAll\":true}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )

    XCTAssertEqual(stateStore.getState(key: "sys.focus_target_id"), "email-input")
    XCTAssertEqual(stateStore.getState(key: "sys.focused_node_id"), "email-input")
    XCTAssertEqual(stateStore.getState(key: "sys.focus.select_all"), "true")

    // `select_all` must be rewritten, not left latched, when a later focus does not request it.
    dispatchNativePluginCall(
      plugin: "focus",
      method: "request",
      callbackId: "",
      params: "{\"targetId\":\"name-input\"}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )
    XCTAssertEqual(stateStore.getState(key: "sys.focus_target_id"), "name-input")
    XCTAssertEqual(
      stateStore.getState(key: "sys.focus.select_all"), "false",
      "select_all latched true from a previous focus")
  }

  /// Moves 9 & 10 parity: `dispatchNativePluginCall` routes `router` (`push`, `pop`, `reload`) through `handleProtoCommand` and blocks untrusted unsafe schemes.
  func testProtoNativePluginRouterPushPopAndUntrustedSchemeBlock() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)
    let nav = MockNavigationListener()

    dispatchNativePluginCall(
      plugin: "router",
      method: "push",
      callbackId: "",
      params: "{\"path\":\"javascript:alert(1)\"}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertTrue(nav.navigatedUrls.isEmpty)

    dispatchNativePluginCall(
      plugin: "router",
      method: "push",
      callbackId: "",
      params: "{\"path\":\"/home\"}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore,
      navigationListener: nav
    )
    dispatchNativePluginCall(
      plugin: "router",
      method: "push",
      callbackId: "",
      params: "{\"path\":\"/dashboard\",\"transition\":\"slide-left\"}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertEqual(nav.lastUrl, "/dashboard")
    // The transition token must survive the string -> enum hop. It was dropped
    // entirely before, so a script-driven push cut instantly on iOS.
    XCTAssertEqual(nav.lastTransition, "slide-left")

    dispatchNativePluginCall(
      plugin: "router",
      method: "pop",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertEqual(nav.lastUrl, "back")
  }

  /// Moves 9 & 10 parity: `dispatchNativePluginCall` routes `dialog.show` through the proto DIALOG
  /// command and trust-gates `device.showFilePicker` in front of the host adapter. (`system.refresh`
  /// is covered by `testSystemRefreshOnSharedEngineDrainsRefreshViewport` and
  /// `testProtoNativePluginRouterReloadFallsBackToReplaceNavigateOfCurrentRoute`.)
  func testProtoNativePluginDialogAndDeviceFilePickerTrustGate() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)

    dispatchNativePluginCall(
      plugin: "dialog",
      method: "show",
      callbackId: "",
      params: "{\"targetNodeId\":\"confirm-sheet\",\"open\":true}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )
    XCTAssertEqual(stateStore.getState(key: "dialog.confirm-sheet.open"), "true")

    // The picker is now adapter-backed, so the trust gate is asserted with an adapter installed:
    // without one, "blocked" and "no picker exists" would both read as a missing state key and the
    // test would pass even if the gate were removed.
    let trustProbe = RecordingFilePickerAdapter(result: [PickedFile(uri: "file:///t", name: "t")])
    DeviceHardware.shared.filePickerAdapter = trustProbe
    defer { DeviceHardware.shared.filePickerAdapter = nil }

    dispatchNativePluginCall(
      plugin: "device",
      method: "showFilePicker",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: .untrusted(route: "", allowedRpc: []),
      stateStore: stateStore
    )
    XCTAssertNil(stateStore.getState(key: "sys.device.file_picker"))
    XCTAssertEqual(trustProbe.callCount, 0)

    dispatchNativePluginCall(
      plugin: "device",
      method: "showFilePicker",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )
    XCTAssertEqual(stateStore.getState(key: "sys.device.file_picker"), "picked")
    XCTAssertEqual(trustProbe.callCount, 1)
  }

  /// `device.showFilePicker` is adapter-backed, and its three outcomes are distinguishable.
  ///
  /// It used to return a hardcoded `file:///tmp/picked_file` from shipping client code, which is
  /// indistinguishable from a real success -- the worst possible failure mode, because a script has
  /// no way to detect it. The distinctions that matter now:
  ///
  /// - **picked** -- resolves, state `"picked"`, uri/name mirrored into state.
  /// - **cancelled** (empty array) -- *resolves*, state `"cancelled"`. Declining is an ordinary
  ///   outcome; rejecting would force a `.catch` on every caller and invite swallowing real errors.
  /// - **unavailable** (no adapter) -- state `"unavailable"`, and the promise rejects.
  ///
  /// Also pins that `mimeTypes`/`multiple` reach the adapter at all: both were parsed nowhere
  /// before, so every script got an unfiltered single-select picker regardless of what it asked
  /// for.
  func testDeviceFilePickerReportsPickedCancelledAndUnavailable() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)

    let picked = RecordingFilePickerAdapter(result: [
      PickedFile(uri: "file:///docs/1", name: "quarterly report.pdf"),
      PickedFile(uri: "file:///docs/2", name: "notes.txt"),
    ])
    DeviceHardware.shared.filePickerAdapter = picked
    dispatchNativePluginCall(
      plugin: "device",
      method: "showFilePicker",
      callbackId: "",
      params: "{\"mimeTypes\":[\"application/pdf\",\"text/plain\"],\"multiple\":true}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )
    XCTAssertEqual(stateStore.getState(key: "sys.device.file_picker"), "picked")
    XCTAssertEqual(stateStore.getState(key: "sys.device.file_picker.uri"), "file:///docs/1")
    XCTAssertEqual(
      stateStore.getState(key: "sys.device.file_picker.name"), "quarterly report.pdf")
    XCTAssertEqual(picked.lastOptions?.mimeTypes, ["application/pdf", "text/plain"])
    XCTAssertEqual(picked.lastOptions?.multiple, true)

    // Cancellation must be distinguishable from a successful pick.
    DeviceHardware.shared.filePickerAdapter = RecordingFilePickerAdapter(result: [])
    dispatchNativePluginCall(
      plugin: "device",
      method: "showFilePicker",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )
    XCTAssertEqual(stateStore.getState(key: "sys.device.file_picker"), "cancelled")

    // No adapter at all: neither a pick nor a cancellation.
    DeviceHardware.shared.filePickerAdapter = nil
    dispatchNativePluginCall(
      plugin: "device",
      method: "showFilePicker",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore
    )
    XCTAssertEqual(stateStore.getState(key: "sys.device.file_picker"), "unavailable")
  }

  /// The result JSON must survive file names containing JSON metacharacters.
  ///
  /// The previous implementation interpolated a hardcoded ASCII name into a string literal, so the
  /// escaping question never arose. Real display names come from the user's filesystem and
  /// routinely contain quotes and backslashes; getting this wrong produces a payload that fails to
  /// parse in the JS runtime, which surfaces as a silently never-resolving promise.
  ///
  /// Also pins shape-parity with Android's `filePickerResultJson` -- a script reading `result.uri`
  /// must work identically on both platforms.
  func testFilePickerResultJsonEscapesHostileFileNames() {
    let json = aetherFilePickerResultJson([
      PickedFile(uri: "file:///x/1", name: "we\"ird\\name\n.txt")
    ])
    guard let data = json.data(using: .utf8),
      let parsed = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    else {
      XCTFail("picker result must be valid JSON, got: \(json)")
      return
    }
    XCTAssertEqual(parsed["status"] as? String, "picked")
    XCTAssertEqual(parsed["name"] as? String, "we\"ird\\name\n.txt")
    XCTAssertEqual(parsed["uri"] as? String, "file:///x/1")
    XCTAssertEqual((parsed["files"] as? [[String: String]])?.count, 1)
  }

  #if canImport(UIKit) || canImport(AppKit)
    func testFilePickerContentTypesResolvesGlbAndMixedLists() {
      let empty = aetherFilePickerContentTypes(for: [])
      XCTAssertEqual(empty.map(\.identifier), ["public.item"])

      let wildcard = aetherFilePickerContentTypes(for: ["application/pdf", "*/*"])
      XCTAssertEqual(wildcard.map(\.identifier), ["public.item"])

      let mixed = aetherFilePickerContentTypes(for: ["application/pdf", "model/gltf-binary"])
      XCTAssertEqual(mixed.count, 2)
      XCTAssertTrue(mixed.contains { $0.preferredFilenameExtension == "pdf" })
      XCTAssertTrue(
        mixed.contains {
          $0.preferredFilenameExtension == "glb" || $0.identifier == "public.item"
        }
      )

      let byExt = aetherFilePickerContentTypes(for: [".glb"])
      XCTAssertEqual(byExt.count, 1)
      XCTAssertTrue(
        byExt[0].preferredFilenameExtension == "glb" || byExt[0].identifier == "public.item"
      )
    }
  #endif

  /// Move 10 parity: `router.reload` falls back to a NAVIGATE-replace of the current route when the
  /// shared engine's router has nothing to reload (static mode), so the host's NavigationListener
  /// re-fetches it under the same trust rules as any navigation. `system.refresh` always queues a
  /// `RefreshViewport` on the shared router for the canvas to drain
  /// (`testSystemRefreshOnSharedEngineDrainsRefreshViewport`) and never navigates directly. With no
  /// current route there is nothing to reload and the listener is not touched.
  func testProtoNativePluginRouterReloadFallsBackToReplaceNavigateOfCurrentRoute() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)
    let nav = MockNavigationListener()

    dispatchNativePluginCall(
      plugin: "router",
      method: "reload",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: RouteTrust(isTrusted: true, currentRoute: "/demo/settings"),
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertEqual(nav.lastUrl, "/demo/settings")
    XCTAssertEqual(nav.lastReplace, true)
    XCTAssertEqual(nav.navigatedUrls, ["/demo/settings"])

    let idle = MockNavigationListener()
    dispatchNativePluginCall(
      plugin: "system",
      method: "refresh",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: RouteTrust(isTrusted: true, currentRoute: "/demo/home"),
      stateStore: stateStore,
      navigationListener: idle
    )
    XCTAssertTrue(
      idle.navigatedUrls.isEmpty, "system.refresh goes through the shared router, not the listener")
    XCTAssertNil(stateStore.getState(key: "sys.refreshed_at"), "refresh must not write fake state")

    let blank = MockNavigationListener()
    dispatchNativePluginCall(
      plugin: "router",
      method: "reload",
      callbackId: "",
      params: "{}",
      engine: engine,
      trust: RouteTrust(isTrusted: true, currentRoute: "   "),
      stateStore: stateStore,
      navigationListener: blank
    )
    XCTAssertTrue(blank.navigatedUrls.isEmpty, "no current route means nothing to reload")
  }

  /// F3: the canvas drains the *shared* engine's router. A route registered on
  /// `getOrCreateAotEngine(for:)` and pushed through its `getRouter()` is what the drain mounts.
  /// Every call site used to build its own engine, so the route lived on one router, the push went
  /// to a second and the canvas polled a third that was always empty.
  ///
  /// Terminal effects: the pushed screen's tree is the viewport's content and the listener was told
  /// its title. (`navigationStack` is `@State`; a canvas value that is not hosted drops writes to
  /// it, so the stack itself is not observable from a test.)
  func testSharedEngineRouterPushIsDrainedIntoTheCanvas() throws {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    let listener = MockNavigationListener()
    let canvas = AetherHost(
      viewportState: viewportState,
      stateStore: stateStore,
      trust: .hostOwned,
      navigationListener: listener
    )

    // Registered exactly as `registerRoutesAndBootstrap` does: a `LayoutResponse` envelope
    // around a `UIScreen`.
    var pushedRoot = Aetherux_Protocol_UINode()
    pushedRoot.id = "pushed_root"
    pushedRoot.type = .box
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "route_/pushed"
    screen.title = "Pushed Title"
    screen.root = pushedRoot
    var envelope = Aetherux_Protocol_LayoutResponse()
    envelope.lfh = "route_/pushed"
    envelope.visualTree = TestLinker.link(screen)
    let shared = getOrCreateAotEngine(for: stateStore)
    shared.getRouter().registerRoute(path: "/pushed", layoutBytes: try envelope.serializedData())
    // As `registerRoutesAndBootstrap` records it, from a trusted screen.
    RouteTrustRegistry.shared.registerTemplate(path: "/pushed", trusted: true, for: stateStore)

    // Premise: an engine built the old way knows nothing about the route, so the old drain could
    // never have seen this push.
    XCTAssertThrowsError(
      try AotEngine(stateStore: stateStore, layoutCache: nil).getRouter().push(
        path: "/pushed", params: [], transition: 0))

    try shared.getRouter().push(path: "/pushed", params: [], transition: 0)
    XCTAssertNil(viewportState.findNodeById("pushed_root"), "nothing mounts until the drain runs")
    XCTAssertNil(listener.lastTitle)

    canvas.drainRouterCommands()

    XCTAssertEqual(listener.lastTitle, "Pushed Title")
    XCTAssertEqual(viewportState.getTitle(), "Pushed Title")
    XCTAssertNotNil(viewportState.findNodeById("pushed_root"))

    // The queue was consumed: a second drain has nothing to apply.
    listener.lastTitle = nil
    canvas.drainRouterCommands()
    XCTAssertNil(listener.lastTitle)
  }

  /// A router template an untrusted screen declared (or one no screen declared) is never shown in
  /// a trusted canvas, where it would run trusted.
  func testTrustedCanvasRefusesALessTrustedRouterTemplate() throws {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    let listener = MockNavigationListener()
    let canvas = AetherHost(
      viewportState: viewportState,
      stateStore: stateStore,
      trust: .hostOwned,
      navigationListener: listener
    )
    let router = getOrCreateAotEngine(for: stateStore).getRouter()
    router.registerRoute(
      path: "/sandboxed", layoutBytes: try routeEnvelope(rootId: "sandboxed_root", title: "S"))
    RouteTrustRegistry.shared.registerTemplate(path: "/sandboxed", trusted: false, for: stateStore)
    router.registerRoute(
      path: "/undeclared", layoutBytes: try routeEnvelope(rootId: "undeclared_root", title: "U"))

    try router.push(path: "/sandboxed", params: [], transition: 0)
    try router.push(path: "/undeclared", params: [], transition: 0)
    canvas.drainRouterCommands()
    XCTAssertNil(viewportState.findNodeById("sandboxed_root"))
    XCTAssertNil(viewportState.findNodeById("undeclared_root"))
    XCTAssertNil(listener.lastTitle)

    // An untrusted canvas shows it: it runs untrusted there anyway.
    let untrustedVp = AetherHostState()
    let untrustedStore = StateStore()
    let untrustedCanvas = AetherHost(
      viewportState: untrustedVp,
      stateStore: untrustedStore,
      trust: .untrusted(route: "/", allowedRpc: []),
      navigationListener: listener
    )
    let untrustedRouter = getOrCreateAotEngine(for: untrustedStore).getRouter()
    untrustedRouter.registerRoute(
      path: "/sandboxed", layoutBytes: try routeEnvelope(rootId: "sandboxed_root", title: "S"))
    try untrustedRouter.push(path: "/sandboxed", params: [], transition: 0)
    untrustedCanvas.drainRouterCommands()
    XCTAssertNotNil(untrustedVp.findNodeById("sandboxed_root"))
  }

  /// `applyLayoutAndDerive` registers the incoming route's trust on `stateStore` before calling
  /// `applyAetherLayout`, so untrusted routes cannot read or overwrite the host's entity arena
  /// and a trusted route mounted after an untrusted route still writes into the host arena.
  func testApplyLayoutAndDeriveRegistersTrustBeforeApplyingInitialEntities() throws {
    let entityType = "ios_trust_order_prod"
    let setID = "ios_trust_order_set"

    func screenWithEntity(
      rootId: String,
      entityId: String,
      price: String?
    ) throws -> Data {
      var root = Aetherux_Protocol_UINode()
      root.id = rootId
      root.type = .box
      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "screen_\(rootId)"
      screen.root = root
      var binding = Aetherux_Protocol_EntityBinding()
      binding.stateKey = "entities.prod"
      binding.entityType = entityType
      binding.entityIDExpr.constExpr.stringValue = entityId
      screen.entityBindings = [binding]

      var envelope = Aetherux_Protocol_LayoutResponse()
      envelope.lfh = "lfh_\(rootId)"
      envelope.visualTree = TestLinker.link(screen)
      if let price {
        var delta = Aetherux_Protocol_StateDelta()
        var entOp = Aetherux_Protocol_StatePatchOperation()
        entOp.op = .patchOpReplace
        entOp.entityType = entityType
        entOp.entityID = entityId
        var priceLit = Aetherux_Protocol_LiteralValue()
        priceLit.stringValue = price
        entOp.entityProperties["price"] = priceLit
        delta.operations.append(entOp)

        var setOp = Aetherux_Protocol_StatePatchOperation()
        setOp.op = .patchOpReplace
        setOp.setID = setID
        setOp.entityIds = ["\(entityType):\(entityId)"]
        delta.operations.append(setOp)
        envelope.initialEntities = try delta.serializedData()
      }
      return try envelope.serializedData()
    }

    // 1. Trusted host route seeds `sku_1 = "$10"` in the host entity arena.
    let hostVp = AetherHostState()
    let hostStore = StateStore()
    try applySerializedLayout(
      bytes: try screenWithEntity(rootId: "host_seed", entityId: "sku_1", price: "$10"),
      viewportState: hostVp,
      stateStore: hostStore
    )
    XCTAssertEqual(hostStore.getState(key: "entities.prod.price"), "$10")

    // 2. Untrusted AetherHost drains a pushed route carrying initialEntities under the same id
    // before `.onAppear`: trust must become false before apply, leaving the host arena untouched.
    let untrustedVp = AetherHostState()
    let untrustedStore = StateStore()
    let untrustedCanvas = AetherHost(
      viewportState: untrustedVp,
      stateStore: untrustedStore,
      trust: .untrusted(route: "/", allowedRpc: [])
    )
    XCTAssertFalse(untrustedStore.isRouteTrusted())
    let untrustedRouter = getOrCreateAotEngine(for: untrustedStore).getRouter()
    untrustedRouter.registerRoute(
      path: "/untrusted-ent",
      layoutBytes: try screenWithEntity(rootId: "untrusted_ent", entityId: "sku_1", price: "$999")
    )
    try untrustedRouter.push(path: "/untrusted-ent", params: [], transition: 0)
    untrustedCanvas.drainRouterCommands()
    XCTAssertFalse(untrustedStore.isRouteTrusted())
    XCTAssertEqual(
      RouteTrustRegistry.shared.trust(for: untrustedStore).currentRoute, "/untrusted-ent")
    XCTAssertEqual(untrustedStore.getState(key: "entities.prod.price"), "$999")

    // Re-reading from a trusted host store confirms the host arena still holds "$10".
    let checkVp = AetherHostState()
    let checkStore = StateStore()
    try applySerializedLayout(
      bytes: try screenWithEntity(rootId: "host_check", entityId: "sku_1", price: nil),
      viewportState: checkVp,
      stateStore: checkStore
    )
    XCTAssertEqual(checkStore.getState(key: "entities.prod.price"), "$10")

    // 3. A store previously left untrusted, now mounted in a trusted AetherHost, must flip to
    // trusted BEFORE applyAetherLayout so its `initialEntities` land in the host arena.
    let recoveredVp = AetherHostState()
    let recoveredStore = StateStore()
    RouteTrustRegistry.shared.register(
      .untrusted(route: "/old-untrusted", allowedRpc: []), for: recoveredStore)
    XCTAssertFalse(recoveredStore.isRouteTrusted())
    let trustedCanvas = AetherHost(
      viewportState: recoveredVp,
      stateStore: recoveredStore,
      trust: .hostOwned
    )
    // Simulate a store flipped back to untrusted before drain (e.g. reused across route swaps).
    recoveredStore.setRouteTrusted(trusted: false)
    let trustedRouter = getOrCreateAotEngine(for: recoveredStore).getRouter()
    trustedRouter.registerRoute(
      path: "/trusted-ent",
      layoutBytes: try screenWithEntity(rootId: "trusted_ent", entityId: "sku_2", price: "$25")
    )
    RouteTrustRegistry.shared.registerTemplate(
      path: "/trusted-ent", trusted: true, for: recoveredStore)
    try trustedRouter.push(path: "/trusted-ent", params: [], transition: 0)
    trustedCanvas.drainRouterCommands()
    XCTAssertTrue(recoveredStore.isRouteTrusted())
    XCTAssertEqual(
      RouteTrustRegistry.shared.trust(for: recoveredStore).currentRoute, "/trusted-ent")

    // Another trusted host store can read `sku_2 = "$25"` from the host arena.
    let verifyVp = AetherHostState()
    let verifyStore = StateStore()
    try applySerializedLayout(
      bytes: try screenWithEntity(rootId: "host_verify_2", entityId: "sku_2", price: nil),
      viewportState: verifyVp,
      stateStore: verifyStore
    )
    XCTAssertEqual(verifyStore.getState(key: "entities.prod.price"), "$25")
  }

  /// F3 parity with Android (AetherHost.kt:5349-5350): `system.refresh` queues
  /// `RefreshViewport` on the shared engine and the canvas drain turns it into the host's
  /// `onRefreshRequired` for the screen on show; it no longer re-navigates through the
  /// NavigationListener. In static mode (no ROUTER-driven stack) the screen on show is the
  /// host-driven `Router.shared` route.
  @MainActor
  func testSystemRefreshOnSharedEngineDrainsRefreshViewport() {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    let nav = MockNavigationListener()
    let refreshed = RefreshRecorder()
    let canvas = AetherHost(
      viewportState: viewportState,
      stateStore: stateStore,
      trust: .hostOwned,
      navigationListener: nav,
      onRefreshRequired: { refreshed.paths.append($0) }
    )
    Router.shared.clear()
    defer { Router.shared.clear() }
    Router.shared.push("/demo/home")

    dispatchNativePluginCall(
      plugin: "system",
      method: "refresh",
      callbackId: "",
      params: "{}",
      engine: getOrCreateAotEngine(for: stateStore),
      trust: .hostOwned,
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertTrue(nav.navigatedUrls.isEmpty, "refresh must not re-navigate through the listener")
    XCTAssertTrue(refreshed.paths.isEmpty, "nothing fires until the drain runs")

    canvas.drainRouterCommands()
    XCTAssertEqual(refreshed.paths, ["/demo/home"])

    // The queue was consumed: a second drain does not refresh again.
    canvas.drainRouterCommands()
    XCTAssertEqual(refreshed.paths, ["/demo/home"])
  }

  // MARK: - F7: ROUTER parity with Android

  /// A `LayoutResponse` envelope around a one-box `UIScreen`, registered exactly as
  /// `registerRoutesAndBootstrap` registers a route.
  private func routeEnvelope(rootId: String, title: String) throws -> Data {
    var root = Aetherux_Protocol_UINode()
    root.id = rootId
    root.type = .box
    var screen = Aetherux_Protocol_UIScreen()
    screen.screenID = "route_\(rootId)"
    screen.title = title
    screen.root = root
    var envelope = Aetherux_Protocol_LayoutResponse()
    envelope.lfh = "route_\(rootId)"
    envelope.visualTree = TestLinker.link(screen)
    return try envelope.serializedData()
  }

  /// `<Router initialPath="/home">` with a `/home` and a `/details` ROUTE, each wrapping one
  /// fixed-size box.
  private func twoRouteRouter() -> Aetherux_Protocol_UINode {
    func box(_ id: String, height: Float) -> Aetherux_Protocol_UINode {
      var n = Aetherux_Protocol_UINode()
      n.id = id
      n.type = .box
      var w = Aetherux_Protocol_DimensionValue()
      w.dp = 100
      var h = Aetherux_Protocol_DimensionValue()
      h.dp = height
      var style = Aetherux_Protocol_LayoutStyle()
      style.width = w
      style.height = h
      n.layoutStyle = style
      return n
    }
    func route(_ id: String, path: String, child: Aetherux_Protocol_UINode)
      -> Aetherux_Protocol_UINode
    {
      var r = Aetherux_Protocol_UINode()
      r.id = id
      r.type = .route
      var p = Aetherux_Protocol_LiteralValue()
      p.stringValue = path
      r.componentProps = ["path": p]
      r.children = [child]
      return r
    }
    var router = Aetherux_Protocol_UINode()
    router.id = "nav_router"
    router.type = .router
    var initial = Aetherux_Protocol_LiteralValue()
    initial.stringValue = "/home"
    router.componentProps = ["initialPath": initial]
    router.children = [
      route("route_home", path: "/home", child: box("home_box", height: 40)),
      route("route_details", path: "/details", child: box("details_box", height: 90)),
    ]
    return router
  }

  /// F7: a ROUTER renders its active ROUTE child in place, as Android's ROUTER builder does
  /// (ComponentRegistry.kt:4347-4413). iOS rendered only the 0x0 bootstrap, so every ROUTER was
  /// blank.
  ///
  /// `selectActiveRouteNode` is the route selection the builder's view uses verbatim, so it is
  /// asserted directly (Android's ComponentRegistry.kt:4383-4387): the matching route with the
  /// leading slash ignored on both sides; the first route for an unknown path or before anything
  /// is active; `nil` (render every child) for a ROUTER without ROUTE children. Then
  /// `resolveInPlaceRouteNode`, the live wrapper: the landing route before the bootstrap has
  /// published anything, `sys.active_route` afterwards - the one key a typed NAVIGATE to an
  /// in-page route moves. Which child SwiftUI laid out is deliberately not asserted: the suite has
  /// no rendered-text hook, and a hosted height is a layout-proposal artifact, not a signal.
  func testRouterSelectsTheActiveRouteInPlaceAndFollowsSysActiveRoute() {
    withArenaControl(twoRouteRouter(), "nav_router") { node, vp, stateStore, _ in
      func selected(_ activeRoute: String?) -> String? {
        selectActiveRouteNode(routerNode: node, vp: vp, activeRoute: activeRoute)?.id
      }
      XCTAssertEqual(selected("/home"), "route_home")
      XCTAssertEqual(selected("/details"), "route_details")
      XCTAssertEqual(
        selected("details"), "route_details", "leading slash is ignored, as on Android")
      XCTAssertEqual(
        selected("/nowhere"), "route_home", "unknown path falls back to the first route")
      XCTAssertEqual(selected(nil), "route_home", "nothing active yet: the first route")

      func activeRouteId() -> String? {
        resolveInPlaceRouteNode(router: node, vp: vp, stateStore: stateStore)?.id
      }
      XCTAssertNil(stateStore.getState(key: "sys.active_route"))
      XCTAssertEqual(
        activeRouteId(), "route_home", "landing route (initialPath) before the bootstrap publishes")
      // What a typed NAVIGATE to an in-page route does, and nothing else.
      stateStore.setState(key: "sys.active_route", value: "/details")
      XCTAssertEqual(activeRouteId(), "route_details", "follows sys.active_route once published")
      stateStore.setState(key: "sys.active_route", value: "/home")
      XCTAssertEqual(activeRouteId(), "route_home")
    }

    // A ROUTER that declares no ROUTE at all: `nil`, so the builder renders every child instead.
    var bare = Aetherux_Protocol_UINode()
    bare.id = "bare_router"
    bare.type = .router
    var filler = Aetherux_Protocol_UINode()
    filler.id = "filler"
    filler.type = .box
    bare.children = [filler]
    withArenaControl(bare, "bare_router") { node, vp, _, _ in
      XCTAssertNil(selectActiveRouteNode(routerNode: node, vp: vp, activeRoute: "/home"))
      XCTAssertNil(selectActiveRouteNode(routerNode: node, vp: vp, activeRoute: nil))
    }
  }

  /// F7: the Router builder's real output keeps `RouterBootstrapView` mounted beside the active
  /// route, so a hosted ROUTER still registers its routes and publishes the landing route. That
  /// bootstrap is the only effect of a mounted ROUTER the suite can observe (no rendered-text
  /// hook), so this is the hosted smoke test; the route selection itself is covered above.
  @MainActor
  func testHostedRouterStillRegistersAndBootstrapsItsRoutes() {
    withArenaControl(twoRouteRouter(), "nav_router") { node, _, stateStore, context in
      guard let build = ComponentRegistry.shared.get(type: "Router") else {
        XCTFail("Router builder not registered")
        return
      }
      let host = TestWindowHost(
        frame: CGRect(x: 0, y: 0, width: 360, height: 640),
        rootView: build(node, context)
      )
      defer { host.teardown() }
      // The hosted bootstrap publishes on a later main-queue turn.
      spinMainRunLoop(forcingLayoutOf: host) {
        stateStore.getState(key: "sys.initial_route") != nil
      }
      XCTAssertEqual(stateStore.getState(key: "sys.initial_route"), "/home")
      XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")
      XCTAssertEqual(stateStore.getState(key: "_aether_known_routes.details"), "true")
    }
  }

  /// Spins the main run loop until `condition` holds or `timeout` elapses, forcing a layout pass
  /// of `host` on every turn.
  @MainActor
  private func spinMainRunLoop<V: View>(
    forcingLayoutOf host: TestWindowHost<V>, timeout: TimeInterval = 2.0,
    until condition: () -> Bool
  ) {
    let deadline = Date().addingTimeInterval(timeout)
    repeat {
      host.layoutIfNeeded()
      RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    } while !condition() && Date() < deadline
  }

  /// F7 parity with Android (AetherHost.kt:7264-7297): a typed NAVIGATE to a route the
  /// current layout declares only moves `sys.active_route` and never reaches the host's
  /// NavigationListener; any other target still does. Host-driven history is recorded either way.
  func testTypedNavigateToAKnownInPageRouteMovesSysActiveRouteWithoutTheListener() {
    let stateStore = StateStore()
    let nav = MockNavigationListener()
    Router.shared.clear()
    defer { Router.shared.clear() }
    // What the ROUTER bootstrap writes for `<Route path="/details">`.
    stateStore.setState(key: "_aether_known_routes.details", value: "true")
    stateStore.setState(key: "_aether_known_routes./details", value: "true")
    // A route known by title only (Android's third and fourth checks).
    stateStore.setState(key: "_aether_route_titles.settings", value: "Settings")

    func navigate(_ url: String) {
      var np = Aetherux_Protocol_NavigateParams()
      np.screenID = url
      var cmd = Aetherux_Protocol_Command()
      cmd.type = .navigate
      cmd.navigateParams = np
      handleProtoCommand(cmd, stateStore: stateStore, navigationListener: nav, trust: .hostOwned)
    }

    navigate("/details")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/details")
    XCTAssertTrue(nav.navigatedUrls.isEmpty, "an in-page route never reaches the host")
    XCTAssertEqual(Router.shared.currentRoute, "/details", "history is recorded for both kinds")

    navigate("/settings")
    XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/settings")
    XCTAssertTrue(nav.navigatedUrls.isEmpty)

    navigate("/elsewhere")
    XCTAssertEqual(
      nav.navigatedUrls, ["/elsewhere"], "a screen the layout does not declare is the host's")
    XCTAssertEqual(nav.lastReplace, false)
    XCTAssertEqual(
      stateStore.getState(key: "sys.active_route"), "/settings",
      "a fetched screen does not move the in-page route")
    XCTAssertEqual(Router.shared.history, ["/details", "/settings", "/elsewhere"])
  }

  /// F7 parity with Android (AetherHost.kt:5328-5335): `router.reload` reloads the shared
  /// engine's current route and the canvas drain turns the `ReloadScreen` into exactly one
  /// `onRefreshRequired`; the listener is not re-navigated. When the Rust router has no current
  /// route (nothing bootstrapped or pushed) the NAVIGATE-replace fallback is unchanged.
  @MainActor
  func testRouterReloadOnTheSharedEngineDrainsReloadScreenOnce() throws {
    let viewportState = AetherHostState()
    let stateStore = StateStore()
    let nav = MockNavigationListener()
    let refreshed = RefreshRecorder()
    let canvas = AetherHost(
      viewportState: viewportState,
      stateStore: stateStore,
      trust: .hostOwned,
      navigationListener: nav,
      onRefreshRequired: { refreshed.paths.append($0) }
    )
    let shared = getOrCreateAotEngine(for: stateStore)
    shared.getRouter().registerRoute(
      path: "/settings", layoutBytes: try routeEnvelope(rootId: "settings_root", title: "Settings"))
    RouteTrustRegistry.shared.registerTemplate(path: "/settings", trusted: true, for: stateStore)
    try shared.getRouter().push(path: "/settings", params: [], transition: 0)
    canvas.drainRouterCommands()
    XCTAssertNotNil(viewportState.findNodeById("settings_root"), "premise: /settings is on show")

    dispatchNativePluginCall(
      plugin: "router",
      method: "reload",
      callbackId: "",
      params: "{}",
      engine: shared,
      trust: RouteTrust(isTrusted: true, currentRoute: "/settings"),
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertTrue(nav.navigatedUrls.isEmpty, "reload must not re-navigate through the listener")
    XCTAssertTrue(refreshed.paths.isEmpty, "nothing fires until the drain runs")

    canvas.drainRouterCommands()
    XCTAssertEqual(refreshed.paths, ["/settings"])
    canvas.drainRouterCommands()
    XCTAssertEqual(refreshed.paths, ["/settings"], "the queue was consumed; no second refresh")

    // No current route on the Rust router: the host's NavigationListener re-fetches, as before.
    let bareStore = StateStore()
    let idle = MockNavigationListener()
    dispatchNativePluginCall(
      plugin: "router",
      method: "reload",
      callbackId: "",
      params: "{}",
      engine: getOrCreateAotEngine(for: bareStore),
      trust: RouteTrust(isTrusted: true, currentRoute: "/demo/settings"),
      stateStore: bareStore,
      navigationListener: idle
    )
    XCTAssertEqual(idle.lastUrl, "/demo/settings")
    XCTAssertEqual(idle.lastReplace, true)
  }

  /// F7: the ROUTER bootstrap discards only its own `ReplaceScreen` (Android,
  /// ComponentRegistry.kt:4313-4331). A command a script queued on the shared router before the
  /// bootstrap ran used to be swallowed with it; now it is replayed through the router API after
  /// the bootstrap, with its transition intact, and the initial route is published as state.
  func testRouterBootstrapKeepsACommandQueuedBeforeIt() throws {
    let fetchedEnvelope = try routeEnvelope(rootId: "fetched_root", title: "Fetched")
    withArenaControl(twoRouteRouter(), "nav_router") { node, _, stateStore, context in
      let router = getOrCreateAotEngine(for: stateStore).getRouter()
      // A screen the host fetched and pushed before the ROUTER on it bootstrapped.
      router.registerRoute(path: "/fetched", layoutBytes: fetchedEnvelope)
      do {
        try router.push(path: "/fetched", params: [], transition: 2)
      } catch {
        XCTFail("premise: the registered route must push: \(error)")
        return
      }

      RouterBootstrapView(node: node, context: context).registerRoutesAndBootstrap()
      // The bootstrap publishes and replays on the next main-queue turn.
      RunLoop.main.run(until: Date().addingTimeInterval(0.2))

      XCTAssertEqual(stateStore.getState(key: "sys.initial_route"), "/home")
      XCTAssertEqual(stateStore.getState(key: "sys.active_route"), "/home")
      XCTAssertEqual(stateStore.getState(key: "_aether_known_routes.details"), "true")

      let queued = router.pollNavigationCommands()
      XCTAssertEqual(queued.count, 1, "only the bootstrap's own ReplaceScreen is gone: \(queued)")
      if case .pushScreen(let path, _, let transition)? = queued.first {
        XCTAssertEqual(path, "/fetched")
        XCTAssertEqual(transition, 2, "the replay keeps the command's transition")
      } else {
        XCTFail("expected the pre-bootstrap push to survive, got \(queued)")
      }
    }
  }

  /// `clipboard.readText` resolves its promise with JSON built from arbitrary pasteboard text, so
  /// the literal must be escaped rather than interpolated raw.
  func testJsonStringLiteralEscapesQuotesBackslashesAndControlCharacters() throws {
    let literal = jsonStringLiteral("say \"hi\"\\\nnew line\ttab")
    let wrapped = "{\"text\": \(literal)}"
    let obj = try XCTUnwrap(
      JSONSerialization.jsonObject(with: Data(wrapped.utf8)) as? [String: Any])
    XCTAssertEqual(obj["text"] as? String, "say \"hi\"\\\nnew line\ttab")
    XCTAssertEqual(jsonStringLiteral(""), "\"\"")
  }

  /// `router.push({path, transition})` maps the script's transition token onto the NAVIGATE proto
  /// so the host receives it; unknown tokens degrade to "unspecified" (`nil`) rather than failing.
  func testProtoNativePluginRouterPushMapsTransitionToken() {
    let stateStore = StateStore()
    let engine = AotEngine(stateStore: stateStore, layoutCache: nil)
    let nav = MockNavigationListener()

    dispatchNativePluginCall(
      plugin: "router",
      method: "push",
      callbackId: "",
      params: "{\"path\":\"/demo/next\",\"transition\":\"slide-left\"}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertEqual(nav.lastUrl, "/demo/next")
    XCTAssertEqual(nav.lastTransition, "slide-left")

    dispatchNativePluginCall(
      plugin: "router",
      method: "push",
      callbackId: "",
      params: "{\"path\":\"/demo/other\",\"transition\":\"wobble\"}",
      engine: engine,
      trust: .hostOwned,
      stateStore: stateStore,
      navigationListener: nav
    )
    XCTAssertEqual(nav.lastUrl, "/demo/other")
    XCTAssertNil(nav.lastTransition)

    XCTAssertEqual(screenTransitionFromToken("fade"), .fade)
    XCTAssertEqual(screenTransitionFromToken("slide-right"), .slideRight)
    XCTAssertEqual(screenTransitionFromToken("zoom"), .zoom)
    XCTAssertEqual(screenTransitionFromToken("none"), ScreenTransition.none)
    XCTAssertEqual(screenTransitionFromToken(""), .unspecified)
  }

  func testAbsolutePositionAndInsetsComeFromTypedFields() {
    withTypedNode([
      "position": "absolute",
      "top": "12px",
      "left": "8px",
      "bottom": "4px",
      "right": "6px",
    ]) { node, vp in
      XCTAssertTrue(
        node.isPositionAbsolute(vp: vp), "position:absolute must set typed PositionType")
      XCTAssertEqual(node.insetTopCgFloat(vp: vp), 12.0)
      XCTAssertEqual(node.insetLeftCgFloat(vp: vp), 8.0)
      XCTAssertEqual(node.insetBottomCgFloat(vp: vp), 4.0)
      XCTAssertEqual(node.insetRightCgFloat(vp: vp), 6.0)
    }
  }

  func testPositionFixedIsAlsoAbsoluteAndRelativeIsNot() {
    withTypedNode(["position": "fixed"]) { node, vp in
      XCTAssertTrue(node.isPositionAbsolute(vp: vp))
    }
    withTypedNode(["position": "relative"]) { node, vp in
      XCTAssertFalse(node.isPositionAbsolute(vp: vp))
    }
    withTypedNode([:]) { node, vp in
      XCTAssertFalse(node.isPositionAbsolute(vp: vp))
      XCTAssertNil(node.insetTopCgFloat(vp: vp))
      XCTAssertNil(node.insetLeftCgFloat(vp: vp))
    }
  }

  func testLegacyPositionSpellingsLowerToTheSameTypedInsets() {
    // `positionAbsolute` / `positionTop` / `positionStart` are the authoring
    // spellings the JSX compiler emits; `positionStart` lowers to the logical
    // `inset.start` field (M2.5).
    withTypedNode([
      "positionAbsolute": "true",
      "positionTop": "20px",
      "positionStart": "10px",
    ]) { node, vp in
      XCTAssertTrue(node.isPositionAbsolute(vp: vp))
      XCTAssertEqual(node.insetTopCgFloat(vp: vp), 20.0)
      XCTAssertEqual(node.insetStartCgFloat(vp: vp), 10.0)
      XCTAssertEqual(node.effectiveInsetLeftCgFloat(vp: vp, layoutDirection: .leftToRight), 10.0)
      XCTAssertEqual(node.effectiveInsetRightCgFloat(vp: vp, layoutDirection: .rightToLeft), 10.0)
    }
  }

  func testOverflowHiddenComesFromTypedFields() {
    withTypedNode(["overflow": "hidden"]) { node, vp in
      XCTAssertTrue(node.isOverflowHidden(vp: vp))
    }
    withTypedNode(["overflow": "visible"]) { node, vp in
      XCTAssertFalse(node.isOverflowHidden(vp: vp))
    }
    // A single hidden axis is enough to clip, matching Android.
    withTypedNode(["overflowY": "hidden"]) { node, vp in
      XCTAssertTrue(node.isOverflowHidden(vp: vp))
    }
    withTypedNode([:]) { node, vp in
      XCTAssertFalse(node.isOverflowHidden(vp: vp))
    }
  }

  func testTransitionDurationComesFromTypedField() {
    withTypedNode(["transition": "all 250ms ease-in-out"]) { node, vp in
      XCTAssertEqual(node.transitionDurationMsVal(vp: vp), 250)
    }
    withTypedNode(["transitionDuration": "0.4s"]) { node, vp in
      XCTAssertEqual(node.transitionDurationMsVal(vp: vp), 400)
    }
    withTypedNode([:]) { node, vp in
      XCTAssertEqual(node.transitionDurationMsVal(vp: vp), 0)
    }
  }
}

// HTML form and popover extras: `<datalist>`, `size` / `cols`, `contenteditable`,
// `<input type=file>`, `<option selected>` and the popover API. Android twins:
// `FormExtrasTest.kt`.
extension AetherHostTests {

  private func extrasTextNode(_ id: String, _ text: String) -> Aetherux_Protocol_UINode {
    var n = Aetherux_Protocol_UINode()
    n.id = id
    n.type = .text
    n.textValue = text
    return n
  }

  private func datalistScreen() -> Aetherux_Protocol_UINode {
    var input = Aetherux_Protocol_UINode()
    input.id = "fruit_in"
    input.type = .input
    input.datalistID = "fruits"
    input.inputStateKey = "fruit"
    var list = Aetherux_Protocol_UINode()
    list.id = "fruits"
    list.type = .box
    list.semanticTag = .datalist
    list.children = [
      extrasTextNode("o1", "Apple"), extrasTextNode("o2", "Banana"),
      extrasTextNode("o3", "Blackberry"),
    ]
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.children = [input, list]
    return root
  }

  func testDatalistSuggestionsFilterCaseInsensitively() {
    let options = ["Apple", "Banana", "Blackberry", "Banana"]
    XCTAssertEqual(
      datalistSuggestions(options: options, typed: ""), ["Apple", "Banana", "Blackberry"])
    XCTAssertEqual(datalistSuggestions(options: options, typed: "AN"), ["Banana"])
    XCTAssertEqual(datalistSuggestions(options: options, typed: "b"), ["Banana", "Blackberry"])
    XCTAssertEqual(
      datalistSuggestions(options: options, typed: "Banana"), [],
      "the field already holds the only match")
    XCTAssertEqual(datalistSuggestions(options: options, typed: "kiwi"), [])
  }

  func testDatalistOptionsComeFromTheListNodeChildren() {
    withArenaControl(datalistScreen(), "fruit_in") { node, vp, stateStore, _ in
      XCTAssertEqual(node.datalistOptionValues(vp: vp), ["Apple", "Banana", "Blackberry"])
      let field = NativeTextField(
        node: node, stateStore: stateStore, stateKey: "fruit", defaultValue: "")
      XCTAssertEqual(field.props.datalistOptions, ["Apple", "Banana", "Blackberry"])
    }
  }

  func testColumnWidthIsColumnsTimesZeroWidthPlusPadding() {
    XCTAssertEqual(columnFieldWidth(columns: 10, zeroGlyphWidth: 8, horizontalPadding: 24), 104)
    XCTAssertNil(columnFieldWidth(columns: 0, zeroGlyphWidth: 8, horizontalPadding: 24))
    XCTAssertNil(columnFieldWidth(columns: -3, zeroGlyphWidth: 8, horizontalPadding: 24))
  }

  func testSizedInputGetsAColumnWidthAndAnUnsizedOneNone() throws {
    var sized = Aetherux_Protocol_UINode()
    sized.id = "sized"
    sized.type = .input
    sized.visibleColumnCount = 4
    var plain = Aetherux_Protocol_UINode()
    plain.id = "plain"
    plain.type = .input
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.children = [sized, plain]
    try withArenaViewport(root) { viewportState, vp, stateStore in
      let sizedNode = try XCTUnwrap(viewportState.findNodeById("sized"))
      let plainNode = try XCTUnwrap(viewportState.findNodeById("plain"))
      let font = aetherFormFieldUIFont(node: sizedNode, vp: vp, viewportState: viewportState)
      let width = try XCTUnwrap(
        NativeTextField(node: sizedNode, stateStore: stateStore, stateKey: "", defaultValue: "")
          .props.columnWidth)
      XCTAssertEqual(width, 4 * zeroGlyphWidth(font) + 14, accuracy: 0.01)
      XCTAssertNil(
        NativeTextField(node: plainNode, stateStore: stateStore, stateKey: "", defaultValue: "")
          .props.columnWidth)
    }
  }

  func testContentEditableValues() {
    XCTAssertTrue(isContentEditableValue("true"))
    XCTAssertTrue(isContentEditableValue("TRUE"))
    XCTAssertTrue(isContentEditableValue("plaintext-only"))
    XCTAssertFalse(isContentEditableValue("false"))
    XCTAssertFalse(isContentEditableValue(""))
  }

  func testAcceptedMediaTypesMapExtensionsAndDropUnknowns() {
    let table = ["pdf": "application/pdf", "png": "image/png"]
    XCTAssertEqual(
      acceptedMediaTypesToMimeTypes(
        ["image/*", ".PDF", " .png ", ".nope", "", "image/*", "bogus"]
      ) { table[$0] },
      ["image/*", "application/pdf", "image/png"])
    XCTAssertEqual(acceptedMediaTypesToMimeTypes([]) { table[$0] }, [])

    var n = Aetherux_Protocol_UINode()
    n.id = "doc"
    n.type = .input
    n.inputType = .file
    n.acceptedMediaTypes = [".pdf", "image/*"]
    withArenaControl(n, "doc") { node, vp, _, _ in
      XCTAssertEqual(node.effectiveInputTypeVal(vp: vp), .file)
      XCTAssertEqual(node.acceptedPickerMimeTypes(vp: vp), ["application/pdf", "image/*"])
    }
  }

  func testFileSelectionJoinsUrisAndNames() {
    let sel = fileInputSelection([
      PickedFile(uri: "file:///a", name: "a.pdf"), PickedFile(uri: "file:///b", name: "b.png"),
    ])
    XCTAssertEqual(sel.value, "file:///a\nfile:///b")
    XCTAssertEqual(sel.names, "a.pdf, b.png")
    XCTAssertEqual(fileInputButtonLabel(false), "Choose file")
    XCTAssertEqual(fileInputButtonLabel(true), "Choose files")
    XCTAssertEqual(fileInputStatusLabel(""), "No file chosen")
  }

  @MainActor
  func testFileSelectionWritesTheBoundKeysAndFiresOnChange() {
    var n = Aetherux_Protocol_UINode()
    n.id = "doc"
    n.type = .input
    n.inputType = .file
    n.inputStateKey = "doc"
    n.actions = [protoAction("onChange", [setStateCmd("picked", "yes")])]
    withArenaControl(n, "doc") { node, _, stateStore, context in
      var trusted = context
      trusted.trust = .hostOwned
      applyFileInputSelection(
        node: node, context: trusted,
        files: [PickedFile(uri: "file:///docs/1", name: "report.pdf")])
      XCTAssertEqual(stateStore.getState(key: "doc"), "file:///docs/1")
      XCTAssertEqual(stateStore.getState(key: "doc.name"), "report.pdf")
      XCTAssertEqual(stateStore.getState(key: "picked"), "yes")
      XCTAssertEqual(
        FormRegistry.shared.getFormData(formId: "default")["doc"] as? String, "file:///docs/1")
      FormRegistry.shared.unregisterField(formId: "default", fieldName: "doc")
    }
  }

  func testIsSelectedOptionsGiveThePickerItsInitialValue() {
    func picker(multiple: Bool) -> Aetherux_Protocol_UINode {
      var n = Aetherux_Protocol_UINode()
      n.id = "pk"
      n.type = .picker
      n.allowsMultipleSelection = multiple
      for (label, value, selected) in [
        ("One", "1", false), ("Two", "2", true), ("Three", "3", true),
      ] {
        var o = Aetherux_Protocol_SelectOption()
        o.label = label
        o.value = value
        o.isSelected = selected
        n.selectOptions.append(o)
      }
      return n
    }
    withArenaControl(picker(multiple: false), "pk") { node, vp, _, _ in
      XCTAssertEqual(node.initiallySelectedOptionValue(vp: vp, multiple: false), "2")
    }
    withArenaControl(picker(multiple: true), "pk") { node, vp, _, _ in
      XCTAssertEqual(node.initiallySelectedOptionValue(vp: vp, multiple: true), "2,3")
    }
    var none = Aetherux_Protocol_UINode()
    none.id = "pk"
    none.type = .picker
    var o = Aetherux_Protocol_SelectOption()
    o.label = "One"
    none.selectOptions = [o]
    withArenaControl(none, "pk") { node, vp, _, _ in
      XCTAssertNil(node.initiallySelectedOptionValue(vp: vp, multiple: false))
    }
  }

  func testPopoverModesAndTargetActions() {
    XCTAssertNil(popoverMode(of: ""))
    XCTAssertEqual(popoverMode(of: "auto"), .auto)
    XCTAssertEqual(popoverMode(of: "Hint"), .hint)
    XCTAssertEqual(popoverMode(of: "manual"), .manual)
    XCTAssertEqual(popoverMode(of: "bogus"), .manual)
    XCTAssertEqual(popoverOpenStateKey("menu"), "popover.menu.open")
    XCTAssertTrue(nextPopoverOpenState(action: "", isOpen: false))
    XCTAssertFalse(nextPopoverOpenState(action: "toggle", isOpen: true))
    XCTAssertTrue(nextPopoverOpenState(action: "show", isOpen: true))
    XCTAssertFalse(nextPopoverOpenState(action: "hide", isOpen: false))
  }

  func testLightDismissSwallowsTheInvokerToggleWithinTheGraceWindow() {
    let tracker = PopoverLightDismiss.shared
    tracker.markDismissed("p", now: 1.0)
    XCTAssertTrue(tracker.justDismissed("p", now: 1.1))
    XCTAssertFalse(tracker.justDismissed("p", now: 1.15), "consumed: a second toggle is real")
    tracker.markDismissed("p", now: 1.0)
    XCTAssertFalse(tracker.justDismissed("p", now: 2.0))
  }

  private func popoverScreen(mode: String, action: String = "") -> Aetherux_Protocol_UINode {
    var invoker = Aetherux_Protocol_UINode()
    invoker.id = "invoker"
    invoker.type = .button
    invoker.textValue = "Open menu"
    invoker.popoverTargetID = "menu"
    invoker.popoverTargetAction = action
    var menu = Aetherux_Protocol_UINode()
    menu.id = "menu"
    menu.type = .box
    menu.popoverMode = mode
    menu.children = [extrasTextNode("menu_body", "Popover body")]
    var root = Aetherux_Protocol_UINode()
    root.id = "root"
    root.type = .stack
    root.children = [invoker, menu]
    return root
  }

  func testInvokerTogglesItsPopoverState() {
    withArenaControl(popoverScreen(mode: "manual"), "invoker") { node, vp, stateStore, _ in
      XCTAssertTrue(performPopoverTargetAction(node: node, vp: vp, stateStore: stateStore))
      XCTAssertEqual(stateStore.getState(key: "popover.menu.open"), "true")
      XCTAssertTrue(performPopoverTargetAction(node: node, vp: vp, stateStore: stateStore))
      XCTAssertEqual(stateStore.getState(key: "popover.menu.open"), "false")
    }
    withArenaControl(popoverScreen(mode: "auto", action: "show"), "invoker") {
      node, vp, stateStore, _ in
      performPopoverTargetAction(node: node, vp: vp, stateStore: stateStore)
      performPopoverTargetAction(node: node, vp: vp, stateStore: stateStore)
      XCTAssertEqual(stateStore.getState(key: "popover.menu.open"), "true", "show only opens")
    }
    // A target that is not a popover is not an invoker.
    withArenaControl(popoverScreen(mode: ""), "invoker") { node, vp, stateStore, _ in
      XCTAssertFalse(performPopoverTargetAction(node: node, vp: vp, stateStore: stateStore))
      XCTAssertNil(stateStore.getState(key: "popover.menu.open"))
    }
  }

  func testHostInvokeAsyncRegistryAndSecurity() throws {
    struct TestHostError: LocalizedError {
      let message: String
      var errorDescription: String? { message }
    }
    @Sendable func stringDelta(_ key: String, _ value: String) -> Data {
      var delta = Aetherux_Protocol_StateDelta()
      var op = Aetherux_Protocol_StatePatchOperation()
      op.op = .patchOpReplace
      op.statePath = key
      var literal = Aetherux_Protocol_LiteralValue()
      literal.stringValue = value
      op.value = literal
      delta.operations.append(op)
      return (try? delta.serializedData()) ?? Data()
    }
    func waitUntil(_ label: String, timeout: TimeInterval = 5.0, _ predicate: () -> Bool) {
      let deadline = Date().addingTimeInterval(timeout)
      while !predicate() && Date() < deadline {
        Thread.sleep(forTimeInterval: 0.005)
      }
      XCTAssertTrue(predicate(), "Timed out waiting for \(label)")
    }

    let store = StateStore()
    store.setRouteTrusted(trusted: true)
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    let guestStore = StateStore()
    let untrustedStore = StateStore()
    untrustedStore.setRouteTrusted(trusted: false)
    let untrustedEngine = AotEngine(stateStore: untrustedStore, layoutCache: nil)

    HostFunctionRegistry.shared.register("test.sync") { call in
      stringDelta("sync_arg", call.args["v"] ?? "")
    }
    HostFunctionRegistry.shared.registerAsync("test.async") { call in
      let flag = call.args["flag"] ?? ""
      let n = call.args["n"] ?? ""
      return HostFunctionReply(
        resultJson: #"{"flag":"\#(flag)","n":"\#(n)"}"#,
        stateDelta: stringDelta("delta_key", "applied_first"))
    }
    HostFunctionRegistry.shared.registerAsync("test.public", allowUntrusted: true) { _ in
      HostFunctionReply(resultJson: #""pub""#)
    }
    HostFunctionRegistry.shared.registerAsync("test.throw") { _ in
      throw TestHostError(message: "host boom")
    }
    HostFunctionRegistry.shared.registerAsync("test.huge") { _ in
      HostFunctionReply(
        resultJson: "\"" + String(repeating: "x", count: 256 * 1024) + "\"",
        stateDelta: stringDelta("huge_delta", "bad"))
    }
    HostFunctionRegistry.shared.registerAsync("aether.reserved", allowUntrusted: true) { _ in
      HostFunctionReply(resultJson: #""nope""#)
    }
    McpAppGuestRegistry.shared.register(
      McpAppGuestHandle(
        embedId: "embed_host", trusted: true, serverOrigin: nil, notifyOutbox: {},
        onToolCall: { _, _ in }, onOpenLink: { _ in }),
      for: guestStore)
    defer {
      McpAppGuestRegistry.shared.unregister(guestStore)
      HostFunctionRegistry.shared.clear()
    }

    let resData = engine.evaluateScriptSandboxed(
      script: """
        Aether.host('test.sync', { v: 'ok' }).then(function(r) {
          Aether.write('sync_res', String(r));
        });
        Aether.host('test.async', { flag: true, n: 7 }).then(function(r) {
          Aether.write('async_res', r.flag + ':' + r.n + '|' + Aether.read('delta_key'));
        });
        Aether.host('test.missing').then(function(r) {
          Aether.write('missing_res', String(r));
        });
        Aether.host('test.throw').catch(function(e) {
          Aether.write('throw_res', e.message);
        });
        Aether.host('test.huge').catch(function(e) {
          Aether.write('huge_res', e.message);
        });
        """,
      namespaceId: "host-invoke-ios",
      isTrusted: true,
      allowedRpc: [])
    let resp = try ClientScriptExecutionResponse(serializedBytes: resData)
    XCTAssertEqual(resp.pluginCalls.count, 5)
    let ctx = PluginCallContext(
      engine: engine, trust: .hostOwned, stateStore: store, namespace: "host-invoke-ios")
    for call in resp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    waitUntil("trusted host.invoke resolutions") {
      store.getState(key: "sync_res") != nil
        && store.getState(key: "async_res") != nil
        && store.getState(key: "missing_res") != nil
        && store.getState(key: "throw_res") != nil
        && store.getState(key: "huge_res") != nil
    }
    XCTAssertEqual(store.getState(key: "sync_arg"), "ok")
    XCTAssertEqual(store.getState(key: "sync_res"), "undefined")
    XCTAssertEqual(store.getState(key: "async_res"), "true:7|applied_first")
    XCTAssertEqual(store.getState(key: "missing_res"), "undefined")
    XCTAssertEqual(store.getState(key: "throw_res"), "host boom")
    XCTAssertTrue((store.getState(key: "huge_res") ?? "").contains("maximum size"))
    XCTAssertNil(store.getState(key: "huge_delta"))

    // Foreign-origin session rejected with SecurityError.
    let sessData = engine.evaluateScriptSandboxed(
      script: "Aether.host('test.public').catch(function(e) { Aether.write('sess_err', e.name); });",
      namespaceId: "host-invoke-ios",
      isTrusted: true,
      allowedRpc: [])
    let sessResp = try ClientScriptExecutionResponse(serializedBytes: sessData)
    let sessCtx = PluginCallContext(
      engine: engine,
      trust: RouteTrust(isTrusted: true, sessionOrigin: "https://foreign.example"),
      stateStore: store,
      namespace: "host-invoke-ios")
    AetherUXSdk.dispatchNativePluginCall(call: sessResp.pluginCalls[0], context: sessCtx)
    waitUntil("session rejection") { store.getState(key: "sess_err") != nil }
    XCTAssertEqual(store.getState(key: "sess_err"), "SecurityError")

    // MCP App guest rejected directly.
    let guestData = engine.evaluateScriptSandboxed(
      script: "Aether.host('test.public').catch(function(e) { Aether.write('guest_err', e.name); });",
      namespaceId: "host-invoke-ios",
      isTrusted: true,
      allowedRpc: [])
    let guestResp = try ClientScriptExecutionResponse(serializedBytes: guestData)
    let guestCtx = PluginCallContext(
      engine: engine, trust: .hostOwned, stateStore: guestStore, namespace: "host-invoke-ios")
    AetherUXSdk.dispatchNativePluginCall(call: guestResp.pluginCalls[0], context: guestCtx)
    waitUntil("guest rejection") { store.getState(key: "guest_err") != nil }
    XCTAssertEqual(store.getState(key: "guest_err"), "SecurityError")

    // Untrusted route: allowUntrusted=false rejects; allowUntrusted=true succeeds; aether.* rejects.
    let uData = untrustedEngine.evaluateScriptSandboxed(
      script: """
        Aether.host('test.sync').catch(function(e) { Aether.write('sandbox.u_denied', e.name); });
        Aether.host('test.public').then(function(r) { Aether.write('sandbox.u_pub', String(r)); });
        Aether.host('aether.reserved').catch(function(e) { Aether.write('sandbox.u_res', e.name); });
        """,
      namespaceId: "/untrusted/host",
      isTrusted: false,
      allowedRpc: [])
    let uResp = try ClientScriptExecutionResponse(serializedBytes: uData)
    XCTAssertEqual(uResp.pluginCalls.count, 2)
    let uCtx = PluginCallContext(
      engine: untrustedEngine,
      trust: .untrusted(route: "/untrusted/host", allowedRpc: []),
      stateStore: untrustedStore,
      namespace: "/untrusted/host")
    for call in uResp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: uCtx)
    }
    waitUntil("untrusted resolutions") {
      untrustedStore.getState(key: "sandbox.u_denied") != nil
        && untrustedStore.getState(key: "sandbox.u_pub") != nil
    }
    XCTAssertEqual(untrustedStore.getState(key: "sandbox.u_denied"), "SecurityError")
    XCTAssertEqual(untrustedStore.getState(key: "sandbox.u_pub"), "pub")
    XCTAssertEqual(untrustedStore.getState(key: "sandbox.u_res"), "SecurityError")

    // Declarative INVOKE_HOST_FUNCTION also invokes registerAsync handlers.
    store.setState(key: "delta_key", value: "before")
    var params = Aetherux_Protocol_InvokeHostFunctionParams()
    params.functionID = "test.async"
    var declCmd = Aetherux_Protocol_Command()
    declCmd.type = .invokeHostFunction
    declCmd.invokeHostFunctionParams = params
    handleProtoCommand(
      ClientCommand(declCmd), stateStore: store, navigationListener: nil, trust: .hostOwned)
    waitUntil("declarative registerAsync delta") {
      store.getState(key: "delta_key") == "applied_first"
    }
  }

  func testRouterReplaceAndSameRouteLocationStack() throws {
    func waitUntil(_ label: String, timeout: TimeInterval = 5.0, _ predicate: () -> Bool) {
      let deadline = Date().addingTimeInterval(timeout)
      while !predicate() && Date() < deadline {
        Thread.sleep(forTimeInterval: 0.005)
      }
      XCTAssertTrue(predicate(), "Timed out waiting for \(label)")
    }
    let store = StateStore()
    store.setRouteTrusted(trusted: true)
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    let trust = RouteTrust(isTrusted: true, currentRoute: "/viewer?keep=1&drop=2#init")
    RouteTrustRegistry.shared.register(trust, for: store)
    defer { RouteTrustRegistry.shared.unregister(store) }

    let script = """
      const init = Aether.router.location();
      Aether.write('loc_init', init.pathname + '|' + init.search + '|' + init.hash);
      globalThis.__pops = [];
      Aether.router.onLocationChange(function(loc, info) {
        if (info.source === 'pop') {
          globalThis.__pops.push(loc.search + loc.hash + ':' + JSON.stringify(loc.state));
          Aether.write('loc_pops', globalThis.__pops.join('|'));
        }
      });
      Aether.router.pushLocation({ query: { drop: null, model: 'a.glb' }, hash: 's=1', state: { navId: 1 }, title: 'Model A' });
      Aether.router.pushLocation({ state: { navId: 1 } });
      Aether.router.replaceLocation({ hash: '' });
      Aether.router.pushLocation({ state: { navId: 2 }, title: 'Model B' });
      """
    let data = engine.evaluateScriptSandboxedInRowScope(
      script: script, namespaceId: "loc-test", isTrusted: true, allowedRpc: [], rowScope: Data())
    let resp = try ClientScriptExecutionResponse(serializedBytes: data)
    XCTAssertEqual(store.getState(key: "loc_init"), "/viewer|?keep=1&drop=2|#init")
    let ctx = PluginCallContext(engine: engine, trust: trust, stateStore: store, namespace: "loc-test")
    for call in resp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
    }
    XCTAssertEqual(RouterLocationRegistry.shared.depth(for: store), 3)
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: store))
    XCTAssertTrue(RouterLocationRegistry.shared.pop(for: store))
    XCTAssertTrue(RouterLocationRegistry.shared.pop(for: store))
    XCTAssertFalse(RouterLocationRegistry.shared.canPop(for: store))
    XCTAssertFalse(RouterLocationRegistry.shared.pop(for: store))
    waitUntil("location pop events delivered") {
      store.getState(key: "loc_pops")?.contains("null") == true
    }
    XCTAssertEqual(
      store.getState(key: "loc_pops"),
      "?keep=1&model=a.glb:{\"navId\":1}|?keep=1&drop=2#init:null")

    let rData = engine.evaluateScriptSandboxedInRowScope(
      script: "Aether.router.replace('/next', { transition: 'fade' });",
      namespaceId: "loc-test", isTrusted: true, allowedRpc: [], rowScope: Data())
    let rResp = try ClientScriptExecutionResponse(serializedBytes: rData)
    XCTAssertEqual(rResp.pluginCalls.count, 1)
    if case .routerReplace(let req)? = rResp.pluginCalls[0].request {
      XCTAssertEqual(req.path, "/next")
    } else {
      XCTFail("expected .routerReplace")
    }

    // Same-path clear bumps epoch so Boa re-seeds and re-subscribes.
    RouterLocationRegistry.shared.clear(for: store)
    XCTAssertFalse(RouterLocationRegistry.shared.canPop(for: store))
    let rcData = engine.evaluateScriptSandboxedInRowScope(
      script: "Aether.write('re_h', Aether.router.location().hash); Aether.router.pushLocation({ hash: '#z' });",
      namespaceId: "loc-test", isTrusted: true, allowedRpc: [], rowScope: Data())
    let rcResp = try ClientScriptExecutionResponse(serializedBytes: rcData)
    XCTAssertEqual(store.getState(key: "re_h"), "#init")
    XCTAssertTrue(rcResp.pluginCalls.contains { if case .routerLocationSubscribe? = $0.request { return true }; return false })

    // Untrusted updateLocation never stores title on the stack.
    let uTrust = RouteTrust(isTrusted: false, currentRoute: "/viewer")
    RouteTrustRegistry.shared.register(uTrust, for: store)
    var upd = ClientPluginCall.RouterUpdateLocationRequest()
    upd.hash = "#spoof"
    upd.hasTitle = true
    upd.title = "Spoof"
    var uCall = ClientPluginCall()
    uCall.request = .routerUpdateLocation(upd)
    AetherUXSdk.dispatchNativePluginCall(
      call: uCall,
      context: PluginCallContext(engine: engine, trust: uTrust, stateStore: store, namespace: "loc-u"))
    XCTAssertEqual(RouterLocationRegistry.shared.current(for: store)?.hasTitle, false)

    // Location subscribers are capped at 64 per store.
    let store2 = StateStore()
    let reg = RouterLocationRegistry.shared
    final class DeliveredBox: @unchecked Sendable { var count = 0 }
    let delivered = DeliveredBox()
    for i in 0..<200 {
      reg.subscribe(for: store2, subscriptionId: "rloc_\(i)") { _ in delivered.count += 1 }
    }
    _ = reg.update(
      for: store2, seedRoute: "/details", search: "?b=2", hash: "", stateJson: "null",
      hasTitle: false, title: "", replace: false, allowTitle: false)
    XCTAssertTrue(reg.pop(for: store2))
    XCTAssertEqual(delivered.count, 64)
  }

  func testHostEventsReachTheScreensScriptAndNoOneElses() throws {
    let store = StateStore()
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    defer { withExtendedLifetime(engine) {} }
    let trust = RouteTrust(isTrusted: true, currentRoute: "/viewer")
    RouteTrustRegistry.shared.register(trust, for: store)
    defer { RouteTrustRegistry.shared.unregister(store) }
    func awaitLog(_ expected: String) {
      let deadline = Date().addingTimeInterval(10)
      while store.getState(key: "log") != expected, Date() < deadline {
        RunLoop.current.run(until: Date().addingTimeInterval(0.01))
      }
      XCTAssertEqual(store.getState(key: "log"), expected)
    }

    // Two arrive before the script listens, as at a cold start.
    XCTAssertTrue(HostEvents.emit(store, type: "open", payloadJson: #"{"uri":"a"}"#))
    XCTAssertTrue(HostEvents.emit(store, type: "open", payloadJson: #"{"uri":"b"}"#))
    XCTAssertFalse(HostEvents.emit(store, type: "open", payloadJson: "not json"))
    let data = engine.evaluateScriptSandboxedInRowScope(
      script: """
        globalThis.log = [];
        Aether.onHostEvent('open', function(e) {
          log.push(e.uri); Aether.write('log', log.join(','));
        });
        """,
      namespaceId: "route", isTrusted: true, allowedRpc: [], rowScope: Data())
    let resp = try ClientScriptExecutionResponse(serializedBytes: data)
    XCTAssertEqual(resp.pluginCalls.count, 1)
    for call in resp.pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(
        call: call,
        context: PluginCallContext(
          engine: engine, trust: trust, stateStore: store, namespace: "route"))
    }
    awaitLog("a,b")
    XCTAssertTrue(HostEvents.emit(store, type: "open", payloadJson: #"{"uri":"c"}"#))
    awaitLog("a,b,c")

    // From here on the store shows another origin's app.
    RouteTrustRegistry.shared.register(
      RouteTrust(
        isTrusted: true, currentRoute: "/viewer", sessionOrigin: "https://other.example"),
      for: store)
    XCTAssertFalse(HostEvents.emit(store, type: "open", payloadJson: #"{"uri":"d"}"#))
  }

  func testInPageRouteSwitchClearsLocationStackAndReseeds() throws {
    let store = StateStore()
    store.setRouteTrusted(trusted: true)
    let engine = AotEngine(stateStore: store, layoutCache: nil)
    let hostRouter = AetherUXSdk.Router()
    RouterRegistry.shared.register(hostRouter, for: store)
    let trust = RouteTrust(isTrusted: true, currentRoute: "/inbox?tab=starred")
    RouteTrustRegistry.shared.register(trust, for: store)
    defer {
      RouterRegistry.shared.unregister(store)
      RouteTrustRegistry.shared.unregister(store)
    }
    for r in ["inbox", "/inbox", "settings", "/settings"] {
      store.setState(key: "_aether_known_routes.\(r)", value: "true")
    }
    store.setState(key: "sys.initial_route", value: "/inbox")

    let ctx = PluginCallContext(
      engine: engine, trust: trust, stateStore: store, namespace: "inpage-test")
    func runScript(_ script: String) throws {
      let data = engine.evaluateScriptSandboxedInRowScope(
        script: script, namespaceId: "inpage-test", isTrusted: true, allowedRpc: [],
        rowScope: Data())
      let resp = try ClientScriptExecutionResponse(serializedBytes: data)
      for call in resp.pluginCalls {
        AetherUXSdk.dispatchNativePluginCall(call: call, context: ctx)
      }
    }
    func nav(
      screenID: String = "",
      delta: Int32 = 0,
      targetStore: StateStore? = nil,
      targetTrust: RouteTrust? = nil
    ) {
      var np = Aetherux_Protocol_NavigateParams()
      np.screenID = screenID
      np.historyDelta = delta
      var cmd = Aetherux_Protocol_Command()
      cmd.type = .navigate
      cmd.navigateParams = np
      handleProtoCommand(
        cmd,
        stateStore: targetStore ?? store,
        navigationListener: nil,
        trust: targetTrust ?? trust)
    }

    // 1. Push on deep-linked host route, then initial "" -> "/inbox" mount preserves query & stack.
    try runScript("Aether.router.pushLocation({ query: { thread: '1' } });")
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: store))
    XCTAssertEqual(RouterLocationRegistry.shared.depth(for: store), 2)
    nav(screenID: "/inbox")
    XCTAssertEqual(store.getState(key: "sys.active_route"), "/inbox")
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/inbox?tab=starred")
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: store))

    // 2. Same-route navigation "/inbox" -> "/inbox" is a no-op on the stack.
    nav(screenID: "/inbox")
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: store))
    XCTAssertEqual(RouterLocationRegistry.shared.depth(for: store), 2)

    // 3. In-page switch "/inbox" -> "/settings" clears stack and reseeds away from host deep link.
    let epochBefore = store.getState(key: "_aether_loc_epoch")
    nav(screenID: "/settings")
    XCTAssertEqual(store.getState(key: "sys.active_route"), "/settings")
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/settings")
    XCTAssertNotEqual(store.getState(key: "_aether_loc_epoch"), epochBefore)
    XCTAssertFalse(RouterLocationRegistry.shared.canPop(for: store))
    XCTAssertEqual(RouterLocationRegistry.shared.depth(for: store), 0)

    // 4. Back on "/settings" returns to "/inbox" instead of popping "/inbox?thread=1", and A->B->A
    //    without running Boa on B still resets Boa's cached location on A.
    nav(delta: -1)
    XCTAssertEqual(store.getState(key: "sys.active_route"), "/inbox")
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/inbox")
    try runScript(
      "Aether.write('loc_a', Aether.router.location().pathname + Aether.router.location().search);")
    XCTAssertEqual(store.getState(key: "loc_a"), "/inbox")

    // 5. Forward (historyDelta == 1) clears a newly pushed stack on A and reseeds B;
    //    an onLocationChange listener registered on A must not fire after switching to B.
    try runScript(
      """
      Aether.router.onLocationChange(function(loc, info) {
        if (loc.pathname === '/settings' || info.source === 'pop') {
          Aether.write('stale_cb', loc.pathname + ':' + info.source);
        }
      });
      Aether.router.pushLocation({ query: { thread: '2' } });
      """)
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: store))
    nav(delta: 1)
    XCTAssertEqual(store.getState(key: "sys.active_route"), "/settings")
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/settings")
    XCTAssertFalse(RouterLocationRegistry.shared.canPop(for: store))

    // 6. Re-registering the same host trust (or unregister + re-register on TabView reappear)
    //    while on in-page "/settings" preserves "_aether_loc_route"; pushLocation seeds from
    //    "/settings" (NOT trust.currentRoute "/inbox?tab=starred") and pop does not fire A's cb.
    RouteTrustRegistry.shared.register(trust, for: store)
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/settings")
    RouteTrustRegistry.shared.unregister(store)
    RouteTrustRegistry.shared.register(trust, for: store)
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/settings")
    try runScript(
      """
      Aether.router.onLocationChange(function(loc, info) {
        if (info.source === 'pop') Aether.write('loc_b_pop', loc.pathname + loc.search);
      });
      Aether.router.pushLocation({ query: { section: 'privacy' } });
      const cur = Aether.router.location();
      Aether.write('loc_b', cur.pathname + cur.search);
      """)
    XCTAssertEqual(store.getState(key: "loc_b"), "/settings?section=privacy")
    XCTAssertEqual(RouterLocationRegistry.shared.current(for: store)?.pathname, "/settings")
    XCTAssertEqual(RouterLocationRegistry.shared.current(for: store)?.search, "?section=privacy")
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: store))
    XCTAssertTrue(RouterLocationRegistry.shared.pop(for: store))
    let popDeadline = Date().addingTimeInterval(5.0)
    while store.getState(key: "loc_b_pop") == nil && Date() < popDeadline {
      Thread.sleep(forTimeInterval: 0.005)
    }
    XCTAssertEqual(store.getState(key: "loc_b_pop"), "/settings")
    XCTAssertNil(store.getState(key: "stale_cb"))
    // Registering a distinct host route updates "_aether_loc_route".
    RouteTrustRegistry.shared.register(
      RouteTrust(isTrusted: true, currentRoute: "/profile"), for: store)
    XCTAssertEqual(store.getState(key: "_aether_loc_route"), "/profile")

    // 7. MCP App guest in-page switch/back/forward also clears the stack and reseeds.
    let guestStore = StateStore()
    guestStore.setRouteTrusted(trusted: true)
    let guestEngine = AotEngine(stateStore: guestStore, layoutCache: nil)
    let guestRouter = AetherUXSdk.Router()
    RouterRegistry.shared.register(guestRouter, for: guestStore)
    let guestTrust = RouteTrust(isTrusted: true, currentRoute: "/inbox?tab=guest")
    RouteTrustRegistry.shared.register(guestTrust, for: guestStore)
    McpAppGuestRegistry.shared.register(
      McpAppGuestHandle(
        embedId: "embed_inpage", trusted: true, serverOrigin: nil, notifyOutbox: {},
        onToolCall: { _, _ in }, onOpenLink: { _ in }),
      for: guestStore)
    defer {
      McpAppGuestRegistry.shared.unregister(guestStore)
      RouterRegistry.shared.unregister(guestStore)
      RouteTrustRegistry.shared.unregister(guestStore)
    }
    for r in ["inbox", "/inbox", "settings", "/settings"] {
      guestStore.setState(key: "_aether_known_routes.\(r)", value: "true")
    }
    guestStore.setState(key: "sys.initial_route", value: "/inbox")
    guestStore.setState(key: "sys.active_route", value: "/inbox")
    guestRouter.push("/inbox")
    let gCtx = PluginCallContext(
      engine: guestEngine, trust: guestTrust, stateStore: guestStore, namespace: "guest-inpage")
    let gPush = guestEngine.evaluateScriptSandboxedInRowScope(
      script: "Aether.router.pushLocation({ query: { thread: '9' } });",
      namespaceId: "guest-inpage", isTrusted: true, allowedRpc: [], rowScope: Data())
    for call in try ClientScriptExecutionResponse(serializedBytes: gPush).pluginCalls {
      AetherUXSdk.dispatchNativePluginCall(call: call, context: gCtx)
    }
    XCTAssertTrue(RouterLocationRegistry.shared.canPop(for: guestStore))
    nav(screenID: "/settings", targetStore: guestStore, targetTrust: guestTrust)
    XCTAssertEqual(guestStore.getState(key: "sys.active_route"), "/settings")
    XCTAssertEqual(guestStore.getState(key: "_aether_loc_route"), "/settings")
    XCTAssertFalse(RouterLocationRegistry.shared.canPop(for: guestStore))
    nav(delta: -1, targetStore: guestStore, targetTrust: guestTrust)
    XCTAssertEqual(guestStore.getState(key: "sys.active_route"), "/inbox")
    nav(delta: 1, targetStore: guestStore, targetTrust: guestTrust)
    XCTAssertEqual(guestStore.getState(key: "sys.active_route"), "/settings")
  }
}
