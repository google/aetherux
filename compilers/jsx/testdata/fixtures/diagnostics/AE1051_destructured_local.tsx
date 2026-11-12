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

// @expect: AE1051
// @scripting: off
// A component local destructured from a call the compiler cannot evaluate, read inside a JSX expression.
function summarize(n) {
  const out = {total: 0};
  for (let i = 0; i < n; i++) {
    out.total += i;
  }
  return out;
}

export default function App() {
  const [count, setCount] = useState(1);
  const {total} = summarize(count);
  return (
    <Box id="root">
      <Button id="b" onTap={() => setCount(count + 1)}>
        add
      </Button>
      <Text id="t">{total}</Text>
    </Box>
  );
}
