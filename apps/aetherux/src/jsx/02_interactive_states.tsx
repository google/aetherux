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
  title: 'Lesson 2: State and user inputs',
  description:
    'Explore reactive local state, session state, and form controls in Aether.',
};

export default function InteractiveStates() {
  const theme = useTheme();
  const [count, setCount] = useState(0);
  const [stepValue, setStepValue] = useState(1);
  const [username, setUsername] = useSession('');
  const [zipcode, setZipcode] = useState('');
  // Derived on every render rather than stored: the error clears as soon as
  // the text is a five-digit ZIP code, with no handler to keep in sync.
  const zipInvalid = zipcode !== '' && !/^[0-9]{5}$/.test(zipcode);
  const [bio, setBio] = useSession('');

  useEffect(() => {
    // Initial mount effect demo
  }, []);

  return (
    <main>
      <VStack className="tutorial-screen-container">
        <TutorialHeader
          prevPath="01_layout_fundamentals"
          nextPath="03_design_tokens_theming"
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
                <h1 className="tutorial-title-large">
                  Lesson 2: State and user inputs
                </h1>
                <p className="tutorial-body-medium">
                  Learn how to accept text input and bind user interactions,
                  such as taps and typing, to dynamic local variables.
                </p>
              </VStack>
            </div>

            <h2 className="tutorial-title-medium">State-driven UI updates</h2>

            {/* Section 1: Button Counter */}
            <div
              style={{
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
                borderRadius: 12,
              }}>
              <VStack style={{gap: 8, alignItems: 'center'}}>
                <h3>Reactive counter</h3>

                {/* Large Counter Display Badge */}
                <Box
                  style={{
                    padding: 16,
                    backgroundColor: 'var(--color-primary-subtle)',
                    borderRadius: 24,
                    width: '80px',
                    height: '80px',
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}>
                  <span
                    id="badge_counter_text"
                    className="tutorial-display"
                    style={{
                      color: 'var(--color-primary)',
                      textAlign: 'center',
                      width: '100%',
                      display: 'inline-block',
                    }}>
                    {count}
                  </span>
                </Box>

                <HStack
                  style={{
                    gap: 16,
                    justifyContent: 'center',
                    flexWrap: 'wrap',
                    width: '100%',
                  }}>
                  <Button
                    variant="secondary"
                    size="md"
                    onClick={() => setCount((c: number) => c - 1)}>
                    Decrement
                  </Button>
                  <Button
                    variant="secondary"
                    size="md"
                    onClick={() => setCount((c: number) => c + 1)}>
                    Increment
                  </Button>
                </HStack>
              </VStack>
            </div>

            {/* Section 2: Input Box Bindings */}
            <div
              style={{
                borderRadius: 12,
                padding: 16,
                backgroundColor: 'var(--color-surface)',
                border: '1px solid var(--color-border)',
              }}>
              <VStack style={{gap: 12}}>
                <h3>Dynamic text input</h3>

                <input
                  type="text"
                  placeholder="Type your name"
                  value={username}
                  onChange={(e: any) => setUsername(e.target.value)}
                />

                <VStack style={{gap: 4}}>
                  <input
                    type="text"
                    placeholder="Enter five-digit ZIP code"
                    value={zipcode}
                    onChange={(e: {target: {value: string}}) =>
                      setZipcode(e.target.value)
                    }
                    title="Enter a five-digit ZIP code"
                  />
                  {zipInvalid && (
                    <span
                      style={{
                        color: 'var(--color-error, #ef4444)',
                        fontSize: 'var(--text-xs)',
                      }}>
                      Enter a five-digit ZIP code
                    </span>
                  )}
                </VStack>

                <textarea
                  placeholder="Type your bio"
                  value={bio}
                  onChange={(e: any) => setBio(e.target.value)}
                />

                <div
                  style={{
                    padding: 12,
                    backgroundColor: 'var(--color-surface-subtle)',
                    border: '1px solid var(--color-border)',
                    borderRadius: 8,
                  }}>
                  <HStack style={{gap: 6}}>
                    <span
                      style={{
                        fontSize: 'var(--text-sm)',
                        color: 'var(--color-text-muted)',
                      }}>
                      Hello,
                    </span>
                    <span
                      style={{
                        fontSize: 'var(--text-sm)',
                        fontWeight: 'bold',
                        color: 'var(--color-primary)',
                      }}>
                      {username === '' ? 'Stranger' : username + '!'}
                    </span>
                  </HStack>
                </div>

                <div
                  style={{
                    padding: 12,
                    backgroundColor: theme === 'dark' ? '#0f172a' : '#f8fafc',
                    borderRadius: 8,
                  }}>
                  <VStack style={{gap: 6}}>
                    <span
                      style={{
                        fontSize: 'var(--text-xs)',
                        fontWeight: 'bold',
                        color: 'var(--color-text-muted)',
                      }}>
                      Bio:
                    </span>
                    <span
                      style={{
                        fontSize: 'var(--text-sm)',
                        color: 'var(--color-text)',
                      }}>
                      {bio || 'No bio provided'}
                    </span>
                  </VStack>
                </div>
              </VStack>
            </div>
          </VStack>
        </ScrollView>
      </VStack>
    </main>
  );
}
