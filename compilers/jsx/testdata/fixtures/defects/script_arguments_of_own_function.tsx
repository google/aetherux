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
// @forbid: AE2106
// `arguments` inside a function the script declares -- a helper, a nested
// function, an object method -- is that function's own and is emitted as
// written; only `arguments` of the handler itself is refused (see
// diagnostics/AE2106_dynamic_code.tsx).
export default function App() {
  const [count, setCount] = useState(0);
  function total() {
    let sum = 0;
    for (let i = 0; i < arguments.length; i++) sum += arguments[i];
    return sum;
  }
  return (
    <Box id="root">
      <Button
        id="helper"
        onTap={() => {
          const n = total(1, 2, 3);
          setCount(n);
        }}>
        helper
      </Button>
      <Button
        id="nested"
        onTap={() => {
          function inner() {
            return arguments.length;
          }
          setCount(inner(1, 2));
        }}>
        nested
      </Button>
      <Button
        id="method"
        onTap={() => {
          const o = {
            m() {
              return arguments.length;
            },
          };
          setCount(o.m(1));
        }}>
        method
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
