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

// @valid-js
// @outcome: ok
// Closed in Stage 1.3: an arrow as a `??` operand and an object-pattern
// assignment statement are parenthesized, so both handlers re-parse.
export default function App() {
  const [count, setCount] = useState(0);
  const [onDone, setOnDone] = useState<any>(null);
  return (
    <Box id="root">
      <Button
        id="b1"
        onTap={() => {
          const cb = onDone ?? (() => {});
          cb();
          setCount(count + 1);
        }}>
        arrow as operand
      </Button>
      <Button
        id="b2"
        onTap={() => {
          let p = {a: 0};
          ({a: p.a} = {a: 1});
          setCount(p.a);
        }}>
        object-pattern assignment
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
