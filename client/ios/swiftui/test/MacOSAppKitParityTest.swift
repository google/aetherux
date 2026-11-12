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
import CoreGraphics
import Foundation
import QuartzCore
import SwiftUI
import XCTest
import aether_client_core_shared

@testable import aether_client_ios_sdk

#if canImport(AppKit)
  import AppKit

  /// Targeted unit tests for the macOS / AppKit-specific code paths in `aether_client_ios_sdk`
  /// (`RichTextNSView`, `FastTextActionNSView`, `ScrollProxyRegistry` on `NSScrollView`,
  /// `FocusRegistry` on `NSTextField`, `AetherAppDelegate` on `NSApplicationDelegate`, and
  /// `NSPasteboard` / `PlatformShim`).
  @MainActor
  final class MacOSAppKitParityTest: XCTestCase {

    override func setUp() {
      super.setUp()
      PerfFlags.fastText = true
      PerfFlags.fastTextFontFallback = true
      PerfFlags.precomputedTreeAndAbi = true
      FastTextFontRegistry.ensureInitialized()
      FocusRegistry.shared.clear()
      ScrollProxyRegistry.shared.clear()
      Notifications.shared.resetForTesting()
      ApnsPushTransport.shared.resetForTesting()
    }

    override func tearDown() {
      FocusRegistry.shared.clear()
      ScrollProxyRegistry.shared.clear()
      Notifications.shared.resetForTesting()
      ApnsPushTransport.shared.resetForTesting()
      super.tearDown()
    }

    // MARK: - 1. RichTextNSView (Word-Boundary Truncation, Indicator, Hit-Testing, A11y)

    func testRichTextNSViewWordTruncationIndicatorHitTestingAndA11yActions() throws {
      var tapCmd = Aetherux_Protocol_Command()
      tapCmd.type = .setState
      tapCmd.setStateParams.key = "more_tapped"
      tapCmd.setStateParams.value.stringValue = "true"

      var tapAction = Aetherux_Protocol_Action()
      tapAction.trigger = "onTap"
      tapAction.commands = [tapCmd]

      var indRun = Aetherux_Protocol_StyledRun()
      indRun.startIndex = 1
      indRun.length = 4
      indRun.actions = [tapAction]

      var indicator = Aetherux_Protocol_TruncationIndicator()
      indicator.text = "…more"
      indicator.styledRuns = [indRun]

      var textNode = Aetherux_Protocol_UINode()
      textNode.id = "rich_mac"
      textNode.type = .text
      textNode.textValue =
        "MacOS AppKit rich text word boundary truncation with interactive indicator"
      textNode.layoutStyle.textStyle.maxLines = 1
      textNode.layoutStyle.textStyle.fontSize.dp = 16
      textNode.layoutStyle.textStyle.truncation = .endAtWord
      textNode.truncationIndicator = indicator

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "rich_mac_screen"
      screen.root = textNode

      let stateStore = StateStore()
      let viewport = UiViewportState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )
      let vp = viewport.getRawPointerOrZero()
      let node = upbFindById(vp: vp, id: "rich_mac")

      let model = RichTextModel.build(
        node: node,
        vp: vp,
        viewportState: viewport,
        layoutDirection: .leftToRight,
        interaction: nil
      )

      var dispatchedRefs: [(UInt32, [String])] = []
      let view = RichTextNSView(frame: NSRect(x: 0, y: 0, width: 180, height: 30))
      XCTAssertTrue(view.isFlipped, "RichTextNSView must use flipped top-left coordinates")
      view.dispatch = { ref, triggers in
        dispatchedRefs.append((ref, triggers))
        return true
      }
      view.setModel(model)
      let fitted = view.fit(width: 180, height: 30)
      XCTAssertGreaterThan(fitted.width, 0)
      XCTAssertLessThanOrEqual(fitted.width, 180)

      let label = view.accessibilityLabel() ?? ""
      XCTAssertTrue(label.hasSuffix("…more"), "Expected indicator suffix in '\(label)'")
      XCTAssertFalse(label.contains("interactive"), "Long tail should be truncated")

      // Custom accessibility action for the indicator's actionable run.
      let actions = try XCTUnwrap(view.accessibilityCustomActions())
      XCTAssertEqual(actions.count, 1)
      XCTAssertEqual(actions[0].name, "more")
      XCTAssertTrue(actions[0].handler?() ?? false)
      XCTAssertEqual(dispatchedRefs.count, 1)
      XCTAssertEqual(
        dispatchedRefs[0].0,
        PACKED_TEXT_SPAN_RUN_REF_INDICATOR | 0
      )
      XCTAssertEqual(dispatchedRefs[0].1, ["onTap", "onPress", "onClick"])
    }

    func testRichTextNSViewFadeMaskAndMultiShadowDrawing() throws {
      var s1 = Aetherux_Protocol_BoxShadowInfo()
      s1.offsetX.dp = 1
      s1.offsetY.dp = 1
      s1.blurRadius.dp = 2
      s1.color.argb = 0xFFFF_0000

      var s2 = Aetherux_Protocol_BoxShadowInfo()
      s2.offsetX.dp = -1
      s2.offsetY.dp = 2
      s2.blurRadius.dp = 3
      s2.color.argb = 0xFF00_00FF

      var textNode = Aetherux_Protocol_UINode()
      textNode.id = "fade_shadow_mac"
      textNode.type = .text
      textNode.textValue = "Fading multi-shadow text on macOS AppKit"
      textNode.layoutStyle.textStyle.maxLines = 1
      textNode.layoutStyle.textStyle.fontSize.dp = 18
      textNode.layoutStyle.textStyle.color.argb = 0xFF11_1111
      textNode.layoutStyle.textStyle.truncation = .fade
      textNode.layoutStyle.textStyle.fadeWidth.dp = 36
      textNode.layoutStyle.textStyle.fadeOffset.dp = 12
      textNode.layoutStyle.textStyle.textShadows = [s1, s2]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "fade_shadow_screen"
      screen.root = textNode

      let stateStore = StateStore()
      let viewport = UiViewportState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )
      let vp = viewport.getRawPointerOrZero()
      let node = upbFindById(vp: vp, id: "fade_shadow_mac")

      let model = RichTextModel.build(
        node: node,
        vp: vp,
        viewportState: viewport,
        layoutDirection: .leftToRight,
        interaction: nil
      )
      XCTAssertEqual(model.shadowLayers.count, 2)

      let view = RichTextNSView(frame: NSRect(x: 0, y: 0, width: 200, height: 32))
      view.setModel(model)
      _ = view.fit(width: 200, height: 32)

      let mask = try XCTUnwrap(view.layer?.mask as? CAGradientLayer)
      XCTAssertEqual(mask.frame.width, 200, accuracy: 0.5)
      let locations = try XCTUnwrap(mask.locations)
      XCTAssertEqual(locations.count, 3)
      // width=200, fadeOffset=12, fadeWidth=36 -> start=(200-12-36)/200=0.76, end=(200-12)/200=0.94
      XCTAssertEqual(locations[1].doubleValue, 0.76, accuracy: 0.01)
      XCTAssertEqual(locations[2].doubleValue, 0.94, accuracy: 0.01)

      // Draw into a bitmap context via NSGraphicsContext to exercise multi-shadow rendering.
      let bytes = drawInTestBitmapContext(width: 200, height: 32) { ctx in
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        view.draw(NSRect(x: 0, y: 0, width: 200, height: 32))
        NSGraphicsContext.restoreGraphicsState()
      }
      let nonZeroPixels = stride(from: 0, to: bytes.count, by: 4).filter { bytes[$0 + 3] > 0 }.count
      XCTAssertGreaterThan(nonZeroPixels, 20, "Multi-shadow draw(_:) should paint visible glyphs")
    }

    // MARK: - 2. FastTextActionNSView & FastTextState on AppKit

    func testFastTextActionNSViewHitTestingDrawingAndAccessibility() throws {
      var tapCmd = Aetherux_Protocol_Command()
      tapCmd.type = .setState
      tapCmd.setStateParams.key = "fast_link_clicked"
      tapCmd.setStateParams.value.stringValue = "1"

      var tapAction = Aetherux_Protocol_Action()
      tapAction.trigger = "onTap"
      tapAction.commands = [tapCmd]

      var run = Aetherux_Protocol_StyledRun()
      run.startIndex = 6
      run.length = 7
      run.actions = [tapAction]
      run.fontColor = 0xFF00_66CC

      var textNode = Aetherux_Protocol_UINode()
      textNode.id = "fast_action_mac"
      textNode.type = .text
      textNode.textValue = "Click Details now"
      textNode.layoutStyle.textStyle.fontSize.dp = 16
      textNode.styledRuns = [run]

      var screen = Aetherux_Protocol_UIScreen()
      screen.screenID = "fast_action_screen"
      screen.root = textNode

      let stateStore = StateStore()
      let viewport = UiViewportState()
      defer { withExtendedLifetime(viewport) {} }
      try applySerializedLayout(
        bytes: TestLinker.link(screen),
        viewportState: viewport,
        stateStore: stateStore
      )
      let vp = viewport.getRawPointerOrZero()
      let node = upbFindById(vp: vp, id: "fast_action_mac")
      let (typoLo, typoHi) = node.packedTypography(vp: vp)

      let state = FastTextState(
        vp: vp,
        handle: node.handle,
        revision: c_upb_tree_revision(vp),
        typoLo: typoLo,
        typoHi: typoHi,
        maxLines: Int32.max,
        letterSpacingSp: 0,
        isRtl: false,
        viewportState: viewport,
        interaction: nil
      )
      let packed = state.measure(minWidthPx: 0, maxWidthPx: 300)
      let w = Int((UInt64(bitPattern: packed) >> 48) & 0x7FFF)
      let h = Int((UInt64(bitPattern: packed) >> 32) & 0xFFFF)
      XCTAssertGreaterThan(w, 40)
      XCTAssertGreaterThan(h, 10)

      var observedDispatch: (UInt32, [String])?
      let nsView = FastTextActionNSView(frame: NSRect(x: 0, y: 0, width: w, height: h))
      XCTAssertTrue(nsView.isFlipped)
      nsView.configure(
        state: state,
        isHeadingOnly: false,
        dispatch: { ref, triggers in
          observedDispatch = (ref, triggers)
          return true
        }
      )

      XCTAssertEqual(nsView.accessibilityLabel(), "Click Details now")
      let a11yActions = try XCTUnwrap(nsView.accessibilityCustomActions())
      XCTAssertEqual(a11yActions.count, 1)
      XCTAssertEqual(a11yActions[0].name, "Details")
      XCTAssertTrue(a11yActions[0].handler?() ?? false)
      XCTAssertEqual(observedDispatch?.0, 0)
      XCTAssertEqual(observedDispatch?.1, FAST_TEXT_RUN_TAP_TRIGGERS)

      // Hit-test across the line to verify "Click " returns nil and "Details" returns run 0.
      let midY = CGFloat(h) / 2.0
      XCTAssertNil(state.runRef(at: CGPoint(x: 2, y: midY)))
      let hitOnDetails = stride(from: 35.0, through: CGFloat(w) - 10.0, by: 5.0).compactMap {
        state.runRef(at: CGPoint(x: $0, y: midY))
      }.first
      XCTAssertEqual(hitOnDetails, 0)

      // Draw through NSView.draw(_:) into a bitmap context.
      let bytes = drawInTestBitmapContext(width: max(w, 1), height: max(h, 1)) { ctx in
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        nsView.draw(NSRect(x: 0, y: 0, width: w, height: h))
        NSGraphicsContext.restoreGraphicsState()
      }
      let painted = stride(from: 0, to: bytes.count, by: 4).filter { bytes[$0 + 3] > 0 }.count
      XCTAssertGreaterThan(painted, 10)
    }

    // MARK: - 3. ScrollProxyRegistry with NSScrollView

    func testScrollProxyRegistryControlsNSScrollView() {
      let scrollView = NSScrollView(frame: NSRect(x: 0, y: 0, width: 320, height: 200))
      let documentView = NSView(frame: NSRect(x: 0, y: 0, width: 320, height: 1000))
      scrollView.documentView = documentView
      scrollView.setAccessibilityIdentifier("mac_scroll")

      let window = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 320, height: 200),
        styleMask: [.borderless],
        backing: .buffered,
        defer: false
      )
      window.contentView = scrollView
      window.makeKeyAndOrderFront(nil)
      defer {
        window.orderOut(nil)
        window.contentView = nil
      }

      // Auto-discovery by accessibilityIdentifier in NSApplication.shared.windows:
      let discovered = ScrollProxyRegistry.shared.discoverScrollView(targetNodeID: "mac_scroll")
      XCTAssertTrue(discovered === scrollView)
      ScrollProxyRegistry.shared.register(nodeId: "mac_scroll", scrollView: scrollView)
      XCTAssertTrue(ScrollProxyRegistry.shared.scrollView(for: "mac_scroll") === scrollView)

      // Absolute scroll to Y = 350.
      ScrollProxyRegistry.shared.scrollNode(
        targetNodeID: "mac_scroll",
        x: 0,
        y: 350,
        deltaX: 0,
        deltaY: 0,
        relative: false,
        animated: false
      )
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 350, accuracy: 0.5)

      // Relative scroll by deltaY = +125 -> 475.
      ScrollProxyRegistry.shared.scrollNode(
        targetNodeID: "mac_scroll",
        x: 0,
        y: 0,
        deltaX: 0,
        deltaY: 125,
        relative: true,
        animated: false
      )
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 475, accuracy: 0.5)

      // Clamping past max content offset (1000 - 200 = 800).
      ScrollProxyRegistry.shared.scrollNode(
        targetNodeID: "mac_scroll",
        x: 0,
        y: 5000,
        deltaX: 0,
        deltaY: 0,
        relative: false,
        animated: false
      )
      XCTAssertEqual(scrollView.contentView.bounds.origin.y, 800, accuracy: 0.5)
    }

    // MARK: - 4. FocusRegistry with NSTextField

    func testFocusRegistryFocusSelectAllAndBlurNSTextField() throws {
      let window = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 300, height: 100),
        styleMask: [.titled],
        backing: .buffered,
        defer: false
      )
      let textField = NSTextField(frame: NSRect(x: 10, y: 10, width: 200, height: 28))
      textField.stringValue = "hello macos"
      window.contentView?.addSubview(textField)
      window.makeKeyAndOrderFront(nil)
      defer {
        window.orderOut(nil)
      }

      FocusRegistry.shared.register(nodeId: "mac_input", textField: textField)
      XCTAssertTrue(FocusRegistry.shared.textField(for: "mac_input") === textField)

      FocusRegistry.shared.focus(targetNodeID: "mac_input", selectAll: true)
      RunLoop.current.run(until: Date().addingTimeInterval(0.05))

      let editor = window.firstResponder as? NSTextView
      XCTAssertTrue(
        window.firstResponder === textField || editor?.delegate as AnyObject? === textField,
        "Focusing mac_input should make textField (or its window field editor) first responder"
      )
      if let editor {
        XCTAssertEqual(editor.selectedRange(), NSRange(location: 0, length: 11))
      }

      FocusRegistry.shared.blur(targetNodeID: "mac_input")
      RunLoop.current.run(until: Date().addingTimeInterval(0.05))
      let afterResponder = window.firstResponder
      XCTAssertFalse(
        afterResponder === textField
          || (afterResponder as? NSTextView)?.delegate as AnyObject? === textField,
        "Blurring mac_input should resign first responder"
      )
    }

    // MARK: - 5. AetherAppDelegate (NSApplicationDelegate)

    func testAetherAppDelegateDeviceTokenAndLaunchNotificationRouting() async {
      let delegate = AetherAppDelegate()
      let tokenData = Data([0xDE, 0xAD, 0xBE, 0xEF, 0x01, 0x23])
      delegate.application(
        NSApplication.shared,
        didRegisterForRemoteNotificationsWithDeviceToken: tokenData
      )
      let pushToken = await ApnsPushTransport.shared.fetchToken()
      XCTAssertEqual(pushToken?.token, "deadbeef0123")
      XCTAssertEqual(pushToken?.platform, "macos")
      XCTAssertEqual(pushToken?.transport, "apns")

      let notificationPayload: [AnyHashable: Any] = [
        "aether": [
          "id": "n-42",
          "route": "/inbox/42",
        ]
      ]
      let launchUserInfo: [AnyHashable: Any] = [
        NSApplication.launchUserNotificationUserInfoKey: notificationPayload
      ]
      let note = Notification(
        name: NSApplication.didFinishLaunchingNotification,
        object: NSApplication.shared,
        userInfo: launchUserInfo
      )
      delegate.applicationDidFinishLaunching(note)

      let policy = NotificationsPolicy(
        enabled: true,
        appRoutes: ["/inbox/*"]
      )
      let store = StateStore()
      let route = AetherAppDelegate.initialRoute(
        fromLaunchUserInfo: launchUserInfo,
        stateStore: store,
        policy: policy
      )
      XCTAssertEqual(route, "/inbox/42")
    }
  }
#endif
