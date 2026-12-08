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

import SwiftUI

@Screen(
  title: "Lesson 10: Device and OS integrations",
  description:
    "Native haptics, biometrics, camera/QR scanning, native sharing, and platform APIs in Aether."
)
struct DeviceIntegrationsScreen: View {
  @State private var clipboardStatus = ""
  @State private var dialogResult = "No action triggered yet."
  @State private var showInpageModal = false
  @State private var targetInputField = ""
  @State private var cameraFacing = "back"
  @State private var showLiveCamera = false
  @State private var cameraBarcode = ""
  @State private var showConfirmDialog = false
  @State private var showSystemAlert = false
  @FocusState private var isInputFocused: Bool
  @Environment(\.platform) private var platform

  func handleDialogConfirm() {
    dialogResult = "✅ Dialog changes confirmed!"
    haptic(.success)
  }

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "09_todomvc",
        nextPath: "11_inpage_navigation"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 10: Device and OS integrations")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Test hardware and system integrations across Android, iOS, macOS, Windows, and Web using Web Standards, Expo, React Native, or Canonical Aether."
            )
            .tutorialBodyMedium()

            (Text("Running on platform: ") + Text(platform).bold())
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
          }

          VStack(alignment: .leading, spacing: 12) {
            Text("Haptic feedback")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            (Text("Trigger vibrations using Web Standards (")
              + Text("navigator.vibrate").font(.system(.caption, design: .monospaced))
              + Text("), Expo (") + Text("Haptics.*").font(.system(.caption, design: .monospaced))
              + Text("), or Aether (")
              + Text("Aether.haptics(...)").font(.system(.caption, design: .monospaced))
              + Text(")."))
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.normal)

            FlowLayout(spacing: 8) {
              Button("Vibrate (Web)") {
                haptic(.light)
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              Button("Heavy Impact (Expo)") {
                haptic(.heavy)
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              Button("Success (Expo)") {
                haptic(.success)
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              Button("Error Haptic (Aether)") {
                haptic(.error)
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }
          }
          .padding(16)
          .frame(maxWidth: .infinity, alignment: .leading)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )

          VStack(alignment: .leading, spacing: 12) {
            Text("Share and clipboard")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            (Text("Access system clipboard and native sharing via standard ")
              + Text("navigator").font(.system(.caption, design: .monospaced)) + Text(", Expo ")
              + Text("Clipboard").font(.system(.caption, design: .monospaced))
              + Text(", or Aether."))
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.normal)

            FlowLayout(spacing: 8) {
              ShareLink(
                "Share Link", item: URL(string: "https://aetherux.dev")!,
                subject: Text("Aether UX Web")
              )
              .buttonStyle(.bordered)
              .controlSize(.small)
              Button("Copy Text (Web)") {
                UIPasteboard.general.string = "Aether Web Standard Code"
                haptic(.success)
                clipboardStatus = "✅ Copied \"Aether Web Standard Code\" to clipboard!"
                Task {
                  try? await Task.sleep(for: .milliseconds(2000))
                  clipboardStatus = ""
                }
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              Button("Copy Text (Expo)") {
                UIPasteboard.general.string = "Expo Clipboard Text"
                haptic(.selection)
                clipboardStatus = "✅ Copied \"Expo Clipboard Text\" to clipboard!"
                Task {
                  try? await Task.sleep(for: .milliseconds(2000))
                  clipboardStatus = ""
                }
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }

            if !clipboardStatus.isEmpty {
              Text(clipboardStatus)
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.primary)
            }
          }
          .padding(16)
          .frame(maxWidth: .infinity, alignment: .leading)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )

          VStack(alignment: .leading, spacing: 12) {
            Text("Programmatic field focus")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            HStack(spacing: 8) {
              TextField("Type anything here", text: $targetInputField)
                .frame(maxWidth: .infinity)
                .focused($isInputFocused)
                .id("target_input_field")

              Button("Focus input") {
                isInputFocused = true
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }
            .frame(maxWidth: .infinity)
          }
          .padding(16)
          .frame(maxWidth: .infinity, alignment: .leading)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )

          VStack(alignment: .leading, spacing: 12) {
            Text("System modal dialog")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            Text(dialogResult)
              .font(.subheadline)
              .foregroundStyle(AetherTheme.colors.primary)

            FlowLayout(spacing: 8) {
              Button("Confirm Dialog (Aether)") {
                showConfirmDialog = true
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              Button("System Alert (RN)") {
                showSystemAlert = true
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }
            .confirmationDialog(
              "Unsaved Changes",
              isPresented: $showConfirmDialog
            ) {
              Button("Confirm") { handleDialogConfirm() }
              Button("Cancel", role: .cancel) {}
            } message: {
              Text("Do you want to save your progress?")
            }
            .alert("React Native Alert", isPresented: $showSystemAlert) {
              Button("OK") {}
            } message: {
              Text("Triggered natively across platforms!")
            }
          }
          .padding(16)
          .frame(maxWidth: .infinity, alignment: .leading)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )

          VStack(alignment: .leading, spacing: 12) {
            Text("In-page modal dialog")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            (Text("This declarative in-page overlay renders directly in the component tree."))
              .font(.subheadline)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.normal)

            FlowLayout(spacing: 8) {
              Button("Open in-page modal") {
                showInpageModal = true
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
            }
            .sheet(isPresented: $showInpageModal) {
              VStack(alignment: .leading, spacing: 12) {
                Text("In-page modal component")
                  .tutorialTitleMedium()
                  .accessibilityHeading(.h2)

                Text(
                  "This is a custom declarative modal dialog rendered directly inside the Aether component tree."
                )
                .tutorialBodyMedium()

                HStack {
                  Spacer()
                  Button("Close modal") {
                    showInpageModal = false
                  }
                  .buttonStyle(.bordered)
                  .controlSize(.small)
                }
                .padding(.top, 8)
              }
              .padding(20)
              .frame(maxWidth: 320)
              .background(AetherTheme.colors.surface)
              .clipShape(RoundedRectangle(cornerRadius: 12))
              .overlay(
                RoundedRectangle(cornerRadius: 12)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
            }
          }
          .padding(16)
          .frame(maxWidth: .infinity, alignment: .leading)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )

          VStack(alignment: .leading, spacing: 12) {
            Text("Live camera and viewfinder (<CameraView>)")
              .tutorialTitleMedium()
              .accessibilityHeading(.h2)

            (Text("Cross-platform Expo ")
              + Text("<CameraView>").font(.system(.caption, design: .monospaced))
              + Text(
                " compiling to native camera surface on mobile and zero-VDOM video stream on Web."))
              .font(.subheadline)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .lineSpacing(AetherTheme.leading.normal)

            FlowLayout(spacing: 8) {
              Button("\(showLiveCamera ? "Hide camera" : "Show live camera")") {
                showLiveCamera = !showLiveCamera
              }
              .buttonStyle(.bordered)
              .controlSize(.small)
              if showLiveCamera {
                Button("Switch to \(cameraFacing == "back" ? "Front" : "Back") Camera") {
                  cameraFacing = cameraFacing == "back" ? "front" : "back"
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
              }
            }

            if showLiveCamera {
              CameraView(
                facing: cameraFacing,
                onBarcodeScanned: { result in
                  cameraBarcode = result.data ?? "Detected barcode"
                  haptic("success")
                }
              ) {
                VStack {
                  Text(
                    cameraBarcode.isEmpty
                      ? "Live Viewfinder (\(cameraFacing) camera)" : "Scanned: \(cameraBarcode)"
                  )
                  .font(.caption)
                  .foregroundStyle(Color.white)
                  .multilineTextAlignment(.center)
                }
                .padding(8)
                .background(Color.black.opacity(0.6))
                .clipShape(RoundedRectangle(cornerRadius: 8))
              }
              .frame(maxWidth: .infinity, minHeight: 240, maxHeight: 240)
              .clipShape(RoundedRectangle(cornerRadius: 12))
              .overlay(
                RoundedRectangle(cornerRadius: 12)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
            }
          }
          .padding(16)
          .frame(maxWidth: .infinity, alignment: .leading)
          .background(AetherTheme.colors.surface)
          .clipShape(RoundedRectangle(cornerRadius: 12))
          .overlay(
            RoundedRectangle(cornerRadius: 12)
              .stroke(AetherTheme.colors.border, lineWidth: 1)
          )
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
    .id("root_scope")
  }
}
