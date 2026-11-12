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
  title: 'Lesson 16: Normalized entities and cross-screen sync',
  description:
    'Edit a normalized entity once and see it change on every screen, with optimistic saves that roll back when the server rejects them.',
};

export default function GlobalEntitiesDemo() {
  const router = useRouter();
  const [selectedId, setSelectedId] = useSession('item_1');
  // The edits waiting for Save; empty means "unchanged".
  const [draftPrice, setDraftPrice] = useState('');
  const [draftStatus, setDraftStatus] = useState('');
  const [simulateError, setSimulateError] = useState(false);
  // The last save's outcome: 'idle', 'pending', 'saved' or 'failed'.
  const [saveState, setSaveState] = useState('idle');
  const [saveMessage, setSaveMessage] = useState(
    'Change the price or the stock status, then save.',
  );

  const [product, updateProduct] = useEntity('product', selectedId || 'item_1');
  // Declared so the catalog loads when this screen is opened directly. Lesson
  // 15 declares the same set with the same options: a resource id names one
  // cache entry for the whole app (AE1089 otherwise).
  useEntitySet('inventory_items', {
    fetchUrl: '/resources/initial_feed.json',
    entityType: 'product',
    staleTimeMs: 300000,
  });

  const activeTitle =
    product?.title ||
    (selectedId === 'item_2'
      ? 'Wireless Noise-Canceling Earbuds'
      : selectedId === 'item_3'
        ? 'Mechanical Ergonomic Keyboard'
        : 'Coffee Maker Pro');
  const activePrice =
    product?.price ||
    (selectedId === 'item_2'
      ? '$129.99'
      : selectedId === 'item_3'
        ? '$159.00'
        : '$79.99');
  const activeStatus = product?.status || 'In Stock';
  const shownPrice = draftPrice || activePrice;
  const shownStatus = draftStatus || activeStatus;
  const hasDraft = draftPrice !== '' || draftStatus !== '';

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader prevPath="15_async_resources" nextPath="17_i18n" />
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
                <h1 className="tutorial-title-large">
                  Lesson 16: Normalized entities and cross-screen sync
                </h1>
                <p className="tutorial-body-medium">
                  Lesson 15 and this screen share the inventory_items entity
                  set, so each product is stored once. Save an edit here and
                  Lesson 15 shows it immediately, before the server answers. If
                  the server rejects the change, it is rolled back on both
                  screens.
                </p>
              </VStack>
            </div>

            {/* Product Selector */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface-subtle)',
                borderRadius: 12,
                border: '1px solid var(--color-border)',
              }}>
              <VStack style={{gap: 12}}>
                <span
                  style={{
                    fontSize: 'var(--text-base)',
                    fontWeight: '600',
                    color: 'var(--color-text)',
                  }}>
                  Product
                </span>
                <HStack style={{gap: 8, flexWrap: 'wrap'}}>
                  {['item_1', 'item_2', 'item_3'].map((id) => (
                    <Button
                      key={id}
                      variant={
                        (selectedId || 'item_1') === id ? 'primary' : 'outline'
                      }
                      size="sm"
                      onClick={() => {
                        setSelectedId(id);
                        setDraftPrice('');
                        setDraftStatus('');
                        setSaveState('idle');
                        setSaveMessage(
                          'Change the price or the stock status, then save.',
                        );
                      }}>
                      {id === 'item_1'
                        ? 'Coffee Maker'
                        : id === 'item_2'
                          ? 'Earbuds'
                          : 'Keyboard'}
                    </Button>
                  ))}
                </HStack>
              </VStack>
            </div>

            {/* Editor Card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                borderRadius: 12,
                border: '1px solid var(--color-border)',
              }}>
              <VStack style={{gap: 16}}>
                <VStack style={{gap: 4}}>
                  <h2
                    style={{
                      fontSize: 'var(--text-lg)',
                      fontWeight: '700',
                      color: 'var(--color-text)',
                      margin: 0,
                    }}>
                    {activeTitle}
                  </h2>
                  <span
                    style={{
                      fontSize: 'var(--text-sm)',
                      color: 'var(--color-text-muted)',
                    }}>
                    {`Saved: ${activePrice} · ${activeStatus}`}
                  </span>
                </VStack>

                {/* Price */}
                <HStack
                  style={{
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 12,
                    flexWrap: 'wrap',
                  }}>
                  <span
                    style={{
                      fontSize: 'var(--text-sm)',
                      fontWeight: '600',
                      color: 'var(--color-text)',
                    }}>
                    Price
                  </span>
                  <HStack
                    style={{alignItems: 'center', gap: 8, flexWrap: 'wrap'}}>
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => {
                        const cur =
                          parseNumber(shownPrice, {
                            style: 'currency',
                            currency: 'USD',
                            locale: 'en-US',
                          }) ?? 50;
                        // The catalog feed stores prices as en-US USD strings ("$79.99"), so this
                        // handler parses and writes that wire format rather than the device
                        // locale. Display-only text should omit `locale` and follow sys.deviceLocale.
                        setDraftPrice(
                          formatNumber(Math.max(10, cur - 10), {
                            style: 'currency',
                            currency: 'USD',
                            locale: 'en-US',
                          }),
                        );
                      }}>
                      − $10
                    </Button>
                    <span
                      style={{
                        minWidth: 72,
                        textAlign: 'center',
                        fontSize: 'var(--text-base)',
                        fontWeight: '700',
                        color: 'var(--color-text)',
                      }}>
                      {shownPrice}
                    </span>
                    <Button
                      variant="outline"
                      size="sm"
                      onClick={() => {
                        const cur =
                          parseNumber(shownPrice, {
                            style: 'currency',
                            currency: 'USD',
                            locale: 'en-US',
                          }) ?? 50;
                        setDraftPrice(
                          formatNumber(cur + 10, {
                            style: 'currency',
                            currency: 'USD',
                            locale: 'en-US',
                          }),
                        );
                      }}>
                      + $10
                    </Button>
                  </HStack>
                </HStack>

                {/* Stock status */}
                <VStack style={{gap: 8}}>
                  <span
                    style={{
                      fontSize: 'var(--text-sm)',
                      fontWeight: '600',
                      color: 'var(--color-text)',
                    }}>
                    Stock status
                  </span>
                  <SegmentedControl
                    value={shownStatus}
                    options={['In Stock', 'Low Stock']}
                    onChange={(e: any) => setDraftStatus(e.target.value)}
                  />
                </VStack>

                {/* Server failure simulation */}
                <HStack
                  style={{
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 12,
                  }}>
                  <VStack style={{gap: 2, flexShrink: 1}}>
                    <span
                      style={{
                        fontSize: 'var(--text-sm)',
                        fontWeight: '600',
                        color: 'var(--color-text)',
                      }}>
                      Simulate server error (404)
                    </span>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        color: 'var(--color-text-muted)',
                      }}>
                      Save to an endpoint that does not exist, so the change is
                      rolled back.
                    </span>
                  </VStack>
                  <Switch
                    checked={simulateError}
                    aria-label="Simulate server error"
                    onChange={(e: any) => setSimulateError(e.target.checked)}
                  />
                </HStack>

                {/* Actions */}
                <HStack
                  style={{
                    gap: 8,
                    justifyContent: 'flex-end',
                    flexWrap: 'wrap',
                  }}>
                  <Button
                    variant="ghost"
                    size="md"
                    disabled={!hasDraft}
                    onClick={() => {
                      setDraftPrice('');
                      setDraftStatus('');
                      setSaveState('idle');
                      setSaveMessage('Changes discarded.');
                    }}>
                    Discard
                  </Button>
                  {/* The optimistic patch and the request that confirms it share
                      one rollbackId: a failed request restores the fields on every
                      screen before `.catch` runs. */}
                  <Button
                    variant="primary"
                    size="md"
                    disabled={!hasDraft}
                    onClick={() => {
                      updateProduct(
                        {price: shownPrice, status: shownStatus},
                        {rollbackId: 'lesson16_save'},
                      );
                      setDraftPrice('');
                      setDraftStatus('');
                      setSaveState('pending');
                      setSaveMessage(
                        'Saving… Lesson 15 already shows the new values.',
                      );
                      Aether.dispatchAction(
                        simulateError
                          ? '/api/products/mutate_nonexistent_endpoint_404'
                          : '/resources/mutation_ack.json',
                        undefined,
                        undefined,
                        undefined,
                        {rollbackOnError: true, rollbackId: 'lesson16_save'},
                      )
                        .then(() => {
                          setSaveState('saved');
                          setSaveMessage('✓ Saved on every screen.');
                        })
                        .catch((err: any) => {
                          setSaveState('failed');
                          setSaveMessage(
                            `✕ ${err.message}. The change was rolled back on every screen.`,
                          );
                        });
                    }}>
                    Save changes
                  </Button>
                </HStack>

                {/* Save result */}
                <div
                  aria-live="polite"
                  style={{
                    padding: '10px 14px',
                    borderRadius: 8,
                    minHeight: 38,
                    display: 'flex',
                    alignItems: 'center',
                    backgroundColor:
                      saveState === 'saved'
                        ? 'var(--color-success-subtle, #ecfdf5)'
                        : saveState === 'failed'
                          ? 'var(--color-error-subtle, #fef2f2)'
                          : 'var(--color-surface-container, #f1f5f9)',
                    border:
                      saveState === 'saved'
                        ? '1px solid var(--color-success, #059669)'
                        : saveState === 'failed'
                          ? '1px solid var(--color-error, #dc2626)'
                          : '1px solid var(--color-border, #e2e8f0)',
                  }}>
                  <span
                    style={{
                      fontSize: 'var(--text-sm)',
                      fontWeight: '600',
                      color:
                        saveState === 'saved'
                          ? 'var(--color-success, #047857)'
                          : saveState === 'failed'
                            ? 'var(--color-error, #b91c1c)'
                            : 'var(--color-text, #334155)',
                    }}>
                    {saveMessage}
                  </span>
                </div>
              </VStack>
            </div>

            {/* Cross-Screen Verification Callout */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface-subtle)',
                borderRadius: 12,
                border: '1px solid var(--color-border)',
              }}>
              <VStack style={{gap: 10}}>
                <h3
                  style={{
                    fontSize: 'var(--text-base)',
                    fontWeight: '700',
                    color: 'var(--color-text)',
                    margin: 0,
                  }}>
                  See it on Lesson 15
                </h3>
                <p
                  style={{
                    fontSize: 'var(--text-sm)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  The catalog there reads the same entities, so saved prices and
                  Low Stock badges are already live without a network fetch.
                  This demo is served from static files: Reload from server on
                  Lesson 15 fetches the original catalog again, where a real
                  backend would return the saved values.
                </p>
                <HStack>
                  <Button
                    variant="outline"
                    size="md"
                    onClick={() =>
                      router.push('15_async_resources', {
                        prefetch: 'hover',
                        transition: 'slide-right',
                      })
                    }>
                    Open Lesson 15 →
                  </Button>
                </HStack>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
