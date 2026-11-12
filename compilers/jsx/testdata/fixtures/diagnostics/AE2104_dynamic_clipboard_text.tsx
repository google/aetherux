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

// @expect: AE2104
// @outcome: ok
// A non-scalar clipboard value computed at runtime: the native command carries only a literal or scalar CEL expression, so an array falls back to script.
export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Button id="b" onTap={() => Aether.clipboard.writeText([count] as any)}>
        copy
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
