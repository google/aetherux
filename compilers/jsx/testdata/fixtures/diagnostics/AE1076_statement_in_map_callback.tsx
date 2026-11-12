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

// @expect: AE1076
// @outcome: ok
// An imperative statement (non-returning `if`) in a `.map` callback: the callback is lowered once, as the list's template, so imperative statements are skipped and the finding says so.
export default function App() {
  const [items] = useState([{id: 'a', name: 'Ada', hidden: false}]);
  return (
    <Box id="root">
      {items.map((item) => {
        if (item.hidden) {
          console.log(item.id);
        }
        return <Text key={item.id}>{item.name}</Text>;
      })}
    </Box>
  );
}
