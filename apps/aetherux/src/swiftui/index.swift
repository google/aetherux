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

/// One layout opened from this screen, persisted in `@AppStorage("recentApps")`.
struct RecentApp: Codable, Identifiable {
  var id: String { url }
  let url: String
  let name: String
  let timestamp: Int
}

@Screen(
  title: "AetherUX",
  description:
    "Native UI. Built for Agents. Explore interactive lessons covering layout fundamentals, reactive states, design tokens, gestures, and native integrations."
)
struct AetherUXHomeScreen: View {
  @Environment(\.colorScheme) private var colorScheme
  @Environment(\.aetherRouter) private var router

  @State private var targetUrl = ""
  @State private var errorMessage = ""
  @State private var isShowingScanner = false
  @State private var showCameraFallback = false
  @State private var dialect = "SwiftUI"
  @AppStorage("recentApps") private var recentApps: [RecentApp] = []

  /// Puts `url` first in the persisted recent list, shown as `host/path` for an http(s) URL.
  private func recordRecentApp(_ url: String) {
    let name =
      url.hasPrefix("http://") || url.hasPrefix("https://")
      ? url
        .replacingOccurrences(of: "^https?:[/][/]", with: "", options: .regularExpression)
        .replacingOccurrences(of: "[?#].*$", with: "", options: .regularExpression)
        .replacingOccurrences(of: "[/]$", with: "", options: .regularExpression)
      : url
    let entry = RecentApp(
      url: url, name: name, timestamp: Int(Date().timeIntervalSince1970 * 1000))
    recentApps = Array(([entry] + recentApps.filter { $0.url != url }).prefix(4))
  }

  private func launchUrl() {
    let clean = targetUrl.trimmingCharacters(in: .whitespaces)
    if !clean.isEmpty {
      haptic(.light)
      errorMessage = ""
      targetUrl = ""
      recordRecentApp(clean)
      router.push(clean)
    } else {
      haptic(.warning)
      errorMessage = "Please enter a valid layout or app URL."
    }
  }

  /// Switches the home page to another dialect's version.
  private func switchDialect(_ label: String) {
    let id = label.lowercased()
    if id != "swiftui" {
      router.replace(id == "jsx" ? "/index" : "/\(id)/index")
    }
  }

  var body: some View {
    ScrollView {
      VStack(spacing: 0) {
        VStack(alignment: .leading, spacing: 20) {
          // Brand
          VStack(spacing: 20) {
            AsyncImage(
              url: URL(
                string: colorScheme == .dark
                  ? "/images/aetherux_logo_white.svg"
                  : "/images/aetherux_logo_black.svg")
            )
            .frame(width: 180, height: 30)
            .accessibilityLabel("AetherUX")

            Text("Native UI. Built for Agents.")
              .font(.subheadline)
              .fontWeight(.medium)
              .tracking(0.2)
              .foregroundStyle(AetherTheme.colors.textMuted)
          }
          .frame(maxWidth: .infinity)
          .padding(.top, 16)

          if !errorMessage.isEmpty {
            Text(errorMessage)
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.error)
              .padding(12)
              .frame(maxWidth: .infinity, alignment: .leading)
              .background(AetherTheme.colors.errorSubtle, in: RoundedRectangle(cornerRadius: 8))
          }

          // 1. Interactive tutorial, in the dialect this page is written in.
          VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
              Text("Interactive tutorial")
                .accessibilityHeading(.h3)
              Text(
                "Hands-on interactive lessons covering layouts, reactive state, design tokens, and device APIs across all four authoring frameworks."
              )
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
            }
            Picker("Tutorial authoring language", selection: $dialect) {
              Text("Compose").tag("Compose")
              Text("SwiftUI").tag("SwiftUI")
              Text("JSX").tag("JSX")
              Text("Flutter").tag("Flutter")
            }
            .pickerStyle(.segmented)
            .tutorialLangSegment()
            .onChange(of: dialect) { _, value in
              switchDialect(value)
            }
            Button("Start tutorial ➔") {
              router.push("/swiftui/00_overview_hub")
            }
            .buttonStyle(.primary)
          }
          .tutorialCardSurface()

          // 2. Documentation
          VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
              Text("Documentation and guides")
                .accessibilityHeading(.h3)
              Text(
                "Practical guides for embedding in Android and iOS apps and integrating server-driven UI."
              )
              .font(.caption)
              .foregroundStyle(AetherTheme.colors.textMuted)
            }
            Button("Explore docs ➔") {
              router.push("/docs")
            }
            .buttonStyle(.secondary)
          }
          .tutorialCardSurface()

          // 3. QR scan: the system scanner (VisionKit on iOS), presented from a sheet.
          HStack(spacing: 14) {
            Text("📷")
              .font(.title3)
              .frame(width: 40, height: 40)
              .background(AetherTheme.colors.surface, in: RoundedRectangle(cornerRadius: 8))
              .overlay(
                RoundedRectangle(cornerRadius: 8)
                  .stroke(AetherTheme.colors.border, lineWidth: 1)
              )
            VStack(alignment: .leading, spacing: 2) {
              Text("Scan QR code")
                .accessibilityHeading(.h3)
              (Text("Aether Studio or Terminal: ")
                + Text("bin/aether dev").monospaced())
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
            }
            Spacer()
            Text("➔")
              .fontWeight(.semibold)
              .foregroundStyle(AetherTheme.colors.textMuted)
          }
          .tutorialCardFilled()
          .onTapGesture {
            isShowingScanner = true
          }
          .sheet(isPresented: $isShowingScanner) {
            CodeScannerView(codeTypes: [.qr], simulatedData: "https://example.com/welcome") {
              result in
              isShowingScanner = false
              switch result {
              case .success(let scan):
                let clean = scan.string.trimmingCharacters(in: .whitespaces)
                if !clean.isEmpty {
                  recordRecentApp(clean)
                  router.push(clean)
                }
              case .failure:
                haptic(.warning)
                showCameraFallback = true
              }
            }
          }

          // 4. Manual URL
          VStack(alignment: .leading, spacing: 12) {
            Text("Load layout or app URL")
              .accessibilityHeading(.h3)
            HStack(spacing: 8) {
              TextField("https://example.com/welcome", text: $targetUrl)
                .textFieldStyle(.roundedBorder)
                .onSubmit { launchUrl() }
              Button("Launch ➔") { launchUrl() }
                .buttonStyle(.secondary)
            }
          }
          .tutorialCardSurface()

          // 5. Recent layouts
          if !recentApps.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
              HStack {
                Text("Recent layouts")
                  .accessibilityHeading(.h3)
                Spacer()
                // Forgets every opened app: this list, and on an Android or iOS developer host the
                // trust and permission answers given to each origin (host_functions.md).
                Button("Clear") {
                  recentApps = []
                  Aether.host("aether.devHost.resetOrigins")
                }
                .font(.caption)
                .foregroundStyle(AetherTheme.colors.textMuted)
              }
              VStack(spacing: 8) {
                ForEach(recentApps) { app in
                  HStack(spacing: 12) {
                    Text("🌐")
                    VStack(alignment: .leading, spacing: 2) {
                      Text(app.name)
                        .font(.subheadline)
                        .fontWeight(.semibold)
                      Text(app.url)
                        .font(.caption)
                        .foregroundStyle(AetherTheme.colors.textMuted)
                    }
                    Spacer()
                    Text(
                      Date(timeIntervalSince1970: Double(app.timestamp) / 1000)
                        .formatted(.relative(presentation: .named))
                    )
                    .font(.caption)
                    .foregroundStyle(AetherTheme.colors.textSecondary)
                  }
                  .tutorialCardInteractive()
                  .onTapGesture {
                    router.push(app.url)
                  }
                }
              }
            }
          }
        }
        .padding(24)
        .frame(maxWidth: 640)
      }
      .frame(maxWidth: .infinity)
    }
    .tutorialScreenContainer()
    .alert("Camera unavailable", isPresented: $showCameraFallback) {
      Button("Enter URL") { showCameraFallback = false }
      Button("Close", role: .cancel) { showCameraFallback = false }
    } message: {
      Text(
        "No camera was found, permission was denied, or QR detection isn't supported on this browser. Try again or enter a layout URL."
      )
    }
  }
}
