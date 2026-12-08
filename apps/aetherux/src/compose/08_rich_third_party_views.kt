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

import android.webkit.WebView
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.*
import androidx.compose.ui.unit.*
import androidx.compose.ui.viewinterop.AndroidView
import coil3.compose.AsyncImage
import com.google.aetherux.*
import com.google.aetherux.styles.*

@Screen(
  title = "Lesson 8: Media, graphics and embedded content",
  description =
    "Embed images, video, audio, sandboxed HTML/iframes, maps, and canvas across Web, Android, and iOS in Aether.",
)
@Composable
fun RichThirdPartyViewsScreen() {
  Column(modifier = Modifier.tutorialScreenContainer()) {
    TutorialHeader(prevPath = "07_vector_canvas", nextPath = "09_todomvc")

    Column(modifier = Modifier.weight(1.0f).verticalScroll(rememberScrollState())) {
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
            text = "Lesson 8: Media, graphics and embedded content",
            modifier = Modifier.tutorialTitleLarge().a11yHeadingLevel(1),
          )
          Text(
            text =
              "Learn how to embed rich media primitives (images, video, audio), sandboxed HTML/iframes, and platform-native viewports (maps and canvas) across Android, iOS, and Web.",
            modifier = Modifier.tutorialBodyMedium(),
          )
        }

        Text(
          text = "Media and embedded primitives",
          modifier = Modifier.tutorialTitleMedium().a11yHeadingLevel(2),
        )

        // Section 1: Responsive Images
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(text = "Responsive image (<img> / <Image>)", modifier = Modifier.a11yHeadingLevel(3))
          Text(
            text =
              "Images support srcset density variants, aspect-ratio constraints, lazy loading, and accessible alt text.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          Box(
            modifier =
              Modifier.height(140.dp)
                .clip(RoundedCornerShape(8.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
          ) {
            AsyncImage(
              model =
                "https://images.unsplash.com/photo-1579546929518-9e396f3cc809?w=600&auto=format&fit=crop",
              contentDescription = "Abstract colorful gradient",
              contentScale = ContentScale.Crop,
              modifier = Modifier.fillMaxSize().loading("lazy"),
            )
          }
        }

        // Section 2: Video Player
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Native video player (<video> / <Video>)",
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(
            text =
              "Standard video playback rendered natively via HTML5 <video> on Web, VideoView on Android, and AVPlayer on iOS.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          Box(
            modifier =
              Modifier.height(160.dp).clip(RoundedCornerShape(8.dp)).background(Color.Black)
          ) {
            Video(
              src = "https://vjs.zencdn.net/v/oceans.mp4",
              poster = "https://vjs.zencdn.net/v/oceans.png",
              controls = true,
              playsInline = true,
              autoPlay = false,
              modifier = Modifier.fillMaxSize(),
            )
          }
        }

        // Section 3: Audio Player
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Native audio player (<audio> / <Audio>)",
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(
            text =
              "Lightweight audio streaming with native playback controls, progress slider, and duration formatting.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          Audio(
            src = "https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3",
            controls = true,
            preload = "metadata",
            modifier = Modifier.fillMaxWidth(),
          )
        }

        // Section 4: Sandboxed HTML / iframe
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Sandboxed HTML view (<iframe> / <HTML>)",
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(
            text =
              "Embed sandboxed HTML or iframe containers to render rich web pages and interactive third-party embeds safely.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          Box(
            modifier =
              Modifier.height(120.dp)
                .clip(RoundedCornerShape(8.dp))
                .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(8.dp))
          ) {
            AndroidView(
              factory = { context ->
                WebView(context).apply {
                  loadDataWithBaseURL(
                    null,
                    "<div style='padding:16px;background:#1e293b;color:#38bdf8;font-family:sans-serif;height:100%;box-sizing:border-box;'><h3>Hello from Sandboxed iframe!</h3><p style='color:#94a3b8;font-size:11px;'>This is a sandboxed web view loading plain HTML strings.</p></div>",
                    "text/html",
                    "UTF-8",
                    null,
                  )
                }
              },
              modifier = Modifier.fillMaxSize(),
            )
          }
        }

        // Section 5: Custom Native Viewport (Google Maps)
        Column(
          verticalArrangement = Arrangement.spacedBy(8.dp),
          modifier =
            Modifier.padding(16.dp)
              .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
              .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp)),
        ) {
          Text(
            text = "Native map viewport (<NativeMapView>)",
            modifier = Modifier.a11yHeadingLevel(3),
          )
          Text(
            text =
              "Native clients register custom viewports to embed native widgets with robust fallback handling.",
            color = AetherTheme.colors.textMuted,
            fontSize = 12.sp,
            modifier = Modifier.paragraph(),
          )

          // Native map viewport
          Box(modifier = Modifier.height(180.dp).clip(RoundedCornerShape(8.dp))) {
            NativeMapView(
              latitude = 37.4220,
              longitude = -122.0841,
              zoom = 14,
              modifier = Modifier.fillMaxSize(),
              fallback = {
                Box(
                  contentAlignment = Alignment.Center,
                  modifier =
                    Modifier.padding(24.dp)
                      .background(Color(0xFFFCA5A5L), RoundedCornerShape(8.dp))
                      .fillMaxHeight(),
                ) {
                  Text(
                    text = "Platform-native map isn't supported in this client version.",
                    color = Color(0xFF991B1BL),
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                  )
                }
              },
            )
          }
        }
      }
    }
  }
}
