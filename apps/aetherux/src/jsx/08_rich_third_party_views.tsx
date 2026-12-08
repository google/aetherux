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

import {NativeMapView} from '@aether/maps';
import TutorialHeader from './TutorialHeader';
export const metadata = {
  title: 'Lesson 8: Media, graphics and embedded content',
  description:
    'Embed images, video, audio, sandboxed HTML/iframes, maps, and canvas across Web, Android, and iOS in Aether.',
};

export default function RichThirdPartyViews(props: any) {
  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader prevPath="07_vector_canvas" nextPath="09_todomvc" />

        <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
          <VStack className="tutorial-column" style={{padding: 16, gap: 16}}>
            {/* Lesson Intro Card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h1 className="tutorial-title-large">
                  Lesson 8: Media, graphics and embedded content
                </h1>
                <p className="tutorial-body-medium">
                  Learn how to embed rich media primitives (images, video,
                  audio), sandboxed HTML/iframes, and platform-native viewports
                  (maps and canvas) across Android, iOS, and Web.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">
              Media and embedded primitives
            </h2>

            {/* Section 1: Responsive Images */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h3>Responsive image (&lt;img&gt; / &lt;Image&gt;)</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Images support srcset density variants, aspect-ratio
                  constraints, lazy loading, and accessible alt text.
                </p>

                <div
                  style={{
                    height: '140px',
                    borderRadius: 8,
                    overflow: 'hidden',
                    border: '1px solid var(--color-border)',
                  }}>
                  <img
                    src="https://images.unsplash.com/photo-1579546929518-9e396f3cc809?w=600&auto=format&fit=crop"
                    alt="Abstract colorful gradient"
                    loading="lazy"
                    style={{width: '100%', height: '100%', objectFit: 'cover'}}
                  />
                </div>
              </VStack>
            </div>

            {/* Section 2: Video Player */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h3>Native video player (&lt;video&gt; / &lt;Video&gt;)</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Standard video playback rendered natively via HTML5
                  &lt;video&gt; on Web, VideoView on Android, and AVPlayer on
                  iOS.
                </p>

                <div
                  style={{
                    height: '160px',
                    borderRadius: 8,
                    overflow: 'hidden',
                    backgroundColor: '#000',
                  }}>
                  <video
                    src="https://vjs.zencdn.net/v/oceans.mp4"
                    poster="https://vjs.zencdn.net/v/oceans.png"
                    controls={true}
                    playsInline={true}
                    style={{width: '100%', height: '100%'}}
                  />
                </div>
              </VStack>
            </div>

            {/* Section 3: Audio Player */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h3>Native audio player (&lt;audio&gt; / &lt;Audio&gt;)</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Lightweight audio streaming with native playback controls,
                  progress slider, and duration formatting.
                </p>

                <audio
                  src="https://www.soundhelix.com/examples/mp3/SoundHelix-Song-1.mp3"
                  controls={true}
                  preload="metadata"
                  style={{width: '100%'}}
                />
              </VStack>
            </div>

            {/* Section 4: Sandboxed HTML / iframe */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h3>Sandboxed HTML view (&lt;iframe&gt; / &lt;HTML&gt;)</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Embed sandboxed HTML or iframe containers to render rich web
                  pages and interactive third-party embeds safely.
                </p>

                <div
                  style={{
                    height: '120px',
                    borderRadius: 8,
                    overflow: 'hidden',
                    border: '1px solid var(--color-border)',
                  }}>
                  <iframe
                    srcDoc="<div style='padding:16px;background:#1e293b;color:#38bdf8;font-family:sans-serif;height:100%;box-sizing:border-box;'><h3>Hello from Sandboxed iframe!</h3><p style='color:#94a3b8;font-size:11px;'>This is a sandboxed web view loading plain HTML strings.</p></div>"
                    style={{width: '100%', height: '100%', border: 'none'}}
                  />
                </div>
              </VStack>
            </div>

            {/* Section 5: Custom Native Viewport (Google Maps) */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h3>Native map viewport (&lt;NativeMapView&gt;)</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Native clients register custom viewports to embed native
                  widgets with robust fallback handling.
                </p>

                <div
                  style={{
                    height: '180px',
                    borderRadius: 8,
                    overflow: 'hidden',
                  }}>
                  <NativeMapView
                    latitude="37.4220"
                    longitude="-122.0841"
                    zoom="14"
                    width="100%"
                    height="100%"
                    fallback={
                      <Box
                        style={{
                          padding: 24,
                          backgroundColor: '#fca5a5',
                          borderRadius: 8,
                          alignItems: 'center',
                          justifyContent: 'center',
                          height: '100%',
                        }}>
                        <span
                          style={{
                            fontSize: 'var(--text-xs)',
                            fontWeight: 'bold',
                            color: '#991b1b',
                          }}>
                          Platform-native map isn't supported in this client
                          version.
                        </span>
                      </Box>
                    }
                  />
                </div>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
