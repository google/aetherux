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

// In-canvas notice used in place of modal dialogs on untrusted routes.

import Foundation
import SwiftUI
import aether_client_core_shared
import os

#if canImport(UIKit)
  import UIKit
#endif

/// One presentational button on an `UntrustedDialogModel`. It never carries an action: on an
/// untrusted route every button only dismisses the notice.
public struct UntrustedDialogButton: Equatable, Sendable {
  public let text: String
  public let isPrimary: Bool

  public init(text: String, isPrimary: Bool = false) {
    self.text = text
    self.isPrimary = isPrimary
  }
}

/// Sandboxed stand-in for a modal `alert` / `confirm` raised from an *untrusted* route.
///
/// An untrusted route must never be able to raise a real system `UIAlertController`: it renders
/// outside the Aether viewport and is indistinguishable from a host-app or OS prompt. The dialog is
/// rendered as an in-canvas, visibly badged notice instead (`UntrustedDialogOverlay`). Because its
/// buttons only dismiss, an untrusted `confirm` can never produce a "user said OK" signal --
/// `target_state_key` / `target_binding` are never written on this path.
///
/// Mirrors Android's `UiViewportState.DialogModel` + `untrustedDialog`.
public struct UntrustedDialogModel: Equatable, Sendable {
  public let title: String
  public let message: String
  /// Empty for an alert (the overlay shows a single "Dismiss"); `OK` + `Cancel` for a confirm.
  public let buttons: [UntrustedDialogButton]

  public init(title: String, message: String, buttons: [UntrustedDialogButton] = []) {
    self.title = title
    self.message = message
    self.buttons = buttons
  }
}

/// Publishes the pending `UntrustedDialogModel` (at most one at a time) to the canvas overlay.
///
/// A process-wide singleton rather than a parameter threaded through the dispatchers, for the same
/// reason `Router.shared` exists: iOS has no per-viewport observable
/// (`UiViewportState` is the UniFFI binding to the Rust core) and `handleProtoAction` /
/// `handleProtoCommand` are free functions reached from a dozen call sites. Writes are marshalled to
/// the main thread because `@Published` drives SwiftUI; when already on the main thread they apply
/// synchronously, which is what lets tests assert right after dispatching.
/// `@unchecked Sendable`: the only mutable state is `dialog`, and every write goes through
/// `onMainActor`, so it is main-thread-confined like the SwiftUI views that observe it.
public final class UntrustedDialogPresenter: ObservableObject, @unchecked Sendable {
  public static let shared = UntrustedDialogPresenter()

  @Published public private(set) var dialog: UntrustedDialogModel?

  public init() {}

  public func present(_ model: UntrustedDialogModel) {
    onMainActor { self.dialog = model }
  }

  public func dismiss() {
    onMainActor { self.dialog = nil }
  }
}

/// Routes an `alert` / `confirm` raised on an untrusted route to the in-canvas notice. Shared by both
/// dispatchers (typed proto `DIALOG` and the JSON script path) so the two can never drift. Button
/// shape matches Android: none for an alert, `OK` (primary) + `Cancel` for a confirm.
func presentUntrustedDialogNotice(title: String, message: String, isConfirm: Bool) {
  RuntimeEnv.shared.logger.info(
    "[Aether Security] Modal dialog downgraded to in-app notice on untrusted route: \(title, privacy: .private)"
  )
  let buttons: [UntrustedDialogButton] =
    isConfirm
    ? [UntrustedDialogButton(text: "OK", isPrimary: true), UntrustedDialogButton(text: "Cancel")]
    : []
  UntrustedDialogPresenter.shared.present(
    UntrustedDialogModel(title: title, message: message, buttons: buttons))
}

/// Renders `UntrustedDialogPresenter.shared.dialog` while one is pending. Its own view so that a
/// dialog change invalidates only this overlay, not the whole canvas body.
struct UntrustedDialogOverlayHost: View {
  @ObservedObject private var presenter = UntrustedDialogPresenter.shared

  var body: some View {
    if let dialog = presenter.dialog {
      UntrustedDialogOverlay(dialog: dialog) { presenter.dismiss() }
        .zIndex(1_000)
    }
  }
}

/// In-viewport, non-blocking stand-in for a modal dialog on an untrusted route. Constrained to the
/// Aether canvas and prominently badged so it can never pass for a host-app or OS prompt.
///
/// The visual contract -- dim backdrop that dismisses on tap, 90%-width amber-bordered card,
/// "Untrusted Route Notice" header, the generic default titles ("Alert"/"Confirm") suppressed, and
/// buttons that only dismiss -- mirrors Android's `UntrustedDialogOverlay` in UiViewportCanvas.kt.
struct UntrustedDialogOverlay: View {
  let dialog: UntrustedDialogModel
  let onDismiss: () -> Void

  private static let badgeColor = parseColor(hex: "#B45309")
  private static let borderColor = parseColor(hex: "#FFB300")
  private static let cardColor = parseColor(hex: "#FFFBEB")
  private static let titleColor = parseColor(hex: "#1F2937")
  private static let messageColor = parseColor(hex: "#374151")

  var body: some View {
    GeometryReader { geometry in
      ZStack {
        Color.black.opacity(0.4)
          .contentShape(Rectangle())
          .onTapGesture(perform: onDismiss)
        VStack(alignment: .leading, spacing: 0) {
          Text("🛡️ Untrusted Route Notice")
            .font(.system(size: 14, weight: .bold))
            .foregroundColor(Self.badgeColor)
            .padding(.bottom, 8)
          if !dialog.title.isEmpty && dialog.title != "Alert" && dialog.title != "Confirm" {
            Text(dialog.title)
              .font(.system(size: 16, weight: .bold))
              .foregroundColor(Self.titleColor)
              .padding(.bottom, 4)
          }
          Text(dialog.message)
            .font(.system(size: 14))
            .foregroundColor(Self.messageColor)
            .padding(.bottom, 16)
          HStack(spacing: 8) {
            Spacer()
            if dialog.buttons.isEmpty {
              Button(action: onDismiss) {
                Text("Dismiss")
                  .font(.system(size: 14, weight: .semibold))
                  .foregroundColor(.white)
                  .padding(.horizontal, 16)
                  .padding(.vertical, 8)
                  .background(Self.badgeColor)
                  .cornerRadius(8)
              }
            } else {
              // iOS HIG 2-button alert ordering: non-primary (Cancel) on leading/left,
              // primary (OK, .semibold) on trailing/right.
              let orderedButtons = dialog.buttons.sorted { !$0.isPrimary && $1.isPrimary }
              ForEach(Array(orderedButtons.enumerated()), id: \.offset) { _, button in
                Button(action: onDismiss) {
                  Text(button.text)
                    .font(.system(size: 14, weight: button.isPrimary ? .semibold : .regular))
                    .foregroundColor(Self.badgeColor)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                }
              }
            }
          }
        }
        .padding(16)
        .frame(width: geometry.size.width * 0.9, alignment: .leading)
        .background(Self.cardColor)
        .cornerRadius(12)
        .overlay(
          RoundedRectangle(cornerRadius: 12)
            .stroke(Self.borderColor, lineWidth: 1.5)
        )
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Untrusted route notice")
      }
      .frame(width: geometry.size.width, height: geometry.size.height)
    }
  }
}
