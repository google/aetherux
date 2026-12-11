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

// Gestures and Animations Demo

import TutorialHeader from './TutorialHeader';

export const metadata = {
  title: 'Lesson 6: Gestures and micro-animations',
  description:
    'Direct manipulation gestures, drag-drop physics, and declarative micro-animations in Aether.',
};

export default function GesturesAnimations(props: any) {
  const [dragX, setDragX] = useState(0);
  const [isPressed, setIsPressed] = useState(false);
  const [lastGesture, setLastGesture] = useState('None');
  const [cards, setCards] = useState([
    '1. Prioritize Tasks',
    '2. Execute Implementation',
    '3. Verify Across Platforms',
  ]);
  const [draggedIdx, setDraggedIdx] = useState(-1);
  const [snapX, setSnapX] = useState(0);
  const [snapIdx, setSnapIdx] = useState(0);
  const [zoomScale, setZoomScale] = useState(1);
  const [zoomAngle, setZoomAngle] = useState(0);
  const [bottomSheetOpen, setBottomSheetOpen] = useState(false);
  const [sheetDetent, setSheetDetent] = useState(0);
  const [minPrice, setMinPrice] = useState(80);
  const [maxPrice, setMaxPrice] = useState(320);

  const handleCardDrop = (targetIdx: number) => {
    if (draggedIdx >= 0 && draggedIdx !== targetIdx) {
      const next = [...cards];
      const [moved] = next.splice(draggedIdx, 1);
      next.splice(targetIdx, 0, moved);
      setCards(next);
    }
    setDraggedIdx(-1);
  };

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="05_scroll_repeating_feeds"
          nextPath="07_vector_canvas"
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
                  Lesson 6: Gestures and micro-animations
                </h1>
                <p className="tutorial-body-medium">
                  Learn how to handle double taps, long presses, drag offsets,
                  and drag-and-drop card reordering.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">Advanced interactions</h2>

            {/* Section 1: Double Tap & Long Press */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack
                style={{
                  gap: 12,
                  alignItems: 'center',
                }}>
                <h3>Tap gestures</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Double-tap or long-press the card below.
                </p>

                {/* Telemetry Indicator */}
                <span
                  id="telemetry_label"
                  style={{
                    fontSize: 'var(--text-sm)',
                    fontWeight: 'bold',
                    color: 'var(--color-primary)',
                  }}>
                  {'Last Gesture: ' + lastGesture}
                </span>

                {/* Platform-Agnostic Reactive Gesture Card */}
                <Box
                  id="gesture_card"
                  style={{
                    alignSelf: 'center',
                    padding: 24,
                    backgroundColor: isPressed
                      ? 'var(--color-primary)'
                      : 'var(--color-surface-subtle)',
                    borderRadius: 12,
                    border: isPressed
                      ? '3px solid #fff'
                      : '3px solid var(--color-primary)',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                  className="clickable"
                  onDoubleTap={() => {
                    setIsPressed(true);
                    setLastGesture('Double-tapped');
                  }}
                  onLongPress={() => {
                    setIsPressed(false);
                    setLastGesture('Long-pressed');
                  }}>
                  <span
                    id="card_text"
                    style={{
                      fontSize: 'var(--text-base)',
                      fontWeight: 'bold',
                      color: isPressed ? '#fff' : 'var(--color-text)',
                    }}>
                    {isPressed
                      ? 'Long press to reset'
                      : 'Double-tap or long-press'}
                  </span>
                </Box>
              </VStack>
            </div>

            {/* Section 2: Drag Bindings */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Horizontal swipe coordinates</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Drag the card left and right to see reactive translation
                  coordinates in real time.
                </p>

                {/* Drag Container Track */}
                <div
                  style={{
                    width: '100%',
                    height: '60px',
                    backgroundColor: 'var(--color-surface-subtle)',
                    borderRadius: 30,
                    padding: 4,
                    overflow: 'hidden',
                  }}>
                  {/* Swipeable Thumb */}
                  <Box
                    style={{
                      width: '52px',
                      height: '52px',
                      backgroundColor: 'var(--color-primary)',
                      borderRadius: 26,
                      alignItems: 'center',
                      justifyContent: 'center',
                      transform: `translate(${dragX || 0}px, 0px)`,
                    }}
                    onDrag={(dx: number) => setDragX(dx)}>
                    <span
                      style={{
                        fontSize: 'var(--text-xl)',
                        fontWeight: 'bold',
                        color: 'var(--color-on-primary)',
                        textAlign: 'center',
                        lineHeight: '1',
                      }}>
                      ↔
                    </span>
                  </Box>
                </div>

                <span
                  id="drag_offset_label"
                  style={{
                    fontSize: 'var(--text-xs)',
                    fontWeight: 'bold',
                    textAlign: 'center',
                    color: 'var(--color-primary)',
                  }}>
                  {'Drag Offset: ' +
                    (dragX !== undefined
                      ? Math.round(Number(dragX)) + 'px'
                      : '0px')}
                </span>
              </VStack>
            </div>

            {/* Section 3: Drag & Drop Card Reordering */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Drag and drop card reordering</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Drag and drop the cards to reorder them in the list.
                </p>

                <VStack style={{gap: 8}}>
                  {cards.map((card: string, idx: number) => (
                    <div
                      key={idx}
                      id={`dnd_card_${idx}`}
                      draggable={true}
                      onDragStart={() => setDraggedIdx(idx)}
                      onDragOver={(e: any) => e.preventDefault?.()}
                      onDragEnd={() => setDraggedIdx(-1)}
                      onDrop={() => handleCardDrop(idx)}
                      style={{
                        padding: 14,
                        backgroundColor:
                          draggedIdx === idx
                            ? 'var(--color-surface-subtle)'
                            : 'var(--color-surface)',
                        border:
                          draggedIdx === idx
                            ? '2px dashed var(--color-primary)'
                            : '1px solid var(--color-border)',
                        borderRadius: 8,
                        cursor: 'grab',
                        display: 'flex',
                        flexDirection: 'row',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                      }}>
                      <span
                        style={{
                          fontSize: 'var(--text-sm)',
                          fontWeight: 'bold',
                          color: 'var(--color-text)',
                        }}>
                        {card}
                      </span>
                      <span
                        style={{
                          fontSize: 'var(--text-xs)',
                          color: 'var(--color-text-muted)',
                        }}>
                        ⋮⋮
                      </span>
                    </div>
                  ))}
                </VStack>
              </VStack>
            </div>

            {/* Section 4: Snap-Point Swipe Card */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Snap-point swipe card</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Drag left or right and release to fling and spring onto the
                  nearest snap stop.
                </p>
                <div
                  style={{
                    width: '100%',
                    height: '60px',
                    backgroundColor: 'var(--color-surface-subtle)',
                    borderRadius: 30,
                    padding: 4,
                    overflow: 'hidden',
                  }}>
                  <Box
                    id="snap_card"
                    style={{
                      width: '96px',
                      height: '52px',
                      backgroundColor: 'var(--color-primary)',
                      borderRadius: 26,
                      alignItems: 'center',
                      justifyContent: 'center',
                      transform: `translate(${snapX}px, 0px)`,
                      transition: 'transform spring',
                    }}
                    onDrag={(dx: number) => setSnapX(dx)}
                    dragBounds={{minX: 0, maxX: 200}}
                    snapPointsX={[0, 100, 200]}
                    snapIndexKey="snapIdx"
                    releaseSpring="spring">
                    <span
                      style={{
                        fontSize: 'var(--text-sm)',
                        fontWeight: 'bold',
                        color: 'var(--color-on-primary)',
                      }}>
                      Snap ↔
                    </span>
                  </Box>
                </div>
                <span
                  id="snap_stop_label"
                  style={{
                    fontSize: 'var(--text-xs)',
                    fontWeight: 'bold',
                    color: 'var(--color-primary)',
                  }}>
                  {'Snap Stop: ' + snapIdx}
                </span>
              </VStack>
            </div>

            {/* Section 5: Pinch & Rotate Surface */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12, alignItems: 'center'}}>
                <h3>Pinch and rotate surface</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Pinch to zoom (0.5x–3.0x) or twist to rotate (-45° to 45°),
                  with rubber-band bounce back.
                </p>
                <Box
                  id="pinch_surface"
                  style={{
                    alignSelf: 'center',
                    width: '140px',
                    height: '90px',
                    backgroundColor: 'var(--color-surface-subtle)',
                    borderRadius: 12,
                    border: '2px solid var(--color-primary)',
                    alignItems: 'center',
                    justifyContent: 'center',
                    transform: `scale(${zoomScale})`,
                  }}
                  onPinch={(s: number) => setZoomScale(s)}
                  minScale={0.5}
                  maxScale={3}
                  onRotate={(deg: number) => setZoomAngle(deg)}
                  minRotation={-45}
                  maxRotation={45}>
                  <span
                    style={{
                      fontSize: 'var(--text-sm)',
                      fontWeight: 'bold',
                      color: 'var(--color-text)',
                    }}>
                    Pinch / Rotate
                  </span>
                </Box>
                <span
                  id="pinch_label"
                  style={{
                    fontSize: 'var(--text-xs)',
                    fontWeight: 'bold',
                    color: 'var(--color-primary)',
                  }}>
                  {'Scale: ' + zoomScale}
                </span>
                <Button
                  variant="primary"
                  onClick={() => {
                    setZoomScale(1);
                    setZoomAngle(0);
                  }}>
                  Reset transform
                </Button>
              </VStack>
            </div>

            {/* Section 6: Multi-Detent Bottom Sheet */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Multi-detent bottom sheet</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Open a platform-native bottom sheet with peek, half, and full
                  detents.
                </p>
                <Button
                  variant="primary"
                  style={{alignSelf: 'flex-start'}}
                  onClick={() => setBottomSheetOpen(true)}>
                  Open detent sheet
                </Button>
              </VStack>
            </div>

            {/* Section 7: Price-Range Filter */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 12}}>
                <h3>Price-range filter</h3>
                <p
                  style={{
                    fontSize: 'var(--text-xs)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  Drag both thumbs on one track with a minimum separation of
                  $40.
                </p>
                <Slider
                  id="price_range"
                  value={minPrice}
                  inputStateKey="minPrice"
                  rangeEndKey="maxPrice"
                  min={0}
                  max={500}
                  step={10}
                  minDistance={40}
                />
                <span
                  id="price_range_label"
                  style={{
                    fontSize: 'var(--text-xs)',
                    fontWeight: 'bold',
                    color: 'var(--color-primary)',
                  }}>
                  {'Min: $' + minPrice}
                </span>
              </VStack>
            </div>

            <BottomSheet
              open={bottomSheetOpen}
              detents={[0.35, 0.7, 1]}
              detentKey="sheetDetent"
              backgroundInteractionUpTo={0}>
              <VStack style={{padding: 16, gap: 12}}>
                <h3>Place details</h3>
                <p
                  style={{
                    fontSize: 'var(--text-sm)',
                    color: 'var(--color-text-muted)',
                    margin: 0,
                  }}>
                  {'Active detent index: ' + sheetDetent}
                </p>
                <HStack style={{gap: 8}}>
                  <Button variant="primary" onClick={() => setSheetDetent(0)}>
                    Peek
                  </Button>
                  <Button variant="primary" onClick={() => setSheetDetent(1)}>
                    Half
                  </Button>
                  <Button variant="primary" onClick={() => setSheetDetent(2)}>
                    Full
                  </Button>
                </HStack>
                <Button
                  variant="primary"
                  onClick={() => setBottomSheetOpen(false)}>
                  Close
                </Button>
              </VStack>
            </BottomSheet>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
