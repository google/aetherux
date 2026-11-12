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

// @outcome: ok
// @profile: strict
// @forbid: AE1051 AE1058
// Stage 3.4: what a name inside a component stands for is decided by where
// its value was written, not by which scopes happen to be innermost when the
// value is used. Every value here crosses a module boundary: `x` is written
// in this file and passed through `Mid` (which has an `x` of its own) to
// `Leaf`; `n` is this route's state, rendered by markup this route passes
// into `Mid`, whose own `n` is a constant; and `unit` is a string literal
// that `Leaf` uses inside an expression, where it once lowered as the state
// key `unit`.
import Mid from './Mid';

export default function App() {
  const [n, setN] = useState(0);
  const x = 'route';
  return (
    <Box id="root">
      <Mid val={x} slot={<Text id="slot">{n}</Text>} />
    </Box>
  );
}
