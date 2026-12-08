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

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*
import kotlin.math.roundToInt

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

  @OptIn(ExperimentalMaterial3Api::class)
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
      var planMenuExpanded by remember { mutableStateOf(false) }
      var drawerOpen by remember { mutableStateOf(false) }
      var detailsExpanded by remember { mutableStateOf(true) }

      Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
        Column(
          verticalArrangement = Arrangement.spacedBy(16.dp),
          modifier = Modifier.tutorialColumn().padding(16.dp),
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
              modifier = Modifier.tutorialBodyMedium(),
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
                Text(text = "System notifications", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                Text(
                  text = "Enable push notifications and live alerts",
                  fontSize = 12.sp,
                  color = AetherTheme.colors.textMuted,
                  modifier = Modifier.lineHeight("var(--leading-normal)"),
                )
              }
              Switch(
                checked = switchState,
                onCheckedChange = { switchState = it },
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
                Text(text = "Output volume", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                Text(text = "$sliderVolume%", fontSize = 14.sp, fontWeight = FontWeight.Medium)
              }
              Slider(
                value = sliderVolume.toFloat(),
                onValueChange = { sliderVolume = it.roundToInt() },
                valueRange = 0f..100f,
                steps = 19,
              )
            }

            Box(modifier = Modifier.height(1.dp).background(AetherTheme.colors.border))

            // Segmented control
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
              Text(text = "Sync frequency", fontSize = 14.sp, fontWeight = FontWeight.Bold)
              SingleChoiceSegmentedButtonRow {
                listOf("Daily", "Weekly", "Monthly").forEachIndexed { index, frequency ->
                  SegmentedButton(
                    selected = selectedFrequency == frequency,
                    onClick = { selectedFrequency = frequency },
                    shape = SegmentedButtonDefaults.itemShape(index = index, count = 3),
                  ) {
                    Text(frequency)
                  }
                }
              }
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
              Text(text = "Subscription tier", fontSize = 14.sp, fontWeight = FontWeight.Bold)
              ExposedDropdownMenuBox(
                expanded = planMenuExpanded,
                onExpandedChange = { planMenuExpanded = it },
                modifier = Modifier.align(Alignment.Start),
              ) {
                OutlinedTextField(
                  value = selectedPlan,
                  onValueChange = {},
                  readOnly = true,
                  modifier = Modifier.menuAnchor(ExposedDropdownMenuAnchorType.PrimaryNotEditable),
                )
                ExposedDropdownMenu(
                  expanded = planMenuExpanded,
                  onDismissRequest = { planMenuExpanded = false },
                ) {
                  listOf("Starter", "Professional", "Enterprise").forEach { plan ->
                    DropdownMenuItem(
                      text = { Text(plan) },
                      onClick = {
                        selectedPlan = plan
                        planMenuExpanded = false
                      },
                    )
                  }
                }
              }
            }

            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
              Text(text = "Deployment target date", fontSize = 14.sp, fontWeight = FontWeight.Bold)
              DatePicker(
                value = selectedDate,
                onValueChange = { selectedDate = it },
                placeholder = "YYYY-MM-DD",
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
                  Text(text = "$sliderVolume%", fontWeight = FontWeight.Medium, fontSize = 14.sp)
                }
                LinearProgressIndicator(
                  progress = { sliderVolume / 100f },
                  modifier = Modifier.fillMaxWidth(),
                )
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
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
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
                CircularProgressIndicator(modifier = Modifier.size(20.dp))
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
                LinearProgressIndicator(
                  progress = { 0.32f },
                  color = MaterialTheme.colorScheme.primary,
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
                LinearProgressIndicator(
                  progress = { 0.68f },
                  color = MaterialTheme.colorScheme.tertiary,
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
                LinearProgressIndicator(
                  progress = { 0.94f },
                  color = MaterialTheme.colorScheme.error,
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
            Column(modifier = Modifier.className("tutorial-details-card")) {
              Text(
                text = "Cluster deployment configuration details",
                fontSize = 14.sp,
                fontWeight = FontWeight.Bold,
                color = AetherTheme.colors.text,
                modifier = Modifier.clickable { detailsExpanded = !detailsExpanded },
              )
              if (detailsExpanded) {
                Box(modifier = Modifier.padding(top = 8.dp)) {
                  Text(
                    text =
                      "Worker replicas configured across 3 availability zones with automated health probing and failover routing.",
                    fontSize = 14.sp,
                    color = AetherTheme.colors.textMuted,
                    modifier = Modifier.lineHeight("var(--leading-normal)"),
                  )
                }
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
              OutlinedButton(
                onClick = { drawerOpen = true },
                modifier = Modifier.alignSelf("flex-start").maxWidth("100%"),
              ) {
                Text("Open inspector sheet")
              }

              CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Rtl) {
                ModalNavigationDrawer(
                  drawerState =
                    DrawerState(if (drawerOpen) DrawerValue.Open else DrawerValue.Closed),
                  drawerContent = {
                    CompositionLocalProvider(LocalLayoutDirection provides LayoutDirection.Ltr) {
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
                          modifier = Modifier.paragraph(),
                        )
                        FilledTonalButton(
                          onClick = { drawerOpen = false },
                          modifier =
                            Modifier.alignSelf("flex-start")
                              .height(ButtonDefaults.ExtraSmallContainerHeight),
                          contentPadding =
                            ButtonDefaults.contentPaddingFor(
                              ButtonDefaults.ExtraSmallContainerHeight
                            ),
                        ) {
                          Text("Close inspector")
                        }
                      }
                    }
                  },
                ) {}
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
              Column(modifier = Modifier.fillMaxWidth()) {
                Text(
                  text = "Regional Infrastructure Performance",
                  fontWeight = FontWeight.Bold,
                  modifier = Modifier.padding(8.dp),
                )
                Row(modifier = Modifier.fillMaxWidth()) {
                  Text(
                    text = "Region",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.3f).padding(8.dp),
                  )
                  Text(
                    text = "Uptime",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.25f).padding(8.dp),
                  )
                  Text(
                    text = "Latency",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.25f).padding(8.dp),
                  )
                  Text(
                    text = "Status",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.2f).padding(8.dp),
                  )
                }
                Row(modifier = Modifier.fillMaxWidth()) {
                  Text(
                    text = "us-central1",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.3f).padding(8.dp),
                  )
                  Text("99.99%", modifier = Modifier.weight(0.25f).padding(8.dp))
                  Text("12ms", modifier = Modifier.weight(0.25f).padding(8.dp))
                  Text("Active", modifier = Modifier.weight(0.2f).padding(8.dp))
                }
                Row(modifier = Modifier.fillMaxWidth()) {
                  Text(
                    text = "europe-west1",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.3f).padding(8.dp),
                  )
                  Text("99.95%", modifier = Modifier.weight(0.25f).padding(8.dp))
                  Text("24ms", modifier = Modifier.weight(0.25f).padding(8.dp))
                  Text("Active", modifier = Modifier.weight(0.2f).padding(8.dp))
                }
                Row(modifier = Modifier.fillMaxWidth()) {
                  Text(
                    text = "asia-east1",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.3f).padding(8.dp),
                  )
                  Text("99.98%", modifier = Modifier.weight(0.25f).padding(8.dp))
                  Text("48ms", modifier = Modifier.weight(0.25f).padding(8.dp))
                  Text("Active", modifier = Modifier.weight(0.2f).padding(8.dp))
                }
                Row(modifier = Modifier.fillMaxWidth()) {
                  Text(
                    text = "Global Average",
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.weight(0.3f).padding(8.dp),
                  )
                  Text("99.97% (28ms avg)", modifier = Modifier.weight(0.5f).padding(8.dp))
                  Text("Healthy", modifier = Modifier.weight(0.2f).padding(8.dp))
                }
              }
            }
          }
        }
      }
    }
  }
}
