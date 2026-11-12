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
// `NaN` and `Infinity` have no literal on the wire; an unbound name is a
// state read, so each used to lower to a binding that read a store key by
// that name, and then was refused. Each now lowers to the IEEE quotient that
// produces it (`0 / 0`, `1 / 0`), even in a lean build.
export default function App() {
  const [n, setN] = useState(2);
  return (
    <Box id="root">
      <Text id="t1">{n === NaN ? 'never' : 'a number'}</Text>
      <Text id="t2">{n > Infinity ? 'no' : 'yes'}</Text>
      <Text id="t0">{n / 0 > 1 ? 'unbounded' : 'bounded'}</Text>
    </Box>
  );
}
