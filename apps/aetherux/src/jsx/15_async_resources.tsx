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
  title: 'Lesson 15: Async resources and state deltas',
  description:
    'Declarative resource fetching, useEntitySet, and atomic state mutations in Aether.',
};

export default function AsyncResourcesDemo() {
  const [resourceStatus, setResourceStatus] = useState(
    '⚡ Live catalog synchronized',
  );
  const [items, {loading, error, refetch}] = useEntitySet('inventory_items', {
    fetchUrl: '/resources/initial_feed.json',
    entityType: 'product',
    // Lesson 16 declares the same set with the same options: a resource id
    // names one cache entry for the whole app (AE1089 otherwise).
    staleTimeMs: 300000,
  });

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader prevPath="14_offline" nextPath="16_entities" />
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
                  Lesson 15: Async resources and state deltas
                </h1>
                <p className="tutorial-body-medium">
                  Fetch a catalog declaratively with useEntitySet and apply
                  atomic state deltas (append, update, remove). Lesson 16 edits
                  the same entities, so its changes are reflected here across
                  screens. This demo is served from static files: Reload from
                  server fetches the original catalog again, where a real
                  backend would return the saved values.
                </p>
              </VStack>
            </div>

            {/* Asynchronous Resource Section */}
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
                  Asynchronous resource loading
                </h2>
                <p
                  style={{
                    color: 'var(--color-text-muted)',
                    fontSize: 'var(--text-sm)',
                    margin: 0,
                  }}>
                  The useEntitySet hook connects declarative views to remote API
                  endpoints with configurable caching, stale-while-revalidate
                  policies, and atomic mutation helpers.
                </p>
              </VStack>
            </div>

            {/* Resource Actions and List */}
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
                  Live resource mutations
                </h3>
                <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                  <Button
                    variant="primary"
                    size="sm"
                    onClick={() => {
                      refetch();
                      setResourceStatus('⚡ Live catalog synchronized');
                    }}>
                    Reload from server
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      Aether.dispatchAction('/resources/delta_append.json')
                    }>
                    Add
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      Aether.dispatchAction('/resources/delta_update.json')
                    }>
                    Update
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={() =>
                      Aether.dispatchAction('/resources/delta_remove.json')
                    }>
                    Delete
                  </Button>
                </HStack>

                <div
                  style={{
                    padding: '10px 14px',
                    backgroundColor: 'var(--color-surface-container, #f1f5f9)',
                    border: '1px solid var(--color-border, #e2e8f0)',
                    borderRadius: 8,
                    minHeight: 38,
                    display: 'flex',
                    alignItems: 'center',
                  }}>
                  <span
                    style={{
                      fontSize: 'var(--text-sm)',
                      fontWeight: '500',
                      color: 'var(--color-text, #334155)',
                    }}>
                    {resourceStatus}
                  </span>
                </div>

                {/* Inventory Items Feed */}
                <VStack style={{gap: 8, marginTop: 8}}>
                  {items?.map((item: any) => (
                    <div
                      key={item.id}
                      className="clickable"
                      onClick={() => {
                        sessionStorage.setItem('selectedId', item.id);
                        Aether.navigate('16_entities', {
                          prefetch: 'hover',
                          transition: 'slide-left',
                        });
                      }}
                      style={{
                        padding: 12,
                        backgroundColor: 'var(--color-surface)',
                        borderRadius: 8,
                        border: '1px solid var(--color-border)',
                        cursor: 'pointer',
                      }}>
                      <HStack
                        style={{
                          alignItems: 'center',
                          width: '100%',
                          gap: 12,
                        }}>
                        {/* Left Column: Title + Metadata Sub-row */}
                        <VStack style={{gap: 4}}>
                          <span
                            style={{
                              fontSize: 'var(--text-sm)',
                              fontWeight: '600',
                              color: 'var(--color-text)',
                            }}>
                            {item.title}
                          </span>
                          <HStack style={{alignItems: 'center', gap: 8}}>
                            <span
                              style={{
                                fontSize: 'var(--text-xs)',
                                color: 'var(--color-text-muted)',
                              }}>
                              {`ID: ${item.id}`}
                            </span>
                            <div
                              style={{
                                padding: '2px 8px',
                                backgroundColor:
                                  item.status === 'Low Stock'
                                    ? '#fffbeb'
                                    : item.status === 'New Arrival'
                                      ? '#eff6ff'
                                      : '#ecfdf5',
                                border:
                                  item.status === 'Low Stock'
                                    ? '1px solid #fde68a'
                                    : item.status === 'New Arrival'
                                      ? '1px solid #bfdbfe'
                                      : '1px solid #a7f3d0',
                                borderRadius: 4,
                              }}>
                              <span
                                style={{
                                  fontSize: 'var(--text-xs)',
                                  fontWeight: '600',
                                  color:
                                    item.status === 'Low Stock'
                                      ? '#92400e'
                                      : item.status === 'New Arrival'
                                        ? '#1e40af'
                                        : '#065f46',
                                }}>
                                {item.status || 'In Stock'}
                              </span>
                            </div>
                          </HStack>
                        </VStack>

                        {/* Flexible Spacer */}
                        <div style={{flexGrow: 1}} />

                        {/* Far Right: Price */}
                        <span
                          style={{
                            fontSize: 'var(--text-base)',
                            fontWeight: '700',
                            color: 'var(--color-text)',
                            whiteSpace: 'nowrap',
                          }}>
                          {item.price}
                        </span>
                      </HStack>
                    </div>
                  ))}
                </VStack>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
