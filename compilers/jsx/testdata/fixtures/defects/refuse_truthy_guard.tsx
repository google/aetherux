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

// @expect: AE1058
// @outcome: ok
const LIMIT = 3;
export default function App() {
  const [count, setCount] = useState(0);
  const [items, setItems] = useState([3, 1, 2]);
  const [user, setUser] = useState(null);
  const [open, setOpen] = useState(false);
  return (
    <Box id="root">
      {count && <Text id="t1">shown when truthy</Text>}
      {items.length && <Text id="t2">has items</Text>}
      {LIMIT && <Text id="t3">under the limit</Text>}
      {items.indexOf(3) && <Text id="t4">found</Text>}
      {count > 0 && <Text id="t5">positive</Text>}
      {user && <Text id="t6">signed in</Text>}
      {open && <Text id="t7">open</Text>}
      <Text id="t0">{count}</Text>
    </Box>
  );
}
