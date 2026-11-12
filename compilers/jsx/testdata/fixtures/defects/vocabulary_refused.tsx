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
// A lean build: with a script module, a binding CEL cannot express runs as
// JavaScript instead of being refused.
// @expect: AE1058
// @forbid: AE2106 AE2102
// A binding may call only the names of the binding language's vocabulary
// (src/expr/vocab.rs): what every client evaluates. A method or function
// outside it used to lower to a call by that name, which the web printed as a
// call to nothing (`ReferenceError`, caught, an empty string in the page) or
// as a method no value has, and the native evaluator rejected at run time.
// Each is now AE1058 at compile time, naming the call and what to do. A
// pure helper of the module (`pretty`) is not outside the vocabulary: its
// body is inlined, so the binding is `count * 2`.
function pretty(n) {
  return n * 2;
}

export default function App() {
  const [price] = useState(3.5);
  const [items] = useState(['a', 'b']);
  const [count] = useState(1);
  return (
    <Box id="root">
      <Text id="fixed">{price.toPrecision(2)}</Text>
      <Text id="popped">{items.pop()}</Text>
      <Text id="joined">{items.reverse()}</Text>
      <Text id="random">{Math.random() * count}</Text>
      <Text id="helper">{pretty(count)}</Text>
      <Text id="ok">{items.slice(0, 1).length + Math.round(price)}</Text>
    </Box>
  );
}
