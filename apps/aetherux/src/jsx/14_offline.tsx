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

export interface OfflineFeedItem {
  id: string;
  title: string;
  summary: string;
  timestamp: string;
}

export interface OfflineScreenProps {
  news_feed?: OfflineFeedItem[];
  sys?: {theme: string; scale: string; platform: string};
}

// Remix-Style Loader: Prepares initial dynamic state on the backend
export const loader = async () => {
  return {
    news_feed: [
      {
        id: 'story_1',
        title: 'Offline-first server-driven UI architecture in production',
        summary:
          'How Aether caches layout ASTs and dynamic state in local client storage for 0ms cold paint.',
        timestamp: 'Just now',
      },
      {
        id: 'story_2',
        title: 'Zero-Waterfall Multiplatform Rendering',
        summary:
          'Eliminating client-side network roundtrips with pre-bound server-driven state.',
        timestamp: '5m ago',
      },
    ],
  };
};

// Remix-Style Action: Handles mutations and returns state deltas
export const action = async ({payload}: {payload: any}) => {
  return {
    last_synced: Date.now(),
    status: 'synced',
  };
};

export const metadata = {
  title: 'Lesson 14: Offline resilience and persistence',
  description:
    'Eager layout manifests, IndexedDB offline state, and zero-waterfall multiplatform rendering in Aether.',
  offline: 'eager',
};

export default function OfflineResilienceDemo(props: OfflineScreenProps) {
  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="13_component_gallery"
          nextPath="15_async_resources"
        />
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
                  Lesson 14: Offline resilience and persistence
                </h1>
                <p className="tutorial-body-medium">
                  Learn how eager layout manifests and multi-tier IndexedDB
                  storage enable fast startup rendering and offline network
                  resilience.
                </p>
              </VStack>
            </div>

            {/* Offline Engine Architecture Overview */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8}}>
                <h2
                  style={{
                    fontSize: 'var(--text-xl)',
                    fontWeight: 'bold',
                    color: 'var(--color-text)',
                    margin: 0,
                  }}>
                  Offline resilience
                </h2>
                <p
                  style={{
                    color: 'var(--color-text-muted)',
                    fontSize: 'var(--text-sm)',
                    margin: 0,
                  }}>
                  {
                    'This screen uses offline="eager" to pre-cache the page layout manifest during idle time. Dynamic state data is injected by the backend and cached in local client storage (IndexedDB on Web, SQLite on Mobile) for fast offline cold paints.'
                  }
                </p>
              </VStack>
            </div>

            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface-subtle)',
                borderRadius: 12,
                border: '1px solid var(--color-border)',
              }}>
              <VStack style={{gap: 12}}>
                <h3
                  style={{
                    fontSize: 'var(--text-base)',
                    fontWeight: '600',
                    color: 'var(--color-primary)',
                    margin: 0,
                  }}>
                  Persisted data feed (cached layout)
                </h3>
                <p
                  style={{
                    color: 'var(--color-text-muted)',
                    fontSize: 'var(--text-sm)',
                    margin: 0,
                  }}>
                  The news feed below is bound directly to the layout and cached
                  locally. If you disable your network connection, Aether loads
                  the layout and renders cached data immediately from client
                  storage without network waterfalls.
                </p>
              </VStack>
            </div>

            {/* Render Persisted Feed Items */}
            <VStack style={{gap: 12}}>
              {(props.news_feed || []).map((item: any) => (
                <div
                  key={item.id}
                  style={{
                    padding: 12,
                    backgroundColor: 'var(--color-surface-container)',
                    borderRadius: 12,
                    border: '1px solid var(--color-border)',
                  }}>
                  <VStack style={{gap: 8}}>
                    <HStack
                      style={{
                        gap: 8,
                        alignItems: 'center',
                        width: '100%',
                      }}>
                      <div
                        style={{
                          padding: '2px 6px',
                          backgroundColor: 'var(--color-primary-subtle)',
                          borderRadius: 4,
                        }}>
                        <span
                          style={{
                            fontSize: 'var(--text-xs)',
                            fontWeight: 'bold',
                            color: 'var(--color-primary)',
                          }}>
                          {item.category}
                        </span>
                      </div>
                      <span
                        style={{
                          fontSize: 'var(--text-xs)',
                          color: 'var(--color-text-muted)',
                        }}>
                        {item.source}
                      </span>
                      <div style={{flexGrow: 1}} />
                      <span
                        style={{
                          fontSize: 'var(--text-xs)',
                          color: 'var(--color-text-muted)',
                        }}>
                        {item.time}
                      </span>
                    </HStack>
                    <p
                      style={{
                        fontSize: 'var(--text-sm)',
                        fontWeight: 'bold',
                        color: 'var(--color-text)',
                        margin: 0,
                      }}>
                      {item.title}
                    </p>
                  </VStack>
                </div>
              ))}
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
