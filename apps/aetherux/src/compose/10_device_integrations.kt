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
    val targetFocus = remember { FocusRequester() }

    Column(
      verticalArrangement = Arrangement.spacedBy(16.dp),
      modifier =
        Modifier.weight(1.0f).fillMaxWidth().verticalScroll(rememberScrollState()).padding(16.dp),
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
          modifier = Modifier.tutorialBodyMedium().paragraph(),
        )
        Text(
          text =
            buildAnnotatedString {
              append("Running on platform: ")
              withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append(Platform.OS) }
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
              withStyle(SpanStyle(fontFamily = FontFamily.Monospace)) { append("navigator.vibrate") }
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
          Button(
            onClick = { haptic("medium") },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Vibrate (Web)")
          }
          Button(
            onClick = { haptic.performHapticFeedback(HapticFeedbackType.LongPress) },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Heavy Impact (Expo)")
          }
          Button(
            onClick = { haptic.performHapticFeedback(HapticFeedbackType.Confirm) },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Success (Expo)")
          }
          Button(
            onClick = { haptic.performHapticFeedback(HapticFeedbackType.Reject) },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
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
          Button(
            onClick = { share(title = "Aether UX Web", url = "https://aetherux.dev") },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Share Link")
          }
          Button(
            onClick = {
              clipboard.setText(AnnotatedString("Aether Web Standard Code"))
              haptic.performHapticFeedback(HapticFeedbackType.Confirm)
              clipboardStatus = "✅ Copied \"Aether Web Standard Code\" to clipboard!"
              delayed(2000) { clipboardStatus = "" }
            },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Copy Text (Web)")
          }
          Button(
            onClick = {
              clipboard.setText(AnnotatedString("Expo Clipboard Text"))
              haptic.performHapticFeedback(HapticFeedbackType.SegmentTick)
              clipboardStatus = "✅ Copied \"Expo Clipboard Text\" to clipboard!"
              delayed(2000) { clipboardStatus = "" }
            },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Copy Text (Expo)")
          }
        }
        if (clipboardStatus.isNotEmpty()) {
          Text(
            text = clipboardStatus,
            color = AetherTheme.colors.primary,
            fontSize = 12.sp,
          )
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
          Button(
            onClick = { targetFocus.requestFocus() },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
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
        Text(
          text = dialogResult,
          color = AetherTheme.colors.primary,
          fontSize = 14.sp,
        )
        Row(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          modifier = Modifier.flexWrap("wrap"),
        ) {
          Button(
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
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Confirm Dialog (Aether)")
          }
          Button(
            onClick = { alert("Triggered natively across platforms!", "React Native Alert") },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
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
          Button(
            onClick = { showInpageModal = true },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text("Open in-page modal")
          }
        }

        Dialog(
          visibleKey = "showInpageModal",
          modal = true,
          ariaModal = true,
          modifier = Modifier.className("tutorial-dialog").open(showInpageModal),
        ) {
          Column(
            verticalArrangement = Arrangement.spacedBy(12.dp),
            modifier =
              Modifier.background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
                .padding(20.dp)
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
                .maxWidth(320)
                .width("90%"),
          ) {
            Text(
              text = "In-page modal component",
              modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
            )
            Text(
              text =
                "This is a custom declarative modal dialog rendered directly inside the Aether component tree.",
              modifier = Modifier.tutorialBodyMedium().paragraph(),
            )
            Row(modifier = Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.End) {
              Button(
                onClick = { showInpageModal = false },
                variant = ComponentVariant.Secondary,
                size = ComponentSize.Small,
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
              append(" compiling to native camera surface on mobile and zero-VDOM video stream on Web.")
            },
          color = AetherTheme.colors.textMuted,
          fontSize = 14.sp,
          modifier = Modifier.paragraph(),
        )
        Row(
          horizontalArrangement = Arrangement.spacedBy(8.dp),
          modifier = Modifier.flexWrap("wrap"),
        ) {
          Button(
            onClick = { showLiveCamera = !showLiveCamera },
            variant = ComponentVariant.Secondary,
            size = ComponentSize.Small,
          ) {
            Text(text = if (showLiveCamera) "Hide camera" else "Show live camera")
          }
          if (showLiveCamera) {
            Button(
              onClick = { cameraFacing = if (cameraFacing == "back") "front" else "back" },
              variant = ComponentVariant.Secondary,
              size = ComponentSize.Small,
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
              modifier = Modifier.fillMaxSize().facing(cameraFacing),
              onBarcodeScanned = { event ->
                cameraBarcode = event.data ?: "Detected barcode"
                haptic.performHapticFeedback(HapticFeedbackType.Confirm)
              },
            ) {
              Column(
                modifier =
                  Modifier.padding(8.dp)
                    .background("rgba(0, 0, 0, 0.6)", RoundedCornerShape(8.dp))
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
