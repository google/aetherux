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

interface RecentApp {
  url: string;
  name: string;
  timestamp: number;
}

export const metadata = {
  title: 'AetherUX',
  description:
    'AI-First Native UI. Explore interactive lessons covering layout fundamentals, reactive states, design tokens, gestures, and native integrations.',
};

export default function AetherUXHomeScreen() {
  const router = useRouter();
  const theme = useTheme();

  const [targetUrl, setTargetUrl] = useState('');
  const [errorMessage, setErrorMessage] = useState('');
  const [showCameraFallback, setShowCameraFallback] = useState(false);
  const [recentApps, setRecentApps] = useStorage<RecentApp[]>([]);
  const [tutorialLanguage, setTutorialLanguage] = useStorage('jsx');

  // Record a newly opened URL into the persistent recentApps storage
  const recordRecentApp = (url: string) => {
    const current: RecentApp[] = Array.isArray(recentApps) ? recentApps : [];
    const filtered = current.filter(
      (item: any) => item && item.url !== url && item !== url,
    );

    // An http(s) URL is shown without its scheme, query, fragment or
    // trailing slash: `host/path`. (Each pattern matches at most once; the
    // `g` flag is the form the native evaluators take, and `[/]` needs no
    // escape in any of their regex dialects.)
    const name =
      url.startsWith('http://') || url.startsWith('https://')
        ? url
            .replace(/^https?:[/][/]/g, '')
            .replace(/[?#].*$/g, '')
            .replace(/[/]$/g, '')
        : url;

    const entry: RecentApp = {url, name, timestamp: Date.now()};
    const updated = [entry, ...filtered].slice(0, 4);

    setRecentApps(updated);
  };

  // QR Code Scanner Action
  const handleScanQrCode = async () => {
    try {
      const scannedUrl = await Aether.camera.scanQrCode();
      if (scannedUrl && scannedUrl.trim().length > 0) {
        const clean = scannedUrl.trim();
        Aether.haptics('success');
        recordRecentApp(clean);
        router.push(clean);
      }
    } catch (e: any) {
      if (e?.message !== 'Cancelled') {
        Aether.haptics('warning');
        setShowCameraFallback(true);
      }
    }
  };

  // Manual URL Launch Action
  const handleLaunchUrl = () => {
    if (targetUrl && targetUrl.trim().length > 0) {
      const clean = targetUrl.trim();
      Aether.haptics('impact');
      setErrorMessage('');
      setTargetUrl('');
      recordRecentApp(clean);
      router.push(clean);
    } else {
      Aether.haptics('warning');
      setErrorMessage('Please enter a valid layout or app URL.');
    }
  };

  return (
    <main>
      <VStack
        className="tutorial-screen-container"
        style={{
          minHeight: '100%',
        }}>
        <ScrollView>
          <VStack
            style={{
              gap: 20,
              padding: 24,
              maxWidth: 640,
              width: '100%',
              margin: '0 auto',
            }}>
            {/* Header Brand */}
            <VStack
              style={{
                gap: 20,
                alignItems: 'center',
                textAlign: 'center',
                marginTop: 16,
              }}>
              <HStack
                style={{
                  gap: 12,
                  alignItems: 'center',
                  justifyContent: 'center',
                }}>
                <img
                  src={
                    theme === 'dark'
                      ? '/images/aetherux_logo_white.svg'
                      : '/images/aetherux_logo_black.svg'
                  }
                  style={{width: '180px', height: '30px', flexShrink: 0}}
                  alt="AetherUX"
                />
              </HStack>
              <p
                style={{
                  fontSize: 'var(--text-sm)',
                  color: 'var(--color-text-muted)',
                  fontWeight: '500',
                  letterSpacing: '0.2px',
                  margin: 0,
                }}>
                AI-First Native UI
              </p>
            </VStack>

            {/* Error banner if any */}
            {errorMessage && (
              <div
                style={{
                  padding: 12,
                  backgroundColor: 'var(--color-error-subtle)',
                  borderRadius: 8,
                }}>
                <p
                  style={{
                    color: 'var(--color-on-error-subtle)',
                    fontSize: 'var(--text-xs)',
                    margin: 0,
                  }}>
                  {errorMessage}
                </p>
              </div>
            )}

            {/* 1. Interactive Tutorial Link */}
            <VStack
              className="tutorial-card-surface"
              style={{
                gap: 12,
              }}>
              <VStack style={{gap: 4}}>
                <h3>Interactive tutorial</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    lineHeight: 'var(--leading-normal)',
                    margin: 0,
                  }}>
                  Hands-on interactive lessons covering layouts, reactive state,
                  design tokens, and device APIs across all four authoring
                  frameworks.
                </p>
              </VStack>
              <SegmentedControl
                className="tutorial-lang-segment"
                aria-label="Tutorial authoring language"
                value={tutorialLanguage}
                options={[
                  {label: 'JSX', value: 'jsx'},
                  {label: 'Compose', value: 'compose'},
                  {label: 'SwiftUI', value: 'swiftui'},
                  {label: 'Flutter', value: 'flutter'},
                ]}
                onChange={(e: {target: {value: string}}) =>
                  setTutorialLanguage(e.target.value)
                }
              />
              <Button
                variant="primary"
                size="md"
                onClick={() =>
                  router.push(
                    `/${tutorialLanguage ? tutorialLanguage : 'jsx'}/00_overview_hub`,
                  )
                }
                style={{
                  alignSelf: 'flex-start',
                }}>
                Start tutorial ➔
              </Button>
            </VStack>

            {/* 2. Documentation & Guides Link */}
            <VStack
              className="tutorial-card-surface"
              style={{
                gap: 12,
              }}>
              <VStack style={{gap: 4}}>
                <h3>Documentation and guides</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    lineHeight: 'var(--leading-normal)',
                    margin: 0,
                  }}>
                  Practical guides for embedding in Android and iOS apps and
                  integrating server-driven UI.
                </p>
              </VStack>
              <Button
                variant="secondary"
                size="md"
                onClick={() => router.push('/docs')}
                style={{
                  alignSelf: 'flex-start',
                  marginTop: 4,
                }}>
                Explore docs ➔
              </Button>
            </VStack>

            {/* 3. Quick QR Scan Card */}
            <div className="tutorial-card-filled" onClick={handleScanQrCode}>
              <HStack style={{gap: 14, alignItems: 'center'}}>
                <div
                  style={{
                    width: 40,
                    height: 40,
                    display: 'flex',
                    borderRadius: 'var(--radius-md)',
                    backgroundColor: 'var(--color-surface)',
                    border: '1px solid var(--color-border)',
                    alignItems: 'center',
                    justifyContent: 'center',
                    flexShrink: 0,
                  }}>
                  <span style={{fontSize: 'var(--text-xl)'}}>📷</span>
                </div>
                <VStack style={{gap: 2, flexGrow: 1}}>
                  <h3>Scan QR code</h3>
                  <p
                    style={{
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                      margin: 0,
                    }}>
                    Aether Studio or Terminal: <code>bin/aether dev</code>
                  </p>
                </VStack>
                <span
                  style={{
                    fontSize: 'var(--text-sm)',
                    fontWeight: '600',
                    color: 'var(--color-text-muted)',
                  }}>
                  ➔
                </span>
              </HStack>
            </div>

            {/* 4. Manual URL Input Form */}
            <VStack
              className="tutorial-card-surface"
              style={{
                gap: 12,
              }}>
              <h3>Load layout or app URL</h3>
              <form
                onSubmit={(e: any) => {
                  e.preventDefault();
                  handleLaunchUrl();
                }}>
                <HStack style={{gap: 8}}>
                  <input
                    type="text"
                    id="target_url_input"
                    placeholder="https://example.com/welcome"
                    value={targetUrl}
                    onChange={(e: any) => setTargetUrl(e.target.value)}
                    style={{
                      flexGrow: 1,
                      padding: 10,
                      borderRadius: 8,
                      border: '1px solid var(--color-border)',
                      backgroundColor: 'var(--color-surface)',
                      fontSize: 'var(--text-sm)',
                    }}
                  />
                  <Button variant="secondary" size="md" type="submit">
                    Launch ➔
                  </Button>
                </HStack>
              </form>
            </VStack>

            {/* 5. Persistent Recent Layouts List */}
            {recentApps?.length > 0 ? (
              <VStack
                className="tutorial-card-surface"
                style={{
                  gap: 12,
                }}>
                <HStack
                  style={{
                    justifyContent: 'space-between',
                    alignItems: 'center',
                  }}>
                  <h3>Recent layouts</h3>
                  {/* Forgets every opened app: the recent list here, and on an
                      Android or iOS developer host the trust and permission
                      answers given to each origin (host_functions.md). On web
                      nothing is registered under that id, so it is a no-op. */}
                  <Button
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      setRecentApps([]);
                      Aether.host('aether.devHost.resetOrigins');
                    }}
                    style={{
                      padding: '4px 8px',
                      fontSize: 'var(--text-xs)',
                      color: 'var(--color-text-muted)',
                    }}>
                    Clear
                  </Button>
                </HStack>

                <VStack style={{gap: 8}}>
                  {(recentApps || []).map((app: any) => (
                    <div
                      key={app.url || app.id || app.title}
                      className="tutorial-card-interactive clickable"
                      onClick={() => router.push(app.url)}
                      style={{
                        padding: '12px 14px',
                      }}>
                      <HStack style={{alignItems: 'center', gap: 12}}>
                        <span style={{fontSize: 'var(--text-lg)'}}>🌐</span>
                        <VStack
                          style={{flexGrow: 1, gap: 2, overflow: 'hidden'}}>
                          <span
                            style={{
                              fontSize: 'var(--text-sm)',
                              fontWeight: '600',
                            }}>
                            {app.name}
                          </span>
                          <span
                            style={{
                              fontSize: 'var(--text-xs)',
                              color: 'var(--color-text-muted)',
                            }}>
                            {app.url}
                          </span>
                        </VStack>
                        <span
                          style={{
                            fontSize: 'var(--text-xs)',
                            color: 'var(--color-text-subtle)',
                          }}>
                          {formatDateTime(app.timestamp, 'relative_time')}
                        </span>
                      </HStack>
                    </div>
                  ))}
                </VStack>
              </VStack>
            ) : null}

            {/* Camera Fallback SDUI Modal Dialog */}
            <Dialog
              open={showCameraFallback}
              className="tutorial-dialog"
              aria-modal="true">
              <VStack
                style={{
                  backgroundColor: 'var(--color-surface-container)',
                  border: '1px solid var(--color-border)',
                  borderRadius: 16,
                  padding: 24,
                  maxWidth: 380,
                  width: '90%',
                  gap: 14,
                  alignItems: 'center',
                  textAlign: 'center',
                  boxShadow: '0 16px 40px rgba(0, 0, 0, 0.5)',
                }}>
                <span style={{fontSize: 'var(--text-3xl)'}}>📷</span>
                <h3>Camera unavailable</h3>
                <p
                  style={{
                    fontSize: 'var(--text-sm)',
                    color: 'var(--color-text-muted)',
                    lineHeight: 'var(--leading-normal)',
                    margin: 0,
                  }}>
                  No camera was found, permission was denied, or QR detection
                  isn't supported on this browser. Try again or enter a layout
                  URL.
                </p>
                <HStack style={{gap: 10, width: '100%', marginTop: 8}}>
                  <Button
                    variant="primary"
                    size="md"
                    onClick={() => setShowCameraFallback(false)}
                    style={{flexGrow: 1}}>
                    Enter URL
                  </Button>
                  <Button
                    variant="secondary"
                    size="md"
                    onClick={() => setShowCameraFallback(false)}
                    style={{flexGrow: 1}}>
                    Close
                  </Button>
                </HStack>
              </VStack>
            </Dialog>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
