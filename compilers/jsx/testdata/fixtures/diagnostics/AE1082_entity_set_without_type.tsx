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

// @expect: AE1082
// @outcome: ok
// `useEntitySet` stores each row as `entityType:<row id>` and no client infers
// a type, so a set declared without a literal `entityType` is refused.
export default function App() {
  const [items] = useEntitySet('catalog', {
    fetchUrl: '/resources/catalog.json',
  });
  return <Text id="count">{`${items.length} items`}</Text>;
}
