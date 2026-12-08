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
  title: 'Lesson 5: Repeated feeds and lists',
  description:
    'Efficient infinite scrolling, lazy viewport hydration, and virtualized feeds in Aether.',
};

interface NewsFeedItem {
  readonly id: string;
  readonly category?: string;
  readonly source?: string;
  readonly time?: string;
  readonly title?: string;
  readonly imageUrl?: string;
}

/** Renders Lesson 5: repeated feeds and lists. */
export default function ScrollRepeatingFeeds(props: {
  readonly news_feed?: readonly NewsFeedItem[];
}) {
  const [searchQuery, setSearchQuery] = useState('');
  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="04_navigation_routing"
          nextPath="06_gestures_animations"
        />

        <ScrollView
          style={{
            flexDirection: 'column',
            flexGrow: 1,
          }}>
          <VStack className="tutorial-column"
            style={{
              padding: 16,
              gap: 16,
            }}>
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack
                style={{
                  gap: 8,
                }}>
                <h1 className="tutorial-title-large">
                  Lesson 5: Repeated feeds and lists
                </h1>
                <p className="tutorial-body-medium">
                  Learn how to render dynamic lists using the repeat_items
                  layout loop. Type in the field below to filter list items in
                  real time.
                </p>
              </VStack>
            </div>

            {/* Section 1: Server-Side Static Unrolled Feed */}
            <VStack style={{gap: 8}}>
              <h2 className="tutorial-title-medium">
                Server-side static feed (unfiltered)
              </h2>
              <VStack
                style={{
                  gap: 12,
                }}>
                {(props.news_feed || []).map((item) => (
                  <div
                    key={item.id}
                    style={{
                      padding: 12,
                      backgroundColor: 'var(--color-surface-subtle)',
                      borderRadius: 12,
                      border: '1px solid var(--color-border)',
                    }}>
                    <VStack
                      style={{
                        gap: 8,
                      }}>
                      <HStack
                        style={{
                          gap: 8,
                          alignItems: 'center',
                          width: '100%',
                        }}>
                        <div
                          style={{
                            padding: '2px 6px',
                            backgroundColor: 'var(--color-accent-subtle)',
                            borderRadius: 4,
                          }}>
                          <span
                            style={{
                              fontSize: 'var(--text-xs)',
                              fontWeight: 'bold',
                              color: 'var(--color-accent)',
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

            {/* Section 2: Client-Side Dynamic Repeater Feed */}
            <VStack style={{gap: 8}}>
              <h2 className="tutorial-title-medium">
                Client-side dynamic repeater feed (real-time filter)
              </h2>

              {/* Filter Input Box */}
              <div style={{padding: 4, width: '100%'}}>
                <input
                  type="search"
                  placeholder="Filter feed items"
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                />
              </div>

              <VStack
                style={{
                  gap: 12,
                }}>
                {(props.news_feed || [])
                  .filter(
                    (item) =>
                      !searchQuery ||
                      (item.title || '')
                        .toLowerCase()
                        .includes(searchQuery.toLowerCase()) ||
                      (item.source || '')
                        .toLowerCase()
                        .includes(searchQuery.toLowerCase()),
                  )
                  .map((item) => (
                    <div
                      key={item.id}
                      style={{
                        padding: 12,
                        backgroundColor: 'var(--color-surface-container)',
                        borderRadius: 12,
                        border: '1px solid var(--color-border)',
                      }}>
                      <VStack
                        style={{
                          gap: 8,
                        }}>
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
                        <div
                          style={{
                            height: '100px',
                            borderRadius: 6,
                            overflow: 'hidden',
                          }}>
                          <img
                            style={{
                              width: '100%',
                              height: '100%',
                              objectFit: 'cover',
                            }}
                            src={item.imageUrl}
                            alt={item.title}
                            data-zoomable="true"
                            data-gallery="news-feed"
                          />
                        </div>
                      </VStack>
                    </div>
                  ))}
              </VStack>

              {/* Scroll-triggered lazy subcomponent */}
              <VStack style={{gap: 8, marginTop: 12}}>
                <h2 className="tutorial-title-medium">
                  Scroll-triggered lazy subcomponent
                </h2>
                <LazyView
                  lazyTargetUrl="lazy_feed_item"
                  style={{minHeight: 140, width: '100%'}}>
                  <div
                    className="tutorial-shimmer-card"
                    infiniteAnimation="pulse:1500"
                    style={{height: 140, borderRadius: 12}}
                  />
                </LazyView>
              </VStack>
            </VStack>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
