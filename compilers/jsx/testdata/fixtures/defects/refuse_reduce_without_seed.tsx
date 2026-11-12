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
// @forbid: AE1058
// @outcome: ok
// A `reduce` without an initial value starts from the first element, as in
// JavaScript (an empty list reads null, where JavaScript throws); it used to
// be refused. It lowers even in a lean build.
export default function App() {
  const [count, setCount] = useState(0);
  const [items, setItems] = useState([3, 1, 2]);
  return (
    <Box id="root">
      <Text id="t1">{items.reduce((p, c) => p * c)}</Text>
      <Text id="t2">{items.reduce((p, c) => p + c, 0)}</Text>
      <Text id="t0">{count}</Text>
    </Box>
  );
}
