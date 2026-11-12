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

import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 4: Navigation and routing',
  description: 'Master stack routing, nested views, declarative URL transitions, and deep linking in Aether.',
};

export default function NavigationRouting(props: any) {
  const router = useRouter();

  return (
    <main style={{ width: '100%', height: '100%', display: 'flex', flexDirection: 'column' }}>
      <Router
        initialPath="/home"
        historyMode="browser"
        width="100%"
        height="100%"
        title="Lesson 4: Navigation and routing">
        {/* Route 1: Home screen */}
        <Route path="/home" title="Lesson 4: Navigation and routing home">
          <VStack className="tutorial-screen-container">
            <TutorialHeader
              prevPath="03_design_tokens_theming"
              nextPath="05_scroll_repeating_feeds"
            />
            <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
              <VStack style={{padding: 16, gap: 16}}>
                {/* Lesson Intro Card */}
                <div
                  style={{
                    padding: 16,
                    backgroundColor: 'var(--color-surface)',
                    border: '1px solid var(--color-border)',
                    borderRadius: 12,
                  }}>
                  <VStack style={{gap: 8}}>
                    <h1 className="tutorial-title-large">Lesson 4: Navigation and routing</h1>
                    <p className="tutorial-body-medium">
                      Learn how to handle multi-screen routing with client-side navigation using declarative Router and Route tags.
                    </p>
                  </VStack>
                </div>

                {/* Demo Content */}
                <div
                  style={{
                    padding: 24,
                    backgroundColor: 'var(--color-surface-subtle)',
                    borderRadius: 12,
                    border: '1px solid var(--color-border)',
                    alignItems: 'center',
                  }}>
                  <VStack
                    style={{
                      gap: 16,
                      alignItems: 'center',
                    }}>
                    <span
                      style={{
                        fontSize: 'var(--text-base)',
                        fontWeight: '500',
                        color: 'var(--color-text)',
                      }}>
                      Sub-route screen: /home
                    </span>
                    <p
                      style={{
                        fontSize: 'var(--text-sm)',
                        textAlign: 'center',
                        color: 'var(--color-text-muted)',
                        margin: 0,
                      }}>
                      This is the default view loaded inside the demo's local Router path. Tap below to navigate to a sub-route.
                    </p>

                    {/* Click to Push screen */}
                    <Button
                      variant="primary"
                      size="md"
                      onClick={() => router.push('/details')}>
                      Go to details screen
                    </Button>
                  </VStack>
                </div>
              </VStack>
            </ScrollView>
          </VStack>
        </Route>

        {/* Route 2: Details screen */}
        <Route path="/details" title="Lesson 4: Details screen">
          <VStack
            style={{
              width: '100%',
              height: '100%',
              gap: 0,
              backgroundColor: 'var(--color-surface)',
            }}>
            {/* Header */}
            <div
              style={{
                padding: 12,
                backgroundColor: 'var(--color-surface-container)',
                borderBottom: '1px solid var(--color-border)',
              }}>
              <HStack
                style={{
                  gap: 8,
                  alignItems: 'center',
                  width: '100%',
                }}>
                {/* Back navigation button */}
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() => router.back()}>
                  Back
                </Button>
                <div style={{flexGrow: 1}} />
                <h2 className="tutorial-title-medium">Sub-route details</h2>
                <div style={{flexGrow: 1}} />
                {/* Spacer matching Back button width roughly to balance title center alignment */}
                <div style={{width: '60px', height: '1px'}} />
              </HStack>
            </div>

            <ScrollView style={{flexDirection: 'column', flexGrow: 1}}>
              <VStack style={{padding: 16, gap: 16}}>
                {/* Demo Content for /details */}
                <div
                  style={{
                    padding: 24,
                    backgroundColor: 'var(--color-surface-subtle)',
                    borderRadius: 12,
                    border: '1px solid var(--color-border)',
                    alignItems: 'center',
                  }}>
                  <VStack
                    style={{
                      gap: 16,
                      alignItems: 'center',
                    }}>
                    <span
                      style={{
                        fontSize: 'var(--text-base)',
                        fontWeight: '500',
                        color: 'var(--color-text)',
                      }}>
                      Sub-route screen: /details
                    </span>
                    <p
                      style={{
                        fontSize: 'var(--text-sm)',
                        textAlign: 'center',
                        color: 'var(--color-text-muted)',
                        margin: 0,
                      }}>
                      The router pushed this screen onto the navigation stack. You can return to /home or replace the history state.
                    </p>

                    <HStack style={{gap: 12}}>
                      <Button
                        variant="secondary"
                        size="md"
                        onClick={() => router.back()}>
                        Back to home
                      </Button>

                      <Button
                        variant="outline"
                        size="md"
                        onClick={() => router.replace('/home')}>
                        Replace with /home
                      </Button>
                    </HStack>
                  </VStack>
                </div>
              </VStack>
            </ScrollView>
          </VStack>
        </Route>
      </Router>
    </main>
  );
}
