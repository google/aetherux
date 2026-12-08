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
import androidx.compose.ui.draw.*
import androidx.compose.ui.focus.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.hapticfeedback.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.text.*
import androidx.compose.ui.text.font.*
import androidx.compose.ui.text.style.*
import androidx.compose.ui.unit.*
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 10: Device and OS integrations",
  description =
    "Native haptics, biometrics, camera/QR scanning, native sharing, and platform APIs in Aether.",
)
@Composable
fun DeviceIntegrationsScreen() {
  Column(modifier = Modifier.id("root_scope").tutorialScreenContainer()) {
    TutorialHeader(prevPath = "09_todomvc", nextPath = "11_inpage_navigation")

    var clipboardStatus by remember { mutableStateOf("") }
    var dialogResult by remember { mutableStateOf("No action triggered yet.") }
    var showInpageModal by remember { mutableStateOf(false) }
    var targetInputField by remember { mutableStateOf("") }
    var cameraFacing by remember { mutableStateOf("back") }
    var showLiveCamera by remember { mutableStateOf(false) }
    var cameraBarcode by remember { mutableStateOf("") }

    val clipboard = LocalClipboardManager.current
    val haptic = LocalHapticFeedback.current
    val platform = LocalAetherSys.current.platform
    val targetFocus = remember { FocusRequester() }

    Column(modifier = Modifier.weight(1.0f).fillMaxWidth().verticalScroll(rememberScrollState())) {
      Column(
        verticalArrangement = Arrangement.spacedBy(16.dp),
        modifier = Modifier.tutorialColumn().padding(16.dp),
      ) {
        // Lesson Intro Card
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Lesson 10: Device and OS integrations",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Test hardware and system integrations across Android, iOS, macOS, Windows, and Web using Web Standards, Expo, React Native, or Canonical Aether.",
            modifier = Modifier.tutorialBodyMedium(),
          )
          Text(
            text =
              buildAnnotatedString {
                append("Running on platform: ")
                withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(platform) }
              },
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
          )
        }

        // Haptic feedback Section
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Haptic feedback",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              buildAnnotatedString {
                append("Trigger vibrations using Web Standards (")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) {
                  append("navigator.vibrate")
                }
                append("), Expo (")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("Haptics.*") }
                append("), or Aether (")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) {
                  append("Aether.haptics(...)")
                }
                append(").")
              },
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { haptic("medium") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Vibrate (Web)")
            }
            FilledTonalButton(
              onClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress) },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Heavy Impact (Expo)")
            }
            FilledTonalButton(
              onClick = { haptic.performHapticFeedback(HapticFeedbackType.Confirm) },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Success (Expo)")
            }
            FilledTonalButton(
              onClick = { haptic.performHapticFeedback(HapticFeedbackType.Reject) },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Error Haptic (Aether)")
            }
          }
        }

        // Share and clipboard Section
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Share and clipboard",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              buildAnnotatedString {
                append("Access system clipboard and native sharing via standard ")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("navigator") }
                append(", Expo ")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("Clipboard") }
                append(", or Aether.")
              },
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { share(title = "Aether UX Web", url = "https://aetherux.dev") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Share Link")
            }
            FilledTonalButton(
              onClick = {
                clipboard.setText(AnnotatedString("Aether Web Standard Code"))
                haptic.performHapticFeedback(HapticFeedbackType.Confirm)
                clipboardStatus = "✅ Copied \"Aether Web Standard Code\" to clipboard!"
                delayed(2000) { clipboardStatus = "" }
              },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Copy Text (Web)")
            }
            FilledTonalButton(
              onClick = {
                clipboard.setText(AnnotatedString("Expo Clipboard Text"))
                haptic.performHapticFeedback(HapticFeedbackType.SegmentTick)
                clipboardStatus = "✅ Copied \"Expo Clipboard Text\" to clipboard!"
                delayed(2000) { clipboardStatus = "" }
              },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Copy Text (Expo)")
            }
          }
          if (clipboardStatus.isNotEmpty()) {
            Text(text = clipboardStatus, color = AetherTheme.colors.primary, fontSize = 12.sp)
          }
        }

        // 3. Focus & Inputs Section
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Programmatic field focus",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
          ) {
            OutlinedTextField(
              value = targetInputField,
              onValueChange = { targetInputField = it },
              placeholder = { Text("Type anything here") },
              singleLine = true,
              modifier =
                Modifier.id("target_input_field")
                  .focusRequester(targetFocus)
                  .weight(1.0f)
                  .flexShrink(1.0f),
            )
            FilledTonalButton(
              onClick = { targetFocus.requestFocus() },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Focus input")
            }
          }
        }

        // 4. Native Alerts Dialogs
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "System modal dialog",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(text = dialogResult, color = AetherTheme.colors.primary, fontSize = 14.sp)
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = {
                confirm(
                  "Do you want to save your progress?",
                  "Unsaved Changes",
                  confirmLabel = "Confirm",
                  cancelLabel = "Cancel",
                  onConfirm = {
                    dialogResult = "✅ Dialog changes confirmed!"
                    haptic.performHapticFeedback(HapticFeedbackType.Confirm)
                  },
                )
              },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Confirm Dialog (Aether)")
            }
            FilledTonalButton(
              onClick = { alert("Triggered natively across platforms!", "React Native Alert") },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("System Alert (RN)")
            }
          }
        }

        // In-page modal dialog
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "In-page modal dialog",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text = "This declarative in-page overlay renders directly in the component tree.",
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { showInpageModal = true },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text("Open in-page modal")
            }
          }

          Dialog(
            open = showInpageModal,
            modal = true,
            ariaModal = true,
            modifier = Modifier.className("tutorial-dialog"),
          ) {
            Column(
              verticalArrangement = Arrangement.spacedBy(12.dp),
              modifier =
                Modifier.background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
                  .padding(20.dp)
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
                  .maxWidth(320.dp)
                  .width("90%"),
            ) {
              Text(
                text = "In-page modal component",
                modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
              )
              Text(
                text =
                  "This is a custom declarative modal dialog rendered directly inside the Aether component tree.",
                modifier = Modifier.tutorialBodyMedium(),
              )
              Row(
                modifier = Modifier.padding(top = 8.dp),
                horizontalArrangement = Arrangement.End,
              ) {
                FilledTonalButton(
                  onClick = { showInpageModal = false },
                  modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
                  contentPadding =
                    ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
                ) {
                  Text("Close modal")
                }
              }
            }
          }
        }

        // 6. Live Camera & Viewfinder (Expo CameraView)
        Column(
          verticalArrangement = Arrangement.spacedBy(12.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Live camera and viewfinder (<CameraView>)",
            modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
          )
          Text(
            text =
              buildAnnotatedString {
                append("Cross-platform Expo ")
                withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("<CameraView>") }
                append(
                  " compiling to native camera surface on mobile and zero-VDOM video stream on Web."
                )
              },
            color = AetherTheme.colors.textMuted,
            fontSize = 14.sp,
            modifier = Modifier.paragraph(),
          )
          Row(
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            modifier = Modifier.flexWrap("wrap"),
          ) {
            FilledTonalButton(
              onClick = { showLiveCamera = !showLiveCamera },
              modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
              contentPadding =
                ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
            ) {
              Text(text = if (showLiveCamera) "Hide camera" else "Show live camera")
            }
            if (showLiveCamera) {
              FilledTonalButton(
                onClick = { cameraFacing = if (cameraFacing == "back") "front" else "back" },
                modifier = Modifier.height(ButtonDefaults.ExtraSmallContainerHeight),
                contentPadding =
                  ButtonDefaults.contentPaddingFor(ButtonDefaults.ExtraSmallContainerHeight),
              ) {
                Text(text = "Switch to ${if (cameraFacing == "back") "Front" else "Back"} Camera")
              }
            }
          }
          if (showLiveCamera) {
            Box(
              modifier =
                Modifier.fillMaxWidth()
                  .height(240.dp)
                  .clip(RoundedCornerShape(12.dp))
                  .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
            ) {
              CameraView(
                facing = cameraFacing,
                modifier = Modifier.fillMaxSize(),
                onBarcodeScanned = { event ->
                  cameraBarcode = event.data.orEmpty().ifEmpty { "Detected barcode" }
                  haptic.performHapticFeedback(HapticFeedbackType.Confirm)
                },
              ) {
                Column(
                  modifier =
                    Modifier.padding(8.dp)
                      .background(Color(0, 0, 0).copy(alpha = 0.6f), RoundedCornerShape(8.dp))
                      .position("absolute")
                      .right(12.dp)
                      .bottom(12.dp)
                      .left(12.dp)
                ) {
                  Text(
                    text =
                      if (cameraBarcode.isNotEmpty()) "Scanned: $cameraBarcode"
                      else "Live Viewfinder ($cameraFacing camera)",
                    color = Color.White,
                    fontSize = 12.sp,
                    textAlign = TextAlign.Center,
                  )
                }
              }
            }
          }
        }
      }
    }
  }
}
