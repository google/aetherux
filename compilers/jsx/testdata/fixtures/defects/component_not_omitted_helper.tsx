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

// @scripting: off
// @outcome: ok
// @expect: AE2102
// @forbid: AE2106
// With scripting off, a real helper is still reported as omitted (`fmt`,
// once); the component beside it is not. (`fmt` declares a `let`, so the
// binding cannot inline it the way it inlines a pure helper.)
function Row({label}) {
  return <Text id="row">{label}</Text>;
}

function fmt(n) {
  while (false) {}
  let s = n + ' items';
  return s;
}

export default function App() {
  const [count, setCount] = useState(0);
  return (
    <Box id="root">
      <Row label={fmt(count)} />
      <Button id="b" onTap={() => setCount(count + 1)}>
        +
      </Button>
    </Box>
  );
}
