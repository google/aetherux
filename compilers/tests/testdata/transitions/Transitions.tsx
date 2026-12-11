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

// Cross-dialect transitions fixture (transitions_parity_test.rs): the same intent as
// Transitions.kt, Transitions.swift and transitions.dart.
export default function Transitions() {
  const [on, setOn] = useState(false);
  return (
    <VStack>
      <Text style={{ opacity: on ? 1 : 0.4, transition: 'opacity 300ms ease-in-out' }}>Fade</Text>
      <Text style={{ transform: on ? 'scale(1.2)' : 'scale(1)', transition: 'transform spring(snappy)' }}>
        Snap
      </Text>
      {on && (
        <Text enterFrom={{ opacity: 0 }} exitTo={{ opacity: 0 }}>
          Toast
        </Text>
      )}
      {on && (
        <Text enterFrom={{ transform: 'translateY(100%)' }} exitTo={{ transform: 'translateY(100%)' }}>
          Sheet
        </Text>
      )}
      <Button onClick={() => setOn(!on)}>Toggle</Button>
    </VStack>
  );
}
