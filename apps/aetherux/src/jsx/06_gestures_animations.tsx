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
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
