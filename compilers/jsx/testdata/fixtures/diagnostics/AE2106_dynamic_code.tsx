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

// @expect: AE2106
// @profile: parity
// @outcome: aborted
// `eval` and `Function(...)` compile text the fold never sees, `with` hides
// which names are the object's, and `arguments` outside a function of the
// script's own is the runtime's wrapper: none can be rewritten faithfully,
// so each is refused where it is written.
export default function App() {
  const [count, setCount] = useState(0);
  const obj = {count: 5};
  return (
    <Box id="root">
      <Button
        id="with"
        onTap={() => {
          with (obj) {
            setCount(count + 1);
          }
        }}>
        with
      </Button>
      <Button
        id="eval"
        onTap={() => {
          setCount(eval('count + 1'));
        }}>
        eval
      </Button>
      <Button
        id="fn"
        onTap={() => {
          setCount(new Function('return count')());
        }}>
        fn
      </Button>
      <Button
        id="args"
        onTap={() => {
          const n = arguments.length;
          setCount(n);
        }}>
        args
      </Button>
      <Text id="t">{count}</Text>
    </Box>
  );
}
