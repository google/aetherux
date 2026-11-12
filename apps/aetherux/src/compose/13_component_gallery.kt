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

@file:Suppress("WildcardImport")

package demo.compose

import com.google.aetherux.dsl.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 13: Standard components gallery",
  description = "Explore the complete standard UI component library in Aether.",
)
class ComponentGalleryScreen {
  companion object {
    fun loader(): Map<String, Any> {
      return mapOf(
        "switchState" to true,
        "checkboxNotifications" to true,
        "checkboxAnalytics" to false,
        "sliderVolume" to 75,
        "selectedFrequency" to "Weekly",
        "selectedDate" to "2026-08-17",
        "selectedPlan" to "Enterprise",
        "drawerOpen" to false,
      )
    }

    fun action(payload: Map<String, Any>): Map<String, Any> {
      return mapOf("synced_at" to System.currentTimeMillis())
    }
  }

  @Composable
  fun Content() {
    Column(modifier = Modifier.tutorialScreenContainer()) {
      TutorialHeader(prevPath = "12_streaming_ssr", nextPath = "14_offline")

      var switchState by remember { mutableStateOf(true) }
      var checkboxNotifications by remember { mutableStateOf(true) }
      var checkboxAnalytics by remember { mutableStateOf(false) }
      var sliderVolume by remember { mutableIntStateOf(75) }
      var selectedFrequency by remember { mutableStateOf("Weekly") }
      var selectedDate by remember { mutableStateOf("2026-08-17") }
      var selectedPlan by remember { mutableStateOf("Enterprise") }
      var drawerOpen by remember { mutableStateOf(false) }

      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState()).padding(16.dp),
      ) {
        // Header intro card
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Lesson 13: Standard components gallery",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Explore Aether's suite of multiplatform standard components. All primitives render with native fidelity across Android Jetpack Compose, iOS SwiftUI, and Web HTML.",
            modifier = Modifier.tutorialBodyMedium().paragraph(),
          )
        }

        // Section 1: Interactive toggles and form controls
        Text(
          text = "Interactive toggles and form controls",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )
        Column(
          verticalArrangement = Arrangement.spacedBy(16.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          // Switch
          Row(
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
          ) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
              Text(
                text = "System notifications",
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
              )
              Text(
                text = "Enable push notifications and live alerts",
                fontSize = 12.sp,
                color = AetherTheme.colors.textMuted,
                modifier = Modifier.lineHeight("var(--leading-normal)"),
              )
            }
            Switch(
              checked = switchState,
              stateKey = "switchState",
              modifier = Modifier.a11yLabel("System notifications"),
            )
          }

          Box(modifier = Modifier.height(1.dp).background(AetherTheme.colors.border))

          // Checkboxes
          Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
              text = "Data and privacy preferences",
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
            )
            Checkbox(
              checked = checkboxNotifications,
              label = "Allow real-time background sync",
              onCheckedChange = { checkboxNotifications = it },
            )
            Checkbox(
              checked = checkboxAnalytics,
              label = "Share anonymous performance metrics",
              onCheckedChange = { checkboxAnalytics = it },
            )
          }

          Box(modifier = Modifier.height(1.dp).background(AetherTheme.colors.border))

          // Slider
          Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(
              horizontalArrangement = Arrangement.SpaceBetween,
              verticalAlignment = Alignment.CenterVertically,
            ) {
              Text(
                text = "Output volume",
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
              )
              Text(
                text = "$sliderVolume%",
                fontSize = 14.sp,
                fontWeight = FontWeight.Medium,
              )
            }
            Slider(
              value = sliderVolume,
              stateKey = "sliderVolume",
              min = 0f,
              max = 100f,
              step = 5f,
            )
          }

          Box(modifier = Modifier.height(1.dp).background(AetherTheme.colors.border))

          // Segmented control
          Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
              text = "Sync frequency",
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
            )
            SegmentedControl(
              value = selectedFrequency,
              options = listOf("Daily", "Weekly", "Monthly"),
              onChange = { selectedFrequency = it },
            )
          }
        }

        // Section 2: Selection pickers and inputs
        Text(
          text = "Selection pickers and inputs",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )
        Column(
          verticalArrangement = Arrangement.spacedBy(16.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
              text = "Subscription tier",
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
            )
            Picker(
              value = selectedPlan,
              stateKey = "selectedPlan",
              options = listOf("Starter", "Professional", "Enterprise"),
              modifier = Modifier.align(Alignment.Start),
            )
          }

          Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
              text = "Deployment target date",
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
            )
            DatePicker(
              value = selectedDate,
              placeholder = "YYYY-MM-DD",
              onChange = { selectedDate = it },
              modifier = Modifier.align(Alignment.Start),
            )
          }
        }

        // Section 3: Progress bars vs. threshold gauges
        Text(
          text = "Progress bars vs. threshold gauges",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )
        Column(
          verticalArrangement = Arrangement.spacedBy(16.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          // Progress bars
          Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
              Text(
                text = "Task completion (<progress>)",
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
              )
              Text(
                text =
                  "Tracks 0-100% completion in primary accent blue, or animates continuously when indeterminate.",
                fontSize = 12.sp,
                color = AetherTheme.colors.textMuted,
                modifier = Modifier.lineHeight("var(--leading-normal)"),
              )
            }

            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Row(horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                  text = "Determinate progress (linked to Output volume)",
                  fontWeight = FontWeight.Medium,
                  fontSize = 14.sp,
                )
                Text(
                  text = "$sliderVolume%",
                  fontWeight = FontWeight.Medium,
                  fontSize = 14.sp,
                )
              }
              ProgressBar(value = sliderVolume, max = 100.0, modifier = Modifier.fillMaxWidth())
            }

            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Row(horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                  text = "Indeterminate progress (background sync in flight)",
                  fontWeight = FontWeight.Medium,
                  fontSize = 14.sp,
                )
                Text(
                  text = "In flight...",
                  fontSize = 12.sp,
                  color = AetherTheme.colors.textMuted,
                  modifier = Modifier.lineHeight("var(--leading-normal)"),
                )
              }
              ProgressBar(max = 100.0, modifier = Modifier.fillMaxWidth())
            }

            Row(
              horizontalArrangement = Arrangement.SpaceBetween,
              verticalAlignment = Alignment.CenterVertically,
            ) {
              Text(
                text = "Spinner (<ActivityIndicator>)",
                fontWeight = FontWeight.Medium,
                fontSize = 14.sp,
              )
              ActivityIndicator(size = ComponentSize.Small)
            }
          }

          Box(modifier = Modifier.height(1.dp).background(AetherTheme.colors.border))

          // Meter gauges
          Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
              Text(
                text = "Threshold gauges (<meter>)",
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
              )
              Text(
                text =
                  "Measures a scalar value against low (50%), high (80%), and optimum (20%) bounds, automatically coloring the bar by threshold zone.",
                fontSize = 12.sp,
                color = AetherTheme.colors.textMuted,
                modifier = Modifier.lineHeight("var(--leading-normal)"),
              )
            }

            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Row(horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                  text = "CPU load (Optimal zone)",
                  fontWeight = FontWeight.Medium,
                  fontSize = 14.sp,
                )
                Text(text = "32%", fontWeight = FontWeight.Medium, fontSize = 14.sp)
              }
              Gauge(
                value = 32.0,
                min = 0.0,
                max = 100.0,
                low = 50.0,
                high = 80.0,
                optimum = 20.0,
                modifier = Modifier.fillMaxWidth(),
              )
            }

            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Row(horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                  text = "Memory pressure (Suboptimal warning zone)",
                  fontWeight = FontWeight.Medium,
                  fontSize = 14.sp,
                )
                Text(text = "68%", fontWeight = FontWeight.Medium, fontSize = 14.sp)
              }
              Gauge(
                value = 68.0,
                min = 0.0,
                max = 100.0,
                low = 50.0,
                high = 80.0,
                optimum = 20.0,
                modifier = Modifier.fillMaxWidth(),
              )
            }

            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Row(horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                  text = "Disk usage (Critical breached zone)",
                  fontWeight = FontWeight.Medium,
                  fontSize = 14.sp,
                )
                Text(text = "94%", fontWeight = FontWeight.Medium, fontSize = 14.sp)
              }
              Gauge(
                value = 94.0,
                min = 0.0,
                max = 100.0,
                low = 50.0,
                high = 80.0,
                optimum = 20.0,
                modifier = Modifier.fillMaxWidth(),
              )
            }
          }
        }

        // Section 4: Disclosure and modal side sheet
        Text(
          text = "Disclosure and modal side sheet",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )
        Column(
          verticalArrangement = Arrangement.spacedBy(16.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Details(modifier = Modifier.className("tutorial-details-card"), open = true) {
            Summary(modifier = Modifier.fontSize(14.sp).fontWeight("bold")) {
              Text(text = "Cluster deployment configuration details")
            }
            Box(
              modifier =
                Modifier.padding(top = 8.dp)
                  .fontSize(14.sp)
                  .lineHeight("var(--leading-normal)")
                  .color(AetherTheme.colors.textMuted)
            ) {
              Text(
                text =
                  "Worker replicas configured across 3 availability zones with automated health probing and failover routing."
              )
            }
          }

          Box(modifier = Modifier.height(1.dp).background(AetherTheme.colors.border))

          Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(
              text = "Contextual side sheet (<Drawer direction=\"right\">)",
              fontSize = 14.sp,
              fontWeight = FontWeight.Bold,
            )
            Text(
              text =
                "Trailing-edge modal sheet for contextual inspectors, filters, and secondary details with backdrop dismissal.",
              fontSize = 12.sp,
              color = AetherTheme.colors.textMuted,
              modifier = Modifier.lineHeight("var(--leading-normal)"),
            )
            Button(
              onClick = { drawerOpen = true },
              variant = ComponentVariant.Outline,
              size = ComponentSize.Medium,
              modifier = Modifier.alignSelf("flex-start").maxWidth("100%"),
            ) {
              Text("Open inspector sheet")
            }

            Drawer(
              visibleKey = "drawerOpen",
              anchor = "right",
              modifier = Modifier.open(drawerOpen),
            ) {
              Column(
                verticalArrangement = Arrangement.spacedBy(16.dp),
                modifier = Modifier.padding(20.dp).width(280.dp),
              ) {
                Text(
                  text = "Cluster inspector",
                  fontSize = 18.sp,
                  fontWeight = FontWeight.Bold,
                  modifier = Modifier.a11yHeadingLevel(3),
                )
                Text(
                  text =
                    "Trailing-edge side sheet for contextual diagnostics and secondary controls without leaving the current screen.",
                  fontSize = 14.sp,
                )
                Button(
                  onClick = { drawerOpen = false },
                  variant = ComponentVariant.Secondary,
                  size = ComponentSize.Small,
                  modifier = Modifier.alignSelf("flex-start"),
                ) {
                  Text("Close inspector")
                }
              }
            }
          }
        }

        // Section 5: Tabular data and responsive tables
        Text(
          text = "Tabular data and responsive tables",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )
        Box(
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
        ) {
          Box(modifier = Modifier.className("table-responsive")) {
            Table(modifier = Modifier.fillMaxWidth()) {
              TableCaption(modifier = Modifier.padding(8.dp).fontWeight("bold")) {
                Text("Regional Infrastructure Performance")
              }
              ColGroup {
                Col(modifier = Modifier.width("30%"))
                Col(modifier = Modifier.width("25%"))
                Col(modifier = Modifier.width("25%"))
                Col(modifier = Modifier.width("20%"))
              }
              Thead {
                TableRow {
                  TableHeader(modifier = Modifier.tableScope("col")) { Text("Region") }
                  TableHeader(modifier = Modifier.tableScope("col")) { Text("Uptime") }
                  TableHeader(modifier = Modifier.tableScope("col")) { Text("Latency") }
                  TableHeader(modifier = Modifier.tableScope("col")) { Text("Status") }
                }
              }
              Tbody {
                TableRow {
                  TableHeader(modifier = Modifier.tableScope("row")) { Text("us-central1") }
                  TableCell { Text("99.99%") }
                  TableCell { Text("12ms") }
                  TableCell { Text("Active") }
                }
                TableRow {
                  TableHeader(modifier = Modifier.tableScope("row")) { Text("europe-west1") }
                  TableCell { Text("99.95%") }
                  TableCell { Text("24ms") }
                  TableCell { Text("Active") }
                }
                TableRow {
                  TableHeader(modifier = Modifier.tableScope("row")) { Text("asia-east1") }
                  TableCell { Text("99.98%") }
                  TableCell { Text("48ms") }
                  TableCell { Text("Active") }
                }
              }
              Tfoot {
                TableRow {
                  TableHeader(modifier = Modifier.tableScope("row")) { Text("Global Average") }
                  TableCell(modifier = Modifier.colSpan(2)) { Text("99.97% (28ms avg)") }
                  TableCell { Text("Healthy") }
                }
              }
            }
          }
        }
      }
    }
  }
}
