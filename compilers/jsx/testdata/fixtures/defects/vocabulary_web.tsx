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
// @forbid: AE1058
// One binding per vocabulary name whose web form was wrong before 1.11: the
// web emitter printed `%` and unary minus as `(void 0)`, `Math.sqrt` and the
// rest of `Math` beyond six names, `Date.now()`, `Date.parse()`, `slice` and
// `toLocaleDateString()` as calls to free functions the page does not
// define, and `.includes()` (`contains` on the wire) and the date getters as
// methods no string, array or number has; `**` (6.3) is `pow`, which the web
// prints as `Math.pow`. tests/vocabulary_test.rs checks each binding's
// JavaScript by node id.
export default function App() {
  const [n] = useState(7);
  const [xs] = useState([3, 1, 2]);
  const [tags] = useState(['a', 'b']);
  const [ts] = useState(0);
  const [stamp] = useState('2026-01-02');
  const [maybe] = useState(null);
  return (
    <Box id="root">
      <Text id="rem">{n % 2}</Text>
      <Text id="neg">{-n}</Text>
      <Text id="sqrt">{Math.sqrt(n)}</Text>
      <Text id="pow">{Math.pow(n, 2)}</Text>
      <Text id="pow2">{n ** 2}</Text>
      <Text id="trunc">{Math.trunc(n / 2)}</Text>
      <Text id="spread_min">{Math.min(...xs)}</Text>
      <Text id="now">{Date.now() - ts}</Text>
      <Text id="parsed">{Date.parse(stamp)}</Text>
      <Text id="year">{new Date(ts).getFullYear()}</Text>
      <Text id="formatted">{new Date(ts).toLocaleDateString()}</Text>
      <Text id="sliced">{tags.slice(0, 1)}</Text>
      <Text id="has">{tags.includes('a') ? 'yes' : 'no'}</Text>
      <Text id="coalesced">{maybe ?? 'none'}</Text>
      <Text id="indexed">{xs[n]}</Text>
      <Text id="count">{xs.length}</Text>
      <Text id="not">{!maybe ? 'empty' : 'set'}</Text>
    </Box>
  );
}
