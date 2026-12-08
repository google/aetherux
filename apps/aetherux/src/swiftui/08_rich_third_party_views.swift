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
import WebKit

@Screen(
  title: "Lesson 8: Media, graphics and embedded content",
  description:
    "Embed images, video, audio, sandboxed HTML/iframes, maps, and canvas across Web, Android, and iOS in Aether."
)
struct RichThirdPartyViewsScreen: View {
  @State private var htmlPage = WebPage()

  var body: some View {
    VStack(spacing: 0) {
      TutorialHeader(
        prevPath: "07_vector_canvas",
        nextPath: "09_todomvc"
      )

      ScrollView {
        VStack(alignment: .leading, spacing: 16) {
          TutorialCard {
            Text("Lesson 8: Media, graphics and embedded content")
              .tutorialTitleLarge()
              .accessibilityHeading(.h1)

            Text(
              "Learn how to embed rich media primitives (images, video, audio), sandboxed HTML/iframes, and platform-native viewports (maps and canvas) across Android, iOS, and Web."
            )
            .tutorialBodyMedium()
          }

          Text("Media and embedded primitives")
            .tutorialTitleMedium()
            .accessibilityHeading(.h2)

          TutorialCard {
            Text("Responsive image (<img> / <Image>)")
              .accessibilityHeading(.h3)

            Text(
              "Images support srcset density variants, aspect-ratio constraints, lazy loading, and accessible alt text."
            )
            .font(.caption)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            AsyncImage(
              url: URL(
                string:
                  "https://images.unsplash.com/photo-1579546929518-9e396f3cc809?w=600&auto=format&fit=crop"
              )
            ) { image in
              image
                .resizable()
                .scaledToFill()
            } placeholder: {
              Color.clear
            }
            .accessibilityLabel("Abstract colorful gradient")
            .frame(maxWidth: .infinity, minHeight: 140, maxHeight: 140)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
              RoundedRectangle(cornerRadius: 8)
                .stroke(AetherTheme.colors.border, lineWidth: 1)
            )
          }

          TutorialCard {
            Text("Native video player (<video> / <Video>)")
              .accessibilityHeading(.h3)

            Text(
              "Standard video playback rendered natively via HTML5 <video> on Web, VideoView on Android, and AVPlayer on iOS."
            )
            .font(.caption)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            VStack {
              Video(
                url: "https://vjs.zencdn.net/v/oceans.mp4",
                poster: "https://vjs.zencdn.net/v/oceans.png",
                controls: true,
                playsInline: true
              )
              .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .frame(maxWidth: .infinity, minHeight: 160, maxHeight: 160)
            .background(Color.black)
            .clipShape(RoundedRectangle(cornerRadius: 8))
          }

          TutorialCard {
            Text("Native audio player (<audio> / <Audio>)")
              .accessibilityHeading(.h3)

            Text(
              "Lightweight audio streaming with native playback controls, progress slider, and duration formatting."
            )
            .font(.caption)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            Audio(
              url: "https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3",
              controls: true,
              preload: "metadata"
            )
            .frame(maxWidth: .infinity)
          }

          TutorialCard {
            Text("Sandboxed HTML view (<iframe> / <HTML>)")
              .accessibilityHeading(.h3)

            Text(
              "Embed sandboxed HTML or iframe containers to render rich web pages and interactive third-party embeds safely."
            )
            .font(.caption)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            VStack {
              WebView(htmlPage)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .onAppear {
                  htmlPage.load(
                    html:
                      "<div style='padding:16px;background:#1e293b;color:#38bdf8;font-family:sans-serif;height:100%;box-sizing:border-box;'><h3>Hello from Sandboxed iframe!</h3><p style='color:#94a3b8;font-size:11px;'>This is a sandboxed web view loading plain HTML strings.</p></div>"
                  )
                }
            }
            .frame(maxWidth: .infinity, minHeight: 120, maxHeight: 120)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
              RoundedRectangle(cornerRadius: 8)
                .stroke(AetherTheme.colors.border, lineWidth: 1)
            )
          }

          TutorialCard {
            Text("Native map viewport (<NativeMapView>)")
              .accessibilityHeading(.h3)

            Text(
              "Native clients register custom viewports to embed native widgets with robust fallback handling."
            )
            .font(.caption)
            .foregroundStyle(AetherTheme.colors.textMuted)
            .lineSpacing(AetherTheme.leading.normal)

            NativeMapView(
              latitude: "37.4220",
              longitude: "-122.0841",
              zoom: "14",
              width: "100%",
              height: "100%",
              fallback: {
                VStack {
                  Text("Platform-native map isn't supported in this client version.")
                    .font(.caption.bold())
                    .foregroundStyle(Color(red: 153 / 255, green: 27 / 255, blue: 27 / 255))
                }
                .padding(24)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .center)
                .background(Color(red: 252 / 255, green: 165 / 255, blue: 165 / 255))
                .clipShape(RoundedRectangle(cornerRadius: 8))
              }
            )
            .frame(maxWidth: .infinity, minHeight: 180, maxHeight: 180)
            .clipShape(RoundedRectangle(cornerRadius: 8))
          }
        }
        .padding(16)
        .tutorialColumn()
      }
    }
    .tutorialScreenContainer()
  }
}
