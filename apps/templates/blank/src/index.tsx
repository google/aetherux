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

import { GreetingCard } from './components/GreetingCard';

// `aether init` replaces the placeholder with your app's name.
const APP_NAME = '{{APP_NAME}}';

export default function App() {
  const [count, setCount] = useState(0);
  const [userName, setUserName] = useState('Aether Explorer');

  return (
    <Box padding="32px" gap="24px" background="var(--color-background)" minHeight="100vh">
      <Stack gap="8px">
        <Text fontSize="28px" fontWeight="700" color="var(--color-text)">
          Welcome to {APP_NAME}! 🚀
        </Text>
        <Text fontSize="16px" color="var(--color-text-muted)">
          Your clean, cross-platform Aether application is ready.
        </Text>
      </Stack>

      <GreetingCard name={userName} />

      <Box
        background="var(--color-surface)"
        padding="20px"
        borderRadius="12px"
        border="1px solid var(--color-border)"
        gap="16px"
      >
        <Text fontSize="16px" fontWeight="600">
          Interactive State Demo
        </Text>
        <Text fontSize="14px" color="var(--color-text-muted)">
          Current count: {count}
        </Text>
        <Stack direction="row" gap="8px">
          <Icon name="favorite" fill="outline" tint="var(--color-primary)" size={24} aria-label="Favorite" />
          <Icon name="back" aria-hidden="true" />
        </Stack>
        <Stack direction="row" gap="12px">
          <Button
            onClick={() => setCount((prev) => prev + 1)}
            background="var(--color-primary)"
            color="#FFFFFF"
            padding="10px 16px"
            borderRadius="8px"
          >
            Increment Count
          </Button>
          <Button
            onClick={() => setCount(0)}
            background="var(--color-surface)"
            color="var(--color-text)"
            border="1px solid var(--color-border)"
            padding="10px 16px"
            borderRadius="8px"
          >
            Reset
          </Button>
        </Stack>
      </Box>

      {/* Embedded Native View Extension Demo */}
      <NativeView
        type="CustomCard"
        props={{
          title: "Custom Native View",
          description: "This component is rendered inside an isolated native viewport sandbox."
        }}
      />
    </Box>
  );
}
