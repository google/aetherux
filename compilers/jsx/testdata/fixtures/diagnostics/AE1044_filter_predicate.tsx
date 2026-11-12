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

// @expect: AE1044
// A `.filter(...)` predicate whose body performs side effects or unsupported statements cannot travel to the clients.
export default function App() {
  const [items, setItems] = useState([
    {title: 'a', done: true},
    {title: 'b', done: false},
  ]);
  return (
    <Box id="root">
      {items
        .filter((item) => {
          console.log(item.title);
          return item.done;
        })
        .map((item) => (
          <Text id="t" key={item.title}>
            {item.title}
          </Text>
        ))}
    </Box>
  );
}
