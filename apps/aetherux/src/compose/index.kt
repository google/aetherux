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
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import coil3.compose.AsyncImage
import com.google.aetherux.*
import com.google.aetherux.styles.*
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning

/** One layout opened from this screen. `rememberStorageState` persists these fields as JSON. */
data class RecentApp(val url: String, val name: String, val timestamp: Long)

@Screen(
  title = "AetherUX",
  description =
    "Native UI. Built for Agents. Explore interactive lessons covering layout fundamentals, reactive states, design tokens, gestures, and native integrations.",
)
@Composable
fun AetherUXHomeScreen() {
  val theme = rememberSystemState("theme")
  val context = LocalContext.current
  val scanner = remember {
    GmsBarcodeScanning.getClient(
      context,
      GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build(),
    )
  }

  var targetUrl by remember { mutableStateOf("") }
  var errorMessage by remember { mutableStateOf("") }
  var showCameraFallback by remember { mutableStateOf(false) }
  var recentApps by rememberStorageState("recentApps", listOf<RecentApp>())
  // This page is the Compose version; picking another dialect opens that dialect's version.
  var dialect by remember { mutableStateOf("Compose") }

  // Puts `url` first in the persisted recent list, shown as `host/path` for an http(s) URL.
  fun recordRecentApp(url: String) {
    val name =
      if (url.startsWith("http://") || url.startsWith("https://"))
        url
          .replace(Regex("^https?:[/][/]"), "")
          .replace(Regex("[?#].*$"), "")
          .replace(Regex("[/]$"), "")
      else url
    val entry = RecentApp(url = url, name = name, timestamp = System.currentTimeMillis())
    recentApps = (listOf(entry) + recentApps.filter { it.url != url }).take(4)
  }

  Column(modifier = Modifier.tutorialScreenContainer().fillMaxSize()) {
    Column(
      horizontalAlignment = Alignment.CenterHorizontally,
      modifier = Modifier.weight(1.0f).fillMaxWidth().verticalScroll(rememberScrollState()),
    ) {
      Column(
        verticalArrangement = Arrangement.spacedBy(20.dp),
        modifier = Modifier.widthIn(max = 640.dp).fillMaxWidth().padding(24.dp),
      ) {
        // Brand
        Column(
          verticalArrangement = Arrangement.spacedBy(20.dp),
          horizontalAlignment = Alignment.CenterHorizontally,
          modifier = Modifier.fillMaxWidth().padding(top = 16.dp),
        ) {
          AsyncImage(
            model =
              if (theme == "dark") "/images/aetherux_logo_white.svg"
              else "/images/aetherux_logo_black.svg",
            contentDescription = "AetherUX",
            modifier = Modifier.width(180.dp).height(30.dp).flexShrink(0f),
          )
          Text(
            text = "Native UI. Built for Agents.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            fontWeight = FontWeight.Medium,
            letterSpacing = 0.2.sp,
          )
        }

        if (errorMessage.isNotEmpty()) {
          Box(
            modifier =
              Modifier.fillMaxWidth()
                .background(AetherTheme.colors.errorSubtle, RoundedCornerShape(8.dp))
                .padding(12.dp)
          ) {
            Text(text = errorMessage, color = AetherTheme.colors.onErrorSubtle, fontSize = 12.sp)
          }
        }

        // 1. Interactive tutorial, in the dialect this page is written in.
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.tutorialCardSurface(),
        ) {
          Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(text = "Interactive tutorial", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Hands-on interactive lessons covering layouts, reactive state, design tokens, and device APIs across all four authoring frameworks.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
            )
          }
          SingleChoiceSegmentedButtonRow(modifier = Modifier.className("tutorial-lang-segment")) {
            listOf("Compose", "SwiftUI", "JSX", "Flutter").forEachIndexed { index, label ->
              SegmentedButton(
                selected = dialect == label,
                onClick = {
                  dialect = label
                  val id = label.lowercase()
                  if (id != "compose") {
                    navigate(if (id == "jsx") "/index" else "/$id/index", replace = true)
                  }
                },
                shape = SegmentedButtonDefaults.itemShape(index = index, count = 4),
              ) {
                Text(label)
              }
            }
          }
          Button(
            onClick = { navigate("/compose/00_overview_hub") },
            modifier = Modifier.align(Alignment.Start),
          ) {
            Text("Start tutorial ➔")
          }
        }

        // 2. Documentation
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.tutorialCardSurface(),
        ) {
          Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(text = "Documentation and guides", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                "Practical guides for embedding in Android and iOS apps and integrating server-driven UI.",
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
            )
          }
          FilledTonalButton(
            onClick = { navigate("/docs") },
            modifier = Modifier.align(Alignment.Start),
          ) {
            Text("Explore docs ➔")
          }
        }

        // 3. QR scan: Google's code scanner on Android, each platform's system scanner elsewhere.
        Row(
          horizontalArrangement = Arrangement.spacedBy(14.dp),
          verticalAlignment = Alignment.CenterVertically,
          modifier =
            Modifier.tutorialCardFilled().clickable {
              scanner
                .startScan()
                .addOnSuccessListener { barcode ->
                  val clean = (barcode.rawValue ?: "").trim()
                  if (clean.isNotEmpty()) {
                    haptic("success")
                    recordRecentApp(clean)
                    navigate(clean)
                  }
                }
                .addOnFailureListener { e ->
                  haptic("warning")
                  showCameraFallback = true
                }
            },
        ) {
          Box(
            contentAlignment = Alignment.Center,
            modifier =
              Modifier.size(40.dp)
                .background(AetherTheme.colors.surface, RoundedCornerShape(8.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp)),
          ) {
            Text(text = "📷", fontSize = 20.sp)
          }
          Column(
            verticalArrangement = Arrangement.spacedBy(2.dp),
            modifier = Modifier.weight(1.0f),
          ) {
            Text(text = "Scan QR code", modifier = Modifier.a11yHeadingLevel(3))
            Text(
              text =
                buildAnnotatedString {
                  append("Aether Studio or Terminal: ")
                  withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) {
                    append("bin/aether dev")
                  }
                },
              color = AetherTheme.colors.textMuted,
              fontSize = 12.sp,
            )
          }
          Text(text = "➔", color = AetherTheme.colors.textMuted, fontWeight = FontWeight.SemiBold)
        }

        // 4. Manual URL
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier = Modifier.tutorialCardSurface(),
        ) {
          Text(text = "Load layout or app URL", modifier = Modifier.a11yHeadingLevel(3))
          Form(
            onSubmit = {
              val clean = targetUrl.trim()
              if (clean.isNotEmpty()) {
                haptic("impact")
                errorMessage = ""
                targetUrl = ""
                recordRecentApp(clean)
                navigate(clean)
              } else {
                haptic("warning")
                errorMessage = "Please enter a valid layout or app URL."
              }
            }
          ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
              OutlinedTextField(
                value = targetUrl,
                onValueChange = { targetUrl = it },
                placeholder = { Text("https://example.com/welcome") },
                singleLine = true,
                modifier = Modifier.id("target_url_input").weight(1.0f),
              )
              FilledTonalButton(onClick = {}, modifier = Modifier.formSubmit()) { Text("Launch ➔") }
            }
          }
        }

        // 5. Recent layouts
        if (recentApps.isNotEmpty()) {
          Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Row(
              horizontalArrangement = Arrangement.SpaceBetween,
              verticalAlignment = Alignment.CenterVertically,
              modifier = Modifier.fillMaxWidth(),
            ) {
              Text(text = "Recent layouts", modifier = Modifier.a11yHeadingLevel(3))
              // Forgets every opened app: this list, and on an Android or iOS developer host the
              // trust and permission answers given to each origin (host_functions.md).
              TextButton(
                onClick = {
                  recentApps = listOf()
                  Aether.host("aether.devHost.resetOrigins")
                }
              ) {
                Text("Clear", fontSize = 12.sp, color = AetherTheme.colors.textMuted)
              }
            }
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
              recentApps.forEach { app ->
                Row(
                  horizontalArrangement = Arrangement.spacedBy(12.dp),
                  verticalAlignment = Alignment.CenterVertically,
                  modifier =
                    Modifier.tutorialCardInteractive().padding(12.dp).clickable {
                      navigate(app.url)
                    },
                ) {
                  Text(text = "🌐", fontSize = 18.sp)
                  Column(
                    verticalArrangement = Arrangement.spacedBy(2.dp),
                    modifier = Modifier.weight(1.0f),
                  ) {
                    Text(text = app.name, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                    Text(text = app.url, fontSize = 12.sp, color = AetherTheme.colors.textMuted)
                  }
                  Text(
                    text = formatDateTime(app.timestamp, "relative_time"),
                    fontSize = 12.sp,
                    color = AetherTheme.colors.textSubtle,
                  )
                }
              }
            }
          }
        }
      }

      Dialog(
        open = showCameraFallback,
        modal = true,
        ariaModal = true,
        modifier = Modifier.className("tutorial-dialog"),
      ) {
        Column(
          verticalArrangement = Arrangement.spacedBy(14.dp),
          horizontalAlignment = Alignment.CenterHorizontally,
          modifier =
            Modifier.background(AetherTheme.colors.surfaceContainer, RoundedCornerShape(16.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(16.dp))
              .padding(24.dp)
              .maxWidth(380.dp)
              .width("90%"),
        ) {
          Text(text = "📷", fontSize = 30.sp)
          Text(text = "Camera unavailable", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text =
              "No camera was found, permission was denied, or QR detection isn't supported on this browser. Try again or enter a layout URL.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
          ) {
            Button(onClick = { showCameraFallback = false }, modifier = Modifier.weight(1.0f)) {
              Text("Enter URL")
            }
            OutlinedButton(
              onClick = { showCameraFallback = false },
              modifier = Modifier.weight(1.0f),
            ) {
              Text("Close")
            }
          }
        }
      }
    }
  }
}
