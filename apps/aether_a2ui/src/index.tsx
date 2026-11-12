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

export default function App() {
  return (
    <Box padding="24px" gap="16px" background="var(--color-background)" minHeight="100vh">
      <Stack gap="6px">
        <Text fontSize="28px" fontWeight="700" color="var(--color-text)">
          A2UI on Aether
        </Text>
        <Text fontSize="15px" color="var(--color-text-muted)">
          A2UI v1.0 surfaces rendered natively on Android, iOS and the web. No A2UI code runs on
          the client: each `.a2ui.json` file in `src/` compiles into an Aether screen.
        </Text>
      </Stack>
      <Button variant="primary" onClick={() => Aether.navigate('/restaurants')}>
        Restaurant Finder
      </Button>
      <Button variant="outline" onClick={() => Aether.navigate('/contact')}>
        Contact form
      </Button>
    </Box>
  );
}
