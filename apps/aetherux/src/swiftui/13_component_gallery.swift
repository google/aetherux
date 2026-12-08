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
  title: "Lesson 13: Standard components gallery",
  description: "Explore the complete standard UI component library in Aether."
)
struct ComponentGalleryScreen: View {
  @State private var switchState = true
  @State private var checkboxNotifications = true
  @State private var checkboxAnalytics = false
  @State private var sliderVolume: Double = 75
  @State private var selectedFrequency = "Weekly"
  @State private var selectedPlan = "Enterprise"
  @State private var selectedDate = "2026-08-17"
  @State private var drawerOpen = false

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "12_streaming_ssr",
        nextPath: "14_offline"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 13: Standard components gallery")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Explore Aether's suite of multiplatform standard components. All primitives render with native fidelity across Android Jetpack Compose, iOS SwiftUI, and Web HTML."
            )
            .tutorialBodyMedium()
          }

          Text("Interactive toggles and form controls")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard(spacing: 16) {
            HStack {
              VStack(alignment: .leading, spacing: 2) {
                Text("System notifications")
                  .font(.subheadline.bold())
                Text("Enable push notifications and live alerts")
                  .font(.caption)
                  .lineSpacing(AetherTheme.leading.normal)
                  .foregroundStyle(AetherTheme.colors.textMuted)
              }
              Spacer()
              Toggle("", isOn: $switchState)
                .labelsHidden()
                .accessibilityLabel("System notifications")
            }
            .frame(maxWidth: .infinity)

            Rectangle()
              .fill(AetherTheme.colors.border)
              .frame(maxWidth: .infinity, minHeight: 1, maxHeight: 1)

            VStack(alignment: .leading, spacing: 8) {
              Text("Data and privacy preferences")
                .font(.subheadline.bold())

              Toggle("Allow real-time background sync", isOn: $checkboxNotifications)
                .toggleStyle(.checkbox)

              Toggle("Share anonymous performance metrics", isOn: $checkboxAnalytics)
                .toggleStyle(.checkbox)
            }

            Rectangle()
              .fill(AetherTheme.colors.border)
              .frame(maxWidth: .infinity, minHeight: 1, maxHeight: 1)

            VStack(alignment: .leading, spacing: 6) {
              HStack {
                Text("Output volume")
                  .font(.subheadline.bold())
                Spacer()
                Text("\(Int(sliderVolume))%")
                  .font(.subheadline.weight(.medium))
              }
              .frame(maxWidth: .infinity)

              Slider(value: $sliderVolume, in: 0...100, step: 5)
            }

            Rectangle()
              .fill(AetherTheme.colors.border)
              .frame(maxWidth: .infinity, minHeight: 1, maxHeight: 1)

            VStack(alignment: .leading, spacing: 8) {
              Text("Sync frequency")
                .font(.subheadline.bold())

              Picker("Sync frequency", selection: $selectedFrequency) {
                Text("Daily").tag("Daily")
                Text("Weekly").tag("Weekly")
                Text("Monthly").tag("Monthly")
              }
              .pickerStyle(.segmented)
            }
          }

          Text("Selection pickers and inputs")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard(spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
              Text("Subscription tier")
                .font(.subheadline.bold())

              Picker("Subscription tier", selection: $selectedPlan) {
                Text("Starter").tag("Starter")
                Text("Professional").tag("Professional")
                Text("Enterprise").tag("Enterprise")
              }
            }

            VStack(alignment: .leading, spacing: 6) {
              Text("Deployment target date")
                .font(.subheadline.bold())

              DatePicker("YYYY-MM-DD", selection: $selectedDate)
            }
          }

          Text("Progress bars vs. threshold gauges")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard(spacing: 16) {
            VStack(alignment: .leading, spacing: 12) {
              VStack(alignment: .leading, spacing: 2) {
                Text("Task completion (<progress>)")
                  .font(.subheadline.bold())
                Text(
                  "Tracks 0-100% completion in primary accent blue, or animates continuously when indeterminate."
                )
                .font(.caption)
                .lineSpacing(AetherTheme.leading.normal)
                .foregroundStyle(AetherTheme.colors.textMuted)
              }

              VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top, spacing: 0) {
                  Text("Determinate progress (linked to Output volume)")
                    .font(.subheadline.weight(.medium))
                  Spacer()
                  Text("\(Int(sliderVolume))%")
                    .font(.subheadline.weight(.medium))
                }
                .frame(maxWidth: .infinity)

                ProgressView(value: sliderVolume, total: 100)
                  .frame(maxWidth: .infinity)
              }

              VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top, spacing: 0) {
                  Text("Indeterminate progress (background sync in flight)")
                    .font(.subheadline.weight(.medium))
                  Spacer()
                  Text("In flight...")
                    .font(.caption)
                    .lineSpacing(AetherTheme.leading.normal)
                    .foregroundStyle(AetherTheme.colors.textMuted)
                }
                .frame(maxWidth: .infinity)

                ProgressView(value: nil, total: 100)
                  .progressViewStyle(.linear)
                  .frame(maxWidth: .infinity)
              }

              HStack {
                Text("Spinner (<ActivityIndicator>)")
                  .font(.subheadline.weight(.medium))
                Spacer()
                ProgressView()
                  .controlSize(.small)
              }
              .frame(maxWidth: .infinity)
            }

            Rectangle()
              .fill(AetherTheme.colors.border)
              .frame(maxWidth: .infinity, minHeight: 1, maxHeight: 1)

            VStack(alignment: .leading, spacing: 12) {
              VStack(alignment: .leading, spacing: 2) {
                Text("Threshold gauges (<meter>)")
                  .font(.subheadline.bold())
                Text(
                  "Measures a scalar value against low (50%), high (80%), and optimum (20%) bounds, automatically coloring the bar by threshold zone."
                )
                .font(.caption)
                .lineSpacing(AetherTheme.leading.normal)
                .foregroundStyle(AetherTheme.colors.textMuted)
              }

              VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top, spacing: 0) {
                  Text("CPU load (Optimal zone)")
                    .font(.subheadline.weight(.medium))
                  Spacer()
                  Text("32%")
                    .font(.subheadline.weight(.medium))
                }
                .frame(maxWidth: .infinity)

                Gauge(value: 32, in: 0...100, low: 50, high: 80, optimum: 20)
                  .frame(maxWidth: .infinity)
              }
              VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top, spacing: 0) {
                  Text("Memory pressure (Suboptimal warning zone)")
                    .font(.subheadline.weight(.medium))
                  Spacer()
                  Text("68%")
                    .font(.subheadline.weight(.medium))
                }
                .frame(maxWidth: .infinity)

                Gauge(value: 68, in: 0...100, low: 50, high: 80, optimum: 20)
                  .frame(maxWidth: .infinity)
              }
              VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .top, spacing: 0) {
                  Text("Disk usage (Critical breached zone)")
                    .font(.subheadline.weight(.medium))
                  Spacer()
                  Text("94%")
                    .font(.subheadline.weight(.medium))
                }
                .frame(maxWidth: .infinity)

                Gauge(value: 94, in: 0...100, low: 50, high: 80, optimum: 20)
                  .frame(maxWidth: .infinity)
              }
            }
          }

          Text("Disclosure and modal side sheet")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard(spacing: 16) {
            DisclosureGroup(isExpanded: .constant(true)) {
              Text(
                "Worker replicas configured across 3 availability zones with automated health probing and failover routing."
              )
              .font(.subheadline)
              .lineSpacing(AetherTheme.leading.normal)
              .foregroundStyle(AetherTheme.colors.textMuted)
              .padding(.top, 8)
            } label: {
              Text("Cluster deployment configuration details")
                .font(.subheadline.weight(.bold))
            }
            .tutorialDetailsCard()

            Rectangle()
              .fill(AetherTheme.colors.border)
              .frame(maxWidth: .infinity, minHeight: 1, maxHeight: 1)

            VStack(alignment: .leading, spacing: 8) {
              Text("Contextual side sheet (<Drawer direction=\"right\">)")
                .font(.subheadline.bold())
              Text(
                "Trailing-edge modal sheet for contextual inspectors, filters, and secondary details with backdrop dismissal."
              )
              .font(.caption)
              .lineSpacing(AetherTheme.leading.normal)
              .foregroundStyle(AetherTheme.colors.textMuted)

              Button("Open inspector sheet") {
                drawerOpen = true
              }
              .buttonStyle(.outline)
              .controlSize(.regular)
              .sheet(isPresented: $drawerOpen) {
                VStack(alignment: .leading, spacing: 16) {
                  Text("Cluster inspector")
                    .font(.headline.bold())
                    .accessibilityHeading(.h3)

                  Text(
                    "Trailing-edge side sheet for contextual diagnostics and secondary controls without leaving the current screen."
                  )
                  .font(.subheadline)
                  .lineSpacing(AetherTheme.leading.normal)

                  Button("Close inspector") {
                    drawerOpen = false
                  }
                  .buttonStyle(.bordered)
                  .controlSize(.small)
                }
                .padding(20)
                .frame(width: 280)
              }
            }
          }

          Text("Tabular data and responsive tables")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard(spacing: 12) {
            VStack {
              DataTable {
                TableCaption("Regional Infrastructure Performance")
                  .bold()
                  .padding(8)
                ColGroup {
                  Col(width: "30%")
                  Col(width: "25%")
                  Col(width: "25%")
                  Col(width: "20%")
                }
                Thead {
                  DataTableRow {
                    TableHeader("Region", scope: "col")
                    TableHeader("Uptime", scope: "col")
                    TableHeader("Latency", scope: "col")
                    TableHeader("Status", scope: "col")
                  }
                }
                TableBody {
                  DataTableRow {
                    TableHeader("us-central1", scope: "row")
                    TableCell("99.99%")
                    TableCell("12ms")
                    TableCell("Active")
                  }
                  DataTableRow {
                    TableHeader("europe-west1", scope: "row")
                    TableCell("99.95%")
                    TableCell("24ms")
                    TableCell("Active")
                  }
                  DataTableRow {
                    TableHeader("asia-east1", scope: "row")
                    TableCell("99.98%")
                    TableCell("48ms")
                    TableCell("Active")
                  }
                }
                TableFooter {
                  DataTableRow {
                    TableHeader("Global Average", scope: "row")
                    TableCell("99.97% (28ms avg)")
                      .gridCellColumns(2)
                    TableCell("Healthy")
                  }
                }
              }
              .frame(maxWidth: .infinity)
            }
            .tableResponsive()
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
