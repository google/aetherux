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

// @expect: AE2102
// @scripting: off
// A module-level helper a handler calls; with scripting off there is no script module to carry it.
// (The `let` keeps it from being inlined into a typed command, as a pure helper is.)
function double(n) {
  while (false) {}
  let r = n * 2;
  return r;
}

export default function App() {
  const [count, setCount] = useState(1);
  return (
    <Box id="root">
      <Button id="b" onTap={() => setCount(double(count))}>
        double
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
