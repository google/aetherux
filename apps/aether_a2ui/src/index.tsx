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

// The demo's landing page: links to the A2UI v1.0 surfaces in `src/`, which
// Aether serves as routes like any `.tsx`, `.kt` or `.md` file.

/** Page title and description metadata for the A2UI demo index route. */
export const metadata = {
  title: 'A2UI on Aether',
  description:
    'Interactive A2UI v1.0 surfaces compiled on the server and rendered natively on Android, iOS, Flutter, and the web.',
};

export default function App() {
  return (
    <Stack
      direction="column"
      style={{
        minHeight: '100vh',
        width: '100%',
        backgroundColor: 'var(--color-surface-subtle)',
        color: 'var(--color-text)',
        padding: '32px 20px',
        alignItems: 'center',
      }}>
      <Stack
        direction="column"
        style={{
          width: '100%',
          maxWidth: '720px',
          gap: '24px',
        }}>
        <Stack direction="column" style={{gap: '10px'}}>
          <Text
            style={{
              alignSelf: 'flex-start',
              fontSize: 'var(--text-xs)',
              fontWeight: '600',
              color: 'var(--color-text)',
              backgroundColor: 'var(--color-surface-container)',
              border: '1px solid var(--color-border)',
              padding: '4px 12px',
              borderRadius: 'var(--radius-full)',
            }}>
            A2UI v1.0 · Zero Client Runtime
          </Text>
          <Text
            style={{
              fontSize: 'var(--text-3xl)',
              fontWeight: '700',
              lineHeight: 'var(--leading-tight)',
              color: 'var(--color-text)',
            }}>
            A2UI on Aether
          </Text>
          <Text
            style={{
              fontSize: 'var(--text-base)',
              lineHeight: 'var(--leading-relaxed)',
              color: 'var(--color-text-muted)',
            }}>
            Interactive A2UI v1.0 surfaces compiled on the server and rendered
            natively on Android, iOS, Flutter, and the web. No A2UI code runs on
            the client: each .a2ui.json or .a2ui.jsonl file compiles directly
            into an Aether screen.
          </Text>
        </Stack>

        <Stack
          direction="column"
          style={{
            backgroundColor: 'var(--color-surface)',
            borderRadius: 'var(--radius-lg)',
            border: '1px solid var(--color-border)',
            padding: '24px',
            gap: '12px',
            boxShadow: 'var(--shadow-1)',
          }}>
          <Text
            style={{
              fontSize: 'var(--text-xl)',
              fontWeight: '600',
              color: 'var(--color-text)',
            }}>
            Restaurant Finder
          </Text>
          <Text
            style={{
              fontSize: 'var(--text-sm)',
              lineHeight: 'var(--leading-normal)',
              color: 'var(--color-text-muted)',
            }}>
            Browse New York restaurants, pick a table, complete a validated
            reservation form, and receive a live confirmation driven by server
            A2UI updates.
          </Text>
          <Text
            style={{
              fontSize: 'var(--text-xs)',
              color: 'var(--color-text-muted)',
            }}>
            /restaurants · src/restaurants.a2ui.json
          </Text>
          <Button
            variant="primary"
            onClick={() => Aether.navigate('/restaurants')}
            style={{
              alignSelf: 'flex-start',
              marginTop: '4px',
              padding: '12px 20px',
              minHeight: '48px',
              borderRadius: 'var(--radius-md)',
              fontSize: 'var(--text-sm)',
              fontWeight: '600',
            }}>
            Launch Demo
          </Button>
        </Stack>

        <Stack
          direction="column"
          style={{
            backgroundColor: 'var(--color-surface)',
            borderRadius: 'var(--radius-lg)',
            border: '1px solid var(--color-border)',
            padding: '24px',
            gap: '12px',
            boxShadow: 'var(--shadow-1)',
          }}>
          <Text
            style={{
              fontSize: 'var(--text-xl)',
              fontWeight: '600',
              color: 'var(--color-text)',
            }}>
            Contact Form
          </Text>
          <Text
            style={{
              fontSize: 'var(--text-sm)',
              lineHeight: 'var(--leading-normal)',
              color: 'var(--color-text-muted)',
            }}>
            Two-way bound inputs, client-side validation checks, choice picker,
            tabs, slider, and a server-handled submit action streamed from
            JSONL.
          </Text>
          <Text
            style={{
              fontSize: 'var(--text-xs)',
              color: 'var(--color-text-muted)',
            }}>
            /contact · src/contact.a2ui.jsonl
          </Text>
          <Button
            variant="outline"
            onClick={() => Aether.navigate('/contact')}
            style={{
              alignSelf: 'flex-start',
              marginTop: '4px',
              padding: '12px 20px',
              minHeight: '48px',
              borderRadius: 'var(--radius-md)',
              border: '1px solid var(--color-border)',
              fontSize: 'var(--text-sm)',
              fontWeight: '600',
            }}>
            Open Form
          </Button>
        </Stack>

        <Stack direction="column" style={{gap: '10px', paddingTop: '4px'}}>
          <Text
            style={{
              fontSize: 'var(--text-xs)',
              fontWeight: '600',
              color: 'var(--color-text-muted)',
            }}>
            Standalone surface previews
          </Text>
          <Stack
            direction="row"
            style={{gap: '12px', flexWrap: 'wrap', alignItems: 'center'}}>
            <Button
              variant="outline"
              onClick={() => Aether.navigate('/restaurants/booking')}
              style={{
                padding: '12px 16px',
                minHeight: '48px',
                borderRadius: 'var(--radius-md)',
                border: '1px solid var(--color-border)',
                fontSize: 'var(--text-sm)',
                fontWeight: '500',
              }}>
              Booking
            </Button>
            <Button
              variant="outline"
              onClick={() => Aether.navigate('/restaurants/confirmation')}
              style={{
                padding: '12px 16px',
                minHeight: '48px',
                borderRadius: 'var(--radius-md)',
                border: '1px solid var(--color-border)',
                fontSize: 'var(--text-sm)',
                fontWeight: '500',
              }}>
              Confirmation
            </Button>
          </Stack>
        </Stack>
      </Stack>
    </Stack>
  );
}
