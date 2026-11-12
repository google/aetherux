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

// @expect: AE1037
// A `.map(...)` loop whose element has no `key`.
export default function App() {
  const [names, setNames] = useState(['Ada', 'Grace']);
  return (
    <Box id="root">
      {names.map((name) => (
        <Text id="n">{name}</Text>
      ))}
    </Box>
  );
}
