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

// @expect: AE1059
// @scripting: off
// With scripting disabled (`--lean`), a `useState` initial value that neither folds to literal JSON nor lowers to CEL (a helper with a loop) cannot be computed on mount or emitted as a script boot initializer, so it starts as null.
function total(n) {
  let s = 0;
  let i = 0;
  while (i < n) {
    s += i;
    i++;
  }
  return s;
}
export default function App() {
  const [count, setCount] = useState(1);
  const [double, setDouble] = useState(() => total(4));
  return (
    <Box id="root">
      <Button id="b" onTap={() => setDouble(count * 2)}>
        recompute
      </Button>
      <Text id="t">{double}</Text>
    </Box>
  );
}
