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
// @expect: AE2106
// @forbid: AE2102 AE1058
// A component has no value a script could call: `Badge` is inlined at its
// tag and is not in the module, so the handler that calls it is refused
// (AE2106) instead of shipping a ReferenceError. `caption` is a helper and
// is hoisted as before.
function Badge({n}) {
  return <Text id="badge">{n}</Text>;
}

function caption(n) {
  return 'count is ' + n;
}

export default function App() {
  const [count, setCount] = useState(0);
  const [label, setLabel] = useState('');
  return (
    <Box id="root">
      <Badge n={count} />
      <Text id="label">{label}</Text>
      <Button
        id="b"
        onTap={() => {
          const next = count + 1;
          setCount(next);
          setLabel(caption(Badge(next)));
        }}>
        +
      </Button>
    </Box>
  );
}
